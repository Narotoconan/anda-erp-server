//! 货物管理用例负责授权、关联校验和事务边界。

use sea_orm::{DatabaseConnection, DatabaseTransaction};
use uuid::Uuid;

use crate::{
    authentication::VerifiedSession,
    modules::{
        admin_write, brands,
        goods_categories::{self, GoodsCategoryNodeType},
        inventory, skus, users,
    },
    shared::{pagination::PageRequest, validation::FieldIssue},
};

use super::{
    error::{GoodsError, GoodsResult},
    queries, repository,
    types::{
        CreateGoods, GoodsOption, GoodsProfile, GoodsSearch, GoodsSearchEntry, GoodsStatus,
        UpdateGoods,
    },
    validation::normalize_remark,
};

pub async fn search(
    db: &DatabaseConnection,
    session: VerifiedSession,
    filters: GoodsSearch,
    page: PageRequest,
) -> GoodsResult<(Vec<GoodsSearchEntry>, u64)> {
    users::validate_session(db, session).await?;
    let (profiles, total) = queries::search(db, filters, page).await?;
    if profiles.is_empty() {
        return Ok((Vec::new(), total));
    }
    let ids: Vec<Uuid> = profiles.iter().map(|profile| profile.id).collect();
    let mut sku_map = inventory::summarize_goods_skus(db, &ids).await?;
    let entries = profiles
        .into_iter()
        .map(|profile| {
            let skus = sku_map.remove(&profile.id).unwrap_or_default();
            let total_stock = skus
                .iter()
                .fold(0_i64, |acc, item| acc.saturating_add(item.total_stock));
            GoodsSearchEntry {
                profile,
                total_stock,
                skus,
            }
        })
        .collect();
    Ok((entries, total))
}

pub async fn get(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> GoodsResult<GoodsProfile> {
    users::validate_session(db, session).await?;
    queries::get(db, id).await
}

pub async fn list_options(
    db: &DatabaseConnection,
    session: VerifiedSession,
) -> GoodsResult<Vec<GoodsOption>> {
    users::validate_session(db, session).await?;
    queries::list_options(db).await
}

pub async fn create(
    db: &DatabaseConnection,
    session: VerifiedSession,
    mut input: CreateGoods,
) -> GoodsResult<GoodsProfile> {
    admin_write::run(db, session, GoodsError::Forbidden, move |txn| {
        Box::pin(async move {
            input.remark = normalize_remark(input.remark)?;
            brands::reference::lock_enabled(txn, input.brand_id).await?;
            let node = goods_categories::reference::lock_enabled(
                txn,
                input.goods_category_id,
                GoodsCategoryNodeType::Goods,
            )
            .await?;
            let track_production_month = input
                .track_production_month
                .unwrap_or(node.default_track_production_month);
            let id = repository::insert(txn, input, track_production_month).await?;
            skus::create_defaults_for_new_goods(txn, id, node.default_skus).await?;
            queries::get(txn, id).await
        })
    })
    .await
}

pub async fn update(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    mut patch: UpdateGoods,
) -> GoodsResult<GoodsProfile> {
    admin_write::run(db, session, GoodsError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = repository::lock_live(txn, id).await?;
            if patch.brand_id.is_none()
                && patch.goods_category_id.is_none()
                && patch.remark.is_none()
                && patch.track_production_month.is_none()
            {
                return Err(GoodsError::InvalidParameters(vec![FieldIssue::new(
                    "请求体",
                    "须至少提供一个可编辑字段",
                )]));
            }
            patch.remark = patch.remark.map(normalize_remark).transpose()?;
            let changes = current.changed_fields(patch);
            if (changes.brand_id.is_some() || changes.goods_category_id.is_some())
                && skus::has_any_for_goods(txn, id).await?
            {
                return Err(GoodsError::HasSkuHistory);
            }
            if changes.track_production_month.is_some() {
                let sku_codes = skus::lock_live_codes_for_goods(txn, id).await?;
                if inventory::has_positive_stock(txn, &sku_codes).await? {
                    return Err(GoodsError::HasStockForTrackingChange);
                }
            }
            lock_associations(txn, changes.brand_id, changes.goods_category_id).await?;
            repository::update(txn, current, changes).await?;
            queries::get(txn, id).await
        })
    })
    .await
}

pub async fn set_status(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    status: GoodsStatus,
) -> GoodsResult<()> {
    admin_write::run(db, session, GoodsError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = repository::lock_live(txn, id).await?;
            if current.status() != status {
                repository::set_status(txn, current, status).await?;
            }
            Ok(())
        })
    })
    .await
}

pub async fn delete(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> GoodsResult<()> {
    admin_write::run(db, session, GoodsError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = repository::lock_live(txn, id).await?;
            if current.status() == GoodsStatus::Enabled {
                return Err(GoodsError::DeleteEnabled);
            }
            if skus::has_live_for_goods(txn, id).await? {
                return Err(GoodsError::HasLiveSkus);
            }
            repository::soft_delete(txn, current).await
        })
    })
    .await
}

async fn lock_associations(
    txn: &DatabaseTransaction,
    brand_id: Option<Uuid>,
    goods_category_id: Option<Uuid>,
) -> GoodsResult<()> {
    // 两个用例均先锁品牌再锁节点，沿用同一事务保存关联。
    if let Some(brand_id) = brand_id {
        brands::reference::lock_enabled(txn, brand_id).await?;
    }
    if let Some(node_id) = goods_category_id {
        goods_categories::reference::lock_enabled(txn, node_id, GoodsCategoryNodeType::Goods)
            .await?;
    }
    Ok(())
}
