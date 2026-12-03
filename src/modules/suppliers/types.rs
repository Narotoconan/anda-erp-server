use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

use crate::shared::validation::no_nul;

use super::validation::http_shop_url;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SupplierStatus {
    Enabled,
    Disabled,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SupplierSource {
    RegionalAgent,
    ManufacturerDirect,
    OnlineShop,
    Other,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct SupplierContact {
    #[validate(length(min = 1, max = 10), custom(function = "no_nul"))]
    #[schema(min_length = 1, max_length = 10)]
    pub name: String,
    #[validate(length(min = 1, max = 100), custom(function = "no_nul"))]
    #[schema(min_length = 1, max_length = 100)]
    pub contact_info: String,
}

#[derive(Eq, PartialEq, Validate)]
pub struct SupplierDetails {
    #[validate(length(min = 2, max = 50), custom(function = "no_nul"))]
    pub name: String,
    pub source: SupplierSource,
    #[validate(length(min = 1, max = 10), custom(function = "no_nul"))]
    pub purchase_platform: Option<String>,
    #[validate(
        length(max = 2048),
        custom(function = "no_nul"),
        custom(function = "http_shop_url")
    )]
    pub shop_url: Option<String>,
    #[validate(length(max = 5))]
    pub contacts: Vec<SupplierContact>,
}

pub struct UpdateSupplier {
    pub name: Option<String>,
    pub source: Option<SupplierSource>,
    pub purchase_platform: Option<String>,
    pub shop_url: Option<String>,
    /// 省略时保留原联系人，传入数组时整体替换，空数组清空。
    pub contacts: Option<Vec<SupplierContact>>,
}

pub struct SupplierSearch {
    pub keyword: Option<String>,
    pub status: Option<SupplierStatus>,
    pub source: Option<SupplierSource>,
}

pub struct SupplierProfile {
    pub id: Uuid,
    pub code: String,
    pub status: SupplierStatus,
    pub details: SupplierDetails,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}
