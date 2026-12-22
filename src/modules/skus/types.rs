use sea_orm::entity::prelude::{DateTimeWithTimeZone, Decimal};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::modules::{goods::GoodsStatus, inventory::StockStatus};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkuStatus {
    Enabled,
    Disabled,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SkuSpecification {
    /// 去除首尾空白后须为 1–50 个字符。
    #[schema(min_length = 1, max_length = 50)]
    pub name: String,
    /// 去除首尾空白后最多 50 个字符，空白按未填写处理。
    #[schema(max_length = 50)]
    pub model: Option<String>,
}

pub struct CreateSku {
    pub goods_id: Uuid,
    pub expected_brand_id: Uuid,
    pub expected_goods_category_id: Uuid,
    pub specification: SkuSpecification,
    pub stock_baseline: Option<i64>,
    pub retail_price: Option<String>,
    pub sale_price: Option<String>,
}

pub struct UpdateSku {
    pub name: Option<String>,
    /// 外层为空表示保留，内层为空表示清空。
    #[allow(clippy::option_option)]
    pub model: Option<Option<String>>,
    pub stock_baseline: Option<i64>,
    /// 外层为空表示保留，内层为空表示清空。
    #[allow(clippy::option_option)]
    pub retail_price: Option<Option<String>>,
    /// 外层为空表示保留，内层为空表示清空。
    #[allow(clippy::option_option)]
    pub sale_price: Option<Option<String>>,
}

pub(super) struct NormalizedUpdateSku {
    pub name: Option<String>,
    #[allow(clippy::option_option)]
    pub model: Option<Option<String>>,
    pub stock_baseline: Option<i64>,
    #[allow(clippy::option_option)]
    pub retail_price: Option<Option<Decimal>>,
    #[allow(clippy::option_option)]
    pub sale_price: Option<Option<Decimal>>,
}

pub struct SkuSearch {
    pub goods_id: Option<Uuid>,
    pub status: Option<SkuStatus>,
    pub keyword: Option<String>,
    pub available_for_new_reference: Option<bool>,
}

pub struct SkuGoods {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub brand_id: Uuid,
    pub goods_category_id: Uuid,
    pub status: GoodsStatus,
    pub track_production_month: bool,
}

pub struct SkuProfile {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub model: Option<String>,
    pub goods: SkuGoods,
    pub status: SkuStatus,
    pub stat_unit: Option<String>,
    pub stock_baseline: i64,
    pub retail_price: Option<Decimal>,
    pub sale_price: Option<Decimal>,
    pub total_stock: i64,
    pub stock_status: StockStatus,
    pub available_for_new_reference: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

/// 供库存过账在持锁事务内读取的商品快照与生产年月管理开关。
pub(in crate::modules) struct SkuInventorySnapshot {
    pub sku_name: String,
    pub model: Option<String>,
    pub goods_name: String,
    pub goods_category_id: Uuid,
    pub stat_unit: Option<String>,
    pub track_production_month: bool,
}
