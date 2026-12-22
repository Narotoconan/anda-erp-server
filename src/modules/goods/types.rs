use sea_orm::entity::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::modules::inventory::{SkuStockSummary, StockStatus};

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
    pub track_production_month: Option<bool>,
}

pub struct UpdateGoods {
    pub brand_id: Option<Uuid>,
    pub goods_category_id: Option<Uuid>,
    /// 外层为空表示保留，内层为空表示清空。
    #[allow(clippy::option_option)]
    pub remark: Option<Option<String>>,
    pub track_production_month: Option<bool>,
}

pub struct GoodsSearch {
    pub brand_ids: Vec<Uuid>,
    pub goods_category_ids: Vec<Uuid>,
    pub status: Option<GoodsStatus>,
    pub keyword: Option<String>,
    pub stock_status: Option<StockStatus>,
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
    pub track_production_month: bool,
    pub remark: Option<String>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

pub struct GoodsSearchEntry {
    pub profile: GoodsProfile,
    pub total_stock: i64,
    pub skus: Vec<SkuStockSummary>,
}

#[derive(sea_orm::FromQueryResult)]
pub struct GoodsOption {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}
