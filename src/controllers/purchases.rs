use crate::{
    authentication::VerifiedSession,
    modules::{
        purchases::{
            self, Candidate, Draft, HistoricalPrice, MatchRequest, Matches, OrderDetail,
            OrderSummary, Preview, PurchaseDetail, PurchaseSummary, ReviewInput, ReviewResult,
            ReviewSearch, SupplierRating, SupplierReview,
        },
        suppliers::supply::{self, BindingResult, SuppliedSku, SupplyInput},
    },
    views::{
        pagination::{Page, Pagination, PaginationParams},
        parameters::{indexed_json_error, json_error, query_error, uuid_path},
        purchases::{
            CandidateFilters, DraftVersion, HistoryFilters, OrderFilters, PurchaseFilters,
            ReviewFilters, DRAFT_FIELDS,
        },
        response::{ApiError, ApiResponse, NoData},
    },
};
use axum::{
    extract::rejection::{PathRejection, QueryRejection},
    http::{header, StatusCode},
    response::IntoResponse,
};
use loco_rs::prelude::*;
use validator::Validate;

pub const OPENAPI_TAG: &str = "采购管理";

fn sku(mut input: String) -> Result<String, ApiError> {
    crate::shared::validation::trim_in_place(&mut input);
    if input.is_empty() || input.contains('\0') || input.len() > 32 {
        return Err(ApiError::invalid_field("sku_code", "须为有效的规格编号"));
    }
    Ok(input)
}

#[utoipa::path(
    get, path = "/api/purchases", tag = OPENAPI_TAG, summary = "分页查询采购",
    operation_id = "purchases_list",
    security(("bearer_auth" = [])),
    params(PaginationParams, PurchaseFilters),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<PurchaseSummary>>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
pub async fn list(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<PurchaseFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<PurchaseSummary>>>, ApiError> {
    let filters =
        filters.map_err(|e| query_error(&e, &["keyword", "status", "date_from", "date_to"]));
    let (pagination, Query(f)) = super::validated_query(pagination, filters)?;
    let p = pagination.request();
    let (items, total) = purchases::list(&ctx.db, session, f.into(), p).await?;
    let data = Page::new(items, p, total);
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    post, path = "/api/purchases", tag = OPENAPI_TAG, summary = "创建采购草稿",
    operation_id = "purchases_create",
    security(("bearer_auth" = [])),
    description = "每次成功提交都会新建一份草稿。首次保存超时后请先查询采购列表，避免重复建单。",
    request_body = Draft,
    responses(
        (status = 201, description = "创建成功", body = ApiResponse<PurchaseDetail>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40404 供应商、40407 客户或 40409 规格不存在", body = ApiResponse<NoData>),
        (status = 409, description = "40925 规格不可选、40927 供应商停用或 40928 客户停用", body = ApiResponse<NoData>)
    )
)]
pub async fn create(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<Draft>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(body) = params.map_err(|e| indexed_json_error(e, DRAFT_FIELDS))?;
    let data = purchases::create(&ctx.db, session, body).await?;
    let location = format!("/api/purchases/{}", data.purchase.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ApiResponse::success("保存成功", data)),
    ))
}

#[utoipa::path(
    get, path = "/api/purchases/{id}", tag = OPENAPI_TAG, summary = "查询采购详情",
    operation_id = "purchases_show",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "资源 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<PurchaseDetail>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40410 采购不存在", body = ApiResponse<NoData>)
    )
)]
pub async fn show(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<PurchaseDetail>>, ApiError> {
    let id = uuid_path(path)?;
    let data = purchases::detail(&ctx.db, session, id).await?;
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    put, path = "/api/purchases/{id}", tag = OPENAPI_TAG, summary = "整体替换采购草稿",
    operation_id = "purchases_update",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "资源 ID")),
    request_body = Draft,
    responses(
        (status = 200, description = "保存成功", body = ApiResponse<PurchaseDetail>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40410 采购、40404 供应商、40407 客户或 40409 规格不存在", body = ApiResponse<NoData>),
        (status = 409, description = "40925 规格不可选、40927 供应商停用、40928 客户停用、40929 版本过期或 40930 已确认", body = ApiResponse<NoData>)
    )
)]
pub async fn update(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<Draft>>,
) -> Result<Json<ApiResponse<PurchaseDetail>>, ApiError> {
    let id = uuid_path(path)?;
    let Json(body) = params.map_err(|e| indexed_json_error(e, DRAFT_FIELDS))?;
    let data = purchases::update(&ctx.db, session, id, body).await?;
    Ok(Json(ApiResponse::success("保存成功", data)))
}

#[utoipa::path(
    get, path = "/api/purchases/{id}/preview", tag = OPENAPI_TAG, summary = "预览采购分组",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "资源 ID"), DraftVersion),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Preview>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40410 采购不存在", body = ApiResponse<NoData>),
        (status = 409, description = "40929 版本过期、40930 已确认或 40932 明细不完整", body = ApiResponse<NoData>)
    )
)]
pub async fn preview(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    filters: Result<Query<DraftVersion>, QueryRejection>,
) -> Result<Json<ApiResponse<Preview>>, ApiError> {
    let id = uuid_path(path)?;
    let filters = filters.map_err(|e| query_error(&e, &["version"]));
    let Query(f) = filters?;

    Validate::validate(&f).map_err(|_| ApiError::invalid_field("version", "须为正整数"))?;
    let data = purchases::preview(&ctx.db, session, id, f.version).await?;
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    post, path = "/api/purchases/{id}/confirmations", tag = OPENAPI_TAG, summary = "按供应商确认拆单",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "资源 ID")),
    request_body = DraftVersion,
    responses(
        (status = 200, description = "确认成功", body = ApiResponse<PurchaseDetail>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40410 采购不存在", body = ApiResponse<NoData>),
        (status = 409, description = "40929 版本过期、40930 已确认或 40932 明细不完整", body = ApiResponse<NoData>)
    )
)]
pub async fn confirm(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<DraftVersion>>,
) -> Result<Json<ApiResponse<PurchaseDetail>>, ApiError> {
    let id = uuid_path(path)?;
    let Json(body) = params.map_err(|e| json_error(e, &["version"]))?;
    Validate::validate(&body).map_err(|_| ApiError::invalid_field("version", "须为正整数"))?;
    let data = purchases::confirm(&ctx.db, session, id, body.version).await?;
    Ok(Json(ApiResponse::success("确认成功", data)))
}

#[utoipa::path(
    get, path = "/api/purchase-orders", tag = OPENAPI_TAG, summary = "分页查询采购单",
    security(("bearer_auth" = [])),
    params(PaginationParams, OrderFilters),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<OrderSummary>>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
pub async fn orders(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<OrderFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<OrderSummary>>>, ApiError> {
    let filters =
        filters.map_err(|e| query_error(&e, &["code", "supplier_id", "purchase_id", "sku_code"]));
    let (pagination, Query(f)) = super::validated_query(pagination, filters)?;
    let p = pagination.request();
    let (items, total) = purchases::orders(&ctx.db, session, f.into(), p).await?;
    let data = Page::new(items, p, total);
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/purchase-orders/{id}", tag = OPENAPI_TAG, summary = "查询采购单详情",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "资源 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<OrderDetail>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40411 采购单不存在", body = ApiResponse<NoData>)
    )
)]
pub async fn order(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<OrderDetail>>, ApiError> {
    let id = uuid_path(path)?;
    let data = purchases::order(&ctx.db, session, id).await?;
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    put, path = "/api/purchase-orders/{id}/review", tag = OPENAPI_TAG, summary = "负责人评价供应商",
    description = "每张采购单最多一条评价。仅该采购任务负责人可提交或修改。整体替换时省略评论会清空原评论。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "资源 ID")),
    request_body = ReviewInput,
    responses(
        (status = 200, description = "评价成功", body = ApiResponse<ReviewResult>),
        (status = 201, description = "创建成功", body = ApiResponse<ReviewResult>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "40301 无权操作", body = ApiResponse<NoData>),
        (status = 404, description = "40411 采购单不存在", body = ApiResponse<NoData>)
    )
)]
pub async fn review(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<ReviewInput>>,
) -> Result<impl IntoResponse, ApiError> {
    let id = uuid_path(path)?;
    let Json(body) = params.map_err(|e| json_error(e, &["score", "comment"]))?;
    let (created, data) = purchases::review(&ctx.db, session, id, body).await?;
    let location = format!("/api/purchase-orders/{id}/review");
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        [(header::LOCATION, location)],
        Json(ApiResponse::success("评价成功", data)),
    ))
}

#[utoipa::path(
    post, path = "/api/purchase-supplier-matches/search", tag = OPENAPI_TAG, summary = "批量匹配供应商",
    security(("bearer_auth" = [])),
    request_body = MatchRequest,
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Matches>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40404 指定供应商不存在", body = ApiResponse<NoData>),
        (status = 409, description = "40927 指定供应商停用", body = ApiResponse<NoData>)
    )
)]
pub async fn matches(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<MatchRequest>>,
) -> Result<Json<ApiResponse<Matches>>, ApiError> {
    let Json(body) = params.map_err(|e| {
        indexed_json_error(
            e,
            &[
                "items",
                "items[]",
                "items[].row_key",
                "items[].sku_code",
                "items[].supplier_id",
            ],
        )
    })?;
    let data = purchases::matches(&ctx.db, session, body).await?;
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/purchase-supplier-candidates", tag = OPENAPI_TAG, summary = "按规格比较供应商价格和评分",
    security(("bearer_auth" = [])),
    params(PaginationParams, CandidateFilters),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<Candidate>>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
pub async fn candidates(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<CandidateFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<Candidate>>>, ApiError> {
    let filters = filters.map_err(|e| query_error(&e, &["sku_code", "sort"]));
    let (pagination, Query(f)) = super::validated_query(pagination, filters)?;
    let p = pagination.request();
    let (items, total) = purchases::candidates(
        &ctx.db,
        session,
        sku(f.sku_code)?,
        f.sort.unwrap_or_default(),
        p,
    )
    .await?;
    let data = Page::new(items, p, total);
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/purchase-price-history", tag = OPENAPI_TAG, summary = "查询供应商历史成交价",
    security(("bearer_auth" = [])),
    params(PaginationParams, HistoryFilters),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<HistoricalPrice>>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
pub async fn history(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<HistoryFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<HistoricalPrice>>>, ApiError> {
    let filters = filters.map_err(|e| query_error(&e, &["sku_code", "supplier_id"]));
    let (pagination, Query(f)) = super::validated_query(pagination, filters)?;
    let p = pagination.request();
    let (items, total) =
        purchases::history(&ctx.db, session, sku(f.sku_code)?, f.supplier_id, p).await?;
    let data = Page::new(items, p, total);
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/suppliers/{id}/skus", tag = OPENAPI_TAG, summary = "分页查询供应货物",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "资源 ID"), PaginationParams),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<SuppliedSku>>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40404 供应商不存在", body = ApiResponse<NoData>)
    )
)]
pub async fn supplied(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    pagination: Result<Pagination, ApiError>,
) -> Result<Json<ApiResponse<Page<SuppliedSku>>>, ApiError> {
    let id = uuid_path(path)?;
    let p = pagination?.request();
    let (items, total) = supply::list(&ctx.db, session, id, p).await?;
    let data = Page::new(items, p, total);
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    post, path = "/api/suppliers/{id}/skus", tag = OPENAPI_TAG, summary = "手动添加供应货物",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "资源 ID")),
    request_body = SupplyInput,
    responses(
        (status = 200, description = "添加成功", body = ApiResponse<BindingResult>),
        (status = 400, description = "40001 请求格式错误或 40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "40301 无权操作", body = ApiResponse<NoData>),
        (status = 404, description = "40404 供应商或 40409 规格不存在", body = ApiResponse<NoData>),
        (status = 409, description = "40925 规格不可选或 40927 供应商停用", body = ApiResponse<NoData>)
    )
)]
pub async fn bind(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SupplyInput>>,
) -> Result<Json<ApiResponse<BindingResult>>, ApiError> {
    let id = uuid_path(path)?;
    let Json(body) = params.map_err(|e| indexed_json_error(e, &["sku_codes", "sku_codes[]"]))?;
    let data = supply::add(&ctx.db, session, id, body).await?;
    Ok(Json(ApiResponse::success("添加成功", data)))
}

#[utoipa::path(
    get, path = "/api/suppliers/{id}/rating", tag = OPENAPI_TAG, summary = "查询供应商总体评分和星级分布",
    description = "汇总该供应商全部已评价采购单，包含停用、软删除供应商的历史。不受明细筛选影响。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "原供应商 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<SupplierRating>),
        (status = 400, description = "40002 供应商 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40404 供应商不存在", body = ApiResponse<NoData>)
    )
)]
pub async fn rating(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<SupplierRating>>, ApiError> {
    let data = purchases::rating(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/suppliers/{id}/reviews", tag = OPENAPI_TAG, summary = "分页查看供应商的采购单评价",
    description = "按首次评价时间倒序。每条评价对应整张采购单，可按星级、商品规格筛选或仅看有评论的评价。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "原供应商 ID"), PaginationParams, ReviewFilters),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<SupplierReview>>),
        (status = 400, description = "40002 参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "40102 请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "40404 供应商不存在", body = ApiResponse<NoData>)
    )
)]
pub async fn reviews(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<ReviewFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<SupplierReview>>>, ApiError> {
    let id = uuid_path(path)?;
    let filters = filters.map_err(|e| query_error(&e, &["score", "only_commented", "sku_code"]));
    let (pagination, Query(f)) = super::validated_query(pagination, filters)?;
    Validate::validate(&f).map_err(|_| ApiError::invalid_field("score", "须为 1–5 星"))?;
    let search = ReviewSearch {
        score: f.score,
        only_commented: f.only_commented.unwrap_or_default(),
        sku_code: f.sku_code.map(sku).transpose()?,
    };
    let p = pagination.request();
    let (items, total) = purchases::reviews(&ctx.db, session, id, search, p).await?;
    Ok(Json(ApiResponse::success(
        "查询成功",
        Page::new(items, p, total),
    )))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/purchases", get(list).post(create))
        .add("/purchases/{id}", get(show).put(update))
        .add("/purchases/{id}/preview", get(preview))
        .add("/purchases/{id}/confirmations", post(confirm))
        .add("/purchase-orders", get(orders))
        .add("/purchase-orders/{id}", get(order))
        .add("/purchase-orders/{id}/review", put(review))
        .add("/suppliers/{id}/rating", get(rating))
        .add("/suppliers/{id}/reviews", get(reviews))
        .add("/purchase-supplier-matches/search", post(matches))
        .add("/purchase-supplier-candidates", get(candidates))
        .add("/purchase-price-history", get(history))
        .add("/suppliers/{id}/skus", get(supplied).post(bind))
}
