//! 通用 API 响应结构、业务码与框架错误的统一处理。

use std::{borrow::Cow, fmt::Display};

use axum::{
    extract::{rejection::JsonRejection, MatchedPath, Request},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;
use utoipa::{
    openapi::schema::{ObjectBuilder, Type},
    PartialSchema, ToSchema,
};

use crate::shared::validation::FieldIssue;

#[derive(Serialize, ToSchema)]
pub struct ApiResponse<T> {
    /// 业务状态码，成功时为 `0`。
    code: u32,
    /// 面向用户的提示信息。
    message: Cow<'static, str>,
    /// 接口返回的业务数据。无业务数据时为 `null`。
    data: T,
}

impl<T> ApiResponse<T> {
    #[must_use]
    pub const fn success(message: &'static str, data: T) -> Self {
        Self {
            code: 0,
            message: Cow::Borrowed(message),
            data,
        }
    }
}

/// 表示响应没有业务数据。JSON 和 `OpenAPI` 都用 `null` 表示此类型。
#[derive(Serialize)]
pub struct NoData;

impl PartialSchema for NoData {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        ObjectBuilder::new().schema_type(Type::Null).into()
    }
}

impl ToSchema for NoData {}

#[derive(Debug)]
pub enum ApiError {
    InvalidJson,
    InvalidParameters,
    InvalidFields(Vec<FieldIssue>),
    InvalidElement(&'static str, usize, FieldIssue),
    InvalidOldPassword,
    InvalidCredentials,
    Unauthorized,
    Forbidden,
    RouteNotFound,
    NotFound(&'static str),
    DuplicateCombination(&'static str),
    DuplicateName(&'static str),
    DisableBeforeDelete(&'static str),
    DeleteBlockedByReferences(&'static str),
    ReferenceDisabled(&'static str),
    VersionConflict(&'static str),
    StateConflict(&'static str),
    InvalidReferenceType(&'static str),
    ReferenceChanged(&'static str),
    ReferenceUnavailable(&'static str),
    DraftIncomplete(i32, &'static str),
    InsufficientStock(&'static str),
    MethodNotAllowed,
    PayloadTooLarge,
    UnsupportedMediaType,
    Internal,
    Framework(StatusCode),
}

impl ApiError {
    pub(crate) fn invalid_field(field: &'static str, rule: &'static str) -> Self {
        Self::InvalidFields(vec![FieldIssue::new(field, rule)])
    }

    pub(crate) fn internal(error: impl Display) -> Self {
        tracing::error!(%error, "API request failed");
        Self::Internal
    }

    fn parts(&self) -> (StatusCode, u32, &'static str) {
        match self {
            Self::InvalidJson => (StatusCode::BAD_REQUEST, 40001, "JSON 语法错误"),
            Self::InvalidParameters | Self::InvalidFields(_) | Self::InvalidElement(..) => {
                (StatusCode::BAD_REQUEST, 40002, "请求参数有误")
            }
            Self::InvalidOldPassword => (StatusCode::BAD_REQUEST, 40002, "旧密码错误"),
            Self::InvalidCredentials => (StatusCode::UNAUTHORIZED, 40101, "用户名或密码错误"),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, 40102, "请登录或重新登录"),
            Self::Forbidden => (StatusCode::FORBIDDEN, 40301, "无权执行此操作"),
            Self::RouteNotFound => (StatusCode::NOT_FOUND, 40401, "接口不存在"),
            Self::NotFound(message) => (StatusCode::NOT_FOUND, 40402, message),
            Self::DuplicateCombination(message) => (StatusCode::CONFLICT, 40901, message),
            Self::DuplicateName(message) => (StatusCode::CONFLICT, 40902, message),
            Self::DisableBeforeDelete(message) => (StatusCode::CONFLICT, 40903, message),
            Self::DeleteBlockedByReferences(message) => (StatusCode::CONFLICT, 40904, message),
            Self::ReferenceDisabled(message) => (StatusCode::CONFLICT, 40905, message),
            Self::VersionConflict(message) => (StatusCode::CONFLICT, 40906, message),
            Self::StateConflict(message) => (StatusCode::CONFLICT, 40907, message),
            Self::InvalidReferenceType(message) => (StatusCode::CONFLICT, 40908, message),
            Self::ReferenceChanged(message) => (StatusCode::CONFLICT, 40924, message),
            Self::ReferenceUnavailable(message) => (StatusCode::CONFLICT, 40925, message),
            Self::DraftIncomplete(..) => (StatusCode::CONFLICT, 40932, "采购明细不完整"),
            Self::InsufficientStock(message) => (StatusCode::CONFLICT, 40933, message),
            Self::MethodNotAllowed => (StatusCode::METHOD_NOT_ALLOWED, 40501, "请求方法不支持"),
            Self::PayloadTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, 41301, "请求体过大"),
            Self::UnsupportedMediaType => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                41501,
                "Content-Type 不支持",
            ),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, 50001, "服务暂时不可用"),
            Self::Framework(status) => (
                *status,
                u32::from(status.as_u16()) * 100 + 1,
                if status.is_server_error() {
                    "服务暂时不可用"
                } else {
                    "请求失败"
                },
            ),
        }
    }

    pub(crate) fn body(&self) -> ApiResponse<NoData> {
        let (_, code, message) = self.parts();
        let message = match self {
            Self::DraftIncomplete(index, key) => {
                Cow::Owned(format!("lines[{index}].{key} 确认前须填写"))
            }
            Self::InvalidElement(list, index, issue) => {
                let field = issue.field;
                let suffix = if field.is_empty() { "" } else { "." };
                Cow::Owned(format!("{list}[{index}]{suffix}{field} {}", issue.rule))
            }
            Self::InvalidFields(issues) => issues.first().map_or(Cow::Borrowed(message), |issue| {
                Cow::Owned(format!("{} {}", issue.field, issue.rule))
            }),
            _ => Cow::Borrowed(message),
        };
        ApiResponse {
            code,
            message,
            data: NoData,
        }
    }

    fn from_status(status: StatusCode) -> Self {
        match status {
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => Self::InvalidParameters,
            StatusCode::UNAUTHORIZED => Self::Unauthorized,
            StatusCode::FORBIDDEN => Self::Forbidden,
            StatusCode::CONFLICT => Self::StateConflict("当前状态不允许此操作"),
            StatusCode::NOT_FOUND => Self::RouteNotFound,
            StatusCode::METHOD_NOT_ALLOWED => Self::MethodNotAllowed,
            StatusCode::PAYLOAD_TOO_LARGE => Self::PayloadTooLarge,
            StatusCode::UNSUPPORTED_MEDIA_TYPE => Self::UnsupportedMediaType,
            StatusCode::INTERNAL_SERVER_ERROR => Self::Internal,
            status => Self::Framework(status),
        }
    }
}

impl From<loco_rs::Error> for ApiError {
    fn from(error: loco_rs::Error) -> Self {
        match error {
            loco_rs::Error::JsonRejection(JsonRejection::JsonSyntaxError(_)) => Self::InvalidJson,
            loco_rs::Error::JsonRejection(error) => Self::from_status(error.status()),
            loco_rs::Error::BadRequest(_)
            | loco_rs::Error::Validation(_)
            | loco_rs::Error::Model(loco_rs::model::ModelError::Validation(_)) => {
                Self::InvalidParameters
            }
            loco_rs::Error::Unauthorized(_) => Self::Unauthorized,
            error => Self::internal(error),
        }
    }
}

// 标记已经统一格式化的错误响应，保留具体的业务码和提示。
#[derive(Clone)]
struct ApiErrorResponse {
    code: u32,
    message: Cow<'static, str>,
    validation_issues: Vec<FieldIssue>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, _, _) = self.parts();
        let body = self.body();
        let unauthorized = matches!(self, Self::Unauthorized);
        let validation_issues = match self {
            Self::InvalidFields(issues) => issues,
            Self::InvalidElement(_, _, issue) => vec![issue],
            _ => Vec::new(),
        };
        let error = ApiErrorResponse {
            code: body.code,
            message: body.message.clone(),
            validation_issues,
        };
        let mut response = (status, Json(body)).into_response();
        if unauthorized {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response.extensions_mut().insert(error);
        response
    }
}

/// 统一 API 错误响应并记录请求方法、路由及错误信息。
pub async fn normalize_api_errors(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if path != "/api" && !path.starts_with("/api/") {
        return next.run(request).await;
    }
    let method = request.method().clone();
    // 路由模板由应用定义，避免把实际路径参数及查询参数写入日志。
    let matched_path = request.extensions().get::<MatchedPath>().cloned();
    let mut response = next.run(request).await;
    let status = response.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return response;
    }

    let error = if let Some(error) = response.extensions().get::<ApiErrorResponse>() {
        error.clone()
    } else {
        let normalized_error = ApiError::from_status(status);
        let (_, code, message) = normalized_error.parts();
        if method != Method::HEAD {
            response = replace_error_body(response, normalized_error);
        }
        ApiErrorResponse {
            code,
            message: Cow::Borrowed(message),
            validation_issues: Vec::new(),
        }
    };
    let route = matched_path
        .as_ref()
        .map_or("<unmatched>", MatchedPath::as_str);
    let status = response.status().as_u16();
    if response.status().is_server_error() {
        tracing::error!(%method, %route, status, business_code = error.code, reason = %error.message, "API request failed");
    } else {
        tracing::warn!(
            %method, %route, status, business_code = error.code, reason = %error.message,
            validation_issues = ?error.validation_issues, "API request failed"
        );
    }
    response
}

fn replace_error_body(response: Response, error: ApiError) -> Response {
    let (mut parts, _) = response.into_parts();
    let (error_parts, body) = error.into_response().into_parts();
    parts.status = error_parts.status;
    // 替换响应体时，保留 `Allow`、请求 ID 等仍然适用的响应头。
    for name in [
        header::CONTENT_LENGTH,
        header::CONTENT_ENCODING,
        header::ETAG,
    ] {
        parts.headers.remove(name);
    }
    for (name, value) in &error_parts.headers {
        if name != header::WWW_AUTHENTICATE || !parts.headers.contains_key(name) {
            parts.headers.insert(name, value.clone());
        }
    }
    Response::from_parts(parts, body)
}
