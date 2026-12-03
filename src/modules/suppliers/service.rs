//! 供应商用例负责权限、资料校验、状态规则和事务。

use sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::{
    authentication::VerifiedSession,
    modules::{admin_write, users, AssociationOption},
    shared::pagination::PageRequest,
};

use super::{
    error::{SupplierError, SupplierResult},
    repository,
    types::{SupplierDetails, SupplierProfile, SupplierSearch, SupplierStatus, UpdateSupplier},
    validation::{apply_patch, normalize},
};

pub async fn list(
    db: &DatabaseConnection,
    session: VerifiedSession,
    filters: SupplierSearch,
    page: PageRequest,
) -> SupplierResult<(Vec<SupplierProfile>, u64)> {
    users::validate_session(db, session).await?;
    repository::list(db, filters, page).await
}

/// 查询当前可供其他业务选择的供应商。
pub async fn list_options(
    db: &DatabaseConnection,
    session: VerifiedSession,
) -> SupplierResult<Vec<AssociationOption>> {
    users::validate_session(db, session).await?;
    repository::list_options(db).await
}

pub async fn get(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> SupplierResult<SupplierProfile> {
    users::validate_session(db, session).await?;
    repository::get(db, id).await
}

pub async fn create(
    db: &DatabaseConnection,
    session: VerifiedSession,
    details: SupplierDetails,
) -> SupplierResult<SupplierProfile> {
    admin_write::run(db, session, SupplierError::Forbidden, move |txn| {
        Box::pin(async move { repository::insert(txn, normalize(details)?).await })
    })
    .await
}

pub async fn update(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    patch: UpdateSupplier,
) -> SupplierResult<SupplierProfile> {
    admin_write::run(db, session, SupplierError::Forbidden, move |txn| {
        Box::pin(async move {
            let supplier = repository::lock_live(txn, id).await?;
            let details = apply_patch(&supplier.details, patch)?;
            if details == supplier.details {
                return Ok(supplier);
            }
            repository::update(txn, supplier, details).await
        })
    })
    .await
}

pub async fn set_status(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    status: SupplierStatus,
) -> SupplierResult<SupplierProfile> {
    admin_write::run(db, session, SupplierError::Forbidden, move |txn| {
        Box::pin(async move {
            let supplier = repository::lock_live(txn, id).await?;
            if supplier.status == status {
                // 重复设置当前状态时保留原更新时间。
                return Ok(supplier);
            }
            repository::set_status(txn, supplier, status).await
        })
    })
    .await
}

pub async fn delete(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> SupplierResult<()> {
    admin_write::run(db, session, SupplierError::Forbidden, move |txn| {
        Box::pin(async move {
            let supplier = repository::lock_live(txn, id).await?;
            if supplier.status == SupplierStatus::Enabled {
                return Err(SupplierError::DeleteEnabled);
            }
            repository::soft_delete(txn, supplier).await
        })
    })
    .await
}
