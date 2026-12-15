//! 登录和当前用户的 HTTP 入口，负责解析请求、签发令牌和转换响应。

use loco_rs::prelude::*;

use crate::{
    authentication::{self, VerifiedSession},
    modules::users,
    views::{
        auth::{LoginParams, LoginResponse},
        parameters::json_error,
        response::{ApiError, ApiResponse, NoData},
        users::UserResponse,
    },
};

pub const OPENAPI_TAG: &str = "用户认证";

/// 使用用户名和密码登录。
#[utoipa::path(
    post,
    path = "/api/auth/login",
    tag = OPENAPI_TAG,
    summary = "账号登录",
    description = "使用用户名和密码登录。成功后可使用返回的访问令牌调用需要登录的接口。",
    request_body(content = LoginParams, description = "登录账号的用户名和密码"),
    responses(
        (status = 200, description = "登录成功，返回访问令牌和用户基本信息", body = ApiResponse<LoginResponse>),
        (status = 400, description = "JSON 语法错误或请求参数无效", body = ApiResponse<NoData>, examples(
            ("invalid_json" = (summary = "JSON 语法错误", value = json!(ApiError::InvalidJson.body()))),
            ("invalid_parameters" = (summary = "请求参数无效", value = json!(ApiError::invalid_field("password", "为必填项").body())))
        )),
        (status = 401, description = "用户名或密码错误，或账号不可用", body = ApiResponse<NoData>, example = json!(ApiError::InvalidCredentials.body())),
        (status = 413, description = "请求体超过大小限制", body = ApiResponse<NoData>, example = json!(ApiError::PayloadTooLarge.body())),
        (status = 415, description = "请求体的内容类型不受支持", body = ApiResponse<NoData>, example = json!(ApiError::UnsupportedMediaType.body())),
        (status = 500, description = "服务端内部异常", body = ApiResponse<NoData>, example = json!(ApiError::Internal.body()))
    )
)]
#[debug_handler]
pub async fn login(
    State(ctx): State<AppContext>,
    params: Result<Json<LoginParams>>,
) -> Result<Json<ApiResponse<LoginResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, &["username", "password"]))?;
    let user = users::login(&ctx.db, &params.username, params.password).await?;
    let token = authentication::issue(
        ctx.config.get_jwt_config()?,
        user.id,
        user.updated_at_micros,
    )
    .map_err(ApiError::internal)?;
    Ok(Json(ApiResponse::success(
        "登录成功",
        LoginResponse::new(user, token),
    )))
}

/// 查询当前登录用户的资料。
#[utoipa::path(
    get,
    path = "/api/auth/current",
    tag = OPENAPI_TAG,
    summary = "查询当前用户",
    description = "查询访问令牌对应的用户资料。",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "查询成功，返回当前登录用户的资料", body = ApiResponse<UserResponse>),
        (status = 401, description = "访问令牌不可用或账号已禁用", body = ApiResponse<NoData>, example = json!(ApiError::Unauthorized.body())),
        (status = 404, description = "当前用户不存在", body = ApiResponse<NoData>, example = json!(ApiError::from(users::UserError::NotFound).body())),
        (status = 500, description = "服务端内部异常", body = ApiResponse<NoData>, example = json!(ApiError::Internal.body()))
    )
)]
#[debug_handler]
pub async fn current(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
) -> Result<Json<ApiResponse<UserResponse>>, ApiError> {
    let user = users::current_user(&ctx.db, session).await?;
    Ok(Json(ApiResponse::success("查询成功", user.into())))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/auth")
        .add("/login", post(login))
        .add("/current", get(current))
}
