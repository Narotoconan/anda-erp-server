//! 规格型号用例负责授权、货物归属检查及事务。

use sea_orm::{DatabaseConnection, DatabaseTransaction};
use uuid::Uuid;

use crate::{
    authentication::VerifiedSession,
    modules::{
        admin_write, goods,
        inventory::{self, DEFAULT_STOCK_BASELINE},
        users,
    },
    shared::pagination::PageRequest,
};

use super::{
    error::{SkuError, SkuResult},
    get_by_code, queries,
    repository::{self, Sku},
    types::{CreateSku, SkuProfile, SkuSearch, SkuSpecification, SkuStatus, UpdateSku},
    validation::{
        normalize_optional_price, normalize_specification, normalize_stock_baseline,
        normalize_update,
    },
};

pub async fn list(
    db: &DatabaseConnection,
    session: VerifiedSession,
    filters: SkuSearch,
    page: PageRequest,
) -> SkuResult<(Vec<SkuProfile>, u64)> {
    users::validate_session(db, session).await?;
    queries::list(db, filters, page).await
}

pub async fn list_for_goods(
    db: &DatabaseConnection,
    session: VerifiedSession,
    goods_id: Uuid,
) -> SkuResult<Vec<SkuProfile>> {
    users::validate_session(db, session).await?;
    queries::list_for_goods(db, goods_id).await
}

pub async fn get(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> SkuResult<SkuProfile> {
    users::validate_session(db, session).await?;
    queries::get(db, id).await
}

pub async fn create(
    db: &DatabaseConnection,
    session: VerifiedSession,
    mut input: CreateSku,
) -> SkuResult<SkuProfile> {
    admin_write::run(db, session, SkuError::Forbidden, move |txn| {
        Box::pin(async move {
            normalize_specification(&mut input.specification)
                .map_err(SkuError::InvalidParameters)?;
            let stock_baseline = normalize_stock_baseline(input.stock_baseline)
                .map_err(SkuError::InvalidParameters)?;
            let retail_price = normalize_optional_price("retail_price", input.retail_price)
                .map_err(SkuError::InvalidParameters)?;
            let sale_price = normalize_optional_price("sale_price", input.sale_price)
                .map_err(SkuError::InvalidParameters)?;
            let goods = goods::reference::lock_live(txn, input.goods_id)
                .await?
                .ok_or(SkuError::GoodsNotFound)?;
            if goods.status == goods::GoodsStatus::Disabled {
                return Err(SkuError::GoodsDisabled);
            }
            if goods.brand_id != input.expected_brand_id
                || goods.goods_category_id != input.expected_goods_category_id
            {
                return Err(SkuError::GoodsAssignmentChanged);
            }
            let code = repository::insert(
                txn,
                input.goods_id,
                input.specification,
                stock_baseline,
                retail_price,
                sale_price,
            )
            .await?;
            get_by_code(txn, &code).await
        })
    })
    .await
}

/// 在货物建档事务内为刚写入的档案生成默认规格型号。
pub(in crate::modules) async fn create_defaults_for_new_goods(
    txn: &DatabaseTransaction,
    goods_id: Uuid,
    defaults: Vec<SkuSpecification>,
) -> SkuResult<()> {
    for specification in defaults {
        repository::insert(
            txn,
            goods_id,
            specification,
            DEFAULT_STOCK_BASELINE,
            None,
            None,
        )
        .await?;
    }
    Ok(())
}

pub async fn update(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    patch: UpdateSku,
) -> SkuResult<SkuProfile> {
    admin_write::run(db, session, SkuError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = lock_for_write(txn, id).await?;
            repository::update(txn, current, normalize_update(patch)?).await?;
            queries::get(txn, id).await
        })
    })
    .await
}

pub async fn set_status(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    status: SkuStatus,
) -> SkuResult<()> {
    admin_write::run(db, session, SkuError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = lock_for_write(txn, id).await?;
            if current.status() != status {
                repository::set_status(txn, current, status).await?;
            }
            Ok(())
        })
    })
    .await
}

pub async fn delete(db: &DatabaseConnection, session: VerifiedSession, id: Uuid) -> SkuResult<()> {
    admin_write::run(db, session, SkuError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = lock_for_write(txn, id).await?;
            if current.status() == SkuStatus::Enabled {
                return Err(SkuError::DeleteEnabled);
            }
            if inventory::has_positive_stock(txn, &[current.code().to_owned()]).await? {
                return Err(SkuError::HasStock);
            }
            repository::soft_delete(txn, current).await
        })
    })
    .await
}

async fn lock_for_write(txn: &DatabaseTransaction, id: Uuid) -> SkuResult<Sku> {
    // 归属固定，可先查定位信息。取得货物行锁后，重新读取并锁定规格型号。
    let goods_id = repository::goods_id(txn, id).await?;
    goods::reference::lock_live(txn, goods_id)
        .await?
        .ok_or(SkuError::NotFound)?;
    repository::lock_live(txn, id).await
}
