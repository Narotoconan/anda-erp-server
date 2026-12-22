//! 货物类目的 HTTP 路由，负责请求提取和响应构造。

use axum::{
    extract::rejection::{PathRejection, QueryRejection},
    http::{header, StatusCode},
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    authentication::VerifiedSession,
    modules::goods_categories,
    views::{
        goods_categories::{
            CreateGoodsCategoryParams, GoodsCategoryFilters, GoodsCategoryOptionResponse,
            GoodsCategoryResponse, GoodsCategoryTreeResponse, SetGoodsCategoryStatusParams,
            UpdateGoodsCategoryParams, CATEGORY_FIELDS,
        },
        parameters::{json_error, query_error, uuid_path},
        response::{ApiError, ApiResponse, NoData},
    },
};

pub const OPENAPI_TAG: &str = "货物类目";

#[utoipa::path(
    get, path = "/api/goods-categories", tag = OPENAPI_TAG, summary = "查询货物类目管理树",
    operation_id = "goods_categories_list",
    description = "无分页返回未删除类目。搜索结果包含直接命中节点及其祖先。同级按排序编码升序（空值最后）、创建时间倒序、ID 升序排列。",
    security(("bearer_auth" = [])), params(GoodsCategoryFilters),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Vec<GoodsCategoryTreeResponse>>),
        (status = 400, description = "筛选参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    filters: Result<Query<GoodsCategoryFilters>, QueryRejection>,
) -> Result<Json<ApiResponse<Vec<GoodsCategoryTreeResponse>>>, ApiError> {
    let Query(filters) = filters.map_err(|error| query_error(&error, &["keyword", "node_type"]))?;
    let data = goods_categories::list(&ctx.db, session, filters.into())
        .await?
        .into_iter()
        .map(GoodsCategoryTreeResponse::from)
        .collect();
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/goods-categories/options", tag = OPENAPI_TAG, summary = "查询货物类目选项树",
    operation_id = "goods_categories_list_options",
    description = "无分页返回启用且未删除的节点，排序与管理树一致。创建下级时选择分类节点，关联货物时选择货物节点。",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<Vec<GoodsCategoryOptionResponse>>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>)
    )
)]
#[debug_handler]
pub async fn list_options(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
) -> Result<Json<ApiResponse<Vec<GoodsCategoryOptionResponse>>>, ApiError> {
    let data = goods_categories::list_options(&ctx.db, session)
        .await?
        .into_iter()
        .map(GoodsCategoryOptionResponse::from)
        .collect();
    Ok(Json(ApiResponse::success("查询成功", data)))
}

#[utoipa::path(
    get, path = "/api/goods-categories/{id}", tag = OPENAPI_TAG, summary = "查询货物类目详情",
    operation_id = "goods_categories_show",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物类目 ID")),
    responses(
        (status = 200, description = "查询成功", body = ApiResponse<GoodsCategoryResponse>),
        (status = 400, description = "类目 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 404, description = "类目不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(goods_categories::GoodsCategoryError::NotFound).body()))
    )
)]
#[debug_handler]
pub async fn show(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<GoodsCategoryResponse>>, ApiError> {
    let category = goods_categories::get(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("查询成功", category.into())))
}

#[utoipa::path(
    post, path = "/api/goods-categories", tag = OPENAPI_TAG, summary = "新增货物类目",
    operation_id = "goods_categories_create",
    description = "超管和管理员可新增类目。一级须为分类节点，树最多六层。货物节点可设置建档时使用的默认规格。",
    security(("bearer_auth" = [])), request_body = CreateGoodsCategoryParams,
    responses(
        (status = 201, description = "创建成功", body = ApiResponse<GoodsCategoryResponse>,
            headers(("Location" = String, description = "新类目详情地址"))),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权新增类目", body = ApiResponse<NoData>),
        (status = 404, description = "上级类目不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(goods_categories::GoodsCategoryError::ParentNotFound).body())),
        (status = 409, description = "名称或上级类目与当前数据冲突", body = ApiResponse<NoData>, examples(
            ("duplicate_name" = (summary = "类目名称已存在", value = json!(ApiError::from(goods_categories::GoodsCategoryError::DuplicateName).body()))),
            ("parent_type" = (summary = "上级类型不符", value = json!(ApiError::from(goods_categories::GoodsCategoryError::UnexpectedNodeType).body()))),
            ("parent_disabled" = (summary = "上级已停用", value = json!(ApiError::from(goods_categories::GoodsCategoryError::DisabledNode).body()))),
            ("depth_limit" = (summary = "超出层级限制", value = json!(ApiError::from(goods_categories::GoodsCategoryError::DepthLimit).body())))
        ))
    )
)]
#[debug_handler]
pub async fn create(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    params: Result<Json<CreateGoodsCategoryParams>>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, CATEGORY_FIELDS))?;
    let category = goods_categories::create(&ctx.db, session, params.into()).await?;
    let location = format!("/api/goods-categories/{}", category.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ApiResponse::success(
            "创建成功",
            GoodsCategoryResponse::from(category),
        )),
    ))
}

#[utoipa::path(
    patch, path = "/api/goods-categories/{id}", tag = OPENAPI_TAG, summary = "编辑货物类目",
    operation_id = "goods_categories_update",
    description = "至少提供名称、排序编码、统计单位、默认规格或默认生产年月开关中的一项。默认规格和默认生产年月开关只用于以后新建的档案。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物类目 ID")),
    request_body = UpdateGoodsCategoryParams,
    responses(
        (status = 200, description = "更新成功", body = ApiResponse<GoodsCategoryResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权编辑类目", body = ApiResponse<NoData>),
        (status = 404, description = "类目不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(goods_categories::GoodsCategoryError::NotFound).body())),
        (status = 409, description = "类目名称已存在", body = ApiResponse<NoData>,
            example = json!(ApiError::from(goods_categories::GoodsCategoryError::DuplicateName).body()))
    )
)]
#[debug_handler]
pub async fn update(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<UpdateGoodsCategoryParams>>,
) -> Result<Json<ApiResponse<GoodsCategoryResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, CATEGORY_FIELDS))?;
    let category =
        goods_categories::update(&ctx.db, session, uuid_path(path)?, params.into()).await?;
    Ok(Json(ApiResponse::success("更新成功", category.into())))
}

#[utoipa::path(
    put, path = "/api/goods-categories/{id}/status", tag = OPENAPI_TAG, summary = "设置货物类目状态",
    operation_id = "goods_categories_set_status",
    description = "提交目标状态。分类节点实际切换时会同步修改所有未删除后代，包括之前单独停用的后代。重复设置当前状态直接返回现状。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物类目 ID")),
    request_body = SetGoodsCategoryStatusParams,
    responses(
        (status = 200, description = "设置成功", body = ApiResponse<GoodsCategoryResponse>),
        (status = 400, description = "请求参数无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权设置类目状态", body = ApiResponse<NoData>),
        (status = 404, description = "类目不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(goods_categories::GoodsCategoryError::NotFound).body())),
        (status = 409, description = "上级类目仍停用", body = ApiResponse<NoData>,
            example = json!(ApiError::from(goods_categories::GoodsCategoryError::DisabledNode).body()))
    )
)]
#[debug_handler]
pub async fn set_status(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
    params: Result<Json<SetGoodsCategoryStatusParams>>,
) -> Result<Json<ApiResponse<GoodsCategoryResponse>>, ApiError> {
    let Json(params) = params.map_err(|error| json_error(error, &["status"]))?;
    let category =
        goods_categories::set_status(&ctx.db, session, uuid_path(path)?, params.status).await?;
    Ok(Json(ApiResponse::success("设置成功", category.into())))
}

#[utoipa::path(
    delete, path = "/api/goods-categories/{id}", tag = OPENAPI_TAG, summary = "删除货物类目",
    operation_id = "goods_categories_remove",
    description = "软删除已停用且没有未删除直接子节点的类目。",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, format = "uuid", description = "货物类目 ID")),
    responses(
        (status = 200, description = "删除成功", body = ApiResponse<NoData>),
        (status = 400, description = "类目 ID 无效", body = ApiResponse<NoData>),
        (status = 401, description = "请登录或重新登录", body = ApiResponse<NoData>),
        (status = 403, description = "无权删除类目", body = ApiResponse<NoData>),
        (status = 404, description = "类目不存在或已删除", body = ApiResponse<NoData>,
            example = json!(ApiError::from(goods_categories::GoodsCategoryError::NotFound).body())),
        (status = 409, description = "类目当前不可删除", body = ApiResponse<NoData>, examples(
            ("enabled" = (summary = "类目仍启用", value = json!(ApiError::from(goods_categories::GoodsCategoryError::DeleteEnabled).body()))),
            ("has_children" = (summary = "仍有未删除子节点", value = json!(ApiError::from(goods_categories::GoodsCategoryError::HasChildren).body())))
        ))
    )
)]
#[debug_handler]
pub async fn remove(
    session: VerifiedSession,
    State(ctx): State<AppContext>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<ApiResponse<NoData>>, ApiError> {
    goods_categories::delete(&ctx.db, session, uuid_path(path)?).await?;
    Ok(Json(ApiResponse::success("删除成功", NoData)))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/goods-categories")
        .add("/", get(list).post(create))
        .add("/options", get(list_options))
        .add("/{id}", get(show).patch(update).delete(remove))
        .add("/{id}/status", put(set_status))
}
