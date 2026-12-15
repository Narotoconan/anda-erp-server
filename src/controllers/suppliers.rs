//! 供应商管理的 HTTP 路由，负责请求提取和响应构造。

use axum::{
    extract::rejection::{PathRejection, QueryRejection},
    http::{header, StatusCode},
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    authentication::VerifiedSession,
    modules::suppliers,
    views::{
        association_options::AssociationOptionResponse,
        pagination::{Page, Pagination, PaginationParams},
        parameters::{json_error, query_error, uuid_path},
        response::{ApiError, ApiResponse, NoData},
        suppliers::{
            CreateSupplierParams, SetSupplierStatusParams, SupplierFilters, SupplierResponse,
            UpdateSupplierParams, SUPPLIER_FIELDS,
        },
    },
};

pub const OPENAPI_TAG: &str = "供应商管理";

#[utoipa::path(
    get, path = "/api/suppliers", tag = OPENAPI_TAG, summary = "分页查询供应商",
    operation_id = "suppliers_list",
    description = "按创建时间倒序返回未删除供应商，默认包含启用和停用供应商。",
    security(("bearer_auth" = [])),
    params(SupplierFilters, PaginationParams),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<SupplierResponse>>),
        (status = 400, description = "筛选或分页参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<SupplierFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<SupplierResponse>>>, ApiError> {
    let filters = filters.map_err(|error| query_error(&error, &["keyword", "status", "source"]));
    let (pagination, Query(filters)) = super::validated_query(pagination, filters)?;
    let request = pagination.request();
    let (suppliers, total) = suppliers::list(&ctx.db, session, filters.into(), request).await?;
    let items = suppliers.into_iter().map(SupplierResponse::from).collect();
    Ok(Json(ApiResponse::success(
        "查询成功",
        Page::new(items, request, total),
    )))
}

#[utoipa::path(
    get, path = "/api/suppliers/options", tag = OPENAPI_TAG, summary = "查询可关联的供应商",
    operation_id = "suppliers_list_options",
    description = "返回全部启用且未删除的供应商选项。按创建时间倒序排列，同创建时间按名称正序排列。",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Vec<AssociationOptionResponse>>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list_options(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
) -> Result<Json<ApiResponse<Vec<AssociationOptionResponse>>>, ApiError> {
    let options = suppliers::list_options(&ctx.db, session).await?;
    let data = options
        .into_iter()
        .map(AssociationOptionResponse::from)
        .collect();
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/suppliers/{id}", tag = OPENAPI_TAG, summary = "查询供应商详情",
    operation_id = "suppliers_show",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "供应商 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<SupplierResponse>),
        (status = 400, description = "供应商 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "供应商不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(suppliers::SupplierError::NotFound).body()))
    )
)]
#[debug_handler]
pub async fn show(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<SupplierResponse>>, ApiError> {
    let supplier = suppliers::get(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("查询成功", supplier.into())))
}

#[utoipa::path(
    post, path = "/api/suppliers", tag = OPENAPI_TAG, summary = "新增供应商",
    operation_id = "suppliers_create",
    description = "超管和管理员可新增供应商。编号自动生成，状态默认启用。",
    security(("bearer_auth" = [])),
    request_body = CreateSupplierParams,
    responses(
        (status = 201, description = "创建成功", body = ApiResponse<SupplierResponse>,
            headers(("Location" = String, description = "新供应商资源地址"))),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权新增供应商", body = ApiResponse<NoData>),
        (status = 409, description = "供应商名称已存在", body = ApiResponse<NoData>,
            example = json!(ApiError::from(suppliers::SupplierError::DuplicateName).body()))
    )
)]
#[debug_handler]
pub async fn create(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<CreateSupplierParams>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, SUPPLIER_FIELDS))?;
    let supplier = suppliers::create(&ctx.db, session, params.into()).await?;
    let location = format!("/api/suppliers/{}", supplier.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ApiResponse::success(
            "创建成功",
            SupplierResponse::from(supplier),
        )),
    ))
}

#[utoipa::path(
    patch, path = "/api/suppliers/{id}", tag = OPENAPI_TAG, summary = "编辑供应商",
    operation_id = "suppliers_update",
    description = "至少提供一个可编辑字段。联系人传空数组时清空。切换到线上店铺时须提供采购平台和店铺链接。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "供应商 ID")),
    request_body = UpdateSupplierParams,
    responses(
        (status = 200, description = "更新成功", body = ApiResponse<SupplierResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权编辑供应商", body = ApiResponse<NoData>),
        (status = 404, description = "供应商不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "供应商名称已存在", body = ApiResponse<NoData>,
            example = json!(ApiError::from(suppliers::SupplierError::DuplicateName).body()))
    )
)]
#[debug_handler]
pub async fn update(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<UpdateSupplierParams>>,
) -> Result<Json<ApiResponse<SupplierResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, SUPPLIER_FIELDS))?;
    let supplier = suppliers::update(&ctx.db, session, uuid_path(path)?, params.into()).await?;
    Ok(Json(ApiResponse::success("更新成功", supplier.into())))
}

#[utoipa::path(
    put, path = "/api/suppliers/{id}/status", tag = OPENAPI_TAG, summary = "设置供应商状态",
    operation_id = "suppliers_set_status",
    description = "提交目标状态。重复提交当前状态时直接返回当前供应商。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "供应商 ID")),
    request_body = SetSupplierStatusParams,
    responses(
        (status = 200, description = "设置成功", body = ApiResponse<SupplierResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权设置供应商状态", body = ApiResponse<NoData>),
        (status = 404, description = "供应商不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn set_status(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SetSupplierStatusParams>>,
) -> Result<Json<ApiResponse<SupplierResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, &["status"]))?;
    let supplier = suppliers::set_status(&ctx.db, session, uuid_path(path)?, params.status).await?;
    Ok(Json(ApiResponse::success("设置成功", supplier.into())))
}

#[utoipa::path(
    delete, path = "/api/suppliers/{id}", tag = OPENAPI_TAG, summary = "删除供应商",
    operation_id = "suppliers_remove",
    description = "软删除已停用供应商。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "供应商 ID")),
    responses(
        (status = 200, description = "删除成功", body = ApiResponse<NoData>),
        (status = 400, description = "供应商 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权删除供应商", body = ApiResponse<NoData>),
        (status = 404, description = "供应商不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "请先停用供应商", body = ApiResponse<NoData>,
            example = json!(ApiError::from(suppliers::SupplierError::DeleteEnabled).body()))
    )
)]
#[debug_handler]
pub async fn remove(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    suppliers::delete(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("删除成功", NoData)))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/suppliers")
        .add("/", get(list).post(create))
        .add("/options", get(list_options))
        .add("/{id}", get(show).patch(update).delete(remove))
        .add("/{id}/status", put(set_status))
}
