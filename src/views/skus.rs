//! 规格型号的 HTTP 参数、响应和业务错误映射。

use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::modules::{
    goods::GoodsStatus,
    skus::{
        CreateSku, SkuError, SkuGoods, SkuProfile, SkuSearch, SkuSpecification, SkuStatus,
        UpdateSku,
    },
};

use super::{
    date_time::format_date_time,
    parameters::{deserialize_optional_filter, deserialize_present_value},
    response::ApiError,
};

pub const CREATE_FIELDS: &[&str] = &[
    "goods_id",
    "expected_brand_id",
    "expected_goods_category_id",
    "name",
    "model",
];
pub const UPDATE_FIELDS: &[&str] = &["name", "model"];
pub const FILTER_FIELDS: &[&str] = &[
    "goods_id",
    "status",
    "keyword",
    "available_for_new_reference",
];

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSkuParams {
    #[schema(value_type = String, format = "uuid")]
    pub goods_id: Uuid,
    /// 选定货物档案时的品牌 ID。
    #[schema(value_type = String, format = "uuid")]
    pub expected_brand_id: Uuid,
    /// 选定货物档案时的货物节点 ID。
    #[schema(value_type = String, format = "uuid")]
    pub expected_goods_category_id: Uuid,
    /// 去除首尾空白后须为 1–50 个字符。
    #[schema(min_length = 1, max_length = 50)]
    pub name: String,
    /// 去除首尾空白后最多 50 个字符。空白按未填写处理。
    #[schema(max_length = 50)]
    pub model: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateSkuParams {
    /// 省略时保留。传入时去除首尾空白后须为 1–50 个字符。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, min_length = 1, max_length = 50)]
    pub name: Option<String>,
    /// 省略时保留，传入 null 或空白时清空。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Option<String>, max_length = 50)]
    #[allow(clippy::option_option)]
    pub model: Option<Option<String>>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSkuStatusParams {
    pub status: SkuStatus,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SkuFilters {
    /// 匹配所属货物档案。可选筛选在省略或传空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    #[param(value_type = Option<String>, format = "uuid")]
    pub goods_id: Option<Uuid>,
    /// 按规格型号自身状态筛选。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub status: Option<SkuStatus>,
    /// 对货物档案名称、规格型号名称、型号和编号做字面子串匹配。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub keyword: Option<String>,
    /// true 查询可选条目，false 查询不可选的在册条目。省略或空白时查询两类条目。
    #[serde(default, deserialize_with = "deserialize_optional_bool_filter")]
    pub available_for_new_reference: Option<bool>,
}

fn deserialize_optional_bool_filter<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<bool>, D::Error> {
    let value: Option<String> = deserialize_optional_filter(deserializer)?;
    value
        .map(|value| value.parse().map_err(serde::de::Error::custom))
        .transpose()
}

#[derive(Serialize, ToSchema)]
pub struct SkuGoodsResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub code: String,
    pub name: String,
    #[schema(value_type = String, format = "uuid")]
    pub brand_id: Uuid,
    #[schema(value_type = String, format = "uuid")]
    pub goods_category_id: Uuid,
    pub status: GoodsStatus,
}

#[derive(Serialize, ToSchema)]
pub struct SkuListItem {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    #[schema(example = "SKU000123")]
    pub code: String,
    pub name: String,
    #[schema(required = true)]
    pub model: Option<String>,
    pub goods: SkuGoodsResponse,
    pub status: SkuStatus,
    /// 货物所关联节点的统计单位。
    #[schema(required = true)]
    pub stat_unit: Option<String>,
    pub available_for_new_reference: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SkuResponse {
    #[serde(flatten)]
    pub sku: SkuListItem,
    /// 创建时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    pub created_at: String,
    /// 更新时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    pub updated_at: String,
}

impl From<CreateSkuParams> for CreateSku {
    fn from(input: CreateSkuParams) -> Self {
        Self {
            goods_id: input.goods_id,
            expected_brand_id: input.expected_brand_id,
            expected_goods_category_id: input.expected_goods_category_id,
            specification: SkuSpecification {
                name: input.name,
                model: input.model,
            },
        }
    }
}

impl From<UpdateSkuParams> for UpdateSku {
    fn from(input: UpdateSkuParams) -> Self {
        Self {
            name: input.name,
            model: input.model,
        }
    }
}

impl From<SkuFilters> for SkuSearch {
    fn from(input: SkuFilters) -> Self {
        Self {
            goods_id: input.goods_id,
            status: input.status,
            keyword: input.keyword,
            available_for_new_reference: input.available_for_new_reference,
        }
    }
}

impl From<SkuGoods> for SkuGoodsResponse {
    fn from(goods: SkuGoods) -> Self {
        Self {
            id: goods.id,
            code: goods.code,
            name: goods.name,
            brand_id: goods.brand_id,
            goods_category_id: goods.goods_category_id,
            status: goods.status,
        }
    }
}

impl From<SkuProfile> for SkuListItem {
    fn from(sku: SkuProfile) -> Self {
        Self {
            id: sku.id,
            code: sku.code,
            name: sku.name,
            model: sku.model,
            goods: sku.goods.into(),
            status: sku.status,
            stat_unit: sku.stat_unit,
            available_for_new_reference: sku.available_for_new_reference,
        }
    }
}

impl From<SkuProfile> for SkuResponse {
    fn from(sku: SkuProfile) -> Self {
        Self {
            created_at: format_date_time(sku.created_at),
            updated_at: format_date_time(sku.updated_at),
            sku: sku.into(),
        }
    }
}

impl From<SkuError> for ApiError {
    fn from(error: SkuError) -> Self {
        match error {
            SkuError::InvalidParameters(issues) => Self::InvalidFields(issues),
            SkuError::Session(error) => Self::from_archive_session(error),
            SkuError::Forbidden => Self::Forbidden,
            SkuError::NotFound => Self::SkuNotFound,
            SkuError::GoodsNotFound => Self::GoodsNotFound,
            SkuError::DuplicateName => Self::DuplicateSkuName,
            SkuError::DeleteEnabled => Self::DeleteEnabledSku,
            SkuError::GoodsDisabled => Self::SkuGoodsDisabled,
            SkuError::GoodsAssignmentChanged => Self::SkuGoodsAssignmentChanged,
            SkuError::Database(error) => Self::internal(error),
        }
    }
}
