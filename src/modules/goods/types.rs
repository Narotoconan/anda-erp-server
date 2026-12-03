use sea_orm::entity::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoodsStatus {
    Enabled,
    Disabled,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceStatus {
    Enabled,
    Disabled,
    Deleted,
}

pub struct CreateGoods {
    pub brand_id: Uuid,
    pub goods_category_id: Uuid,
    pub remark: Option<String>,
}

pub struct UpdateGoods {
    pub brand_id: Option<Uuid>,
    pub goods_category_id: Option<Uuid>,
    /// 外层为空表示保留，内层为空表示清空。
    #[allow(clippy::option_option)]
    pub remark: Option<Option<String>>,
}

pub struct GoodsSearch {
    pub brand_ids: Vec<Uuid>,
    pub goods_category_ids: Vec<Uuid>,
    pub status: Option<GoodsStatus>,
    pub keyword: Option<String>,
}

pub struct GoodsReference {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub status: ReferenceStatus,
}

pub struct GoodsProfile {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub brand: GoodsReference,
    pub goods_category: GoodsReference,
    pub stat_unit: Option<String>,
    pub status: GoodsStatus,
    pub remark: Option<String>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(sea_orm::FromQueryResult)]
pub struct GoodsOption {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}
