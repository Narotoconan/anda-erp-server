//! 客户管理的 HTTP 参数、响应和业务错误映射。

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::modules::customers::{
    CustomerContact, CustomerDetails, CustomerError, CustomerOption, CustomerProfile,
    CustomerSearch, CustomerStatus, CustomerType, UpdateCustomer,
};

use super::{
    date_time::format_date_time,
    parameters::{deserialize_optional_filter, deserialize_present_value},
    response::ApiError,
};

pub const CUSTOMER_FIELDS: &[&str] = &[
    "name",
    "customer_type",
    "contacts",
    "contacts[]",
    "contacts[].name",
    "contacts[].description",
    "contacts[].contact_info",
];

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCustomerParams {
    /// 去除首尾空白后为 2–50 个字符。
    #[schema(min_length = 2, max_length = 50)]
    pub name: String,
    pub customer_type: CustomerType,
    /// 省略时使用空数组。忽略全空行后最多 3 位联系人。
    #[serde(default)]
    #[schema(required = false)]
    pub contacts: Vec<CustomerContact>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateCustomerParams {
    /// 省略时保留，去除首尾空白后为 2–50 个字符。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = String, required = false, min_length = 2, max_length = 50)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = CustomerType, required = false)]
    pub customer_type: Option<CustomerType>,
    /// 省略时保留，传数组时整体替换，传空数组时清空。忽略全空行后最多保留 3 位。
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[schema(value_type = Vec<CustomerContact>, required = false)]
    pub contacts: Option<Vec<CustomerContact>>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCustomerStatusParams {
    pub status: CustomerStatus,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CustomerFilters {
    /// 对名称或编码做子串匹配。省略或传空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub keyword: Option<String>,
    /// 精确匹配客户类型。省略或传空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub customer_type: Option<CustomerType>,
    /// 精确匹配客户状态。省略或传空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub status: Option<CustomerStatus>,
}

#[derive(Serialize, ToSchema)]
pub struct CustomerListItem {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    pub customer_type: CustomerType,
    #[schema(example = "CU0001")]
    pub code: String,
    pub status: CustomerStatus,
    #[schema(max_items = 3)]
    pub contacts: Vec<CustomerContact>,
}

#[derive(Serialize, ToSchema)]
pub struct CustomerResponse {
    #[serde(flatten)]
    pub customer: CustomerListItem,
    /// 创建时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-12-02 08:00:00")]
    pub created_at: String,
    /// 更新时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-12-02 08:00:00")]
    pub updated_at: String,
}

#[derive(Serialize, ToSchema)]
pub struct CustomerOptionResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    pub customer_type: CustomerType,
}

impl From<CreateCustomerParams> for CustomerDetails {
    fn from(input: CreateCustomerParams) -> Self {
        Self {
            name: input.name,
            customer_type: input.customer_type,
            contacts: input.contacts,
        }
    }
}

impl From<UpdateCustomerParams> for UpdateCustomer {
    fn from(input: UpdateCustomerParams) -> Self {
        Self {
            name: input.name,
            customer_type: input.customer_type,
            contacts: input.contacts,
        }
    }
}

impl From<CustomerFilters> for CustomerSearch {
    fn from(input: CustomerFilters) -> Self {
        Self {
            keyword: input.keyword,
            customer_type: input.customer_type,
            status: input.status,
        }
    }
}

impl From<CustomerProfile> for CustomerListItem {
    fn from(customer: CustomerProfile) -> Self {
        Self {
            id: customer.id,
            name: customer.details.name,
            customer_type: customer.details.customer_type,
            code: customer.code,
            status: customer.status,
            contacts: customer.details.contacts,
        }
    }
}

impl From<CustomerProfile> for CustomerResponse {
    fn from(customer: CustomerProfile) -> Self {
        Self {
            created_at: format_date_time(customer.created_at),
            updated_at: format_date_time(customer.updated_at),
            customer: customer.into(),
        }
    }
}

impl From<CustomerOption> for CustomerOptionResponse {
    fn from(option: CustomerOption) -> Self {
        Self {
            id: option.id,
            name: option.name,
            customer_type: option.customer_type,
        }
    }
}

impl From<CustomerError> for ApiError {
    fn from(error: CustomerError) -> Self {
        match error {
            CustomerError::InvalidParameters(issues) => Self::InvalidFields(issues),
            CustomerError::Session(error) => Self::from_archive_session(error),
            CustomerError::Database(error) => Self::internal(error),
            CustomerError::Forbidden => Self::Forbidden,
            CustomerError::NotFound => Self::NotFound("客户不存在"),
            CustomerError::DuplicateName => Self::DuplicateName("单位客户名称已存在"),
            CustomerError::DeleteEnabled => Self::DisableBeforeDelete("请先停用客户"),
        }
    }
}
