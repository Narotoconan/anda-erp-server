//! 库存核心值类型、库存状态计算规则与自然月统计口径。

use std::{fmt, time::SystemTime};

use sea_orm::prelude::{Date, DateTimeUtc, DateTimeWithTimeZone, Decimal};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::modules::{goods::GoodsStatus, skus::SkuStatus};

/// 规格型号未自定义时的默认基准库存。
pub const DEFAULT_STOCK_BASELINE: i64 = 100;

/// 生产年月允许的年份下限与上限。
pub const MIN_PRODUCTION_YEAR: i32 = 2000;
pub const MAX_PRODUCTION_YEAR: i32 = 2100;

/// 规格型号库存状态，由当前总库存与基准库存按整数比例实时计算。
///
/// - `out_of_stock`: 数量为 0
/// - `shortage`: 数量大于 0 且小于基准库存的 20%
/// - `low`: 数量在基准库存的 20% 至 40% 之间（含两端）
/// - `sufficient`: 数量大于基准库存的 40%
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StockStatus {
    OutOfStock,
    Shortage,
    Low,
    Sufficient,
}

impl StockStatus {
    /// 按当前总库存与基准库存计算库存状态。使用 `i128` 防止大数值乘法溢出。
    #[must_use]
    pub fn evaluate(quantity: i64, baseline: i64) -> Self {
        if quantity <= 0 {
            return Self::OutOfStock;
        }
        let qty = i128::from(quantity) * 100;
        let base = i128::from(baseline.max(1));
        if qty < base * 20 {
            Self::Shortage
        } else if qty <= base * 40 {
            Self::Low
        } else {
            Self::Sufficient
        }
    }

    /// 返回与 `evaluate` 等价的 PostgreSQL 筛选片段。
    ///
    /// 调用方须保证 SQL 上下文中 `qty_expr` 为非负整数表达式、`baseline_expr` 为正整数表达式。
    #[must_use]
    pub fn postgres_predicate(self, qty_expr: &str, baseline_expr: &str) -> String {
        match self {
            Self::OutOfStock => format!("({qty_expr}) = 0"),
            Self::Shortage => format!(
                "(({qty_expr}) > 0 AND ({qty_expr})::numeric * 100 < ({baseline_expr})::numeric * 20)"
            ),
            Self::Low => format!(
                "(({qty_expr}) > 0 AND ({qty_expr})::numeric * 100 >= ({baseline_expr})::numeric * 20 \
                 AND ({qty_expr})::numeric * 100 <= ({baseline_expr})::numeric * 40)"
            ),
            Self::Sufficient => {
                format!("(({qty_expr})::numeric * 100 > ({baseline_expr})::numeric * 40)")
            }
        }
    }
}

/// 生产年月值对象，格式固定为 `YYYY-MM`。
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ProductionMonth {
    year: i32,
    month: u32,
}

impl ProductionMonth {
    #[must_use]
    pub const fn new(year: i32, month: u32) -> Option<Self> {
        if year < MIN_PRODUCTION_YEAR || year > MAX_PRODUCTION_YEAR || month < 1 || month > 12 {
            return None;
        }
        Some(Self { year, month })
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let bytes = trimmed.as_bytes();
        if bytes.len() != 7 || bytes[4] != b'-' {
            return None;
        }
        if !bytes[..4].iter().all(u8::is_ascii_digit) || !bytes[5..].iter().all(u8::is_ascii_digit)
        {
            return None;
        }
        let year: i32 = trimmed[..4].parse().ok()?;
        let month: u32 = trimmed[5..].parse().ok()?;
        Self::new(year, month)
    }

    #[must_use]
    pub const fn year(self) -> i32 {
        self.year
    }

    #[must_use]
    pub const fn month(self) -> u32 {
        self.month
    }

    #[must_use]
    pub const fn ordinal(self) -> i32 {
        self.year * 12 + self.month.cast_signed()
    }

    /// 相对基准自然月的月龄差（`reference - self`）。
    #[must_use]
    pub const fn age_months(self, reference: Self) -> i32 {
        reference.ordinal() - self.ordinal()
    }

    /// 近三月库存口径：含当月共 3 个自然月（`age_months <= 2`）。
    #[must_use]
    pub const fn is_recent_3m(self, reference: Self) -> bool {
        self.age_months(reference) <= 2
    }

    /// 超一年库存口径：严格超过 12 个自然月（`age_months > 12`）。
    #[must_use]
    pub const fn is_over_1y(self, reference: Self) -> bool {
        self.age_months(reference) > 12
    }
}

impl fmt::Display for ProductionMonth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

/// 以东八区（UTC+8）计算指定 UTC 时刻所在的自然年月。
#[must_use]
pub fn year_month_utc8(now_utc: DateTimeUtc) -> ProductionMonth {
    let cst_secs = now_utc.timestamp().saturating_add(8 * 3600);
    let cst = DateTimeUtc::from_timestamp(cst_secs, 0).unwrap_or(now_utc);
    let formatted = cst.format("%Y-%m").to_string();
    ProductionMonth::parse(&formatted).unwrap_or(ProductionMonth {
        year: MIN_PRODUCTION_YEAR,
        month: 1,
    })
}

/// 返回当前东八区（UTC+8）自然年月。
#[must_use]
pub fn current_year_month_utc8() -> ProductionMonth {
    year_month_utc8(DateTimeUtc::from(SystemTime::now()))
}

/// 全部库存变动流水类型（包含预留给后续进货/出货模块的 `inbound` 与 `outbound`）。
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MovementType {
    Opening,
    Inbound,
    Outbound,
    AdjustmentGain,
    AdjustmentLoss,
}

impl MovementType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Inbound => "inbound",
            Self::Outbound => "outbound",
            Self::AdjustmentGain => "adjustment_gain",
            Self::AdjustmentLoss => "adjustment_loss",
        }
    }

    #[must_use]
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "opening" => Some(Self::Opening),
            "inbound" => Some(Self::Inbound),
            "outbound" => Some(Self::Outbound),
            "adjustment_gain" => Some(Self::AdjustmentGain),
            "adjustment_loss" => Some(Self::AdjustmentLoss),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_increase(self) -> bool {
        matches!(self, Self::Opening | Self::Inbound | Self::AdjustmentGain)
    }
}

/// 第一阶段手工库存过账允许的变动类型。
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManualMovementType {
    Opening,
    AdjustmentGain,
    AdjustmentLoss,
}

impl From<ManualMovementType> for MovementType {
    fn from(value: ManualMovementType) -> Self {
        match value {
            ManualMovementType::Opening => Self::Opening,
            ManualMovementType::AdjustmentGain => Self::AdjustmentGain,
            ManualMovementType::AdjustmentLoss => Self::AdjustmentLoss,
        }
    }
}

/// 供后续进货/出货模块传入的上游单据来源信息。
#[derive(Clone, Debug)]
pub struct InventoryMovementSource {
    pub kind: String,
    pub id: Uuid,
    pub code: String,
}

/// 单条库存变动明细输入。
#[derive(Clone, Debug)]
pub struct InventoryMovementLineInput {
    pub sku_code: String,
    pub production_month: Option<String>,
    pub quantity: i64,
    pub source_line_id: Option<Uuid>,
    pub note: Option<String>,
}

/// 统一事务内库存过账输入。
#[derive(Clone, Debug)]
pub struct PostMovements {
    pub movement_type: MovementType,
    pub business_date: Date,
    pub note: Option<String>,
    pub source: Option<InventoryMovementSource>,
    pub lines: Vec<InventoryMovementLineInput>,
}

/// SKU 简要库存信息（用于 SKU 列表、货物列表批量装配）。
#[derive(Clone, Debug)]
pub struct SkuStockSummary {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub model: Option<String>,
    pub status: SkuStatus,
    pub stock_baseline: i64,
    pub retail_price: Option<Decimal>,
    pub total_stock: i64,
    pub stock_status: StockStatus,
}

/// 某生产年月的库存数量。
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct SkuInventoryMonth {
    /// 生产年月，格式 `YYYY-MM`。
    #[schema(example = "2026-10")]
    pub production_month: String,
    /// 月份（1–12）。
    pub month: u32,
    /// 该生产年月当前剩余库存。
    pub quantity: i64,
}

/// 按年份分组的库存明细。
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct GoodsInventoryYear {
    /// 生产年份。
    pub year: i32,
    /// 该年份下所有月份库存小计。
    pub year_total: i64,
    /// 该年份下仍有库存的月份列表，按月份升序排列。
    pub months: Vec<SkuInventoryMonth>,
}

/// 货物详情库存面板中的单个规格型号库存信息。
#[derive(Clone, Debug)]
pub struct GoodsInventorySku {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub model: Option<String>,
    pub status: SkuStatus,
    pub stock_baseline: i64,
    pub retail_price: Option<Decimal>,
    pub sale_price: Option<Decimal>,
    pub total_stock: i64,
    pub stock_status: StockStatus,
    pub recent_3m_stock: Option<i64>,
    pub over_1y_stock: Option<i64>,
    pub available_years: Vec<i32>,
    pub years: Vec<GoodsInventoryYear>,
}

/// 货物详情库存面板结果。
#[derive(Clone, Debug)]
pub struct GoodsInventory {
    pub goods_id: Uuid,
    pub goods_code: String,
    pub goods_name: String,
    pub stat_unit: Option<String>,
    pub track_production_month: bool,
    pub total_stock: i64,
    pub skus: Vec<GoodsInventorySku>,
}

/// 单 SKU 实时库存与出货可选生产年月结果。
#[derive(Clone, Debug)]
pub struct SkuInventory {
    pub sku_id: Uuid,
    pub sku_code: String,
    pub sku_name: String,
    pub model: Option<String>,
    pub sku_status: SkuStatus,
    pub goods_id: Uuid,
    pub goods_code: String,
    pub goods_name: String,
    pub goods_status: GoodsStatus,
    pub stat_unit: Option<String>,
    pub track_production_month: bool,
    pub stock_baseline: i64,
    pub retail_price: Option<Decimal>,
    pub sale_price: Option<Decimal>,
    pub total_stock: i64,
    pub stock_status: StockStatus,
    pub months: Vec<SkuInventoryMonth>,
}

/// 库存变动流水分页筛选条件。
#[derive(Clone, Debug, Default)]
pub struct InventoryMovementSearch {
    pub sku_code: Option<String>,
    pub production_month: Option<String>,
    pub movement_type: Option<MovementType>,
    pub code: Option<String>,
    pub date_from: Option<Date>,
    pub date_to: Option<Date>,
}

/// 单条库存变动流水记录。
#[derive(Clone, Debug)]
pub struct InventoryMovementRecord {
    pub id: Uuid,
    pub code: String,
    pub movement_type: MovementType,
    pub sku_code: String,
    pub production_month: Option<String>,
    pub delta_quantity: i64,
    pub balance_before: i64,
    pub balance_after: i64,
    pub goods_name: String,
    pub goods_category_id: Uuid,
    pub sku_name: String,
    pub model: Option<String>,
    pub unit_snapshot: Option<String>,
    pub stat_unit: Option<String>,
    pub source_type: Option<String>,
    pub source_id: Option<Uuid>,
    pub source_code: Option<String>,
    pub source_line_id: Option<Uuid>,
    pub operator_id: Uuid,
    pub operator_name: Option<String>,
    pub business_date: Date,
    pub occurred_at: DateTimeWithTimeZone,
    pub note: Option<String>,
}

#[cfg(test)]
mod tests {
    use sea_orm::prelude::DateTimeWithTimeZone;

    use super::{year_month_utc8, ProductionMonth, StockStatus};

    #[test]
    fn evaluates_stock_status_thresholds_without_gaps() {
        // 默认基准 100：0 无货，1..=19 缺货，20..=40 偏低，>=41 充足
        assert_eq!(StockStatus::evaluate(0, 100), StockStatus::OutOfStock);
        assert_eq!(StockStatus::evaluate(1, 100), StockStatus::Shortage);
        assert_eq!(StockStatus::evaluate(19, 100), StockStatus::Shortage);
        assert_eq!(StockStatus::evaluate(20, 100), StockStatus::Low);
        assert_eq!(StockStatus::evaluate(40, 100), StockStatus::Low);
        assert_eq!(StockStatus::evaluate(41, 100), StockStatus::Sufficient);

        // 基准 1000：校验 191..=199 与 1..=9 不出现区间空档
        assert_eq!(StockStatus::evaluate(1, 1000), StockStatus::Shortage);
        assert_eq!(StockStatus::evaluate(199, 1000), StockStatus::Shortage);
        assert_eq!(StockStatus::evaluate(200, 1000), StockStatus::Low);
        assert_eq!(StockStatus::evaluate(400, 1000), StockStatus::Low);
        assert_eq!(StockStatus::evaluate(401, 1000), StockStatus::Sufficient);

        // 小基准 5 和 1：平滑过渡且不溢出
        assert_eq!(StockStatus::evaluate(1, 5), StockStatus::Low);
        assert_eq!(StockStatus::evaluate(2, 5), StockStatus::Low);
        assert_eq!(StockStatus::evaluate(3, 5), StockStatus::Sufficient);
        assert_eq!(StockStatus::evaluate(1, 1), StockStatus::Sufficient);
        assert_eq!(
            StockStatus::evaluate(i64::MAX, i64::MAX),
            StockStatus::Sufficient
        );
    }

    #[test]
    fn evaluates_recent_3m_and_over_1y_natural_month_boundaries() {
        let reference = ProductionMonth::parse("2026-12").unwrap();
        // 近三月：含当月共 3 个自然月（2026-10、2026-11、2026-12）
        assert!(ProductionMonth::parse("2026-12")
            .unwrap()
            .is_recent_3m(reference));
        assert!(ProductionMonth::parse("2026-10")
            .unwrap()
            .is_recent_3m(reference));
        assert!(!ProductionMonth::parse("2026-09")
            .unwrap()
            .is_recent_3m(reference));

        // 超一年：严格超过 12 个自然月（2025-11 及更早）
        assert!(!ProductionMonth::parse("2025-12")
            .unwrap()
            .is_over_1y(reference));
        assert!(ProductionMonth::parse("2025-11")
            .unwrap()
            .is_over_1y(reference));
        assert!(ProductionMonth::parse("2024-06")
            .unwrap()
            .is_over_1y(reference));

        // 跨年边界检查：UTC 2026-12-31 16:00:00 对应东八区 2027-01-01 00:00:00
        let utc_ts = DateTimeWithTimeZone::parse_from_rfc3339("2026-12-31T16:00:00Z")
            .unwrap()
            .to_utc();
        assert_eq!(
            year_month_utc8(utc_ts),
            ProductionMonth::new(2027, 1).unwrap()
        );
    }

    #[test]
    fn parses_valid_and_rejects_invalid_production_months() {
        assert_eq!(
            ProductionMonth::parse(" 2026-03 ").map(|m| m.to_string()),
            Some("2026-03".to_owned())
        );
        for invalid in [
            "",
            "2026-00",
            "2026-13",
            "2026-3",
            "2026/03",
            "1999-12",
            "2101-01",
            "2026-03-01",
        ] {
            assert!(ProductionMonth::parse(invalid).is_none(), "{invalid}");
        }
    }
}
