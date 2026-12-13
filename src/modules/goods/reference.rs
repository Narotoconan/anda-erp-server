//! 规格型号写入持有货物行锁，和档案状态、归属修改及删除依次生效。

use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use super::{repository, GoodsStatus};

pub(in crate::modules) struct GoodsAssignment {
    pub brand_id: Uuid,
    pub goods_category_id: Uuid,
    pub status: GoodsStatus,
}

pub(in crate::modules) async fn lock_live(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> Result<Option<GoodsAssignment>, DbErr> {
    Ok(repository::find_live_for_update(txn, id)
        .await?
        .map(|goods| goods.assignment()))
}

pub(in crate::modules) use super::repository::lock_references;
