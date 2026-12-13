//! 跨档案只读查询。历史快照按明细是否已归单选择，不能用现值填补原本为空的型号。
use crate::{
    authentication::VerifiedSession,
    database::{pagination::fetch_page, search::postgres_substring_pattern},
    modules::{goods::DISPLAY_NAME_SQL, suppliers::SUPPLY_SOURCES_SQL, users},
    shared::{
        pagination::PageRequest,
        validation::{trim_in_place, FieldIssue},
    },
};
use sea_orm::{
    prelude::Decimal, AccessMode, ConnectionTrait, DatabaseConnection as Db,
    DatabaseTransaction as Tx, DbBackend, FromQueryResult, IsolationLevel, PaginatorTrait,
    Statement, TransactionTrait, Value,
};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;
use validator::Validate;

use super::{
    error::Result,
    validation::{invalid, parse_money},
    Candidate, CandidateSort, HistoricalPrice, Line, MatchRequest, MatchedRow, Matches,
    OrderDetail, OrderSearch, OrderSummary, PurchaseDetail, PurchaseError as Error, PurchaseSearch,
    PurchaseSummary, ReviewProduct, ReviewSearch, SupplierRating, SupplierReview,
};

fn statement<const N: usize>(sql: impl Into<String>, values: [Value; N]) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, sql, values)
}

async fn page<T: FromQueryResult + Send + Sync + 'static>(
    db: &impl ConnectionTrait,
    query: Statement,
    request: PageRequest,
) -> Result<(Vec<T>, u64)> {
    let paginator = T::find_by_statement(query).paginate(db, request.page_size());
    Ok(fetch_page(&paginator, request).await?)
}

// 所有时间戳按 UTC 秒输出，价格用 NUMERIC 的定标文本保留三位小数。
const HEAD: &str = "
    SELECT p.id, p.code, p.name, p.status, p.version, p.purchase_date, p.owner_id, p.customer_id, p.note, p.created_by, p.confirmed_by,
           to_char(p.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') created_at,
           to_char(p.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') updated_at,
           to_char(p.confirmed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') confirmed_at,
           p.total_amount::text FROM purchases p";
const ORDERS: &str = "
    SELECT o.id, o.code, o.purchase_id, p.name purchase_name, p.code purchase_code, o.supplier_id,
           o.supplier_name_snapshot supplier_name, o.amount::text,
           to_char(o.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') created_at,
           (SELECT count(*) FROM purchase_lines l WHERE l.order_id = o.id) line_count,
           r.score, r.comment, p.owner_id = $1 can_review
    FROM purchase_orders o JOIN purchases p ON p.id = o.purchase_id
    LEFT JOIN purchase_supplier_reviews r ON r.order_id = o.id";

pub(super) async fn lines(tx: &Tx, id: Uuid, order_id: Option<Uuid>) -> Result<Vec<Line>> {
    let sql = format!("
        SELECT l.id, l.position, l.sku_code, l.supplier_id, l.supplier_name_snapshot AS supplier_name,
               s.name AS current_supplier_name,
               CASE WHEN l.supplier_id IS NULL THEN NULL WHEN s.deleted_at IS NOT NULL THEN 'deleted' ELSE s.status::text END supplier_status,
               l.quantity, l.unit_price::text, l.line_amount::text, l.order_id,
               COALESCE(l.goods_name_snapshot, {DISPLAY_NAME_SQL}) AS goods_name,
               COALESCE(l.sku_name_snapshot, skus.name) AS sku_name,
               CASE WHEN l.order_id IS NULL THEN skus.model ELSE l.model_snapshot END model,
               COALESCE(l.goods_category_id, goods.goods_category_id) AS goods_category_id,
               COALESCE(l.unit_snapshot, goods_categories.stat_unit) AS unit,
               CASE WHEN skus.deleted_at IS NOT NULL THEN 'deleted' ELSE skus.status::text END sku_status,
               CASE WHEN goods.deleted_at IS NOT NULL THEN 'deleted' ELSE goods.status::text END goods_status
        FROM purchase_lines l LEFT JOIN suppliers s ON s.id = l.supplier_id
        JOIN skus ON skus.code = l.sku_code JOIN goods ON goods.id = skus.goods_id
        JOIN brands ON brands.id = goods.brand_id JOIN goods_categories ON goods_categories.id = goods.goods_category_id
        WHERE l.purchase_id = $1 AND ($2::uuid IS NULL OR l.order_id = $2) ORDER BY l.position");
    Ok(
        Line::find_by_statement(statement(sql, [id.into(), order_id.into()]))
            .all(tx)
            .await?,
    )
}

pub(super) async fn read(tx: &Tx, id: Uuid, actor: Uuid) -> Result<PurchaseDetail> {
    let purchase =
        PurchaseSummary::find_by_statement(statement(format!("{HEAD} WHERE p.id=$1"), [id.into()]))
            .one(tx)
            .await?
            .ok_or(Error::Missing)?;
    let lines = lines(tx, id, None).await?;
    let orders = OrderSummary::find_by_statement(statement(
        format!("{ORDERS} WHERE o.purchase_id=$2 ORDER BY o.code"),
        [actor.into(), id.into()],
    ))
    .all(tx)
    .await?;
    let mut subtotal = Decimal::ZERO;
    let mut incomplete = 0;
    for line in &lines {
        if let Some(amount) = &line.line_amount {
            subtotal += parse_money(amount)?;
        }
        if line.supplier_id.is_none() || line.line_amount.is_none() {
            incomplete += 1;
        }
    }
    Ok(PurchaseDetail {
        purchase,
        lines,
        orders,
        priced_subtotal: format!("{subtotal:.3}"),
        incomplete_line_count: incomplete,
    })
}

async fn snapshot(db: &Db, session: VerifiedSession) -> Result<(Tx, Uuid)> {
    let tx = db
        .begin_with_config(
            Some(IsolationLevel::RepeatableRead),
            Some(AccessMode::ReadOnly),
        )
        .await?;
    let actor = users::validate_session(&tx, session).await?;
    Ok((tx, actor.id()))
}

pub async fn detail(db: &Db, session: VerifiedSession, id: Uuid) -> Result<PurchaseDetail> {
    let (tx, actor) = snapshot(db, session).await?;
    let data = read(&tx, id, actor).await?;
    tx.commit().await?;
    Ok(data)
}

pub async fn order(db: &Db, session: VerifiedSession, id: Uuid) -> Result<OrderDetail> {
    let (tx, actor) = snapshot(db, session).await?;
    let order = OrderSummary::find_by_statement(statement(
        format!("{ORDERS} WHERE o.id=$2"),
        [actor.into(), id.into()],
    ))
    .one(&tx)
    .await?
    .ok_or(Error::OrderMissing)?;
    let lines = lines(&tx, order.purchase_id, Some(id)).await?;
    tx.commit().await?;
    Ok(OrderDetail { order, lines })
}

pub async fn list(
    db: &Db,
    session: VerifiedSession,
    f: PurchaseSearch,
    p: PageRequest,
) -> Result<(Vec<PurchaseSummary>, u64)> {
    users::validate_session(db, session).await?;
    if f.status
        .as_deref()
        .is_some_and(|s| !matches!(s, "draft" | "confirmed"))
    {
        return Err(invalid("status", "须为 draft 或 confirmed"));
    }
    if f.date_from.zip(f.date_to).is_some_and(|(a, b)| a > b) {
        return Err(invalid("date_to", "不得早于开始日期"));
    }
    let pattern = f
        .keyword
        .map(|s| postgres_substring_pattern(s.trim(), "keyword"))
        .transpose()
        .map_err(Error::Invalid)?;
    let sql = format!(
        "
        {HEAD} WHERE ($1::text IS NULL OR p.name ILIKE $1 ESCAPE '!' OR p.code ILIKE $1 ESCAPE '!')
        AND ($2::text IS NULL OR p.status = $2) AND ($3::date IS NULL OR p.purchase_date >= $3)
        AND ($4::date IS NULL OR p.purchase_date <= $4) ORDER BY p.created_at DESC, p.id DESC"
    );
    page(
        db,
        statement(
            sql,
            [
                pattern.into(),
                f.status.into(),
                f.date_from.into(),
                f.date_to.into(),
            ],
        ),
        p,
    )
    .await
}

pub async fn orders(
    db: &Db,
    session: VerifiedSession,
    f: OrderSearch,
    p: PageRequest,
) -> Result<(Vec<OrderSummary>, u64)> {
    let actor = users::validate_session(db, session).await?;
    for (name, value) in [("code", &f.code), ("sku_code", &f.sku_code)] {
        if value.as_ref().is_some_and(|s| s.contains('\0')) {
            return Err(invalid(name, "不能包含空字符"));
        }
    }
    let sql = format!(
        "
        {ORDERS} WHERE ($2::text IS NULL OR o.code = $2) AND ($3::uuid IS NULL OR o.supplier_id = $3)
        AND ($4::uuid IS NULL OR o.purchase_id = $4) AND ($5::text IS NULL OR EXISTS(
        SELECT 1 FROM purchase_lines l WHERE l.order_id = o.id AND l.sku_code = $5))
        ORDER BY o.created_at DESC, o.id DESC"
    );
    page(
        db,
        statement(
            sql,
            [
                actor.id().into(),
                f.code.into(),
                f.supplier_id.into(),
                f.purchase_id.into(),
                f.sku_code.into(),
            ],
        ),
        p,
    )
    .await
}

pub async fn history(
    db: &Db,
    session: VerifiedSession,
    code: String,
    supplier: Uuid,
    p: PageRequest,
) -> Result<(Vec<HistoricalPrice>, u64)> {
    users::validate_session(db, session).await?;
    let sql = "
        SELECT o.id order_id, o.code, o.purchase_id, p.purchase_date,
               to_char(p.confirmed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') confirmed_at,
               l.quantity, l.unit_snapshot AS unit, l.unit_price::text
        FROM purchase_lines l JOIN purchase_orders o ON l.order_id = o.id JOIN purchases p ON p.id = o.purchase_id
        WHERE l.sku_code = $1 AND o.supplier_id = $2 AND p.status = 'confirmed'
        ORDER BY p.confirmed_at DESC, o.id DESC, l.position DESC";
    page(db, statement(sql, [code.into(), supplier.into()]), p).await
}

// 比价和供应商详情使用同一计算口径。每张已评价的采购单只计一次，不联查明细。
const RATING: &str = "round(avg(v.score), 1)::float8 AS rating, count(v.score) AS rating_count";

pub async fn rating(db: &Db, session: VerifiedSession, id: Uuid) -> Result<SupplierRating> {
    users::validate_session(db, session).await?;
    let sql = format!(
        "SELECT s.id AS supplier_id, {RATING},
                count(*) FILTER (WHERE v.score = 5) AS five_star_count,
                count(*) FILTER (WHERE v.score = 4) AS four_star_count,
                count(*) FILTER (WHERE v.score = 3) AS three_star_count,
                count(*) FILTER (WHERE v.score = 2) AS two_star_count,
                count(*) FILTER (WHERE v.score = 1) AS one_star_count
         FROM suppliers s
         LEFT JOIN purchase_orders o ON o.supplier_id = s.id
         LEFT JOIN purchase_supplier_reviews v ON v.order_id = o.id
         WHERE s.id = $1 GROUP BY s.id"
    );
    SupplierRating::find_by_statement(statement(sql, [id.into()]))
        .one(db)
        .await?
        .ok_or(Error::SupplierMissing)
}

/// 按原 ID 查阅历史，供应商停用或软删除不会使评价失去归属。
pub async fn reviews(
    db: &Db,
    session: VerifiedSession,
    id: Uuid,
    filters: ReviewSearch,
    request: PageRequest,
) -> Result<(Vec<SupplierReview>, u64)> {
    let (tx, _) = snapshot(db, session).await?;
    tx.query_one_raw(statement(
        "SELECT id FROM suppliers WHERE id = $1",
        [id.into()],
    ))
    .await?
    .ok_or(Error::SupplierMissing)?;
    let sql = "
        SELECT o.id AS order_id, o.code AS order_code, o.supplier_id,
               o.supplier_name_snapshot AS supplier_name,
               p.id AS purchase_id, p.code AS purchase_code, p.name AS purchase_name,
               v.reviewer_id, u.nickname AS reviewer_name, v.score, v.comment,
               to_char(v.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') AS created_at,
               to_char(v.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') AS updated_at
        FROM purchase_supplier_reviews v
        JOIN purchase_orders o ON o.id = v.order_id
        JOIN purchases p ON p.id = o.purchase_id
        JOIN users u ON u.id = v.reviewer_id
        WHERE o.supplier_id = $1 AND ($2::smallint IS NULL OR v.score = $2)
          AND (NOT $3::boolean OR v.comment IS NOT NULL)
          AND ($4::text IS NULL OR EXISTS (
              SELECT 1 FROM purchase_lines l WHERE l.order_id = o.id AND l.sku_code = $4
          ))
        ORDER BY v.created_at DESC, v.order_id DESC";
    let query = statement(
        sql,
        [
            id.into(),
            filters.score.into(),
            filters.only_commented.into(),
            filters.sku_code.into(),
        ],
    );
    let (mut items, total) = page::<SupplierReview>(&tx, query, request).await?;
    if !items.is_empty() {
        load_review_products(&tx, &mut items).await?;
    }
    tx.commit().await?;
    Ok((items, total))
}

/// 先按评价分页，再一次读取当页所有原单快照。筛选 SKU 只决定哪些订单入选。
async fn load_review_products(tx: &Tx, items: &mut [SupplierReview]) -> Result<()> {
    let mut by_order: HashMap<_, _> = items
        .iter_mut()
        .map(|r| (r.order_id, &mut r.products))
        .collect();
    let ids: Vec<_> = by_order.keys().copied().collect();
    let sql = "
        SELECT order_id, sku_code, goods_name_snapshot AS goods_name,
               sku_name_snapshot AS sku_name, model_snapshot AS model
        FROM purchase_lines WHERE order_id = ANY($1::uuid[])
        ORDER BY order_id, position";
    let rows = ReviewProduct::find_by_statement(statement(sql, [ids.into()]))
        .all(tx)
        .await?;
    for row in rows {
        if let Some(products) = by_order.get_mut(&row.order_id) {
            products.push(row);
        }
    }
    Ok(())
}

// 候选与手选项共用价格、次数和评分口径。先聚合各自的记录，避免多行相乘。
fn candidate_sql() -> String {
    format!("
    SELECT s.id, s.name, pair.sku_code, pair.bound, s.status = 'enabled' AS enabled,
           last_price.unit_price::text AS last_purchase_price,
           last_price.unit_snapshot AS last_purchase_unit, last_price.purchase_date AS last_purchase_date,
           to_char(last_price.confirmed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') AS last_confirmed_at,
           pair.purchase_count, r.rating, r.rating_count
    FROM (
        SELECT sku_code, supplier_id, bool_or(bound) AS bound, bool_or(NOT bound) AS chosen,
               count(DISTINCT order_id) AS purchase_count
        FROM (
            SELECT sku_code, supplier_id, true AS bound, order_id
            FROM ({SUPPLY_SOURCES_SQL}) sources WHERE sku_code = ANY($1::text[])
            UNION ALL
            SELECT sku_code, supplier_id, false, NULL::uuid
            FROM jsonb_to_recordset($2::jsonb) AS input(sku_code text, supplier_id uuid)
        ) requested GROUP BY sku_code, supplier_id
    ) pair
    JOIN suppliers s ON s.id = pair.supplier_id AND s.deleted_at IS NULL
        AND (s.status = 'enabled' OR pair.chosen)
    LEFT JOIN LATERAL (
        SELECT l.unit_price, l.unit_snapshot, p.purchase_date, p.confirmed_at
        FROM purchase_lines l JOIN purchases p ON p.id = l.purchase_id
        WHERE l.sku_code = pair.sku_code AND l.supplier_id = s.id AND l.order_id IS NOT NULL AND p.status = 'confirmed'
        ORDER BY p.confirmed_at DESC, l.order_id DESC, l.position DESC LIMIT 1
    ) last_price ON true
    JOIN LATERAL (
        SELECT {RATING}
        FROM purchase_orders o JOIN purchase_supplier_reviews v ON v.order_id = o.id
        WHERE o.supplier_id = s.id
    ) r ON true")
}

pub async fn candidates(
    db: &Db,
    session: VerifiedSession,
    code: String,
    sort: CandidateSort,
    p: PageRequest,
) -> Result<(Vec<Candidate>, u64)> {
    users::validate_session(db, session).await?;
    let ordering = match sort {
        CandidateSort::Price => "last_price.unit_price ASC",
        CandidateSort::Rating => "r.rating DESC",
        CandidateSort::Recent => "last_price.confirmed_at DESC",
    };
    let sql = format!("{} ORDER BY {ordering} NULLS LAST, s.id", candidate_sql());
    page(
        db,
        statement(sql, [vec![code].into(), serde_json::json!([]).into()]),
        p,
    )
    .await
}

pub async fn matches(
    db: &Db,
    session: VerifiedSession,
    mut input: MatchRequest,
) -> Result<Matches> {
    users::validate_session(db, session).await?;
    if input.validate().is_err() {
        return Err(invalid("items", "须包含 1–500 行"));
    }
    let mut keys = HashSet::new();
    let mut codes = Vec::new();
    let mut chosen = Vec::new();
    for (i, item) in input.items.iter_mut().enumerate() {
        trim_in_place(&mut item.sku_code);
        let errors = item.validate().err();
        let bad = |name: &str| {
            errors
                .as_ref()
                .is_some_and(|e| e.errors().contains_key(name))
        };
        if item.row_key.trim().is_empty() || bad("row_key") || !keys.insert(item.row_key.clone()) {
            return Err(Error::Item(
                i,
                FieldIssue::new("row_key", "须为 1–128 个字符的非空唯一标识"),
            ));
        }
        if bad("sku_code") {
            return Err(Error::Item(
                i,
                FieldIssue::new("sku_code", "须为有效的规格编号"),
            ));
        }
        codes.push(item.sku_code.clone());
        if let Some(id) = item.supplier_id {
            chosen.push(serde_json::json!({"sku_code":item.sku_code,"supplier_id":id}));
        }
    }
    let rows = Candidate::find_by_statement(statement(
        candidate_sql(),
        [codes.into(), serde_json::Value::Array(chosen).into()],
    ))
    .all(db)
    .await?;
    let mut by_code = HashMap::<String, Vec<Candidate>>::new();
    for row in rows {
        // 候选自动排除停用档案，显式指定的停用项应当提示换选。
        if !row.enabled {
            return Err(Error::SupplierDisabled);
        }
        by_code.entry(row.sku_code.clone()).or_default().push(row);
    }
    let mut items = Vec::new();
    for item in input.items {
        let options = by_code.get(&item.sku_code).map_or(&[][..], Vec::as_slice);
        let mut bound = options.iter().filter(|r| r.bound);
        let supplier_count = bound.clone().count();
        let default_supplier = if supplier_count == 1 {
            bound.next().cloned()
        } else {
            None
        };
        let selected_supplier = item
            .supplier_id
            .map(|id| {
                options
                    .iter()
                    .find(|s| s.id == id)
                    .cloned()
                    .ok_or(Error::SupplierMissing)
            })
            .transpose()?;
        items.push(MatchedRow {
            row_key: item.row_key,
            sku_code: item.sku_code,
            supplier_count,
            default_supplier,
            selected_supplier,
        });
    }
    Ok(Matches { items })
}
