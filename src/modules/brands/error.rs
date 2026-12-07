use sea_orm::DbErr;
use thiserror::Error;

use crate::{
    database::error::DatabaseFailure, modules::users::SessionError, shared::validation::FieldIssue,
};

#[derive(Debug, Error)]
pub enum BrandError {
    #[error("invalid parameters")]
    InvalidParameters(Vec<FieldIssue>),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("forbidden")]
    Forbidden,
    #[error("brand not found")]
    NotFound,
    #[error("brand name already exists")]
    DuplicateName,
    #[error("brand company name already exists")]
    DuplicateCompanyName,
    #[error("enabled brands cannot be deleted")]
    DeleteEnabled,
    #[error("brand database operation failed")]
    Database(#[from] DatabaseFailure),
}

impl From<DbErr> for BrandError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}

pub(super) type BrandResult<T> = Result<T, BrandError>;
