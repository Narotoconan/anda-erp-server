use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::modules::skus::SkuSpecification;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoodsCategoryNodeType {
    Category,
    Goods,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoodsCategoryStatus {
    Enabled,
    Disabled,
}

pub struct CreateGoodsCategory {
    pub name: String,
    pub node_type: GoodsCategoryNodeType,
    pub parent_id: Option<Uuid>,
    pub sort_order: Option<i32>,
    pub stat_unit: Option<String>,
    pub default_skus: Vec<SkuSpecification>,
    pub default_track_production_month: bool,
}

pub struct UpdateGoodsCategory {
    pub name: Option<String>,
    /// 外层空值表示保留，内层空值表示清空。
    #[allow(clippy::option_option)]
    pub sort_order: Option<Option<i32>>,
    #[allow(clippy::option_option)]
    pub stat_unit: Option<Option<String>>,
    pub default_skus: Option<Vec<SkuSpecification>>,
    pub default_track_production_month: Option<bool>,
}

pub struct GoodsCategorySearch {
    pub keyword: Option<String>,
    pub node_type: Option<GoodsCategoryNodeType>,
}

pub struct GoodsCategoryProfile {
    pub id: Uuid,
    pub name: String,
    pub node_type: GoodsCategoryNodeType,
    pub status: GoodsCategoryStatus,
    pub code: String,
    pub parent_id: Option<Uuid>,
    pub sort_order: Option<i32>,
    pub stat_unit: Option<String>,
    pub default_skus: Vec<SkuSpecification>,
    pub default_track_production_month: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
    pub deleted_at: Option<DateTimeWithTimeZone>,
}

pub struct GoodsCategoryNode {
    pub id: Uuid,
    pub name: String,
    pub node_type: GoodsCategoryNodeType,
    pub status: GoodsCategoryStatus,
    pub code: String,
    pub(super) parent_id: Option<Uuid>,
    pub children: Vec<Self>,
}
