//! 品牌管理的 HTTP 路由，负责请求提取和响应构造。

use axum::{
    extract::rejection::{PathRejection, QueryRejection},
    http::{header, StatusCode},
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    authentication::VerifiedSession,
    modules::brands,
    views::{
        association_options::AssociationOptionResponse,
        brands::{
            BrandFilters, BrandResponse, CreateBrandParams, SetBrandStatusParams, UpdateBrandParams,
        },
        pagination::{Page, Pagination, PaginationParams},
        parameters::{json_error, query_error, uuid_path},
        response::{ApiError, ApiResponse, NoData},
    },
};

pub const OPENAPI_TAG: &str = "品牌管理";

#[utoipa::path(
    get, path = "/api/brands", tag = OPENAPI_TAG, summary = "分页查询品牌",
    operation_id = "brands_list",
    description = "按创建时间倒序返回未删除品牌，默认包含启用和停用品牌。",
    security(("bearer_auth" = [])),
    params(BrandFilters, PaginationParams),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<BrandResponse>>),
        (status = 400, description = "筛选或分页参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<BrandFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<BrandResponse>>>, ApiError> {
    let filters = filters.map_err(|error| query_error(&error, &["keyword", "status"]));
    let (pagination, Query(filters)) = super::validated_query(pagination, filters)?;
    let request = pagination.request();
    let (brands, total) = brands::list(&ctx.db, session, filters.into(), request).await?;
    let items = brands.into_iter().map(BrandResponse::from).collect();
    Ok(Json(ApiResponse::success(
        "查询成功",
        Page::new(items, request, total),
    )))
}

#[utoipa::path(
    get, path = "/api/brands/options", tag = OPENAPI_TAG, summary = "查询可关联的品牌",
    operation_id = "brands_list_options",
    description = "返回全部启用且未删除的品牌选项。按创建时间倒序排列，同创建时间按名称正序排列。",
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
    let options = brands::list_options(&ctx.db, session).await?;
    let data = options
        .into_iter()
        .map(AssociationOptionResponse::from)
        .collect();
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/brands/{id}", tag = OPENAPI_TAG, summary = "查询品牌详情",
    operation_id = "brands_show",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "品牌 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<BrandResponse>),
        (status = 400, description = "品牌 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "品牌不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(brands::BrandError::NotFound).body()))
    )
)]
#[debug_handler]
pub async fn show(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<BrandResponse>>, ApiError> {
    let brand = brands::get(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("查询成功", brand.into())))
}

#[utoipa::path(
    post, path = "/api/brands", tag = OPENAPI_TAG, summary = "新增品牌",
    operation_id = "brands_create",
    description = "超管和管理员可新增品牌。编号自动生成，状态默认启用。",
    security(("bearer_auth" = [])),
    request_body = CreateBrandParams,
    responses(
        (status = 201, description = "创建成功", body = ApiResponse<BrandResponse>,
            headers(("Location" = String, description = "新品牌资源地址"))),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权新增品牌", body = ApiResponse<NoData>),
        (status = 409, description = "品牌名称或品牌企业名称已存在", body = ApiResponse<NoData>, examples(
            ("duplicate_name" = (summary = "品牌名称已存在", value = json!(ApiError::from(brands::BrandError::DuplicateName).body()))),
            ("duplicate_company_name" = (summary = "品牌企业名称已存在", value = json!(ApiError::from(brands::BrandError::DuplicateCompanyName).body())))
        ))
    )
)]
#[debug_handler]
pub async fn create(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<CreateBrandParams>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(params) =
        params.map_err(|error| json_error(error, &["name", "company_name", "remark"]))?;
    let brand = brands::create(&ctx.db, session, params.into()).await?;
    let location = format!("/api/brands/{}", brand.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ApiResponse::success("创建成功", BrandResponse::from(brand))),
    ))
}

#[utoipa::path(
    patch, path = "/api/brands/{id}", tag = OPENAPI_TAG, summary = "编辑品牌",
    operation_id = "brands_update",
    description = "至少提供品牌名称、品牌企业名称或备注中的一项。品牌企业名称和备注可传 null 清空。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "品牌 ID")),
    request_body = UpdateBrandParams,
    responses(
        (status = 200, description = "更新成功", body = ApiResponse<BrandResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权编辑品牌", body = ApiResponse<NoData>),
        (status = 404, description = "品牌不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "品牌名称或品牌企业名称已存在", body = ApiResponse<NoData>, examples(
            ("duplicate_name" = (summary = "品牌名称已存在", value = json!(ApiError::from(brands::BrandError::DuplicateName).body()))),
            ("duplicate_company_name" = (summary = "品牌企业名称已存在", value = json!(ApiError::from(brands::BrandError::DuplicateCompanyName).body())))
        ))
    )
)]
#[debug_handler]
pub async fn update(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<UpdateBrandParams>>,
) -> Result<Json<ApiResponse<BrandResponse>>, ApiError> {
    let Json(params) =
        params.map_err(|error| json_error(error, &["name", "company_name", "remark"]))?;
    let brand = brands::update(&ctx.db, session, uuid_path(path)?, params.into()).await?;
    Ok(Json(ApiResponse::success("更新成功", brand.into())))
}

#[utoipa::path(
    put, path = "/api/brands/{id}/status", tag = OPENAPI_TAG, summary = "设置品牌状态",
    operation_id = "brands_set_status",
    description = "提交目标状态。重复提交当前状态时直接返回当前品牌。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "品牌 ID")),
    request_body = SetBrandStatusParams,
    responses(
        (status = 200, description = "设置成功", body = ApiResponse<BrandResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权设置品牌状态", body = ApiResponse<NoData>),
        (status = 404, description = "品牌不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn set_status(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SetBrandStatusParams>>,
) -> Result<Json<ApiResponse<BrandResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, &["status"]))?;
    let brand = brands::set_status(&ctx.db, session, uuid_path(path)?, params.status).await?;
    Ok(Json(ApiResponse::success("设置成功", brand.into())))
}

#[utoipa::path(
    delete, path = "/api/brands/{id}", tag = OPENAPI_TAG, summary = "删除品牌",
    operation_id = "brands_remove",
    description = "软删除已停用品牌。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "品牌 ID")),
    responses(
        (status = 200, description = "删除成功", body = ApiResponse<NoData>),
        (status = 400, description = "品牌 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权删除品牌", body = ApiResponse<NoData>),
        (status = 404, description = "品牌不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "请先停用品牌", body = ApiResponse<NoData>,
            example = json!(ApiError::from(brands::BrandError::DeleteEnabled).body()))
    )
)]
#[debug_handler]
pub async fn remove(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    brands::delete(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("删除成功", NoData)))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/brands")
        .add("/", get(list).post(create))
        .add("/options", get(list_options))
        .add("/{id}", get(show).patch(update).delete(remove))
        .add("/{id}/status", put(set_status))
}
