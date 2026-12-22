//! 库存模块的 HTTP 参数、响应结构体与错误映射。

use sea_orm::prelude::Date;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::modules::{
    goods::GoodsStatus,
    inventory::{
        GoodsInventory, GoodsInventorySku, GoodsInventoryYear, InventoryError,
        InventoryMovementLineInput, InventoryMovementRecord, InventoryMovementSearch,
        ManualMovementType, MovementType, PostMovements, SkuInventory, SkuInventoryMonth,
        StockStatus,
    },
    money::format_money,
    skus::SkuStatus,
};

use super::{
    date_time::format_date_time,
    parameters::{deserialize_optional_filter, parse_optional_filter},
    response::ApiError,
};

pub const MOVEMENT_CREATE_FIELDS: &[&str] = &[
    "movement_type",
    "business_date",
    "note",
    "lines",
    "lines[]",
    "lines[].sku_code",
    "lines[].production_month",
    "lines[].quantity",
    "lines[].note",
];

pub const MOVEMENT_FILTER_FIELDS: &[&str] = &[
    "sku_code",
    "production_month",
    "movement_type",
    "code",
    "date_from",
    "date_to",
];

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct GoodsInventoryFilters {
    /// 按指定年份筛选 `years` 明细；省略或空白时返回全部有库存年份。汇总指标始终保留全量统计。
    #[serde(default, deserialize_with = "parse_optional_filter")]
    #[param(minimum = 2000, maximum = 2100, example = 2026)]
    pub year: Option<i32>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct InventoryMovementFilters {
    /// 按规格型号编号精确筛选。省略或空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub sku_code: Option<String>,
    /// 按生产年月（`YYYY-MM`）精确筛选。省略或空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub production_month: Option<String>,
    /// 按变动类型筛选。省略或空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub movement_type: Option<MovementType>,
    /// 按流水编号字面子串筛选。省略或空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub code: Option<String>,
    /// 业务日期起始（含，格式 `YYYY-MM-DD`）。省略或空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    #[param(value_type = Option<String>, format = "date")]
    pub date_from: Option<Date>,
    /// 业务日期截止（含，格式 `YYYY-MM-DD`）。省略或空白时跳过。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    #[param(value_type = Option<String>, format = "date")]
    pub date_to: Option<Date>,
}

impl From<InventoryMovementFilters> for InventoryMovementSearch {
    fn from(filters: InventoryMovementFilters) -> Self {
        Self {
            sku_code: filters.sku_code,
            production_month: filters.production_month,
            movement_type: filters.movement_type,
            code: filters.code,
            date_from: filters.date_from,
            date_to: filters.date_to,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInventoryMovementLineParams {
    /// 规格型号固定编号。
    #[schema(example = "SKU000001")]
    pub sku_code: String,
    /// 生产年月（`YYYY-MM`）。货物启用生产年月管理时必填，未启用时须省略或传 null。
    #[schema(example = "2026-10")]
    pub production_month: Option<String>,
    /// 本次变动数量，正整数。
    #[schema(minimum = 1, example = 50)]
    pub quantity: i64,
    /// 单行备注，最多 500 个字符；省略时沿用单据备注。
    #[schema(max_length = 500)]
    pub note: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInventoryMovementsParams {
    /// 手工变动类型：`opening` 期初录入、`adjustment_gain` 盘盈调增、`adjustment_loss` 盘亏调减。
    pub movement_type: ManualMovementType,
    /// 业务发生日期，格式 `YYYY-MM-DD`。
    #[schema(value_type = String, format = "date", example = "2026-12-22")]
    pub business_date: Date,
    /// 整批备注，最多 500 个字符。
    #[schema(max_length = 500)]
    pub note: Option<String>,
    /// 1–500 条变动明细，同一批次内不允许重复 `(sku_code, production_month)`。
    pub lines: Vec<CreateInventoryMovementLineParams>,
}

impl From<CreateInventoryMovementsParams> for PostMovements {
    fn from(params: CreateInventoryMovementsParams) -> Self {
        Self {
            movement_type: params.movement_type.into(),
            business_date: params.business_date,
            note: params.note,
            source: None,
            lines: params
                .lines
                .into_iter()
                .map(|line| InventoryMovementLineInput {
                    sku_code: line.sku_code,
                    production_month: line.production_month,
                    quantity: line.quantity,
                    source_line_id: None,
                    note: line.note,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct GoodsInventorySkuResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    #[schema(example = "SKU000001")]
    pub code: String,
    pub name: String,
    #[schema(required = true)]
    pub model: Option<String>,
    pub status: SkuStatus,
    /// 计算库存状态的基准库存。
    pub stock_baseline: i64,
    /// 对外参考零售价，保留三位小数；未定价时为 null。
    #[schema(required = true, example = "45.000")]
    pub retail_price: Option<String>,
    /// 内部销售底价，保留三位小数；未定价时为 null。
    #[schema(required = true, example = "32.500")]
    pub sale_price: Option<String>,
    /// 该规格型号全量总库存（不受 `year` 筛选影响）。
    pub total_stock: i64,
    pub stock_status: StockStatus,
    /// 近三个自然月（含当前月）库存总量；未启用生产年月管理时为 null。
    #[schema(required = true)]
    pub recent_3m_stock: Option<i64>,
    /// 严格超过 12 个自然月的库存总量；未启用生产年月管理时为 null。
    #[schema(required = true)]
    pub over_1y_stock: Option<i64>,
    /// 当前仍有库存的全部生产年份（降序）；未启用生产年月管理时为空数组。
    pub available_years: Vec<i32>,
    /// 按年份降序分组的年月库存明细；未启用生产年月管理时为空数组。
    pub years: Vec<GoodsInventoryYear>,
}

#[derive(Serialize, ToSchema)]
pub struct GoodsInventoryResponse {
    #[schema(value_type = String, format = "uuid")]
    pub goods_id: Uuid,
    #[schema(example = "G00001")]
    pub goods_code: String,
    pub goods_name: String,
    #[schema(required = true)]
    pub stat_unit: Option<String>,
    /// 该货物是否启用生产年月库存管理。
    pub track_production_month: bool,
    /// 该货物名下全部在册规格型号的总库存。
    pub total_stock: i64,
    pub skus: Vec<GoodsInventorySkuResponse>,
}

#[derive(Serialize, ToSchema)]
pub struct SkuInventoryResponse {
    #[schema(value_type = String, format = "uuid")]
    pub sku_id: Uuid,
    #[schema(example = "SKU000001")]
    pub sku_code: String,
    pub sku_name: String,
    #[schema(required = true)]
    pub model: Option<String>,
    pub sku_status: SkuStatus,
    #[schema(value_type = String, format = "uuid")]
    pub goods_id: Uuid,
    #[schema(example = "G00001")]
    pub goods_code: String,
    pub goods_name: String,
    pub goods_status: GoodsStatus,
    #[schema(required = true)]
    pub stat_unit: Option<String>,
    /// 所属货物是否启用生产年月库存管理。
    pub track_production_month: bool,
    pub stock_baseline: i64,
    /// 对外参考零售价，保留三位小数；未定价时为 null。
    #[schema(required = true, example = "45.000")]
    pub retail_price: Option<String>,
    /// 内部销售底价，保留三位小数；未定价时为 null。
    #[schema(required = true, example = "32.500")]
    pub sale_price: Option<String>,
    /// 当前剩余总库存。
    pub total_stock: i64,
    pub stock_status: StockStatus,
    /// 仍有库存的生产年月列表（按生产年月升序，供出货下拉使用）；未启用生产年月管理时为空数组。
    pub months: Vec<SkuInventoryMonth>,
}

#[derive(Serialize, ToSchema)]
pub struct InventoryMovementItem {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    #[schema(example = "IM00000001")]
    pub code: String,
    pub movement_type: MovementType,
    #[schema(example = "SKU000001")]
    pub sku_code: String,
    #[schema(required = true, example = "2026-10")]
    pub production_month: Option<String>,
    /// 变动数量（增加为正，减少为负）。
    pub delta_quantity: i64,
    pub balance_before: i64,
    pub balance_after: i64,
    pub goods_name: String,
    #[schema(value_type = String, format = "uuid")]
    pub goods_category_id: Uuid,
    pub sku_name: String,
    #[schema(required = true)]
    pub model: Option<String>,
    /// 过账时记录的统计单位快照。
    #[schema(required = true)]
    pub unit_snapshot: Option<String>,
    /// 按原类目 ID 读取的当前统计单位。
    #[schema(required = true)]
    pub stat_unit: Option<String>,
    #[schema(required = true)]
    pub source_type: Option<String>,
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub source_id: Option<Uuid>,
    #[schema(required = true)]
    pub source_code: Option<String>,
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    pub source_line_id: Option<Uuid>,
    #[schema(value_type = String, format = "uuid")]
    pub operator_id: Uuid,
    #[schema(required = true)]
    pub operator_name: Option<String>,
    /// 业务日期，格式 `YYYY-MM-DD`。
    #[schema(example = "2026-12-22")]
    pub business_date: String,
    /// 过账时间，格式 `YYYY-MM-DD HH:mm:ss`（UTC）。
    #[schema(example = "2026-12-22 15:00:00")]
    pub occurred_at: String,
    #[schema(required = true)]
    pub note: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct InventoryMovementsCreatedResponse {
    pub items: Vec<InventoryMovementItem>,
}

impl From<GoodsInventorySku> for GoodsInventorySkuResponse {
    fn from(sku: GoodsInventorySku) -> Self {
        Self {
            id: sku.id,
            code: sku.code,
            name: sku.name,
            model: sku.model,
            status: sku.status,
            stock_baseline: sku.stock_baseline,
            retail_price: sku.retail_price.map(format_money),
            sale_price: sku.sale_price.map(format_money),
            total_stock: sku.total_stock,
            stock_status: sku.stock_status,
            recent_3m_stock: sku.recent_3m_stock,
            over_1y_stock: sku.over_1y_stock,
            available_years: sku.available_years,
            years: sku.years,
        }
    }
}

impl From<GoodsInventory> for GoodsInventoryResponse {
    fn from(data: GoodsInventory) -> Self {
        Self {
            goods_id: data.goods_id,
            goods_code: data.goods_code,
            goods_name: data.goods_name,
            stat_unit: data.stat_unit,
            track_production_month: data.track_production_month,
            total_stock: data.total_stock,
            skus: data
                .skus
                .into_iter()
                .map(GoodsInventorySkuResponse::from)
                .collect(),
        }
    }
}

impl From<SkuInventory> for SkuInventoryResponse {
    fn from(data: SkuInventory) -> Self {
        Self {
            sku_id: data.sku_id,
            sku_code: data.sku_code,
            sku_name: data.sku_name,
            model: data.model,
            sku_status: data.sku_status,
            goods_id: data.goods_id,
            goods_code: data.goods_code,
            goods_name: data.goods_name,
            goods_status: data.goods_status,
            stat_unit: data.stat_unit,
            track_production_month: data.track_production_month,
            stock_baseline: data.stock_baseline,
            retail_price: data.retail_price.map(format_money),
            sale_price: data.sale_price.map(format_money),
            total_stock: data.total_stock,
            stock_status: data.stock_status,
            months: data.months,
        }
    }
}

impl From<InventoryMovementRecord> for InventoryMovementItem {
    fn from(record: InventoryMovementRecord) -> Self {
        Self {
            id: record.id,
            code: record.code,
            movement_type: record.movement_type,
            sku_code: record.sku_code,
            production_month: record.production_month,
            delta_quantity: record.delta_quantity,
            balance_before: record.balance_before,
            balance_after: record.balance_after,
            goods_name: record.goods_name,
            goods_category_id: record.goods_category_id,
            sku_name: record.sku_name,
            model: record.model,
            unit_snapshot: record.unit_snapshot,
            stat_unit: record.stat_unit,
            source_type: record.source_type,
            source_id: record.source_id,
            source_code: record.source_code,
            source_line_id: record.source_line_id,
            operator_id: record.operator_id,
            operator_name: record.operator_name,
            business_date: record.business_date.format("%Y-%m-%d").to_string(),
            occurred_at: format_date_time(record.occurred_at),
            note: record.note,
        }
    }
}

impl From<InventoryError> for ApiError {
    fn from(error: InventoryError) -> Self {
        match error {
            InventoryError::InvalidParameters(issues) => Self::InvalidFields(issues),
            InventoryError::InvalidLine(index, issue) => {
                Self::InvalidElement("lines", index, issue)
            }
            InventoryError::Session(error) => Self::from_archive_session(error),
            InventoryError::GoodsNotFound => Self::NotFound("货物不存在"),
            InventoryError::SkuNotFound => Self::NotFound("规格型号不存在"),
            InventoryError::InsufficientStock => Self::InsufficientStock("库存不足"),
            InventoryError::QuantityOverflow => Self::StateConflict("库存数量超出允许范围"),
            InventoryError::Database(error) => Self::internal(error),
        }
    }
}
