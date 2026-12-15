//! 品牌管理的 HTTP 参数、响应和业务错误映射。

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::modules::brands::{
    BrandError, BrandProfile, BrandSearch, BrandStatus, CreateBrand, UpdateBrand,
};

use super::{
    date_time::format_date_time,
    parameters::{deserialize_optional_filter, deserialize_present_value},
    response::ApiError,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBrandParams {
    /// 去掉首尾空白后需为 2–50 个字符。
    #[schema(min_length = 2, max_length = 50)]
    pub name: String,
    /// 品牌企业名称，去掉首尾空白后最多 100 个字符，空白按未填写处理。
    #[schema(max_length = 100)]
    pub company_name: Option<String>,
    /// 去掉首尾空白后最多 255 个字符，空白按无备注处理。
    #[schema(max_length = 255)]
    pub remark: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateBrandParams {
    /// 省略时保留，传入时须为去掉首尾空白后长度为 2–50 的字符串。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, min_length = 2, max_length = 50)]
    pub name: Option<String>,
    /// 品牌企业名称，省略时保留，传入 null 或空白时清空。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Option<String>, max_length = 100)]
    #[allow(clippy::option_option)]
    pub company_name: Option<Option<String>>,
    /// 省略时保留，传入 null 或空白时清空。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Option<String>, max_length = 255)]
    #[allow(clippy::option_option)]
    pub remark: Option<Option<String>>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetBrandStatusParams {
    pub status: BrandStatus,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BrandFilters {
    /// 对品牌名称、品牌企业名称、编号或备注做子串匹配。省略、空字符串或纯空白时跳过筛选。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub keyword: Option<String>,
    /// 精确匹配状态。省略、空字符串或纯空白时返回所有未删除品牌。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub status: Option<BrandStatus>,
}

#[derive(Serialize, ToSchema)]
pub struct BrandResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    /// 品牌企业名称，未填写时返回 null。
    pub company_name: Option<String>,
    #[schema(example = "B00001")]
    pub code: String,
    pub status: BrandStatus,
    pub remark: Option<String>,
    /// 新增时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-11-26 03:15:00")]
    pub created_at: String,
    /// 更新时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-11-26 03:15:00")]
    pub updated_at: String,
}

impl From<CreateBrandParams> for CreateBrand {
    fn from(input: CreateBrandParams) -> Self {
        Self {
            name: input.name,
            company_name: input.company_name,
            remark: input.remark,
        }
    }
}

impl From<UpdateBrandParams> for UpdateBrand {
    fn from(input: UpdateBrandParams) -> Self {
        Self {
            name: input.name,
            company_name: input.company_name,
            remark: input.remark,
        }
    }
}

impl From<BrandFilters> for BrandSearch {
    fn from(input: BrandFilters) -> Self {
        Self {
            keyword: input.keyword,
            status: input.status,
        }
    }
}

impl From<BrandProfile> for BrandResponse {
    fn from(brand: BrandProfile) -> Self {
        Self {
            id: brand.id,
            name: brand.name,
            company_name: brand.company_name,
            code: brand.code,
            status: brand.status,
            remark: brand.remark,
            created_at: format_date_time(brand.created_at),
            updated_at: format_date_time(brand.updated_at),
        }
    }
}

impl From<BrandError> for ApiError {
    fn from(error: BrandError) -> Self {
        match error {
            BrandError::InvalidParameters(issues) => Self::InvalidFields(issues),
            BrandError::Session(error) => Self::from_archive_session(error),
            BrandError::Database(error) => Self::internal(error),
            BrandError::Forbidden => Self::Forbidden,
            BrandError::NotFound => Self::NotFound("品牌不存在"),
            BrandError::DuplicateName => Self::DuplicateName("品牌名称已存在"),
            BrandError::DuplicateCompanyName => Self::DuplicateName("品牌企业名称已存在"),
            BrandError::DeleteEnabled => Self::DisableBeforeDelete("请先停用品牌"),
        }
    }
}
