use sea_orm::DbErr;
use thiserror::Error;

use crate::{
    database::error::DatabaseFailure, modules::users::SessionError, shared::validation::FieldIssue,
};

#[derive(Debug, Error)]
pub enum SupplierError {
    #[error("invalid parameters")]
    InvalidParameters(Vec<FieldIssue>),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("forbidden")]
    Forbidden,
    #[error("supplier disabled")]
    Disabled,
    #[error("SKU not found")]
    SkuMissing,
    #[error("SKU disabled")]
    SkuDisabled,
    #[error("supplier not found")]
    NotFound,
    #[error("supplier name already exists")]
    DuplicateName,
    #[error("enabled suppliers cannot be deleted")]
    DeleteEnabled,
    #[error("supplier database operation failed")]
    Database(#[from] DatabaseFailure),
}

impl From<DbErr> for SupplierError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}

pub(super) type SupplierResult<T> = Result<T, SupplierError>;
