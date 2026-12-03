//! 客户用例负责授权、档案校验和状态规则。

use sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::{
    authentication::VerifiedSession,
    modules::{admin_write, users},
    shared::pagination::PageRequest,
};

use super::{
    error::{CustomerError, CustomerResult},
    repository,
    types::{
        CustomerDetails, CustomerOption, CustomerProfile, CustomerSearch, CustomerStatus,
        UpdateCustomer,
    },
    validation::{apply_patch, normalize},
};

pub async fn list(
    db: &DatabaseConnection,
    session: VerifiedSession,
    filters: CustomerSearch,
    page: PageRequest,
) -> CustomerResult<(Vec<CustomerProfile>, u64)> {
    users::validate_session(db, session).await?;
    repository::list(db, filters, page).await
}

pub async fn list_options(
    db: &DatabaseConnection,
    session: VerifiedSession,
) -> CustomerResult<Vec<CustomerOption>> {
    users::validate_session(db, session).await?;
    repository::list_options(db).await
}

pub async fn get(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> CustomerResult<CustomerProfile> {
    users::validate_session(db, session).await?;
    repository::get(db, id).await
}

pub async fn create(
    db: &DatabaseConnection,
    session: VerifiedSession,
    details: CustomerDetails,
) -> CustomerResult<CustomerProfile> {
    admin_write::run(db, session, CustomerError::Forbidden, move |txn| {
        Box::pin(async move { repository::insert(txn, normalize(details)?).await })
    })
    .await
}

pub async fn update(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    patch: UpdateCustomer,
) -> CustomerResult<CustomerProfile> {
    admin_write::run(db, session, CustomerError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = repository::lock_live(txn, id).await?;
            let details = apply_patch(&current.details, patch)?;
            if details == current.details {
                return Ok(current);
            }
            repository::update(txn, &current, details).await
        })
    })
    .await
}

pub async fn set_status(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    status: CustomerStatus,
) -> CustomerResult<CustomerProfile> {
    admin_write::run(db, session, CustomerError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = repository::lock_live(txn, id).await?;
            if current.status == status {
                return Ok(current);
            }
            repository::set_status(txn, &current, status).await
        })
    })
    .await
}

pub async fn delete(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> CustomerResult<()> {
    admin_write::run(db, session, CustomerError::Forbidden, move |txn| {
        Box::pin(async move {
            let current = repository::lock_live(txn, id).await?;
            if current.status == CustomerStatus::Enabled {
                return Err(CustomerError::DeleteEnabled);
            }
            repository::soft_delete(txn, &current).await
        })
    })
    .await
}
