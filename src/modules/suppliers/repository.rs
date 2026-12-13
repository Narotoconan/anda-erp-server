//! 供应商的持久化、查询、行锁和数据库错误映射。

use std::time::SystemTime;

use sea_orm::{
    entity::prelude::*,
    ActiveValue::{Set, Unchanged},
    DatabaseTransaction, PaginatorTrait, QueryOrder, QuerySelect,
};

use crate::{
    database::{
        error::violates_unique_key, pagination::fetch_page, search::postgres_substring_pattern,
    },
    models::_entities::{
        sea_orm_active_enums::{SupplierSource as DbSource, SupplierStatus as DbStatus},
        suppliers::{ActiveModel, Column, Entity, Model},
    },
    modules::AssociationOption,
    shared::pagination::PageRequest,
};

use super::{
    error::{SupplierError, SupplierResult},
    types::{SupplierDetails, SupplierProfile, SupplierSearch, SupplierSource, SupplierStatus},
};

// 管理查询和关联选项共用软删除筛选，由调用方决定是否保留停用档案。
fn live() -> sea_orm::Select<Entity> {
    Entity::find().filter(Column::DeletedAt.is_null())
}

pub(super) async fn list(
    db: &impl ConnectionTrait,
    filters: SupplierSearch,
    page: PageRequest,
) -> SupplierResult<(Vec<SupplierProfile>, u64)> {
    let mut query = live();
    if let Some(keyword) = filters.keyword {
        let pattern = postgres_substring_pattern(keyword.trim(), "keyword")
            .map_err(|issue| SupplierError::InvalidParameters(vec![issue]))?;
        // 多位联系人同时命中时，EXISTS 使该供应商在分页计数中只出现一次。
        query = query.filter(Expr::cust_with_values(
            "(name ILIKE $1 ESCAPE '!' OR code ILIKE $1 ESCAPE '!' OR EXISTS (
                SELECT 1
                  FROM jsonb_array_elements(contacts) AS contact(value)
                 WHERE contact.value ->> 'name' ILIKE $1 ESCAPE '!'
                    OR contact.value ->> 'contact_info' ILIKE $1 ESCAPE '!'
            ))",
            [pattern],
        ));
    }
    if let Some(status) = filters.status {
        query = query.filter(Column::Status.eq(DbStatus::from(status)));
    }
    if let Some(source) = filters.source {
        query = query.filter(Column::Source.eq(DbSource::from(source)));
    }
    let paginator = query
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
        .paginate(db, page.page_size());
    let (items, total) = fetch_page(&paginator, page).await?;
    let items = items
        .into_iter()
        .map(profile)
        .collect::<SupplierResult<_>>()?;
    Ok((items, total))
}

pub(super) async fn list_options(
    db: &impl ConnectionTrait,
) -> SupplierResult<Vec<AssociationOption>> {
    live()
        .filter(Column::Status.eq(DbStatus::Enabled))
        .select_only()
        .columns([Column::Id, Column::Name])
        .order_by_desc(Column::CreatedAt)
        .order_by_asc(Column::Name)
        .into_model::<AssociationOption>()
        .all(db)
        .await
        .map_err(SupplierError::from)
}

pub(super) async fn get(db: &impl ConnectionTrait, id: Uuid) -> SupplierResult<SupplierProfile> {
    profile(
        live()
            .filter(Column::Id.eq(id))
            .one(db)
            .await?
            .ok_or(SupplierError::NotFound)?,
    )
}

// 编辑、启停和删除共用此行锁，字段合并与状态判断都基于取锁后读到的档案。
pub(super) async fn lock_live(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> SupplierResult<SupplierProfile> {
    profile(
        live()
            .filter(Column::Id.eq(id))
            .lock_exclusive()
            .one(txn)
            .await?
            .ok_or(SupplierError::NotFound)?,
    )
}

pub(super) async fn insert(
    txn: &DatabaseTransaction,
    details: SupplierDetails,
) -> SupplierResult<SupplierProfile> {
    let active = with_details(<ActiveModel as Default>::default(), details)?;
    profile(active.insert(txn).await.map_err(write_error)?)
}

pub(super) async fn update(
    txn: &DatabaseTransaction,
    supplier: SupplierProfile,
    details: SupplierDetails,
) -> SupplierResult<SupplierProfile> {
    let active = with_details(for_update(&supplier), details)?;
    profile(active.update(txn).await.map_err(write_error)?)
}

pub(super) async fn set_status(
    txn: &DatabaseTransaction,
    supplier: SupplierProfile,
    status: SupplierStatus,
) -> SupplierResult<SupplierProfile> {
    let mut active = for_update(&supplier);
    active.status = Set(status.into());
    profile(active.update(txn).await?)
}

// 保留原档案和 ID，供既有关联继续引用。
pub(super) async fn soft_delete(
    txn: &DatabaseTransaction,
    supplier: SupplierProfile,
) -> SupplierResult<()> {
    let mut active = for_update(&supplier);
    active.deleted_at = Set(Some(DateTimeUtc::from(SystemTime::now()).fixed_offset()));
    active.update(txn).await?;
    Ok(())
}

fn for_update(supplier: &SupplierProfile) -> ActiveModel {
    ActiveModel {
        id: Unchanged(supplier.id),
        // 保存钩子以档案的原更新时间为基准推进时间戳。
        updated_at: Unchanged(supplier.updated_at),
        ..Default::default()
    }
}

fn with_details(mut active: ActiveModel, details: SupplierDetails) -> SupplierResult<ActiveModel> {
    active.name = Set(details.name);
    active.source = Set(details.source.into());
    active.purchase_platform = Set(details.purchase_platform);
    active.shop_url = Set(details.shop_url);
    active.contacts =
        Set(serde_json::to_value(details.contacts)
            .map_err(|error| DbErr::Json(error.to_string()))?);
    Ok(active)
}

fn profile(supplier: Model) -> SupplierResult<SupplierProfile> {
    Ok(SupplierProfile {
        id: supplier.id,
        code: supplier.code,
        status: supplier.status.into(),
        details: SupplierDetails {
            name: supplier.name,
            source: supplier.source.into(),
            purchase_platform: supplier.purchase_platform,
            shop_url: supplier.shop_url,
            contacts: serde_json::from_value(supplier.contacts)
                .map_err(|error| DbErr::Json(error.to_string()))?,
        },
        created_at: supplier.created_at,
        updated_at: supplier.updated_at,
    })
}

// 由未删除名称的唯一索引裁决并发重名，按索引名识别业务冲突。
fn write_error(error: DbErr) -> SupplierError {
    if violates_unique_key(&error, "suppliers_live_name_key") {
        SupplierError::DuplicateName
    } else {
        error.into()
    }
}

impl From<DbSource> for SupplierSource {
    fn from(source: DbSource) -> Self {
        match source {
            DbSource::RegionalAgent => Self::RegionalAgent,
            DbSource::ManufacturerDirect => Self::ManufacturerDirect,
            DbSource::OnlineShop => Self::OnlineShop,
            DbSource::Other => Self::Other,
        }
    }
}

impl From<SupplierSource> for DbSource {
    fn from(source: SupplierSource) -> Self {
        match source {
            SupplierSource::RegionalAgent => Self::RegionalAgent,
            SupplierSource::ManufacturerDirect => Self::ManufacturerDirect,
            SupplierSource::OnlineShop => Self::OnlineShop,
            SupplierSource::Other => Self::Other,
        }
    }
}

impl From<DbStatus> for SupplierStatus {
    fn from(status: DbStatus) -> Self {
        match status {
            DbStatus::Enabled => Self::Enabled,
            DbStatus::Disabled => Self::Disabled,
        }
    }
}

impl From<SupplierStatus> for DbStatus {
    fn from(status: SupplierStatus) -> Self {
        match status {
            SupplierStatus::Enabled => Self::Enabled,
            SupplierStatus::Disabled => Self::Disabled,
        }
    }
}

/// 只用于新增和更换供应商。保留原关联时由采购按原 ID 和快照继续办理。
pub(in crate::modules) async fn lock_references(
    tx: &DatabaseTransaction,
    ids: Vec<Uuid>,
) -> Result<std::collections::HashMap<Uuid, (String, bool)>, DbErr> {
    let rows = live()
        .filter(Column::Id.is_in(ids))
        .order_by_asc(Column::Id)
        .lock_shared()
        .all(tx)
        .await?;
    Ok(rows
        .into_iter()
        .map(|m| (m.id, (m.name, m.status == DbStatus::Enabled)))
        .collect())
}

/// 只写手工来源。并发提交相同规格时保留首次添加时间。
pub(super) async fn add_manual_skus(
    tx: &DatabaseTransaction,
    supplier_id: Uuid,
    codes: &std::collections::BTreeSet<String>,
) -> Result<u64, DbErr> {
    use crate::models::_entities::supplier_skus::{
        ActiveModel as Supply, Column as Field, Entity as Supplies,
    };
    use sea_orm::sea_query::OnConflict;
    let rows = codes.iter().map(|code| Supply {
        supplier_id: Set(supplier_id),
        sku_code: Set(code.clone()),
        ..Default::default()
    });
    Supplies::insert_many(rows)
        .on_conflict(
            OnConflict::columns([Field::SupplierId, Field::SkuCode])
                .do_nothing()
                .to_owned(),
        )
        .exec_without_returning(tx)
        .await
}
