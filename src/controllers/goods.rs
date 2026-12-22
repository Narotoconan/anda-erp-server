//! 货物管理的请求提取、路由及 `OpenAPI` 声明。

use axum::{
    extract::rejection::PathRejection,
    http::{header, StatusCode},
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    authentication::VerifiedSession,
    modules::{goods, skus},
    views::{
        goods::{
            CreateGoodsParams, GoodsListItem, GoodsOptionResponse, GoodsResponse,
            SearchGoodsParams, SetGoodsStatusParams, UpdateGoodsParams, GOODS_FIELDS,
            SEARCH_FIELDS,
        },
        pagination::{Page, Pagination, PaginationParams},
        parameters::{json_error, uuid_path},
        response::{ApiError, ApiResponse, NoData},
        skus::GoodsSkuItem,
    },
};

pub const OPENAPI_TAG: &str = "货物管理";

#[utoipa::path(
    post, path = "/api/goods/search", tag = OPENAPI_TAG, summary = "分页查询货物",
    description = "有效会话均可查询。品牌和货物节点可分别多选，关键词匹配品牌或节点名称，并随行返回货物总库存及名下各规格型号库存摘要。",
    security(("bearer_auth" = [])),
    params(PaginationParams),
    request_body = SearchGoodsParams,
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<GoodsListItem>>),
        (status = 400, description = "筛选或分页参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn search(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    params: Result<Json<SearchGoodsParams>>,
) -> Result<Json<ApiResponse<Page<GoodsListItem>>>, ApiError> {
    let params = params.map_err(|error| json_error(error, SEARCH_FIELDS));
    let (pagination, Json(filters)) = super::validated_query(pagination, params)?;
    let request = pagination.request();
    let (goods, total) = goods::search(&ctx.db, session, filters.into(), request).await?;
    let items = goods.into_iter().map(GoodsListItem::from).collect();
    Ok(Json(ApiResponse::success(
        "查询成功",
        Page::new(items, request, total),
    )))
}

#[utoipa::path(
    get, path = "/api/goods/options", tag = OPENAPI_TAG, summary = "查询可关联的货物",
    operation_id = "goods_list_options",
    description = "一次返回全部启用且未删除的货物档案。",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Vec<GoodsOptionResponse>>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list_options(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
) -> Result<Json<ApiResponse<Vec<GoodsOptionResponse>>>, ApiError> {
    let options = goods::list_options(&ctx.db, session).await?;
    let data = options.into_iter().map(GoodsOptionResponse::from).collect();
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/goods/{id}", tag = OPENAPI_TAG, summary = "查询货物详情",
    operation_id = "goods_show",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<GoodsResponse>),
        (status = 400, description = "货物 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "货物不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn show(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<GoodsResponse>>, ApiError> {
    let goods = goods::get(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("查询成功", goods.into())))
}

#[utoipa::path(
    get, path = "/api/goods/{id}/skus", tag = OPENAPI_TAG, summary = "查询货物档案下的规格型号",
    description = "货物详情页使用，一次返回档案下全部未删除的规格型号（包含停用记录及参考零售价、内部销售底价）。没有规格型号时返回空数组。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物档案 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Vec<GoodsSkuItem>>),
        (status = 400, description = "货物档案 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "货物档案不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list_skus(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<Vec<GoodsSkuItem>>>, ApiError> {
    let records = skus::list_for_goods(&ctx.db, session, uuid_path(path)?).await?;
    let data = records.into_iter().map(GoodsSkuItem::from).collect();
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    post, path = "/api/goods", tag = OPENAPI_TAG, summary = "新增货物",
    operation_id = "goods_create",
    description = "仅超管和管理员可新增。品牌与货物节点组合唯一。建档时复制货物节点的默认规格并分别生成 SKU 编号。",
    security(("bearer_auth" = [])),
    request_body = CreateGoodsParams,
    responses(
        (status = 201, description = "创建成功", body = ApiResponse<GoodsResponse>,
            headers(("Location" = String, description = "新货物资源地址"))),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权新增货物", body = ApiResponse<NoData>),
        (status = 404, description = "品牌或货物类目不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "组合已存在、关联已停用或节点类型不符",
            body = ApiResponse<NoData>, example = json!(ApiError::from(goods::GoodsError::DuplicateCombination).body()))
    )
)]
#[debug_handler]
pub async fn create(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<CreateGoodsParams>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, GOODS_FIELDS))?;
    let goods = goods::create(&ctx.db, session, params.into()).await?;
    let location = format!("/api/goods/{}", goods.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ApiResponse::success("创建成功", GoodsResponse::from(goods))),
    ))
}

#[utoipa::path(
    patch, path = "/api/goods/{id}", tag = OPENAPI_TAG, summary = "编辑货物",
    operation_id = "goods_update",
    description = "至少提供一个可编辑字段。曾创建规格型号的货物固定品牌和货物节点，名下仍有库存时不可变更生产年月管理开关。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物 ID")),
    request_body = UpdateGoodsParams,
    responses(
        (status = 200, description = "更新成功", body = ApiResponse<GoodsResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权编辑货物", body = ApiResponse<NoData>),
        (status = 404, description = "货物或新选关联不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "货物已固定品牌和节点、组合已存在、关联已停用或节点类型不符",
            body = ApiResponse<NoData>, example = json!(ApiError::from(goods::GoodsError::HasSkuHistory).body()))
    )
)]
#[debug_handler]
pub async fn update(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<UpdateGoodsParams>>,
) -> Result<Json<ApiResponse<GoodsResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, GOODS_FIELDS))?;
    let goods = goods::update(&ctx.db, session, uuid_path(path)?, params.into()).await?;
    Ok(Json(ApiResponse::success("更新成功", goods.into())))
}

#[utoipa::path(
    put, path = "/api/goods/{id}/status", tag = OPENAPI_TAG, summary = "设置货物状态",
    operation_id = "goods_set_status",
    description = "提交目标状态。重复提交当前状态时保留更新时间。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物 ID")),
    request_body = SetGoodsStatusParams,
    responses(
        (status = 200, description = "设置成功", body = ApiResponse<NoData>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权设置货物状态", body = ApiResponse<NoData>),
        (status = 404, description = "货物不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn set_status(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SetGoodsStatusParams>>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, &["status"]))?;
    goods::set_status(&ctx.db, session, uuid_path(path)?, params.status).await?;
    Ok(Json(ApiResponse::success("设置成功", NoData)))
}

#[utoipa::path(
    delete, path = "/api/goods/{id}", tag = OPENAPI_TAG, summary = "删除货物",
    operation_id = "goods_remove",
    description = "软删除已停用且没有未删除规格型号的货物。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物 ID")),
    responses(
        (status = 200, description = "删除成功", body = ApiResponse<NoData>),
        (status = 400, description = "货物 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权删除货物", body = ApiResponse<NoData>),
        (status = 404, description = "货物不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "货物仍在启用或仍有规格型号", body = ApiResponse<NoData>, examples(
            ("goods_enabled" = (summary = "货物仍在启用", value = json!(ApiError::from(goods::GoodsError::DeleteEnabled).body()))),
            ("goods_has_live_skus" = (summary = "货物仍有未删除的规格型号", value = json!(ApiError::from(goods::GoodsError::HasLiveSkus).body())))
        ))
    )
)]
#[debug_handler]
pub async fn remove(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    goods::delete(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("删除成功", NoData)))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/goods")
        .add("/", post(create))
        .add("/search", post(search))
        .add("/options", get(list_options))
        .add("/{id}", get(show).patch(update).delete(remove))
        .add("/{id}/skus", get(list_skus))
        .add("/{id}/status", put(set_status))
}
