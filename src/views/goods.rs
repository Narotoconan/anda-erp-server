//! 货物管理的请求、响应及错误映射。

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::modules::{
    brands::reference::BrandReferenceError,
    goods::{
        CreateGoods, GoodsError, GoodsOption, GoodsProfile, GoodsReference, GoodsSearch,
        GoodsStatus, ReferenceStatus, UpdateGoods,
    },
    goods_categories::GoodsCategoryError,
};

use super::{
    date_time::format_date_time,
    parameters::{deserialize_optional_filter, deserialize_present_value},
    response::ApiError,
};

pub const GOODS_FIELDS: &[&str] = &["brand_id", "goods_category_id", "remark"];
pub const SEARCH_FIELDS: &[&str] = &[
    "brand_ids",
    "brand_ids[]",
    "goods_category_ids",
    "goods_category_ids[]",
    "status",
    "keyword",
];

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateGoodsParams {
    #[schema(value_type = String, format = "uuid")]
    pub brand_id: Uuid,
    #[schema(value_type = String, format = "uuid")]
    pub goods_category_id: Uuid,
    /// 去除首尾空白后最多 255 个字符。空白按无备注处理。
    #[schema(max_length = 255)]
    pub remark: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateGoodsParams {
    /// 省略时保留原品牌。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, format = "uuid", required = false)]
    pub brand_id: Option<Uuid>,
    /// 省略时保留原货物节点。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, format = "uuid", required = false)]
    pub goods_category_id: Option<Uuid>,
    /// 省略时保留，传 null 或空白时清空。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Option<String>, max_length = 255)]
    #[allow(clippy::option_option)]
    pub remark: Option<Option<String>>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetGoodsStatusParams {
    pub status: GoodsStatus,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchGoodsParams {
    /// 匹配任一品牌 ID。省略、null 或空数组时跳过。
    #[schema(value_type = Option<Vec<String>>, format = "uuid")]
    pub brand_ids: Option<Vec<Uuid>>,
    /// 匹配任一货物节点 ID。省略、null 或空数组时跳过。
    #[schema(value_type = Option<Vec<String>>, format = "uuid")]
    pub goods_category_ids: Option<Vec<Uuid>>,
    /// 货物自身状态。省略、null 或空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub status: Option<GoodsStatus>,
    /// 对品牌名、类目名做字面子串匹配。省略、null 或空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub keyword: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct GoodsReferenceResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub status: ReferenceStatus,
}

#[derive(Serialize, ToSchema)]
pub struct GoodsListItem {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    #[schema(example = "G00001")]
    pub code: String,
    pub name: String,
    pub brand: GoodsReferenceResponse,
    pub goods_category: GoodsReferenceResponse,
    #[schema(required = true)]
    pub stat_unit: Option<String>,
    pub status: GoodsStatus,
}

#[derive(Serialize, ToSchema)]
pub struct GoodsResponse {
    #[serde(flatten)]
    pub goods: GoodsListItem,
    #[schema(required = true)]
    pub remark: Option<String>,
    /// 创建时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    pub created_at: String,
    /// 更新时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    pub updated_at: String,
}

#[derive(Serialize, ToSchema)]
pub struct GoodsOptionResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

impl From<CreateGoodsParams> for CreateGoods {
    fn from(input: CreateGoodsParams) -> Self {
        Self {
            brand_id: input.brand_id,
            goods_category_id: input.goods_category_id,
            remark: input.remark,
        }
    }
}

impl From<UpdateGoodsParams> for UpdateGoods {
    fn from(input: UpdateGoodsParams) -> Self {
        Self {
            brand_id: input.brand_id,
            goods_category_id: input.goods_category_id,
            remark: input.remark,
        }
    }
}

impl From<SearchGoodsParams> for GoodsSearch {
    fn from(input: SearchGoodsParams) -> Self {
        Self {
            brand_ids: input.brand_ids.unwrap_or_default(),
            goods_category_ids: input.goods_category_ids.unwrap_or_default(),
            status: input.status,
            keyword: input.keyword,
        }
    }
}

impl From<GoodsReference> for GoodsReferenceResponse {
    fn from(reference: GoodsReference) -> Self {
        Self {
            id: reference.id,
            code: reference.code,
            name: reference.name,
            status: reference.status,
        }
    }
}

impl From<GoodsProfile> for GoodsListItem {
    fn from(goods: GoodsProfile) -> Self {
        Self {
            id: goods.id,
            code: goods.code,
            name: goods.name,
            brand: goods.brand.into(),
            goods_category: goods.goods_category.into(),
            stat_unit: goods.stat_unit,
            status: goods.status,
        }
    }
}

impl From<GoodsProfile> for GoodsResponse {
    fn from(mut goods: GoodsProfile) -> Self {
        Self {
            remark: goods.remark.take(),
            created_at: format_date_time(goods.created_at),
            updated_at: format_date_time(goods.updated_at),
            goods: goods.into(),
        }
    }
}

impl From<GoodsOption> for GoodsOptionResponse {
    fn from(option: GoodsOption) -> Self {
        Self {
            id: option.id,
            code: option.code,
            name: option.name,
        }
    }
}

impl From<GoodsError> for ApiError {
    fn from(error: GoodsError) -> Self {
        match error {
            GoodsError::InvalidParameters(issues) => Self::InvalidFields(issues),
            GoodsError::Session(error) => Self::from_archive_session(error),
            GoodsError::Forbidden => Self::Forbidden,
            GoodsError::NotFound => Self::NotFound("货物不存在"),
            GoodsError::DuplicateCombination => Self::DuplicateCombination("货物组合已存在"),
            GoodsError::DeleteEnabled => Self::DisableBeforeDelete("请先停用货物"),
            GoodsError::HasSkuHistory => {
                Self::StateConflict("货物已有规格型号记录，品牌和货物节点不可更换")
            }
            GoodsError::HasLiveSkus => {
                Self::DeleteBlockedByReferences("请先删除货物档案下的全部规格型号")
            }
            GoodsError::Brand(BrandReferenceError::NotFound) => Self::NotFound("品牌不存在"),
            GoodsError::Brand(BrandReferenceError::Disabled) => {
                Self::ReferenceDisabled("品牌已停用")
            }
            GoodsError::Category(GoodsCategoryError::NotFound) => Self::NotFound("货物类目不存在"),
            GoodsError::Category(GoodsCategoryError::DisabledNode) => {
                Self::ReferenceDisabled("货物节点已停用")
            }
            GoodsError::Category(GoodsCategoryError::UnexpectedNodeType) => {
                Self::InvalidReferenceType("请选择货物节点")
            }
            error @ GoodsError::DefaultSku(_) => Self::internal(error),
            GoodsError::Database(error) => Self::internal(error),
            GoodsError::Brand(error) => Self::internal(error),
            GoodsError::Category(error) => Self::internal(error),
        }
    }
}
