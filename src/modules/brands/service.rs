//! 品牌用例负责授权、状态规则和写事务。

use sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::{
    authentication::VerifiedSession,
    modules::{admin_write, users, AssociationOption},
    shared::pagination::PageRequest,
};

use super::{
    error::{BrandError, BrandResult},
    repository,
    types::{BrandProfile, BrandSearch, BrandStatus, CreateBrand, UpdateBrand},
    validation::{normalize_create, normalize_update},
};

pub async fn list(
    db: &DatabaseConnection,
    session: VerifiedSession,
    filters: BrandSearch,
    page: PageRequest,
) -> BrandResult<(Vec<BrandProfile>, u64)> {
    users::validate_session(db, session).await?;
    repository::list(db, filters, page).await
}

/// 查询当前可供其他业务选择的品牌。
pub async fn list_options(
    db: &DatabaseConnection,
    session: VerifiedSession,
) -> BrandResult<Vec<AssociationOption>> {
    users::validate_session(db, session).await?;
    repository::list_options(db).await
}

pub async fn get(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> BrandResult<BrandProfile> {
    users::validate_session(db, session).await?;
    repository::get(db, id).await
}

pub async fn create(
    db: &DatabaseConnection,
    session: VerifiedSession,
    input: CreateBrand,
) -> BrandResult<BrandProfile> {
    admin_write::run(db, session, BrandError::Forbidden, move |txn| {
        Box::pin(async move { repository::insert(txn, normalize_create(input)?).await })
    })
    .await
}

pub async fn update(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    input: UpdateBrand,
) -> BrandResult<BrandProfile> {
    admin_write::run(db, session, BrandError::Forbidden, move |txn| {
        Box::pin(async move {
            let input = normalize_update(input)?;
            let brand = repository::lock_live(txn, id).await?;
            repository::update(txn, brand, input).await
        })
    })
    .await
}

pub async fn set_status(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    status: BrandStatus,
) -> BrandResult<BrandProfile> {
    admin_write::run(db, session, BrandError::Forbidden, move |txn| {
        Box::pin(async move {
            let brand = repository::lock_live(txn, id).await?;
            if brand.status() == status {
                // 重复设置当前状态时保留原更新时间。
                return Ok(brand.into());
            }
            repository::set_status(txn, brand, status).await
        })
    })
    .await
}

pub async fn delete(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> BrandResult<()> {
    admin_write::run(db, session, BrandError::Forbidden, move |txn| {
        Box::pin(async move {
            let brand = repository::lock_live(txn, id).await?;
            if brand.status() == BrandStatus::Enabled {
                return Err(BrandError::DeleteEnabled);
            }
            repository::soft_delete(txn, brand).await
        })
    })
    .await
}
