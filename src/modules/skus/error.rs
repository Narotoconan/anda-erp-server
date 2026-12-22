use sea_orm::DbErr;
use thiserror::Error;

use crate::{
    database::error::DatabaseFailure, modules::users::SessionError, shared::validation::FieldIssue,
};

#[derive(Debug, Error)]
pub enum SkuError {
    #[error("invalid parameters")]
    InvalidParameters(Vec<FieldIssue>),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("forbidden")]
    Forbidden,
    #[error("SKU not found")]
    NotFound,
    #[error("goods not found")]
    GoodsNotFound,
    #[error("SKU name already exists under the same goods archive")]
    DuplicateName,
    #[error("enabled SKU cannot be deleted")]
    DeleteEnabled,
    #[error("SKU with positive stock cannot be deleted")]
    HasStock,
    #[error("the goods archive is disabled")]
    GoodsDisabled,
    #[error("the goods archive brand or category has changed")]
    GoodsAssignmentChanged,
    #[error("SKU database operation failed")]
    Database(#[from] DatabaseFailure),
}

impl From<DbErr> for SkuError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}

pub(super) type SkuResult<T> = Result<T, SkuError>;
