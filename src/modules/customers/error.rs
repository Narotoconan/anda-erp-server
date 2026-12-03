use sea_orm::DbErr;
use thiserror::Error;

use crate::{
    database::error::DatabaseFailure, modules::users::SessionError, shared::validation::FieldIssue,
};

#[derive(Debug, Error)]
pub enum CustomerError {
    #[error("invalid parameters")]
    InvalidParameters(Vec<FieldIssue>),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("forbidden")]
    Forbidden,
    #[error("customer not found")]
    NotFound,
    #[error("organization customer name already exists")]
    DuplicateName,
    #[error("enabled customers cannot be deleted")]
    DeleteEnabled,
    #[error("customer database operation failed")]
    Database(#[from] DatabaseFailure),
}

impl From<DbErr> for CustomerError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}

pub(super) type CustomerResult<T> = Result<T, CustomerError>;
