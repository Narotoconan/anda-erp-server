//! 从 HTTP 请求提取会话，并将会话错误映射为接口响应。

use std::future::{ready, Future};

use axum::{extract::FromRequestParts, http::request::Parts};
use loco_rs::{
    app::AppContext,
    controller::extractor::auth::{extract_token, get_jwt_from_config},
};

use crate::{
    authentication::{VerificationError, VerifiedSession},
    modules::users::SessionError,
    views::response::ApiError,
};

fn extract_session(parts: &Parts, state: &AppContext) -> Result<VerifiedSession, ApiError> {
    let config = get_jwt_from_config(state)?;
    let token = extract_token(config, parts).map_err(|_| ApiError::Unauthorized)?;
    VerifiedSession::verify(config, &token).map_err(|error| match error {
        VerificationError::InvalidKey(error) => ApiError::internal(error),
        VerificationError::InvalidToken => ApiError::Unauthorized,
    })
}

impl FromRequestParts<AppContext> for VerifiedSession {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        state: &AppContext,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(extract_session(parts, state))
    }
}

impl From<SessionError> for ApiError {
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::NotFound => Self::NotFound("用户不存在"),
            SessionError::Invalid => Self::Unauthorized,
            SessionError::Database(error) => Self::internal(error),
        }
    }
}

impl ApiError {
    pub(crate) fn from_archive_session(error: SessionError) -> Self {
        match error {
            SessionError::NotFound => Self::Unauthorized,
            error => error.into(),
        }
    }
}
