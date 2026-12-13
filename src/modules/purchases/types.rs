use crate::shared::validation::no_nul;
use sea_orm::{
    prelude::{Date, Decimal},
    FromQueryResult,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

#[derive(Deserialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
#[schema(example = json!({
    "name": "园区补货", "purchase_date": "2026-12-12",
    "lines": [{"sku_code":"SKU000001", "quantity":3, "unit_price":"30.125"}]
}))]
pub struct Draft {
    #[validate(length(min = 1, max = 100), custom(function = "no_nul"))]
    pub name: String,
    pub purchase_date: Date,
    pub customer_id: Option<Uuid>,
    #[validate(custom(function = "no_nul"))]
    pub note: Option<String>,
    /// 更新必填，首次创建省略。
    pub version: Option<i64>,
    #[validate(length(min = 1, max = 500))]
    pub lines: Vec<DraftLine>,
}

#[derive(Deserialize, Serialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct DraftLine {
    /// 新行省略，已保存行带回原 ID。
    pub id: Option<Uuid>,
    #[validate(length(min = 1, max = 32), custom(function = "no_nul"))]
    pub sku_code: String,
    pub supplier_id: Option<Uuid>,
    #[validate(range(min = 1))]
    pub quantity: Option<i64>,
    /// 人民币正数，最多三位小数，未定价时留空。
    pub unit_price: Option<String>,
}
pub(super) struct PricedLine {
    pub id: Uuid,
    pub price: Option<Decimal>,
    pub amount: Option<Decimal>,
    pub supplier_name: Option<String>,
}

#[derive(Deserialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
#[schema(example = json!({"items":[{"row_key":"row-1","sku_code":"SKU000001"}]}))]
pub struct MatchRequest {
    #[validate(length(min = 1, max = 500))]
    pub items: Vec<MatchItem>,
}

#[derive(Deserialize, Serialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct MatchItem {
    #[validate(length(min = 1, max = 128), custom(function = "no_nul"))]
    pub row_key: String,
    #[validate(length(min = 1, max = 32), custom(function = "no_nul"))]
    pub sku_code: String,
    pub supplier_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct Matches {
    pub items: Vec<MatchedRow>,
}

#[derive(Serialize, ToSchema)]
pub struct MatchedRow {
    pub row_key: String,
    pub sku_code: String,
    pub supplier_count: usize,
    pub default_supplier: Option<Candidate>,
    pub selected_supplier: Option<Candidate>,
}

#[derive(Clone, Serialize, ToSchema, FromQueryResult)]
pub struct Candidate {
    #[serde(skip)]
    pub(super) bound: bool,
    #[serde(skip)]
    pub(super) enabled: bool,
    pub id: Uuid,
    pub name: String,
    pub sku_code: String,
    pub last_purchase_price: Option<String>,
    pub last_purchase_unit: Option<String>,
    pub last_purchase_date: Option<Date>,
    pub last_confirmed_at: Option<String>,
    pub purchase_count: i64,
    pub rating: Option<f64>,
    pub rating_count: i64,
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum CandidateSort {
    Price,
    Rating,
    #[default]
    Recent,
}

#[derive(Serialize, ToSchema, FromQueryResult)]
pub struct HistoricalPrice {
    pub order_id: Uuid,
    pub code: String,
    pub purchase_id: Uuid,
    pub purchase_date: Date,
    pub confirmed_at: String,
    pub quantity: i64,
    pub unit: String,
    pub unit_price: String,
}

#[derive(Serialize, ToSchema, FromQueryResult)]
pub struct PurchaseSummary {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub purchase_date: Date,
    pub owner_id: Uuid,
    pub customer_id: Option<Uuid>,
    pub note: Option<String>,
    pub created_by: Uuid,
    pub created_at: String,
    pub updated_at: String,
    pub confirmed_by: Option<Uuid>,
    pub confirmed_at: Option<String>,
    pub total_amount: Option<String>,
}

#[derive(Serialize, ToSchema, FromQueryResult)]
pub struct Line {
    pub id: Uuid,
    pub position: i32,
    pub sku_code: String,
    pub goods_name: String,
    pub sku_name: String,
    pub model: Option<String>,
    pub goods_category_id: Uuid,
    pub unit: String,
    pub sku_status: String,
    pub goods_status: String,
    pub supplier_id: Option<Uuid>,
    pub supplier_name: Option<String>,
    pub current_supplier_name: Option<String>,
    pub supplier_status: Option<String>,
    pub quantity: Option<i64>,
    pub unit_price: Option<String>,
    #[allow(clippy::struct_field_names)]
    pub line_amount: Option<String>,
    pub order_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema, FromQueryResult)]
pub struct OrderSummary {
    pub id: Uuid,
    pub code: String,
    pub purchase_id: Uuid,
    pub purchase_name: String,
    pub purchase_code: String,
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub amount: String,
    pub created_at: String,
    pub line_count: i64,
    pub score: Option<i16>,
    pub comment: Option<String>,
    pub can_review: bool,
}

#[derive(Serialize, ToSchema)]
pub struct PurchaseDetail {
    #[serde(flatten)]
    pub purchase: PurchaseSummary,
    pub lines: Vec<Line>,
    pub orders: Vec<OrderSummary>,
    pub priced_subtotal: String,
    pub incomplete_line_count: usize,
}

#[derive(Serialize, ToSchema)]
pub struct OrderDetail {
    #[serde(flatten)]
    pub order: OrderSummary,
    pub lines: Vec<Line>,
}

#[derive(Serialize, ToSchema)]
pub struct Group {
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub amount: String,
    pub line_count: usize,
    pub lines: Vec<Line>,
}

#[derive(Serialize, ToSchema)]
pub struct Preview {
    pub purchase_id: Uuid,
    pub version: i64,
    pub groups: Vec<Group>,
    pub total_amount: String,
}

#[derive(Deserialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct ReviewInput {
    /// 对整张采购单的综合评分。
    #[validate(range(min = 1, max = 5))]
    #[schema(minimum = 1, maximum = 5)]
    pub score: i16,
    /// 选填。更新时省略、传 null 或纯空白会清空原评论。
    #[validate(length(max = 500), custom(function = "no_nul"))]
    #[schema(max_length = 500)]
    pub comment: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct ReviewResult {
    pub order_id: Uuid,
    pub score: i16,
    pub comment: Option<String>,
}

#[derive(Serialize, ToSchema, FromQueryResult)]
pub struct SupplierRating {
    pub supplier_id: Uuid,
    /// 按全部已评价采购单等权计算，保留一位小数。暂无评价时为空。
    pub rating: Option<f64>,
    pub rating_count: i64,
    pub five_star_count: i64,
    pub four_star_count: i64,
    pub three_star_count: i64,
    pub two_star_count: i64,
    pub one_star_count: i64,
}

#[derive(Serialize, ToSchema, FromQueryResult)]
pub struct SupplierReview {
    pub order_id: Uuid,
    pub order_code: String,
    pub purchase_id: Uuid,
    pub purchase_code: String,
    pub purchase_name: String,
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub reviewer_id: Uuid,
    pub reviewer_name: String,
    pub score: i16,
    pub comment: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// 原采购单全部商品。按 SKU 筛选时也保留其他行。
    #[sea_orm(skip)]
    pub products: Vec<ReviewProduct>,
}

#[derive(Serialize, ToSchema, FromQueryResult)]
pub struct ReviewProduct {
    #[serde(skip)]
    pub(super) order_id: Uuid,
    pub sku_code: String,
    pub goods_name: String,
    pub sku_name: String,
    pub model: Option<String>,
}

pub struct ReviewSearch {
    pub score: Option<i16>,
    pub only_commented: bool,
    pub sku_code: Option<String>,
}

#[derive(Default)]
pub struct PurchaseSearch {
    pub keyword: Option<String>,
    pub status: Option<String>,
    pub date_from: Option<Date>,
    pub date_to: Option<Date>,
}

#[derive(Default)]
pub struct OrderSearch {
    pub code: Option<String>,
    pub supplier_id: Option<Uuid>,
    pub purchase_id: Option<Uuid>,
    pub sku_code: Option<String>,
}
