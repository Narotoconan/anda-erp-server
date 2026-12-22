//! 规格型号自身的行锁、写入和货物引用检查。

use std::time::SystemTime;

use sea_orm::{
    entity::prelude::*, ActiveValue::Set, DatabaseTransaction, IntoActiveModel, QuerySelect, Select,
};

use crate::{
    database::error::violates_unique_key,
    models::_entities::{
        sea_orm_active_enums::SkuStatus as DbStatus,
        skus::{ActiveModel, Column, Entity, Model},
    },
};

use super::{
    error::{SkuError, SkuResult},
    types::{NormalizedUpdateSku, SkuSpecification, SkuStatus},
};

pub(super) struct Sku(Model);

impl Sku {
    pub(super) fn status(&self) -> SkuStatus {
        self.0.status.into()
    }

    pub(super) fn code(&self) -> &str {
        &self.0.code
    }
}

fn for_goods(id: Uuid) -> Select<Entity> {
    Entity::find().filter(Column::GoodsId.eq(id))
}

/// 在持有所属货物行锁时检查是否曾创建规格型号。
pub(in crate::modules) async fn has_any_for_goods(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> Result<bool, DbErr> {
    for_goods(id).exists(txn).await
}

/// 在持有所属货物行锁时检查是否还有未删除的规格型号。
pub(in crate::modules) async fn has_live_for_goods(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> Result<bool, DbErr> {
    for_goods(id)
        .filter(Column::DeletedAt.is_null())
        .exists(txn)
        .await
}

/// 在持有所属货物行锁时，按稳定编号顺序共享锁定名下全部未删除的规格型号并返回编号列表。
pub(in crate::modules) async fn lock_live_codes_for_goods(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> Result<Vec<String>, DbErr> {
    use sea_orm::QueryOrder;
    for_goods(id)
        .filter(Column::DeletedAt.is_null())
        .select_only()
        .column(Column::Code)
        .order_by_asc(Column::Code)
        .lock_shared()
        .into_tuple::<String>()
        .all(txn)
        .await
}

pub(super) async fn goods_id(txn: &DatabaseTransaction, id: Uuid) -> SkuResult<Uuid> {
    Entity::find_by_id(id)
        .select_only()
        .column(Column::GoodsId)
        .filter(Column::DeletedAt.is_null())
        .into_tuple::<Uuid>()
        .one(txn)
        .await?
        .ok_or(SkuError::NotFound)
}

pub(super) async fn lock_live(txn: &DatabaseTransaction, id: Uuid) -> SkuResult<Sku> {
    Entity::find_by_id(id)
        .filter(Column::DeletedAt.is_null())
        .lock_exclusive()
        .one(txn)
        .await?
        .map(Sku)
        .ok_or(SkuError::NotFound)
}

pub(super) async fn insert(
    txn: &DatabaseTransaction,
    goods_id: Uuid,
    specification: SkuSpecification,
    stock_baseline: i64,
    retail_price: Option<Decimal>,
    sale_price: Option<Decimal>,
) -> SkuResult<String> {
    let row = ActiveModel {
        goods_id: Set(goods_id),
        name: Set(specification.name),
        model: Set(specification.model),
        stock_baseline: Set(stock_baseline),
        retail_price: Set(retail_price),
        sale_price: Set(sale_price),
        ..Default::default()
    }
    .insert(txn)
    .await
    .map_err(write_error)?;
    Ok(row.code)
}

pub(super) async fn update(
    txn: &DatabaseTransaction,
    Sku(current): Sku,
    patch: NormalizedUpdateSku,
) -> SkuResult<()> {
    let name = patch.name.filter(|name| *name != current.name);
    let model = patch.model.filter(|model| *model != current.model);
    let stock_baseline = patch
        .stock_baseline
        .filter(|baseline| *baseline != current.stock_baseline);
    let retail_price = patch
        .retail_price
        .filter(|price| *price != current.retail_price);
    let sale_price = patch
        .sale_price
        .filter(|price| *price != current.sale_price);
    if name.is_none()
        && model.is_none()
        && stock_baseline.is_none()
        && retail_price.is_none()
        && sale_price.is_none()
    {
        return Ok(());
    }
    let mut active = current.into_active_model();
    if let Some(name) = name {
        active.name = Set(name);
    }
    if let Some(model) = model {
        active.model = Set(model);
    }
    if let Some(stock_baseline) = stock_baseline {
        active.stock_baseline = Set(stock_baseline);
    }
    if let Some(retail_price) = retail_price {
        active.retail_price = Set(retail_price);
    }
    if let Some(sale_price) = sale_price {
        active.sale_price = Set(sale_price);
    }
    active.update(txn).await.map_err(write_error)?;
    Ok(())
}

pub(super) async fn set_status(
    txn: &DatabaseTransaction,
    Sku(current): Sku,
    status: SkuStatus,
) -> SkuResult<()> {
    let mut active = current.into_active_model();
    active.status = Set(status.into());
    active.update(txn).await?;
    Ok(())
}

pub(super) async fn soft_delete(txn: &DatabaseTransaction, Sku(current): Sku) -> SkuResult<()> {
    let mut active = current.into_active_model();
    active.deleted_at = Set(Some(DateTimeUtc::from(SystemTime::now()).fixed_offset()));
    active.update(txn).await?;
    Ok(())
}

fn write_error(error: DbErr) -> SkuError {
    if violates_unique_key(&error, "skus_live_goods_name_key") {
        SkuError::DuplicateName
    } else {
        error.into()
    }
}

impl From<DbStatus> for SkuStatus {
    fn from(status: DbStatus) -> Self {
        match status {
            DbStatus::Enabled => Self::Enabled,
            DbStatus::Disabled => Self::Disabled,
        }
    }
}

impl From<SkuStatus> for DbStatus {
    fn from(status: SkuStatus) -> Self {
        match status {
            SkuStatus::Enabled => Self::Enabled,
            SkuStatus::Disabled => Self::Disabled,
        }
    }
}

/// 归属固定。只复核首轮找到的编号，避免并发新建的规格绕过所属货物的行锁。
pub(in crate::modules) async fn lock_availability(
    tx: &DatabaseTransaction,
    requested: &[String],
) -> Result<std::collections::HashMap<String, bool>, DbErr> {
    use sea_orm::QueryOrder;
    let (codes, ids): (Vec<String>, Vec<Uuid>) = Entity::find()
        .filter(Column::Code.is_in(requested.iter().cloned()))
        .select_only()
        .columns([Column::Code, Column::GoodsId])
        .into_tuple::<(String, Uuid)>()
        .all(tx)
        .await?
        .into_iter()
        .unzip();
    crate::modules::goods::reference::lock_references(tx, ids).await?;
    Entity::find()
        .filter(Column::Code.is_in(codes.iter().cloned()))
        .order_by_asc(Column::Code)
        .lock_shared()
        .all(tx)
        .await?;
    super::queries::availability(tx, codes).await
}

/// 按 `goods -> skus` 顺序对在册（未删除）规格型号加共享锁，并返回库存过账所需的商品快照。
pub(in crate::modules) async fn lock_live_for_inventory(
    tx: &DatabaseTransaction,
    requested: &[String],
) -> Result<std::collections::HashMap<String, super::types::SkuInventorySnapshot>, DbErr> {
    use sea_orm::QueryOrder;
    if requested.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let (codes, ids): (Vec<String>, Vec<Uuid>) = Entity::find()
        .filter(Column::Code.is_in(requested.iter().cloned()))
        .filter(Column::DeletedAt.is_null())
        .select_only()
        .columns([Column::Code, Column::GoodsId])
        .into_tuple::<(String, Uuid)>()
        .all(tx)
        .await?
        .into_iter()
        .unzip();
    if codes.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    crate::modules::goods::reference::lock_references(tx, ids).await?;
    let locked_codes: Vec<String> = Entity::find()
        .filter(Column::Code.is_in(codes))
        .filter(Column::DeletedAt.is_null())
        .select_only()
        .column(Column::Code)
        .order_by_asc(Column::Code)
        .lock_shared()
        .into_tuple::<String>()
        .all(tx)
        .await?;
    super::queries::inventory_snapshots(tx, locked_codes).await
}
