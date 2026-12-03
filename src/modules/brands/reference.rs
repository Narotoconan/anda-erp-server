//! 新关联的品牌状态由品牌模块在调用方的保存事务内校验。

use sea_orm::{sea_query::LockType, DatabaseTransaction};
use thiserror::Error;
use uuid::Uuid;

use crate::database::error::DatabaseFailure;

use super::{repository, BrandStatus};

#[derive(Debug, Error)]
pub(crate) enum BrandReferenceError {
    #[error("brand not found")]
    NotFound,
    #[error("brand is disabled")]
    Disabled,
    #[error(transparent)]
    Database(#[from] DatabaseFailure),
}

pub(crate) async fn lock_enabled(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> Result<(), BrandReferenceError> {
    let brand = repository::lock_reference(txn, id, LockType::Share)
        .await
        .map_err(DatabaseFailure::from)?
        .ok_or(BrandReferenceError::NotFound)?;
    if brand.status() != BrandStatus::Enabled {
        return Err(BrandReferenceError::Disabled);
    }
    Ok(())
}
