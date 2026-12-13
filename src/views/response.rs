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
    DuplicateUsername,
    InvalidOldPassword,
    LastSuperAdmin,
    InvalidCredentials,
    Unauthorized,
    Forbidden,
    RouteNotFound,
    UserNotFound,
    BrandNotFound,
    DuplicateBrandName,
    DuplicateBrandCompanyName,
    DeleteEnabledBrand,
    SupplierNotFound,
    DuplicateSupplierName,
    DeleteEnabledSupplier,
    GoodsCategoryNotFound,
    GoodsCategoryParentNotFound,
    DuplicateGoodsCategoryName,
    GoodsCategoryParentType,
    GoodsCategoryParentDisabled,
    GoodsCategoryDepthLimit,
    DeleteEnabledGoodsCategory,
    GoodsCategoryHasChildren,
    CustomerNotFound,
    DuplicateCustomerName,
    DeleteEnabledCustomer,
    GoodsNotFound,
    DuplicateGoodsCombination,
    DeleteEnabledGoods,
    GoodsBrandDisabled,
    GoodsNodeDisabled,
    GoodsNodeRequired,
    GoodsHasSkuHistory,
    GoodsHasLiveSkus,
    SkuNotFound,
    DuplicateSkuName,
    DeleteEnabledSku,
    SkuGoodsDisabled,
    SkuGoodsAssignmentChanged,
    InvalidElement(&'static str, usize, FieldIssue),
    DraftIncomplete(i32, &'static str),
    PurchaseMissing,
    OrderMissing,
    SkuUnavailable,
    SupplierDisabled,
    CustomerDisabled,
    PurchaseStale,
    PurchaseConfirmed,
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
            Self::DuplicateUsername => (StatusCode::BAD_REQUEST, 40002, "用户名称已存在"),
            Self::InvalidOldPassword => (StatusCode::BAD_REQUEST, 40002, "旧密码错误"),
            Self::LastSuperAdmin => (StatusCode::BAD_REQUEST, 40002, "至少保留一个启用的超管"),
            Self::InvalidCredentials => (StatusCode::UNAUTHORIZED, 40101, "用户名或密码错误"),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, 40102, "请登录或重新登录"),
            Self::Forbidden => (StatusCode::FORBIDDEN, 40301, "无权执行此操作"),
            Self::RouteNotFound => (StatusCode::NOT_FOUND, 40401, "接口不存在"),
            Self::UserNotFound => (StatusCode::NOT_FOUND, 40402, "用户不存在"),
            Self::BrandNotFound => (StatusCode::NOT_FOUND, 40403, "品牌不存在"),
            Self::DuplicateBrandName => (StatusCode::CONFLICT, 40902, "品牌名称已存在"),
            Self::DuplicateBrandCompanyName => (StatusCode::CONFLICT, 40920, "品牌企业名称已存在"),
            Self::DeleteEnabledBrand => (StatusCode::CONFLICT, 40903, "请先停用品牌"),
            Self::SupplierNotFound => (StatusCode::NOT_FOUND, 40404, "供应商不存在"),
            Self::DuplicateSupplierName => (StatusCode::CONFLICT, 40904, "供应商名称已存在"),
            Self::DeleteEnabledSupplier => (StatusCode::CONFLICT, 40905, "请先停用供应商"),
            Self::GoodsCategoryNotFound => (StatusCode::NOT_FOUND, 40405, "货物类目不存在"),
            Self::GoodsCategoryParentNotFound => (StatusCode::NOT_FOUND, 40406, "上级类目不存在"),
            Self::DuplicateGoodsCategoryName => (StatusCode::CONFLICT, 40906, "类目名称已存在"),
            Self::GoodsCategoryParentType => (StatusCode::CONFLICT, 40907, "上级类目须为分类节点"),
            Self::GoodsCategoryParentDisabled => (StatusCode::CONFLICT, 40908, "请先启用上级类目"),
            Self::GoodsCategoryDepthLimit => (StatusCode::CONFLICT, 40909, "类目最多六层"),
            Self::DeleteEnabledGoodsCategory => (StatusCode::CONFLICT, 40910, "请先停用类目"),
            Self::GoodsCategoryHasChildren => (StatusCode::CONFLICT, 40911, "请先删除下级类目"),
            Self::CustomerNotFound => (StatusCode::NOT_FOUND, 40407, "客户不存在"),
            Self::DuplicateCustomerName => (StatusCode::CONFLICT, 40912, "单位客户名称已存在"),
            Self::DeleteEnabledCustomer => (StatusCode::CONFLICT, 40913, "请先停用客户"),
            Self::GoodsNotFound => (StatusCode::NOT_FOUND, 40408, "货物不存在"),
            Self::DuplicateGoodsCombination => (StatusCode::CONFLICT, 40914, "货物组合已存在"),
            Self::DeleteEnabledGoods => (StatusCode::CONFLICT, 40915, "请先停用货物"),
            Self::GoodsBrandDisabled => (StatusCode::CONFLICT, 40916, "品牌已停用"),
            Self::GoodsNodeDisabled => (StatusCode::CONFLICT, 40917, "货物节点已停用"),
            Self::GoodsNodeRequired => (StatusCode::CONFLICT, 40918, "请选择货物节点"),
            Self::GoodsHasSkuHistory => (
                StatusCode::CONFLICT,
                40919,
                "货物已有规格型号记录，品牌和货物节点不可更换",
            ),
            Self::GoodsHasLiveSkus => (
                StatusCode::CONFLICT,
                40926,
                "请先删除货物档案下的全部规格型号",
            ),
            Self::SkuNotFound => (StatusCode::NOT_FOUND, 40409, "规格型号不存在"),
            Self::DuplicateSkuName => (
                StatusCode::CONFLICT,
                40921,
                "该货物档案下的规格型号名称已存在",
            ),
            Self::DeleteEnabledSku => (StatusCode::CONFLICT, 40922, "请先停用规格型号"),
            Self::SkuGoodsDisabled => (StatusCode::CONFLICT, 40923, "请先启用所属货物档案"),
            Self::SkuGoodsAssignmentChanged => (
                StatusCode::CONFLICT,
                40924,
                "品牌或货物节点已变更，请重新选择货物档案",
            ),
            Self::DraftIncomplete(..) => (StatusCode::CONFLICT, 40932, "采购明细不完整"),
            Self::PurchaseMissing => (StatusCode::NOT_FOUND, 40410, "采购不存在"),
            Self::OrderMissing => (StatusCode::NOT_FOUND, 40411, "采购单不存在"),
            Self::SkuUnavailable => (StatusCode::CONFLICT, 40925, "规格型号不可选"),
            Self::SupplierDisabled => (StatusCode::CONFLICT, 40927, "供应商已失效，请重新选择"),
            Self::CustomerDisabled => (StatusCode::CONFLICT, 40928, "客户已停用"),
            Self::PurchaseStale => (StatusCode::CONFLICT, 40929, "采购已更新，请重新加载"),
            Self::PurchaseConfirmed => (StatusCode::CONFLICT, 40930, "采购已确认"),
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
