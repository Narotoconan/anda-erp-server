use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BrandStatus {
    Enabled,
    Disabled,
}

pub struct CreateBrand {
    pub name: String,
    pub company_name: Option<String>,
    pub remark: Option<String>,
}

pub struct UpdateBrand {
    pub name: Option<String>,
    /// 外层 `None` 表示保留企业名称，`Some(None)` 表示清空企业名称。
    #[allow(clippy::option_option)]
    pub company_name: Option<Option<String>>,
    /// 外层 `None` 表示保留备注，`Some(None)` 表示清空备注。
    #[allow(clippy::option_option)]
    pub remark: Option<Option<String>>,
}

pub struct BrandSearch {
    pub keyword: Option<String>,
    pub status: Option<BrandStatus>,
}

pub struct BrandProfile {
    pub id: Uuid,
    pub name: String,
    pub company_name: Option<String>,
    pub code: String,
    pub status: BrandStatus,
    pub remark: Option<String>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}
