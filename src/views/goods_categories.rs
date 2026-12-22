//! 类目接口的参数、详情、树响应和业务错误映射。

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::modules::{
    goods_categories::{
        CreateGoodsCategory, GoodsCategoryError, GoodsCategoryNode, GoodsCategoryNodeType,
        GoodsCategoryProfile, GoodsCategorySearch, GoodsCategoryStatus, UpdateGoodsCategory,
    },
    skus::SkuSpecification,
};

use super::{
    date_time::format_date_time,
    parameters::{deserialize_optional_filter, deserialize_present_value},
    response::ApiError,
};

pub const CATEGORY_FIELDS: &[&str] = &[
    "name",
    "node_type",
    "parent_id",
    "sort_order",
    "stat_unit",
    "default_skus",
    "default_skus[]",
    "default_skus[].name",
    "default_skus[].model",
    "default_track_production_month",
];

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateGoodsCategoryParams {
    /// 去除首尾空白后为 2–50 个字符。
    #[schema(min_length = 2, max_length = 50)]
    pub name: String,
    pub node_type: GoodsCategoryNodeType,
    /// 创建一级分类节点时必须显式传 null。
    // 自定义反序列化要求字段出现，Option 接收显式 null。
    #[serde(deserialize_with = "Option::deserialize")]
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub parent_id: Option<Uuid>,
    /// 非负整数，省略或传 null 时排在有排序编码的同级节点之后。
    #[schema(minimum = 0)]
    pub sort_order: Option<i32>,
    /// 去除首尾空白后为 1–10 个字符，货物节点必填。
    #[schema(min_length = 1, max_length = 10)]
    pub stat_unit: Option<String>,
    /// 货物节点的默认规格。省略时为空数组。
    #[serde(default)]
    pub default_skus: Vec<SkuSpecification>,
    /// 建货物档案时默认是否启用生产年月管理。省略时为 false，分类节点固定为 false。
    #[serde(default)]
    pub default_track_production_month: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateGoodsCategoryParams {
    /// 省略时保留，去除首尾空白后为 2–50 个字符。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, min_length = 2, max_length = 50)]
    pub name: Option<String>,
    /// 省略时保留，传 null 时清空。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Option<i32>, minimum = 0)]
    #[allow(clippy::option_option)]
    pub sort_order: Option<Option<i32>>,
    /// 省略时保留，分类节点可传 null 清空。货物节点须保留有效单位。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Option<String>, min_length = 1, max_length = 10)]
    #[allow(clippy::option_option)]
    pub stat_unit: Option<Option<String>>,
    /// 省略时保留。提交数组时整体替换，空数组清空。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Vec<SkuSpecification>, required = false)]
    pub default_skus: Option<Vec<SkuSpecification>>,
    /// 省略时保留。仅货物节点可设为 true，只影响后续新建的货物档案。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = bool, required = false)]
    pub default_track_production_month: Option<bool>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetGoodsCategoryStatusParams {
    pub status: GoodsCategoryStatus,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct GoodsCategoryFilters {
    /// 在名称和编码中做子串匹配，忽略大小写。空白时跳过筛选。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub keyword: Option<String>,
    /// 匹配指定节点类型，并补齐命中节点的祖先。空白时跳过筛选。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub node_type: Option<GoodsCategoryNodeType>,
}

#[derive(Serialize, ToSchema)]
pub struct GoodsCategoryResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    pub node_type: GoodsCategoryNodeType,
    pub status: GoodsCategoryStatus,
    #[schema(example = "C00001-00002")]
    pub code: String,
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub parent_id: Option<Uuid>,
    #[schema(required = true)]
    pub sort_order: Option<i32>,
    #[schema(required = true)]
    pub stat_unit: Option<String>,
    /// 建货物档案时使用的默认规格，未配置时为空数组。
    pub default_skus: Vec<SkuSpecification>,
    /// 建货物档案时默认是否启用生产年月库存管理。
    pub default_track_production_month: bool,
    /// 创建时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-12-01 02:15:00")]
    pub created_at: String,
    /// 更新时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-12-01 02:15:00")]
    pub updated_at: String,
}

#[derive(Serialize, ToSchema)]
pub struct GoodsCategoryTreeResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    pub node_type: GoodsCategoryNodeType,
    pub status: GoodsCategoryStatus,
    pub code: String,
    /// 结果中的直接下级，叶节点为空数组。
    // 用类型名生成指向当前 OpenAPI 组件的引用，停止递归展开 children。
    #[schema(no_recursion, value_type = Vec<GoodsCategoryTreeResponse>)]
    pub children: Vec<Self>,
}

#[derive(Serialize, ToSchema)]
pub struct GoodsCategoryOptionResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    pub node_type: GoodsCategoryNodeType,
    pub code: String,
    /// 启用且未删除的直接下级，叶节点为空数组。
    #[schema(no_recursion, value_type = Vec<GoodsCategoryOptionResponse>)]
    pub children: Vec<Self>,
}

impl From<CreateGoodsCategoryParams> for CreateGoodsCategory {
    fn from(input: CreateGoodsCategoryParams) -> Self {
        Self {
            name: input.name,
            node_type: input.node_type,
            parent_id: input.parent_id,
            sort_order: input.sort_order,
            stat_unit: input.stat_unit,
            default_skus: input.default_skus,
            default_track_production_month: input.default_track_production_month,
        }
    }
}

impl From<UpdateGoodsCategoryParams> for UpdateGoodsCategory {
    fn from(input: UpdateGoodsCategoryParams) -> Self {
        Self {
            name: input.name,
            sort_order: input.sort_order,
            stat_unit: input.stat_unit,
            default_skus: input.default_skus,
            default_track_production_month: input.default_track_production_month,
        }
    }
}

impl From<GoodsCategoryFilters> for GoodsCategorySearch {
    fn from(input: GoodsCategoryFilters) -> Self {
        Self {
            keyword: input.keyword,
            node_type: input.node_type,
        }
    }
}

impl From<GoodsCategoryProfile> for GoodsCategoryResponse {
    fn from(node: GoodsCategoryProfile) -> Self {
        Self {
            id: node.id,
            name: node.name,
            node_type: node.node_type,
            status: node.status,
            code: node.code,
            parent_id: node.parent_id,
            sort_order: node.sort_order,
            stat_unit: node.stat_unit,
            default_skus: node.default_skus,
            default_track_production_month: node.default_track_production_month,
            created_at: format_date_time(node.created_at),
            updated_at: format_date_time(node.updated_at),
        }
    }
}

impl From<GoodsCategoryNode> for GoodsCategoryTreeResponse {
    fn from(node: GoodsCategoryNode) -> Self {
        Self {
            id: node.id,
            name: node.name,
            node_type: node.node_type,
            status: node.status,
            code: node.code,
            children: node.children.into_iter().map(Self::from).collect(),
        }
    }
}

impl From<GoodsCategoryNode> for GoodsCategoryOptionResponse {
    fn from(node: GoodsCategoryNode) -> Self {
        Self {
            id: node.id,
            name: node.name,
            node_type: node.node_type,
            code: node.code,
            children: node.children.into_iter().map(Self::from).collect(),
        }
    }
}

impl From<GoodsCategoryError> for ApiError {
    fn from(error: GoodsCategoryError) -> Self {
        match error {
            GoodsCategoryError::InvalidParameters(issues) => Self::InvalidFields(issues),
            GoodsCategoryError::Session(error) => Self::from_archive_session(error),
            GoodsCategoryError::Database(error) => Self::internal(error),
            GoodsCategoryError::Forbidden => Self::Forbidden,
            GoodsCategoryError::NotFound => Self::NotFound("货物类目不存在"),
            GoodsCategoryError::ParentNotFound => Self::NotFound("上级类目不存在"),
            GoodsCategoryError::DuplicateName => Self::DuplicateName("类目名称已存在"),
            GoodsCategoryError::UnexpectedNodeType => {
                Self::InvalidReferenceType("上级类目须为分类节点")
            }
            GoodsCategoryError::DisabledNode => Self::ReferenceDisabled("请先启用上级类目"),
            GoodsCategoryError::DepthLimit => Self::StateConflict("类目最多六层"),
            GoodsCategoryError::DeleteEnabled => Self::DisableBeforeDelete("请先停用类目"),
            GoodsCategoryError::HasChildren => Self::DeleteBlockedByReferences("请先删除下级类目"),
        }
    }
}
