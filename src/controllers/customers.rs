//! 客户管理的 HTTP 路由，负责请求提取和响应构造。

use axum::{
    extract::rejection::{PathRejection, QueryRejection},
    http::{header, StatusCode},
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    authentication::VerifiedSession,
    modules::customers,
    views::{
        customers::{
            CreateCustomerParams, CustomerFilters, CustomerListItem, CustomerOptionResponse,
            CustomerResponse, SetCustomerStatusParams, UpdateCustomerParams, CUSTOMER_FIELDS,
        },
        pagination::{Page, Pagination, PaginationParams},
        parameters::{json_error, query_error, uuid_path},
        response::{ApiError, ApiResponse, NoData},
    },
};

pub const OPENAPI_TAG: &str = "客户管理";

#[utoipa::path(
    get, path = "/api/customers", tag = OPENAPI_TAG, summary = "分页查询客户",
    operation_id = "customers_list",
    description = "按创建时间倒序返回未删除客户，默认包含启用和停用客户。联系人资料按原值返回。",
    security(("bearer_auth" = [])),
    params(CustomerFilters, PaginationParams),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<CustomerListItem>>),
        (status = 400, description = "筛选或分页参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<CustomerFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<CustomerListItem>>>, ApiError> {
    let filters =
        filters.map_err(|error| query_error(&error, &["keyword", "customer_type", "status"]));
    let (pagination, Query(filters)) = super::validated_query(pagination, filters)?;
    let request = pagination.request();
    let (customers, total) = customers::list(&ctx.db, session, filters.into(), request).await?;
    let items = customers.into_iter().map(CustomerListItem::from).collect();
    Ok(Json(ApiResponse::success(
        "查询成功",
        Page::new(items, request, total),
    )))
}

#[utoipa::path(
    get, path = "/api/customers/options", tag = OPENAPI_TAG, summary = "查询可关联的客户",
    operation_id = "customers_list_options",
    description = "无分页返回全部启用且未删除的客户选项。同名客户按各自 ID 返回。",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Vec<CustomerOptionResponse>>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list_options(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
) -> Result<Json<ApiResponse<Vec<CustomerOptionResponse>>>, ApiError> {
    let options = customers::list_options(&ctx.db, session).await?;
    let data = options
        .into_iter()
        .map(CustomerOptionResponse::from)
        .collect();
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/customers/{id}", tag = OPENAPI_TAG, summary = "查询客户详情",
    operation_id = "customers_show",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "客户 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<CustomerResponse>),
        (status = 400, description = "客户 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "客户不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(customers::CustomerError::NotFound).body()))
    )
)]
#[debug_handler]
pub async fn show(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<CustomerResponse>>, ApiError> {
    let customer = customers::get(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("查询成功", customer.into())))
}

#[utoipa::path(
    post, path = "/api/customers", tag = OPENAPI_TAG, summary = "新增客户",
    operation_id = "customers_create",
    description = "超管和管理员可新增客户。编码自动生成，状态默认启用。只有未删除的单位客户之间要求名称唯一。",
    security(("bearer_auth" = [])),
    request_body = CreateCustomerParams,
    responses(
        (status = 201, description = "创建成功", body = ApiResponse<CustomerResponse>,
            headers(("Location" = String, description = "新客户资源地址"))),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权新增客户", body = ApiResponse<NoData>),
        (status = 409, description = "单位客户名称已存在", body = ApiResponse<NoData>,
            example = json!(ApiError::from(customers::CustomerError::DuplicateName).body()))
    )
)]
#[debug_handler]
pub async fn create(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<CreateCustomerParams>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, CUSTOMER_FIELDS))?;
    let customer = customers::create(&ctx.db, session, params.into()).await?;
    let location = format!("/api/customers/{}", customer.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ApiResponse::success(
            "创建成功",
            CustomerResponse::from(customer),
        )),
    ))
}

#[utoipa::path(
    patch, path = "/api/customers/{id}", tag = OPENAPI_TAG, summary = "编辑客户",
    operation_id = "customers_update",
    description = "至少提供名称、类型、联系人中的一项。单位名称按保存后的名称和类型查重，联系人传空数组时清空。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "客户 ID")),
    request_body = UpdateCustomerParams,
    responses(
        (status = 200, description = "更新成功", body = ApiResponse<CustomerResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权编辑客户", body = ApiResponse<NoData>),
        (status = 404, description = "客户不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(customers::CustomerError::NotFound).body())),
        (status = 409, description = "单位客户名称已存在", body = ApiResponse<NoData>,
            example = json!(ApiError::from(customers::CustomerError::DuplicateName).body()))
    )
)]
#[debug_handler]
pub async fn update(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<UpdateCustomerParams>>,
) -> Result<Json<ApiResponse<CustomerResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, CUSTOMER_FIELDS))?;
    let customer = customers::update(&ctx.db, session, uuid_path(path)?, params.into()).await?;
    Ok(Json(ApiResponse::success("更新成功", customer.into())))
}

#[utoipa::path(
    put, path = "/api/customers/{id}/status", tag = OPENAPI_TAG, summary = "设置客户状态",
    operation_id = "customers_set_status",
    description = "提交目标状态。重复提交当前状态时保留原更新时间。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "客户 ID")),
    request_body = SetCustomerStatusParams,
    responses(
        (status = 200, description = "设置成功", body = ApiResponse<CustomerResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权设置客户状态", body = ApiResponse<NoData>),
        (status = 404, description = "客户不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(customers::CustomerError::NotFound).body()))
    )
)]
#[debug_handler]
pub async fn set_status(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SetCustomerStatusParams>>,
) -> Result<Json<ApiResponse<CustomerResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, &["status"]))?;
    let customer = customers::set_status(&ctx.db, session, uuid_path(path)?, params.status).await?;
    Ok(Json(ApiResponse::success("设置成功", customer.into())))
}

#[utoipa::path(
    delete, path = "/api/customers/{id}", tag = OPENAPI_TAG, summary = "删除客户",
    operation_id = "customers_remove",
    description = "软删除已停用客户，保留原档案及 ID。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "客户 ID")),
    responses(
        (status = 200, description = "删除成功", body = ApiResponse<NoData>),
        (status = 400, description = "客户 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权删除客户", body = ApiResponse<NoData>),
        (status = 404, description = "客户不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(customers::CustomerError::NotFound).body())),
        (status = 409, description = "请先停用客户", body = ApiResponse<NoData>,
            example = json!(ApiError::from(customers::CustomerError::DeleteEnabled).body()))
    )
)]
#[debug_handler]
pub async fn remove(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    customers::delete(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("删除成功", NoData)))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/customers")
        .add("/", get(list).post(create))
        .add("/options", get(list_options))
        .add("/{id}", get(show).patch(update).delete(remove))
        .add("/{id}/status", put(set_status))
}
