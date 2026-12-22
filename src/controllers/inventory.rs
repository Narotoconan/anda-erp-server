//! 库存管理的请求提取、路由注册及 `OpenAPI` 声明。

use axum::{
    extract::rejection::{PathRejection, QueryRejection},
    http::StatusCode,
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    authentication::VerifiedSession,
    modules::inventory,
    views::{
        inventory::{
            CreateInventoryMovementsParams, GoodsInventoryFilters, GoodsInventoryResponse,
            InventoryMovementFilters, InventoryMovementItem, InventoryMovementsCreatedResponse,
            SkuInventoryResponse, MOVEMENT_CREATE_FIELDS, MOVEMENT_FILTER_FIELDS,
        },
        pagination::{Page, Pagination, PaginationParams},
        parameters::{indexed_json_error, query_error, uuid_path},
        response::{ApiError, ApiResponse, NoData},
    },
};

pub const OPENAPI_TAG: &str = "库存管理";

#[utoipa::path(
    get, path = "/api/goods/{id}/inventory", tag = OPENAPI_TAG, summary = "查询货物库存面板",
    operation_id = "goods_inventory",
    description = "有效会话均可查询。返回货物总库存及名下各在册规格型号的总库存、库存状态、近三月库存、超一年库存和按年份分组的年月库存明细。",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, format = "uuid", description = "货物档案 ID"),
        GoodsInventoryFilters
    ),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<GoodsInventoryResponse>),
        (status = 400, description = "货物 ID 或年份参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "货物不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn goods_inventory(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    filters: Result<Query<GoodsInventoryFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<GoodsInventoryResponse>>, ApiError> {
    let goods_id = uuid_path(path)?;
    let Query(filters) = filters.map_err(|error| query_error(&error, &["year"]))?;
    let data = inventory::get_goods_inventory(&ctx.db, session, goods_id, filters.year).await?;
    Ok(Json(ApiResponse::success("查询成功", data.into())))
}

#[utoipa::path(
    get, path = "/api/inventory/skus/{sku_code}", tag = OPENAPI_TAG, summary = "查询单个规格型号实时库存及可选年月",
    operation_id = "inventory_sku_show",
    description = "有效会话均可查询。返回指定规格型号的实时总库存、库存状态及仍有库存的生产年月列表（按生产年月升序，供出货下拉使用）。",
    security(("bearer_auth" = [])),
    params(("sku_code" = String, Path, description = "规格型号固定编号", example = "SKU000001")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<SkuInventoryResponse>),
        (status = 400, description = "规格型号编号无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "规格型号不存在或已删除", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn sku_inventory(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<ApiResponse<SkuInventoryResponse>>, ApiError> {
    let Path(sku_code) =
        path.map_err(|_| ApiError::invalid_field("sku_code", "须为有效的规格编号"))?;
    let data = inventory::get_sku_inventory(&ctx.db, session, &sku_code).await?;
    Ok(Json(ApiResponse::success("查询成功", data.into())))
}

#[utoipa::path(
    get, path = "/api/inventory/movements", tag = OPENAPI_TAG, summary = "分页查询库存变动流水",
    operation_id = "inventory_movements_list",
    description = "有效会话均可查询。按过账时间倒序、ID 倒序稳定分页返回库存变动流水，历史记录保留过账时的商品快照。",
    security(("bearer_auth" = [])),
    params(InventoryMovementFilters, PaginationParams),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Page<InventoryMovementItem>>),
        (status = 400, description = "筛选或分页参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list_movements(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    pagination: Result<Pagination, ApiError>,
    filters: Result<Query<InventoryMovementFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Page<InventoryMovementItem>>>, ApiError> {
    let filters = filters.map_err(|error| query_error(&error, MOVEMENT_FILTER_FIELDS));
    let (pagination, Query(filters)) = super::validated_query(pagination, filters)?;
    let request = pagination.request();
    let (records, total) =
        inventory::list_movements(&ctx.db, session, filters.into(), request).await?;
    let items = records
        .into_iter()
        .map(InventoryMovementItem::from)
        .collect();
    Ok(Json(ApiResponse::success(
        "查询成功",
        Page::new(items, request, total),
    )))
}

#[utoipa::path(
    post, path = "/api/inventory/movements", tag = OPENAPI_TAG, summary = "提交手工库存变动（期初/盘点调整）",
    operation_id = "inventory_movements_create",
    description = "三种有效会话角色均可操作。支持批量提交期初录入、盘盈调增或盘亏调减，在同一事务内更新库存余额并写入不可变流水。",
    security(("bearer_auth" = [])),
    request_body = CreateInventoryMovementsParams,
    responses(
        (status = 201, description = "过账成功", body = ApiResponse<InventoryMovementsCreatedResponse>),
        (status = 400, description = "请求格式错误或明细参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "规格型号不存在或已删除", body = ApiResponse<NoData>),
        (status = 409, description = "库存不足或数量溢出", body = ApiResponse<NoData>,
            example = json!(ApiError::from(inventory::InventoryError::InsufficientStock).body()))
    )
)]
#[debug_handler]
pub async fn create_movements(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<CreateInventoryMovementsParams>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(params) = params.map_err(|error| indexed_json_error(error, MOVEMENT_CREATE_FIELDS))?;
    let records = inventory::post_manual_movements(&ctx.db, session, params.into()).await?;
    let items = records
        .into_iter()
        .map(InventoryMovementItem::from)
        .collect();
    Ok((
        StatusCode::CREATED,
        Json(ApiResponse::success(
            "过账成功",
            InventoryMovementsCreatedResponse { items },
        )),
    ))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/goods/{id}/inventory", get(goods_inventory))
        .add("/inventory/skus/{sku_code}", get(sku_inventory))
        .add(
            "/inventory/movements",
            get(list_movements).post(create_movements),
        )
}
