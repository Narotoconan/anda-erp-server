//! 供应商管理的 HTTP 参数、响应和业务错误映射。

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::modules::suppliers::{
    SupplierContact, SupplierDetails, SupplierError, SupplierProfile, SupplierSearch,
    SupplierSource, SupplierStatus, UpdateSupplier,
};

use super::{
    date_time::format_date_time,
    parameters::{deserialize_optional_filter, deserialize_present_value},
    response::ApiError,
};

pub const SUPPLIER_FIELDS: &[&str] = &[
    "name",
    "source",
    "purchase_platform",
    "shop_url",
    "contacts",
    "contacts[]",
    "contacts[].name",
    "contacts[].contact_info",
];

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSupplierParams {
    /// 去掉首尾空白后为 2–50 个字符。
    #[schema(min_length = 2, max_length = 50)]
    pub name: String,
    pub source: SupplierSource,
    /// 仅线上店铺填写且必填，去掉首尾空白后为 1–10 个字符。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, min_length = 1, max_length = 10, example = "1688")]
    pub purchase_platform: Option<String>,
    /// 仅线上店铺填写且必填，须为完整的 HTTP 或 HTTPS 链接。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, format = "uri", max_length = 2048)]
    pub shop_url: Option<String>,
    /// 省略时使用空数组，最多包含 5 位联系人。
    #[serde(default)]
    #[schema(required = false, max_items = 5)]
    pub contacts: Vec<SupplierContact>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateSupplierParams {
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, min_length = 2, max_length = 50)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = SupplierSource, required = false)]
    pub source: Option<SupplierSource>,
    /// 切换到线上店铺时须与店铺链接一起提供。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, min_length = 1, max_length = 10)]
    pub purchase_platform: Option<String>,
    /// 切换到其他来源时，系统清空采购平台和店铺链接。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, format = "uri", max_length = 2048)]
    pub shop_url: Option<String>,
    /// 省略时保留，传入数组时整组替换，空数组表示清空。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Vec<SupplierContact>, required = false, max_items = 5)]
    pub contacts: Option<Vec<SupplierContact>>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSupplierStatusParams {
    pub status: SupplierStatus,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SupplierFilters {
    /// 对名称、编号、联系人姓名和联系方式做子串匹配。省略或传空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub keyword: Option<String>,
    /// 精确匹配状态。省略或传空白时返回满足其他条件的所有未删除供应商。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub status: Option<SupplierStatus>,
    /// 精确匹配主要来源。省略或传空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub source: Option<SupplierSource>,
}

#[derive(Serialize, ToSchema)]
pub struct SupplierResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    #[schema(example = "S00001")]
    pub code: String,
    pub status: SupplierStatus,
    pub source: SupplierSource,
    /// 非线上来源返回 null。
    pub purchase_platform: Option<String>,
    /// 非线上来源返回 null。
    #[schema(format = "uri")]
    pub shop_url: Option<String>,
    #[schema(max_items = 5)]
    pub contacts: Vec<SupplierContact>,
    /// 新增时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-11-28 08:00:00")]
    pub created_at: String,
    /// 更新时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-11-28 08:00:00")]
    pub updated_at: String,
}

impl From<CreateSupplierParams> for SupplierDetails {
    fn from(input: CreateSupplierParams) -> Self {
        Self {
            name: input.name,
            source: input.source,
            purchase_platform: input.purchase_platform,
            shop_url: input.shop_url,
            contacts: input.contacts,
        }
    }
}

impl From<UpdateSupplierParams> for UpdateSupplier {
    fn from(input: UpdateSupplierParams) -> Self {
        Self {
            name: input.name,
            source: input.source,
            purchase_platform: input.purchase_platform,
            shop_url: input.shop_url,
            contacts: input.contacts,
        }
    }
}

impl From<SupplierFilters> for SupplierSearch {
    fn from(input: SupplierFilters) -> Self {
        Self {
            keyword: input.keyword,
            status: input.status,
            source: input.source,
        }
    }
}

impl From<SupplierProfile> for SupplierResponse {
    fn from(supplier: SupplierProfile) -> Self {
        Self {
            id: supplier.id,
            name: supplier.details.name,
            code: supplier.code,
            status: supplier.status,
            source: supplier.details.source,
            purchase_platform: supplier.details.purchase_platform,
            shop_url: supplier.details.shop_url,
            contacts: supplier.details.contacts,
            created_at: format_date_time(supplier.created_at),
            updated_at: format_date_time(supplier.updated_at),
        }
    }
}

impl From<SupplierError> for ApiError {
    fn from(error: SupplierError) -> Self {
        match error {
            SupplierError::InvalidParameters(issues) => Self::InvalidFields(issues),
            SupplierError::Session(error) => Self::from_archive_session(error),
            SupplierError::Database(error) => Self::internal(error),
            SupplierError::Forbidden => Self::Forbidden,
            SupplierError::Disabled => Self::ReferenceDisabled("供应商已失效，请重新选择"),
            SupplierError::SkuMissing => Self::NotFound("规格型号不存在"),
            SupplierError::SkuDisabled => Self::ReferenceUnavailable("规格型号不可选"),
            SupplierError::NotFound => Self::NotFound("供应商不存在"),
            SupplierError::DuplicateName => Self::DuplicateName("供应商名称已存在"),
            SupplierError::DeleteEnabled => Self::DisableBeforeDelete("请先停用供应商"),
        }
    }
}
