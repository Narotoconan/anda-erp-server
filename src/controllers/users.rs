//! 用户管理的 HTTP 路由，负责请求提取、参数转换和响应构造。

use axum::{
    extract::rejection::{PathRejection, QueryRejection},
    http::{header, StatusCode},
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    authentication::VerifiedSession,
    modules::users,
    views::{
        pagination::{Page, Pagination, PaginationParams},
        parameters::{json_error, query_error, uuid_path},
        response::{ApiError, ApiResponse, NoData},
        users::{
            CreateUserParams, SetPasswordParams, SetStatusParams, UpdateUserParams, UserFilters,
            UserResponse,
        },
    },
};

pub const OPENAPI_TAG: &str = "用户管理";

#[utoipa::path(
    get, path = "/api/users", tag = OPENAPI_TAG, summary = "分页查询用户",
    operation_id = "users_list",
    description = "按创建时间倒序返回未删除用户。管理员仅能查询普通用户。",
    security(("bearer_auth" = [])),
    params(UserFilters, PaginationParams),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<UserResponse>>),
        (status = 400, description = "筛选或分页参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权查询用户列表", body = ApiResponse<NoData>),
        (status = 404, description = "当前用户不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(users::UserError::NotFound).body()))
    )
)]
#[debug_handler]
pub async fn list(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<UserFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<UserResponse>>>, ApiError> {
    let filters = filters
        .map_err(|error| query_error(&error, &["id", "username", "nickname", "role", "status"]));
    let (pagination, Query(filters)) = super::validated_query(pagination, filters)?;
    let (users, total) =
        users::list_users(&ctx.db, session, filters.into(), pagination.request()).await?;
    let items = users.into_iter().map(UserResponse::from).collect();
    Ok(Json(ApiResponse::success(
        "查询成功",
        Page::new(items, pagination.request(), total),
    )))
}

#[utoipa::path(
    get, path = "/api/users/{id}", tag = OPENAPI_TAG, summary = "查询用户资料",
    operation_id = "users_show",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "用户 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<UserResponse>),
        (status = 400, description = "用户 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权查看该用户", body = ApiResponse<NoData>),
        (status = 404, description = "用户不存在", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn show(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<UserResponse>>, ApiError> {
    let user = users::get_user(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("查询成功", user.into())))
}

#[utoipa::path(
    post, path = "/api/users", tag = OPENAPI_TAG, summary = "新增用户",
    operation_id = "users_create",
    security(("bearer_auth" = [])),
    request_body = CreateUserParams,
    responses(
        (status = 201, description = "创建成功", body = ApiResponse<UserResponse>,
            headers(("Location" = String, description = "新用户资源地址"))),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>,
            example = json!(ApiError::invalid_field("username", "为必填项").body())),
        (status = 409, description = "40902 用户名称已存在", body = ApiResponse<NoData>,
            example = json!(ApiError::from(users::UserError::DuplicateUsername).body())),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权创建该角色的用户", body = ApiResponse<NoData>),
        (status = 404, description = "当前用户不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(users::UserError::NotFound).body()))
    )
)]
#[debug_handler]
pub async fn create(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<CreateUserParams>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(params) =
        params.map_err(|error| json_error(error, &["username", "nickname", "password", "role"]))?;
    let user = users::create_user(&ctx.db, session, params.into()).await?;
    let location = format!("/api/users/{}", user.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ApiResponse::success("创建成功", UserResponse::from(user))),
    ))
}

#[utoipa::path(
    patch, path = "/api/users/{id}", tag = OPENAPI_TAG, summary = "编辑用户",
    operation_id = "users_update",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "用户 ID")),
    request_body = UpdateUserParams,
    responses(
        (status = 200, description = "更新成功", body = ApiResponse<UserResponse>),
        (status = 400, description = "参数无效", body = ApiResponse<NoData>),
        (status = 409, description = "40902 用户名称已存在或40907 至少保留一个启用的超管", body = ApiResponse<NoData>,
            example = json!(ApiError::from(users::UserError::LastSuperAdmin).body())),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权编辑该用户或分配该角色", body = ApiResponse<NoData>),
        (status = 404, description = "用户不存在", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn update(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<UpdateUserParams>>,
) -> Result<Json<ApiResponse<UserResponse>>, ApiError> {
    let Json(params) =
        params.map_err(|error| json_error(error, &["username", "nickname", "role"]))?;
    let user = users::update_user(&ctx.db, session, uuid_path(path)?, params.into()).await?;
    Ok(Json(ApiResponse::success("更新成功", user.into())))
}

#[utoipa::path(
    put, path = "/api/users/{id}/status", tag = OPENAPI_TAG, summary = "设置用户状态",
    operation_id = "users_set_status",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "用户 ID")),
    request_body = SetStatusParams,
    responses(
        (status = 200, description = "设置成功", body = ApiResponse<UserResponse>),
        (status = 400, description = "参数无效", body = ApiResponse<NoData>),
        (status = 409, description = "40907 至少保留一个启用的超管", body = ApiResponse<NoData>,
            example = json!(ApiError::from(users::UserError::LastSuperAdmin).body())),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权设置该用户的状态", body = ApiResponse<NoData>),
        (status = 404, description = "用户不存在", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn set_status(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SetStatusParams>>,
) -> Result<Json<ApiResponse<UserResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, &["status"]))?;
    let user = users::set_user_status(&ctx.db, session, uuid_path(path)?, params.status).await?;
    Ok(Json(ApiResponse::success("设置成功", user.into())))
}

#[utoipa::path(
    delete, path = "/api/users/{id}", tag = OPENAPI_TAG, summary = "删除用户",
    operation_id = "users_remove",
    description = "仅允许软删除已停用的用户。删除成功后释放用户名。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "用户 ID")),
    responses(
        (status = 200, description = "删除成功", body = ApiResponse<NoData>),
        (status = 400, description = "参数无效", body = ApiResponse<NoData>),
        (status = 409, description = "40903 请先停用用户", body = ApiResponse<NoData>,
            example = json!(ApiError::from(users::UserError::DeleteEnabled).body())),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权删除该用户", body = ApiResponse<NoData>),
        (status = 404, description = "用户不存在或已经删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn remove(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    users::delete_user(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("删除成功", NoData)))
}

#[utoipa::path(
    put, path = "/api/users/{id}/password", tag = OPENAPI_TAG, summary = "设置用户密码",
    description = "改本人密码需提供旧密码。超管可直接为他人设置新密码。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "用户 ID")),
    request_body = SetPasswordParams,
    responses(
        (status = 200, description = "修改成功", body = ApiResponse<NoData>),
        (status = 400, description = "参数无效或旧密码错误", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权修改该用户的密码", body = ApiResponse<NoData>),
        (status = 404, description = "用户不存在", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn set_password(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SetPasswordParams>>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    let Json(params) =
        params.map_err(|error| json_error(error, &["old_password", "new_password"]))?;
    users::set_user_password(&ctx.db, session, uuid_path(path)?, params.into()).await?;
    Ok(Json(ApiResponse::success("修改成功", NoData)))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/users")
        .add("/", get(list).post(create))
        .add("/{id}", get(show).patch(update).delete(remove))
        .add("/{id}/status", put(set_status))
        .add("/{id}/password", put(set_password))
}
