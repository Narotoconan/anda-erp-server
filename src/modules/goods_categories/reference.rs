//! 查验新关联和读取既有关联，由调用用例决定授权与事务提交。

use sea_orm::{ConnectionTrait, DatabaseTransaction};
use uuid::Uuid;

use super::{
    error::{GoodsCategoryError, GoodsCategoryResult},
    repository,
    types::{GoodsCategoryNodeType, GoodsCategoryProfile, GoodsCategoryStatus},
};

/// 以保存的类目 ID 读取当前资料，包含已停用和软删除的记录。
///
/// 同名重建会分配新 ID，历史统计单位依然取原记录的当前值。
pub async fn get(db: &impl ConnectionTrait, id: Uuid) -> GoodsCategoryResult<GoodsCategoryProfile> {
    repository::get(db, id).await
}

/// 在保存关联的同一事务内校验节点，并持有共享行锁直至事务结束。
///
/// `FOR SHARE` 允许多笔关联同时校验。停用或软删除的更新会等待持锁事务结束。
pub async fn lock_enabled(
    txn: &DatabaseTransaction,
    id: Uuid,
    node_type: GoodsCategoryNodeType,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    let node = repository::lock_live(txn, id).await?;
    if node.node_type != node_type {
        return Err(GoodsCategoryError::UnexpectedNodeType);
    }
    if node.status != GoodsCategoryStatus::Enabled {
        return Err(GoodsCategoryError::DisabledNode);
    }
    Ok(node)
}

#[cfg(test)]
mod tests {
    use loco_rs::testing::prelude::boot_test;
    use sea_orm::TransactionTrait;
    use serial_test::serial;

    use crate::app::App;

    use super::super::types::{CreateGoodsCategory, UpdateGoodsCategory};
    use super::{
        get, lock_enabled, repository, GoodsCategoryError, GoodsCategoryNodeType,
        GoodsCategoryStatus,
    };

    #[tokio::test]
    #[serial]
    async fn reads_the_current_unit_from_the_original_reference_after_soft_deletion() {
        let boot = boot_test::<App>().await.unwrap();
        let db = &boot.app_context.db;
        let txn = db.begin().await.unwrap();
        let parent = repository::insert(
            &txn,
            CreateGoodsCategory {
                name: "灭火器材".to_owned(),
                node_type: GoodsCategoryNodeType::Category,
                parent_id: None,
                sort_order: None,
                stat_unit: None,
                default_skus: Vec::new(),
                default_track_production_month: false,
            },
            None,
        )
        .await
        .unwrap();
        let goods_input = |unit: &str| CreateGoodsCategory {
            name: "干粉灭火器".to_owned(),
            node_type: GoodsCategoryNodeType::Goods,
            parent_id: Some(parent.id),
            sort_order: None,
            stat_unit: Some(unit.to_owned()),
            default_skus: Vec::new(),
            default_track_production_month: false,
        };
        let original = repository::insert(&txn, goods_input("具"), Some(&parent.code))
            .await
            .unwrap();
        let historical_category_id = original.id;
        txn.commit().await.unwrap();
        let original = get(db, historical_category_id).await.unwrap();
        assert_eq!(original.stat_unit.as_deref(), Some("具"));

        let txn = db.begin().await.unwrap();
        assert!(matches!(
            lock_enabled(&txn, parent.id, GoodsCategoryNodeType::Goods).await,
            Err(GoodsCategoryError::UnexpectedNodeType)
        ));
        let target = lock_enabled(&txn, historical_category_id, GoodsCategoryNodeType::Goods)
            .await
            .unwrap();
        repository::update(
            &txn,
            target,
            UpdateGoodsCategory {
                name: None,
                sort_order: None,
                stat_unit: Some(Some("箱".to_owned())),
                default_skus: None,
                default_track_production_month: None,
            },
        )
        .await
        .unwrap();
        txn.commit().await.unwrap();
        let edited = get(db, historical_category_id).await.unwrap();
        assert_eq!(edited.stat_unit.as_deref(), Some("箱"));

        let txn = db.begin().await.unwrap();
        let disabled = repository::set_status(&txn, &edited, GoodsCategoryStatus::Disabled)
            .await
            .unwrap();
        assert!(matches!(
            lock_enabled(&txn, historical_category_id, GoodsCategoryNodeType::Goods).await,
            Err(GoodsCategoryError::DisabledNode)
        ));
        repository::soft_delete(&txn, &disabled).await.unwrap();
        assert!(matches!(
            lock_enabled(&txn, historical_category_id, GoodsCategoryNodeType::Goods).await,
            Err(GoodsCategoryError::NotFound)
        ));
        let rebuilt = repository::insert(&txn, goods_input("件"), Some(&parent.code))
            .await
            .unwrap();
        assert!(lock_enabled(&txn, rebuilt.id, GoodsCategoryNodeType::Goods)
            .await
            .is_ok());
        txn.commit().await.unwrap();

        let history = get(db, historical_category_id).await.unwrap();
        assert_eq!(history.code, original.code);
        assert_eq!(history.stat_unit.as_deref(), Some("箱"));
        assert!(history.deleted_at.is_some());
        assert_ne!(history.id, rebuilt.id);
        assert_eq!(
            get(db, rebuilt.id).await.unwrap().stat_unit.as_deref(),
            Some("件")
        );
    }
}
