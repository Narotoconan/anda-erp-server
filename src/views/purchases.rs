use super::response::ApiError;
use crate::modules::purchases::PurchaseError;
impl From<PurchaseError> for ApiError {
    fn from(error: PurchaseError) -> Self {
        match error {
            PurchaseError::Session(e) => Self::from_archive_session(e),
            PurchaseError::Database(e) => Self::internal(e),
            PurchaseError::Line(i, issue) => Self::InvalidElement("lines", i, issue),
            PurchaseError::Item(i, issue) => Self::InvalidElement("items", i, issue),
            PurchaseError::Invalid(issue) => Self::InvalidFields(vec![issue]),
            PurchaseError::Incomplete(i, key) => Self::DraftIncomplete(i, key),
            PurchaseError::Forbidden => Self::Forbidden,
            PurchaseError::Missing => Self::PurchaseMissing,
            PurchaseError::OrderMissing => Self::OrderMissing,
            PurchaseError::SkuMissing => Self::SkuNotFound,
            PurchaseError::Unavailable => Self::SkuUnavailable,
            PurchaseError::SupplierDisabled => Self::SupplierDisabled,
            PurchaseError::CustomerDisabled => Self::CustomerDisabled,
            PurchaseError::CustomerMissing => Self::CustomerNotFound,
            PurchaseError::SupplierMissing => Self::SupplierNotFound,
            PurchaseError::Confirmed => Self::PurchaseConfirmed,
            PurchaseError::Stale => Self::PurchaseStale,
        }
    }
}

use super::parameters::deserialize_optional_filter;
use crate::modules::purchases::{CandidateSort, OrderSearch, PurchaseSearch};
use sea_orm::prelude::Date;
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use validator::Validate;

pub const DRAFT_FIELDS: &[&str] = &[
    "name",
    "purchase_date",
    "customer_id",
    "note",
    "version",
    "lines",
    "lines[]",
    "lines[].id",
    "lines[].sku_code",
    "lines[].supplier_id",
    "lines[].quantity",
    "lines[].unit_price",
];

#[derive(Deserialize, ToSchema, IntoParams, Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in=Query)]
pub struct DraftVersion {
    #[validate(range(min = 1))]
    pub version: i64,
}

// URL 中的星级和布尔值先按可选筛选跳过空白，再从字符串解析。
fn parse_review_filter<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    let value: Option<String> = deserialize_optional_filter(deserializer)?;
    value
        .map(|s| s.parse().map_err(serde::de::Error::custom))
        .transpose()
}

#[derive(Deserialize, IntoParams, Validate)]
#[into_params(parameter_in = Query)]
pub struct ReviewFilters {
    /// 只看指定星级。
    #[serde(default, deserialize_with = "parse_review_filter")]
    #[validate(range(min = 1, max = 5))]
    #[param(minimum = 1, maximum = 5)]
    pub score: Option<i16>,
    /// 为 true 时仅返回带文字评论的评价。
    #[serde(default, deserialize_with = "parse_review_filter")]
    pub only_commented: Option<bool>,
    /// 仅匹配包含该规格的订单，仍显示整单商品。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub sku_code: Option<String>,
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct PurchaseFilters {
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub keyword: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub date_from: Option<Date>,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub date_to: Option<Date>,
}
impl From<PurchaseFilters> for PurchaseSearch {
    fn from(f: PurchaseFilters) -> Self {
        Self {
            keyword: f.keyword,
            status: f.status,
            date_from: f.date_from,
            date_to: f.date_to,
        }
    }
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct OrderFilters {
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub code: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub supplier_id: Option<Uuid>,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub purchase_id: Option<Uuid>,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub sku_code: Option<String>,
}
impl From<OrderFilters> for OrderSearch {
    fn from(f: OrderFilters) -> Self {
        Self {
            code: f.code,
            supplier_id: f.supplier_id,
            purchase_id: f.purchase_id,
            sku_code: f.sku_code,
        }
    }
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct CandidateFilters {
    pub sku_code: String,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub sort: Option<CandidateSort>,
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct HistoryFilters {
    pub sku_code: String,
    pub supplier_id: Uuid,
}
