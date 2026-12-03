use sea_orm::entity::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

use crate::shared::validation::no_nul;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CustomerType {
    Organization,
    Individual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CustomerStatus {
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct CustomerContact {
    /// 可选。去除首尾空白后，有值时为 2–10 个字符。
    #[validate(length(min = 2, max = 10), custom(function = "no_nul"))]
    pub name: Option<String>,
    /// 可选。去除首尾空白后，有值时为 1–10 个字符。
    #[validate(length(min = 1, max = 10), custom(function = "no_nul"))]
    pub description: Option<String>,
    /// 填写姓名时必填。去除首尾空白后，有值时为 1–15 个字符。
    #[validate(length(min = 1, max = 15), custom(function = "no_nul"))]
    pub contact_info: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Validate)]
pub struct CustomerDetails {
    #[validate(length(min = 2, max = 50), custom(function = "no_nul"))]
    pub name: String,
    pub customer_type: CustomerType,
    #[validate(length(max = 3))]
    pub contacts: Vec<CustomerContact>,
}

pub struct UpdateCustomer {
    pub name: Option<String>,
    pub customer_type: Option<CustomerType>,
    pub contacts: Option<Vec<CustomerContact>>,
}

pub struct CustomerSearch {
    pub keyword: Option<String>,
    pub customer_type: Option<CustomerType>,
    pub status: Option<CustomerStatus>,
}

pub struct CustomerProfile {
    pub id: Uuid,
    pub code: String,
    pub status: CustomerStatus,
    pub details: CustomerDetails,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

pub struct CustomerOption {
    pub id: Uuid,
    pub name: String,
    pub customer_type: CustomerType,
}
