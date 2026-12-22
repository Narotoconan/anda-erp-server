//! 库存多维只读联查：批量 SKU 汇总、货物库存面板、单 SKU 年月明细与流水分页。
//!
//! 本文件登记在 `docs/architecture.md` 只读联查名单中，只执行只读 SQL，不执行任何写入。

use std::collections::{BTreeMap, HashMap};

use sea_orm::{
    prelude::{Date, DateTimeWithTimeZone, Decimal},
    ConnectionTrait, DbBackend, DbErr, FromQueryResult, Statement, Value,
};
use uuid::Uuid;

use crate::{
    database::search::postgres_substring_pattern,
    modules::{goods::GoodsStatus, skus::SkuStatus},
    shared::pagination::PageRequest,
};

use super::{
    error::{InventoryError, InventoryResult},
    types::{
        current_year_month_utc8, GoodsInventory, GoodsInventorySku, GoodsInventoryYear,
        InventoryMovementRecord, InventoryMovementSearch, MovementType, ProductionMonth,
        SkuInventory, SkuInventoryMonth, SkuStockSummary, StockStatus,
    },
};

#[derive(FromQueryResult)]
struct SkuStockTotalRow {
    sku_code: String,
    total_stock: i64,
}

#[derive(FromQueryResult)]
struct GoodsSkuSummaryRow {
    id: Uuid,
    goods_id: Uuid,
    code: String,
    name: String,
    model: Option<String>,
    status: String,
    stock_baseline: i64,
    retail_price: Option<Decimal>,
    total_stock: i64,
}

#[derive(FromQueryResult)]
struct GoodsHeaderRow {
    id: Uuid,
    code: String,
    name: String,
    stat_unit: Option<String>,
    track_production_month: bool,
}

#[derive(FromQueryResult)]
struct SkuHeaderRow {
    id: Uuid,
    code: String,
    name: String,
    model: Option<String>,
    status: String,
    stock_baseline: i64,
    retail_price: Option<Decimal>,
    sale_price: Option<Decimal>,
}

#[derive(FromQueryResult)]
struct BalanceRow {
    sku_code: String,
    production_month: Option<String>,
    quantity: i64,
}

#[derive(FromQueryResult)]
struct SkuDetailRow {
    sku_id: Uuid,
    sku_code: String,
    sku_name: String,
    model: Option<String>,
    sku_status: String,
    stock_baseline: i64,
    retail_price: Option<Decimal>,
    sale_price: Option<Decimal>,
    goods_id: Uuid,
    goods_code: String,
    goods_name: String,
    goods_status: String,
    stat_unit: Option<String>,
    track_production_month: bool,
}

#[derive(FromQueryResult)]
struct SingleSkuBalanceRow {
    production_month: Option<String>,
    quantity: i64,
}

#[derive(FromQueryResult)]
struct MovementRow {
    id: Uuid,
    code: String,
    movement_type: String,
    sku_code: String,
    production_month: Option<String>,
    delta_quantity: i64,
    balance_before: i64,
    balance_after: i64,
    goods_name_snapshot: String,
    goods_category_id: Uuid,
    sku_name_snapshot: String,
    model_snapshot: Option<String>,
    unit_snapshot: Option<String>,
    stat_unit: Option<String>,
    source_type: Option<String>,
    source_id: Option<Uuid>,
    source_code: Option<String>,
    source_line_id: Option<Uuid>,
    operator_id: Uuid,
    operator_name: Option<String>,
    business_date: Date,
    occurred_at: DateTimeWithTimeZone,
    note: Option<String>,
}

/// 按 SKU 编号集合批量汇总当前实时总库存，缺失编号视为 0。
pub async fn summarize_skus(
    db: &impl ConnectionTrait,
    sku_codes: &[String],
) -> Result<HashMap<String, i64>, DbErr> {
    if sku_codes.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = SkuStockTotalRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT sku_code, COALESCE(SUM(quantity), 0)::bigint AS total_stock
         FROM inventory_balances
         WHERE sku_code = ANY($1)
         GROUP BY sku_code",
        [sku_codes.to_vec().into()],
    ))
    .all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.sku_code, row.total_stock))
        .collect())
}

/// 批量读取指定货物集合下全部在册（未删除）SKU 及其库存摘要，按 `created_at DESC, id DESC` 排列。
pub async fn summarize_goods_skus(
    db: &impl ConnectionTrait,
    goods_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<SkuStockSummary>>, DbErr> {
    if goods_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = GoodsSkuSummaryRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT
             s.id,
             s.goods_id,
             s.code,
             s.name,
             s.model,
             s.status::text AS status,
             s.stock_baseline,
             s.retail_price,
             COALESCE(b.total_stock, 0)::bigint AS total_stock
         FROM skus AS s
         LEFT JOIN (
             SELECT sku_code, SUM(quantity)::bigint AS total_stock
             FROM inventory_balances
             GROUP BY sku_code
         ) AS b ON b.sku_code = s.code
         WHERE s.goods_id = ANY($1) AND s.deleted_at IS NULL
         ORDER BY s.created_at DESC, s.id DESC",
        [goods_ids.to_vec().into()],
    ))
    .all(db)
    .await?;

    let mut grouped: HashMap<Uuid, Vec<SkuStockSummary>> = HashMap::with_capacity(goods_ids.len());
    for row in rows {
        let status = parse_sku_status(&row.status)?;
        let stock_status = StockStatus::evaluate(row.total_stock, row.stock_baseline);
        grouped
            .entry(row.goods_id)
            .or_default()
            .push(SkuStockSummary {
                id: row.id,
                code: row.code,
                name: row.name,
                model: row.model,
                status,
                stock_baseline: row.stock_baseline,
                retail_price: row.retail_price,
                total_stock: row.total_stock,
                stock_status,
            });
    }
    Ok(grouped)
}

/// 查询单个货物详情页的库存面板（含名下各 SKU 总量、近三月、超一年及按年份分组的年月库存）。
pub(super) async fn goods_inventory(
    db: &impl ConnectionTrait,
    goods_id: Uuid,
    year_filter: Option<i32>,
) -> InventoryResult<GoodsInventory> {
    let header = GoodsHeaderRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT
             g.id,
             g.code,
             (br.name || ' · ' || gc.name) AS name,
             gc.stat_unit,
             g.track_production_month
         FROM goods AS g
         JOIN brands AS br ON br.id = g.brand_id
         JOIN goods_categories AS gc ON gc.id = g.goods_category_id
         WHERE g.id = $1 AND g.deleted_at IS NULL",
        [goods_id.into()],
    ))
    .one(db)
    .await?
    .ok_or(InventoryError::GoodsNotFound)?;

    let skus = SkuHeaderRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT id, code, name, model, status::text AS status, stock_baseline, retail_price, sale_price
         FROM skus
         WHERE goods_id = $1 AND deleted_at IS NULL
         ORDER BY created_at DESC, id DESC",
        [goods_id.into()],
    ))
    .all(db)
    .await?;

    let mut balances_by_sku = load_positive_balances_by_sku(db, &skus).await?;
    let reference_month = current_year_month_utc8();
    let mut goods_total_stock: i64 = 0;
    let mut sku_items = Vec::with_capacity(skus.len());

    for sku in skus {
        let rows = balances_by_sku.remove(&sku.code).unwrap_or_default();
        let item = build_goods_inventory_sku(
            sku,
            rows,
            header.track_production_month,
            reference_month,
            year_filter,
        )?;
        goods_total_stock = goods_total_stock.saturating_add(item.total_stock);
        sku_items.push(item);
    }

    Ok(GoodsInventory {
        goods_id: header.id,
        goods_code: header.code,
        goods_name: header.name,
        stat_unit: header.stat_unit,
        track_production_month: header.track_production_month,
        total_stock: goods_total_stock,
        skus: sku_items,
    })
}

async fn load_positive_balances_by_sku(
    db: &impl ConnectionTrait,
    skus: &[SkuHeaderRow],
) -> Result<HashMap<String, Vec<BalanceRow>>, DbErr> {
    if skus.is_empty() {
        return Ok(HashMap::new());
    }
    let codes: Vec<String> = skus.iter().map(|sku| sku.code.clone()).collect();
    let balances = BalanceRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT sku_code, production_month, quantity
         FROM inventory_balances
         WHERE sku_code = ANY($1) AND quantity > 0
         ORDER BY sku_code ASC, production_month ASC NULLS FIRST",
        [codes.into()],
    ))
    .all(db)
    .await?;

    let mut grouped: HashMap<String, Vec<BalanceRow>> = HashMap::new();
    for row in balances {
        grouped.entry(row.sku_code.clone()).or_default().push(row);
    }
    Ok(grouped)
}

fn build_goods_inventory_sku(
    sku: SkuHeaderRow,
    rows: Vec<BalanceRow>,
    track_production_month: bool,
    reference_month: ProductionMonth,
    year_filter: Option<i32>,
) -> Result<GoodsInventorySku, DbErr> {
    let mut total_stock: i64 = 0;
    let mut recent_3m: i64 = 0;
    let mut over_1y: i64 = 0;
    let mut by_year: BTreeMap<i32, Vec<SkuInventoryMonth>> = BTreeMap::new();

    for row in rows {
        total_stock = total_stock.saturating_add(row.quantity);
        if track_production_month {
            if let Some(month_str) = row.production_month {
                if let Some(parsed) = ProductionMonth::parse(&month_str) {
                    if parsed.is_recent_3m(reference_month) {
                        recent_3m = recent_3m.saturating_add(row.quantity);
                    }
                    if parsed.is_over_1y(reference_month) {
                        over_1y = over_1y.saturating_add(row.quantity);
                    }
                    by_year
                        .entry(parsed.year())
                        .or_default()
                        .push(SkuInventoryMonth {
                            production_month: month_str,
                            month: parsed.month(),
                            quantity: row.quantity,
                        });
                }
            }
        }
    }

    let stock_status = StockStatus::evaluate(total_stock, sku.stock_baseline);
    let available_years: Vec<i32> = by_year.keys().rev().copied().collect();
    let years: Vec<GoodsInventoryYear> = by_year
        .into_iter()
        .rev()
        .filter(|(year, _)| year_filter.is_none_or(|target| target == *year))
        .map(|(year, mut months)| {
            months.sort_by_key(|item| item.month);
            let year_total = months.iter().map(|item| item.quantity).sum();
            GoodsInventoryYear {
                year,
                year_total,
                months,
            }
        })
        .collect();

    Ok(GoodsInventorySku {
        id: sku.id,
        code: sku.code,
        name: sku.name,
        model: sku.model,
        status: parse_sku_status(&sku.status)?,
        stock_baseline: sku.stock_baseline,
        retail_price: sku.retail_price,
        sale_price: sku.sale_price,
        total_stock,
        stock_status,
        recent_3m_stock: track_production_month.then_some(recent_3m),
        over_1y_stock: track_production_month.then_some(over_1y),
        available_years,
        years,
    })
}

/// 查询单个 SKU 的实时总库存及有库存的生产年月列表（按生产年月升序排列，供出货下拉使用）。
pub(super) async fn sku_inventory(
    db: &impl ConnectionTrait,
    sku_code: &str,
) -> InventoryResult<SkuInventory> {
    let sku = SkuDetailRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT
             s.id AS sku_id,
             s.code AS sku_code,
             s.name AS sku_name,
             s.model,
             s.status::text AS sku_status,
             s.stock_baseline,
             s.retail_price,
             s.sale_price,
             g.id AS goods_id,
             g.code AS goods_code,
             (br.name || ' · ' || gc.name) AS goods_name,
             g.status::text AS goods_status,
             gc.stat_unit,
             g.track_production_month
         FROM skus AS s
         JOIN goods AS g ON g.id = s.goods_id
         JOIN brands AS br ON br.id = g.brand_id
         JOIN goods_categories AS gc ON gc.id = g.goods_category_id
         WHERE s.code = $1 AND s.deleted_at IS NULL",
        [sku_code.into()],
    ))
    .one(db)
    .await?
    .ok_or(InventoryError::SkuNotFound)?;

    let rows = SingleSkuBalanceRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT production_month, quantity
         FROM inventory_balances
         WHERE sku_code = $1 AND quantity > 0
         ORDER BY production_month ASC NULLS LAST",
        [sku.sku_code.clone().into()],
    ))
    .all(db)
    .await?;

    let mut total_stock: i64 = 0;
    let mut months = Vec::new();
    for row in rows {
        total_stock = total_stock.saturating_add(row.quantity);
        if sku.track_production_month {
            if let Some(month_str) = row.production_month {
                if let Some(parsed) = ProductionMonth::parse(&month_str) {
                    months.push(SkuInventoryMonth {
                        production_month: month_str,
                        month: parsed.month(),
                        quantity: row.quantity,
                    });
                }
            }
        }
    }

    let stock_status = StockStatus::evaluate(total_stock, sku.stock_baseline);
    Ok(SkuInventory {
        sku_id: sku.sku_id,
        sku_code: sku.sku_code,
        sku_name: sku.sku_name,
        model: sku.model,
        sku_status: parse_sku_status(&sku.sku_status)?,
        goods_id: sku.goods_id,
        goods_code: sku.goods_code,
        goods_name: sku.goods_name,
        goods_status: parse_goods_status(&sku.goods_status)?,
        stat_unit: sku.stat_unit,
        track_production_month: sku.track_production_month,
        stock_baseline: sku.stock_baseline,
        retail_price: sku.retail_price,
        sale_price: sku.sale_price,
        total_stock,
        stock_status,
        months,
    })
}

/// 分页查询库存变动流水，按 `occurred_at DESC, id DESC` 稳定排序。
pub(super) async fn list_movements(
    db: &impl ConnectionTrait,
    filters: InventoryMovementSearch,
    page: PageRequest,
) -> InventoryResult<(Vec<InventoryMovementRecord>, u64)> {
    let (where_clause, mut values) = build_movement_where(filters)?;
    let count_sql =
        format!("SELECT COUNT(*)::bigint AS total FROM inventory_movements AS m {where_clause}");
    let total: i64 = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            count_sql,
            values.clone(),
        ))
        .await?
        .ok_or_else(|| DbErr::Custom("inventory movement count query returned no row".to_owned()))?
        .try_get("", "total")?;
    let total = u64::try_from(total).unwrap_or_default();
    if total == 0 || page.page() > total.div_ceil(page.page_size()) {
        return Ok((Vec::new(), total));
    }

    let offset = (page.page() - 1).saturating_mul(page.page_size());
    values.push(i64::try_from(page.page_size()).unwrap_or(20).into());
    let limit_idx = values.len();
    values.push(i64::try_from(offset).unwrap_or(0).into());
    let offset_idx = values.len();

    let list_sql = format!(
        "SELECT
             m.id, m.code, m.movement_type, m.sku_code, m.production_month,
             m.delta_quantity, m.balance_before, m.balance_after,
             m.goods_name_snapshot, m.goods_category_id, m.sku_name_snapshot,
             m.model_snapshot, m.unit_snapshot, gc.stat_unit,
             m.source_type, m.source_id, m.source_code, m.source_line_id,
             m.operator_id, u.nickname AS operator_name,
             m.business_date, m.occurred_at, m.note
         FROM inventory_movements AS m
         LEFT JOIN goods_categories AS gc ON gc.id = m.goods_category_id
         LEFT JOIN users AS u ON u.id = m.operator_id
         {where_clause}
         ORDER BY m.occurred_at DESC, m.id DESC
         LIMIT ${limit_idx} OFFSET ${offset_idx}"
    );

    let rows = MovementRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        list_sql,
        values,
    ))
    .all(db)
    .await?;

    let items = rows
        .into_iter()
        .map(movement_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((items, total))
}

fn build_movement_where(filters: InventoryMovementSearch) -> InventoryResult<(String, Vec<Value>)> {
    let mut conditions = Vec::new();
    let mut values: Vec<Value> = Vec::new();

    if let Some(sku_code) = filters.sku_code {
        values.push(sku_code.into());
        conditions.push(format!("m.sku_code = ${}", values.len()));
    }
    if let Some(production_month) = filters.production_month {
        values.push(production_month.into());
        conditions.push(format!("m.production_month = ${}", values.len()));
    }
    if let Some(movement_type) = filters.movement_type {
        values.push(movement_type.as_str().into());
        conditions.push(format!("m.movement_type = ${}", values.len()));
    }
    if let Some(code) = filters.code {
        let pattern = postgres_substring_pattern(&code, "code")
            .map_err(|issue| InventoryError::InvalidParameters(vec![issue]))?;
        values.push(pattern.into());
        conditions.push(format!("m.code ILIKE ${} ESCAPE '!'", values.len()));
    }
    if let Some(date_from) = filters.date_from {
        values.push(date_from.into());
        conditions.push(format!("m.business_date >= ${}", values.len()));
    }
    if let Some(date_to) = filters.date_to {
        values.push(date_to.into());
        conditions.push(format!("m.business_date <= ${}", values.len()));
    }

    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };
    Ok((where_clause, values))
}

fn movement_from_row(row: MovementRow) -> Result<InventoryMovementRecord, DbErr> {
    let movement_type = MovementType::from_db(&row.movement_type).ok_or_else(|| {
        DbErr::Custom(format!(
            "unknown inventory movement_type: {}",
            row.movement_type
        ))
    })?;
    Ok(InventoryMovementRecord {
        id: row.id,
        code: row.code,
        movement_type,
        sku_code: row.sku_code,
        production_month: row.production_month,
        delta_quantity: row.delta_quantity,
        balance_before: row.balance_before,
        balance_after: row.balance_after,
        goods_name: row.goods_name_snapshot,
        goods_category_id: row.goods_category_id,
        sku_name: row.sku_name_snapshot,
        model: row.model_snapshot,
        unit_snapshot: row.unit_snapshot,
        stat_unit: row.stat_unit,
        source_type: row.source_type,
        source_id: row.source_id,
        source_code: row.source_code,
        source_line_id: row.source_line_id,
        operator_id: row.operator_id,
        operator_name: row.operator_name,
        business_date: row.business_date,
        occurred_at: row.occurred_at,
        note: row.note,
    })
}

fn parse_sku_status(raw: &str) -> Result<SkuStatus, DbErr> {
    match raw {
        "enabled" => Ok(SkuStatus::Enabled),
        "disabled" => Ok(SkuStatus::Disabled),
        other => Err(DbErr::Custom(format!("unknown sku_status: {other}"))),
    }
}

fn parse_goods_status(raw: &str) -> Result<GoodsStatus, DbErr> {
    match raw {
        "enabled" => Ok(GoodsStatus::Enabled),
        "disabled" => Ok(GoodsStatus::Disabled),
        other => Err(DbErr::Custom(format!("unknown goods_status: {other}"))),
    }
}

pub(super) async fn operator_nickname(
    db: &impl ConnectionTrait,
    operator_id: Uuid,
) -> Result<Option<String>, DbErr> {
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT nickname FROM users WHERE id = $1",
            [operator_id.into()],
        ))
        .await?;
    row.map(|row| row.try_get("", "nickname")).transpose()
}
