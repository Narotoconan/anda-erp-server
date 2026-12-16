//! 业务错误保留失败原因，由 HTTP 和 CLI 入口转换为各自的响应。

use sea_orm::DbErr;
use thiserror::Error;

use crate::{database::error::DatabaseFailure, shared::validation::FieldIssue};

/// 区分账号缺失、会话失效与数据库异常，供各鉴权入口统一处理。
#[derive(Debug, Error)]
pub enum SessionError {
    #[error("account not found")]
    NotFound,
    #[error("session invalidated")]
    Invalid,
    #[error("account lookup failed")]
    Database(#[from] DatabaseFailure),
}

/// 用户用例的失败结果，共用会话错误会保留原有语义。
#[derive(Debug, Error)]
pub enum UserError {
    #[error("invalid parameters")]
    InvalidParameters(Vec<FieldIssue>),
    #[error("invalid old password")]
    InvalidOldPassword,
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("forbidden")]
    Forbidden,
    #[error("account not found")]
    NotFound,
    #[error("username already exists")]
    DuplicateUsername,
    #[error("disable the user before deletion")]
    DeleteEnabled,
    #[error("at least one super admin must remain enabled")]
    LastSuperAdmin,
    #[error("user database operation failed")]
    Database(#[from] DatabaseFailure),
    #[error("password computation failed")]
    PasswordComputation,
}

impl UserError {
    pub(super) fn invalid_field(field: &'static str, rule: &'static str) -> Self {
        Self::InvalidParameters(vec![FieldIssue::new(field, rule)])
    }
}

pub(super) type UserResult<T> = Result<T, UserError>;

impl From<DbErr> for UserError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}

impl From<DbErr> for SessionError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}
