//! 规格型号的请求提取、路由及 `OpenAPI` 声明。

use axum::{
    extract::rejection::{PathRejection, QueryRejection},
    http::{header, StatusCode},
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    authentication::VerifiedSession,
    modules::skus,
    views::{
        pagination::{Page, Pagination, PaginationParams},
        parameters::{json_error, query_error, uuid_path},
        response::{ApiError, ApiResponse, NoData},
        skus::{
            CreateSkuParams, SetSkuStatusParams, SkuFilters, SkuListItem, SkuResponse,
            UpdateSkuParams, CREATE_FIELDS, FILTER_FIELDS, UPDATE_FIELDS,
        },
    },
};

pub const OPENAPI_TAG: &str = "规格型号管理";

#[utoipa::path(
    get, path = "/api/skus", tag = OPENAPI_TAG, summary = "分页查询规格型号",
    operation_id = "skus_list",
    description = "有效会话均可查询未删除的规格型号（仅返回参考零售价，不返回内部销售底价）。可选条目要求货物档案和规格型号均启用。",
    security(("bearer_auth" = [])),
    params(SkuFilters, PaginationParams),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<SkuListItem>>),
        (status = 400, description = "筛选或分页参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<SkuFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<SkuListItem>>>, ApiError> {
    let filters = filters.map_err(|error| query_error(&error, FILTER_FIELDS));
    let (pagination, Query(filters)) = super::validated_query(pagination, filters)?;
    let request = pagination.request();
    let (skus, total) = skus::list(&ctx.db, session, filters.into(), request).await?;
    let items = skus.into_iter().map(SkuListItem::from).collect();
    Ok(Json(ApiResponse::success(
        "查询成功",
        Page::new(items, request, total),
    )))
}

#[utoipa::path(
    get, path = "/api/skus/{id}", tag = OPENAPI_TAG, summary = "查询规格型号详情",
    operation_id = "skus_show",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "规格型号 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<SkuResponse>),
        (status = 400, description = "规格型号 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "规格型号不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn show(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<SkuResponse>>, ApiError> {
    let sku = skus::get(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("查询成功", sku.into())))
}

#[utoipa::path(
    post, path = "/api/skus", tag = OPENAPI_TAG, summary = "新增规格型号",
    operation_id = "skus_create",
    description = "仅超管和管理员可新增。同一档案下名称唯一，编号自动生成，状态默认启用。",
    security(("bearer_auth" = [])),
    request_body = CreateSkuParams,
    responses(
        (status = 201, description = "创建成功", body = ApiResponse<SkuResponse>,
            headers(("Location" = String, description = "新规格型号资源地址"))),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权新增规格型号", body = ApiResponse<NoData>),
        (status = 404, description = "货物档案不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "名称已存在、货物档案已停用或归属已变化", body = ApiResponse<NoData>, examples(
            ("duplicate_name" = (summary = "名称已存在", value = json!(ApiError::from(skus::SkuError::DuplicateName).body()))),
            ("goods_disabled" = (summary = "货物档案已停用", value = json!(ApiError::from(skus::SkuError::GoodsDisabled).body()))),
            ("goods_assignment_changed" = (summary = "货物档案归属已变化", value = json!(ApiError::from(skus::SkuError::GoodsAssignmentChanged).body())))
        ))
    )
)]
#[debug_handler]
pub async fn create(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<CreateSkuParams>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, CREATE_FIELDS))?;
    let sku = skus::create(&ctx.db, session, params.into()).await?;
    let location = format!("/api/skus/{}", sku.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ApiResponse::success("创建成功", SkuResponse::from(sku))),
    ))
}

#[utoipa::path(
    patch, path = "/api/skus/{id}", tag = OPENAPI_TAG, summary = "编辑规格型号",
    operation_id = "skus_update",
    description = "至少提供名称、型号、基准库存、零售价或销售价中的一项。省略的字段保留原值，型号、零售价和销售价可传 null 或空白清空。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "规格型号 ID")),
    request_body = UpdateSkuParams,
    responses(
        (status = 200, description = "更新成功", body = ApiResponse<SkuResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权编辑规格型号", body = ApiResponse<NoData>),
        (status = 404, description = "规格型号不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "同一档案下名称已存在", body = ApiResponse<NoData>,
            example = json!(ApiError::from(skus::SkuError::DuplicateName).body()))
    )
)]
#[debug_handler]
pub async fn update(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<UpdateSkuParams>>,
) -> Result<Json<ApiResponse<SkuResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, UPDATE_FIELDS))?;
    let sku = skus::update(&ctx.db, session, uuid_path(path)?, params.into()).await?;
    Ok(Json(ApiResponse::success("更新成功", sku.into())))
}

#[utoipa::path(
    put, path = "/api/skus/{id}/status", tag = OPENAPI_TAG, summary = "设置规格型号状态",
    operation_id = "skus_set_status",
    description = "提交目标状态。重复提交当前状态时保留更新时间。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "规格型号 ID")),
    request_body = SetSkuStatusParams,
    responses(
        (status = 200, description = "设置成功", body = ApiResponse<NoData>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权设置规格型号状态", body = ApiResponse<NoData>),
        (status = 404, description = "规格型号不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn set_status(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SetSkuStatusParams>>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, &["status"]))?;
    skus::set_status(&ctx.db, session, uuid_path(path)?, params.status).await?;
    Ok(Json(ApiResponse::success("设置成功", NoData)))
}

#[utoipa::path(
    delete, path = "/api/skus/{id}", tag = OPENAPI_TAG, summary = "删除规格型号",
    operation_id = "skus_remove",
    description = "软删除已停用且库存为零的规格型号，保留原编号。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "规格型号 ID")),
    responses(
        (status = 200, description = "删除成功", body = ApiResponse<NoData>),
        (status = 400, description = "规格型号 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权删除规格型号", body = ApiResponse<NoData>),
        (status = 404, description = "规格型号不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "规格型号仍在启用或仍有库存", body = ApiResponse<NoData>, examples(
            ("enabled" = (summary = "规格型号仍在启用", value = json!(ApiError::from(skus::SkuError::DeleteEnabled).body()))),
            ("has_stock" = (summary = "规格型号仍有库存", value = json!(ApiError::from(skus::SkuError::HasStock).body())))
        ))
    )
)]
#[debug_handler]
pub async fn remove(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    skus::delete(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("删除成功", NoData)))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/skus")
        .add("/", get(list).post(create))
        .add("/{id}", get(show).patch(update).delete(remove))
        .add("/{id}/status", put(set_status))
}
