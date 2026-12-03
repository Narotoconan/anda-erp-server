use sea_orm::{DbErr, TransactionError};
use thiserror::Error;

use crate::{
    database::error::DatabaseFailure, modules::users::SessionError, shared::validation::FieldIssue,
};

#[derive(Debug, Error)]
pub enum GoodsCategoryError {
    #[error("invalid parameters")]
    InvalidParameters(Vec<FieldIssue>),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("forbidden")]
    Forbidden,
    #[error("goods category not found")]
    NotFound,
    #[error("parent goods category not found")]
    ParentNotFound,
    #[error("goods category name already exists")]
    DuplicateName,
    #[error("unexpected goods category node type")]
    UnexpectedNodeType,
    #[error("goods category is disabled")]
    DisabledNode,
    #[error("goods category depth limit exceeded")]
    DepthLimit,
    #[error("enabled goods categories cannot be deleted")]
    DeleteEnabled,
    #[error("goods category has undeleted child nodes")]
    HasChildren,
    #[error("goods category database operation failed")]
    Database(#[from] DatabaseFailure),
}

impl From<DbErr> for GoodsCategoryError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}

impl From<TransactionError<Self>> for GoodsCategoryError {
    fn from(error: TransactionError<Self>) -> Self {
        match error {
            TransactionError::Connection(error) => error.into(),
            TransactionError::Transaction(error) => error,
        }
    }
}

pub(super) type GoodsCategoryResult<T> = Result<T, GoodsCategoryError>;
