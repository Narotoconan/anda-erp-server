use sea_orm::DbErr;
use thiserror::Error;

use crate::{
    database::error::DatabaseFailure, modules::users::SessionError, shared::validation::FieldIssue,
};

#[derive(Debug, Error)]
pub enum InventoryError {
    #[error("invalid parameters")]
    InvalidParameters(Vec<FieldIssue>),
    #[error("invalid movement line")]
    InvalidLine(usize, FieldIssue),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("goods not found")]
    GoodsNotFound,
    #[error("SKU not found")]
    SkuNotFound,
    #[error("insufficient stock")]
    InsufficientStock,
    #[error("inventory quantity overflow")]
    QuantityOverflow,
    #[error("inventory database operation failed")]
    Database(#[from] DatabaseFailure),
}

impl From<DbErr> for InventoryError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}

pub(super) type InventoryResult<T> = Result<T, InventoryError>;
