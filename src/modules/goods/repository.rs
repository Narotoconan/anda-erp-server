//! 货物自身的写入、行锁和约束错误映射。

use std::time::SystemTime;

use sea_orm::{
    entity::prelude::*, ActiveValue::Set, DatabaseTransaction, IntoActiveModel, QuerySelect,
};

use crate::{
    database::error::violates_unique_key,
    models::_entities::{
        goods::{ActiveModel, Column, Entity, Model},
        sea_orm_active_enums::GoodsStatus as DbStatus,
    },
};

use super::{
    error::{GoodsError, GoodsResult},
    reference::GoodsAssignment,
    types::{CreateGoods, GoodsStatus, UpdateGoods},
};

pub(super) struct Goods(Model);

impl Goods {
    pub(super) fn status(&self) -> GoodsStatus {
        self.0.status.clone().into()
    }

    pub(super) fn assignment(&self) -> GoodsAssignment {
        GoodsAssignment {
            brand_id: self.0.brand_id,
            goods_category_id: self.0.goods_category_id,
            status: self.status(),
        }
    }

    pub(super) fn changed_fields(&self, mut patch: UpdateGoods) -> UpdateGoods {
        patch.brand_id = patch.brand_id.filter(|id| *id != self.0.brand_id);
        patch.goods_category_id = patch
            .goods_category_id
            .filter(|id| *id != self.0.goods_category_id);
        patch.remark = patch.remark.filter(|remark| *remark != self.0.remark);
        patch.track_production_month = patch
            .track_production_month
            .filter(|track| *track != self.0.track_production_month);
        patch
    }
}

pub(super) async fn lock_live(txn: &DatabaseTransaction, id: Uuid) -> GoodsResult<Goods> {
    find_live_for_update(txn, id)
        .await?
        .ok_or(GoodsError::NotFound)
}

pub(super) async fn find_live_for_update(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> Result<Option<Goods>, DbErr> {
    Ok(Entity::find_by_id(id)
        .filter(Column::DeletedAt.is_null())
        .lock_exclusive()
        .one(txn)
        .await?
        .map(Goods))
}

pub(super) async fn insert(
    txn: &DatabaseTransaction,
    input: CreateGoods,
    track_production_month: bool,
) -> GoodsResult<Uuid> {
    let row = ActiveModel {
        brand_id: Set(input.brand_id),
        goods_category_id: Set(input.goods_category_id),
        remark: Set(input.remark),
        track_production_month: Set(track_production_month),
        ..Default::default()
    }
    .insert(txn)
    .await
    .map_err(write_error)?;
    Ok(row.id)
}

pub(super) async fn update(
    txn: &DatabaseTransaction,
    Goods(current): Goods,
    patch: UpdateGoods,
) -> GoodsResult<()> {
    if patch.brand_id.is_none()
        && patch.goods_category_id.is_none()
        && patch.remark.is_none()
        && patch.track_production_month.is_none()
    {
        return Ok(());
    }
    let mut active = current.into_active_model();
    if let Some(id) = patch.brand_id {
        active.brand_id = Set(id);
    }
    if let Some(id) = patch.goods_category_id {
        active.goods_category_id = Set(id);
    }
    if let Some(remark) = patch.remark {
        active.remark = Set(remark);
    }
    if let Some(track) = patch.track_production_month {
        active.track_production_month = Set(track);
    }
    active.update(txn).await.map_err(write_error)?;
    Ok(())
}

pub(super) async fn set_status(
    txn: &DatabaseTransaction,
    Goods(current): Goods,
    status: GoodsStatus,
) -> GoodsResult<()> {
    let mut active = current.into_active_model();
    active.status = Set(status.into());
    active.update(txn).await?;
    Ok(())
}

pub(super) async fn soft_delete(
    txn: &DatabaseTransaction,
    Goods(current): Goods,
) -> GoodsResult<()> {
    let mut active = current.into_active_model();
    active.deleted_at = Set(Some(DateTimeUtc::from(SystemTime::now()).fixed_offset()));
    active.update(txn).await?;
    Ok(())
}

fn write_error(error: DbErr) -> GoodsError {
    if violates_unique_key(&error, "goods_live_brand_category_key") {
        GoodsError::DuplicateCombination
    } else {
        error.into()
    }
}

impl From<DbStatus> for GoodsStatus {
    fn from(status: DbStatus) -> Self {
        match status {
            DbStatus::Enabled => Self::Enabled,
            DbStatus::Disabled => Self::Disabled,
        }
    }
}

impl From<GoodsStatus> for DbStatus {
    fn from(status: GoodsStatus) -> Self {
        match status {
            GoodsStatus::Enabled => Self::Enabled,
            GoodsStatus::Disabled => Self::Disabled,
        }
    }
}

/// 先保护所属货物，包含停用和已删除的原行，之后由规格模块区分新旧引用。
pub(in crate::modules) async fn lock_references(
    tx: &DatabaseTransaction,
    ids: Vec<Uuid>,
) -> Result<(), DbErr> {
    use sea_orm::QueryOrder;
    Entity::find()
        .filter(Column::Id.is_in(ids))
        .order_by_asc(Column::Id)
        .lock_shared()
        .all(tx)
        .await?;
    Ok(())
}
