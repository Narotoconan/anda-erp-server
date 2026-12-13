//! 采购写入只接受用例已有的事务。采购主记录锁保护整份草稿及其归单关系。
use super::{
    error::Result, validation::parse_money, Draft, Preview, PricedLine, PurchaseError, ReviewInput,
};
use crate::models::_entities::{
    purchase_lines::{ActiveModel as Item, Column as LineCol, Entity as Lines},
    purchase_orders::{ActiveModel as Order, Entity as Orders},
    purchase_supplier_reviews::{ActiveModel as Review, Entity as Reviews},
    purchases::{ActiveModel as Purchase, Entity as Purchases},
};
use sea_orm::{
    entity::prelude::*,
    ActiveValue::{Set, Unchanged},
    DatabaseTransaction as Tx, DbBackend, QuerySelect, Statement,
};
use std::time::SystemTime;

fn now() -> DateTimeWithTimeZone {
    DateTimeUtc::from(SystemTime::now()).fixed_offset()
}

pub(super) struct Locked {
    pub id: Uuid,
    pub version: i64,
    pub customer_id: Option<Uuid>,
    pub confirmed_from: Option<i64>,
    pub owner_id: Uuid,
}
pub(super) async fn lock(tx: &Tx, id: Uuid) -> Result<Locked> {
    let row = Purchases::find_by_id(id)
        .lock_exclusive()
        .one(tx)
        .await?
        .ok_or(PurchaseError::Missing)?;
    Ok(Locked {
        id,
        version: row.version,
        customer_id: row.customer_id,
        confirmed_from: row.confirmed_from_version,
        owner_id: row.owner_id,
    })
}

pub(super) async fn create(tx: &Tx, actor: Uuid, d: &Draft) -> Result<Uuid> {
    let id = Uuid::now_v7();
    Purchase {
        id: Set(id),
        name: Set(d.name.clone()),
        purchase_date: Set(d.purchase_date),
        owner_id: Set(actor),
        customer_id: Set(d.customer_id),
        note: Set(d.note.clone()),
        created_by: Set(actor),
        ..Default::default()
    }
    .insert(tx)
    .await?;
    Ok(id)
}

pub(super) async fn update(tx: &Tx, p: &Locked, d: &Draft) -> Result<()> {
    Purchase {
        id: Unchanged(p.id),
        name: Set(d.name.clone()),
        purchase_date: Set(d.purchase_date),
        customer_id: Set(d.customer_id),
        note: Set(d.note.clone()),
        version: Set(p.version + 1),
        updated_at: Set(now()),
        ..Default::default()
    }
    .update(tx)
    .await?;
    // PUT 全量替换。行 ID 在用例层已按所属采购复核，重排时避免唯一位置冲突。
    Lines::delete_many()
        .filter(LineCol::PurchaseId.eq(p.id))
        .exec(tx)
        .await?;
    Ok(())
}

pub(super) async fn save_lines(
    tx: &Tx,
    id: Uuid,
    d: &Draft,
    prices: Vec<PricedLine>,
) -> Result<()> {
    let rows = d
        .lines
        .iter()
        .zip(prices)
        .zip(0_i32..)
        .map(|((input, p), index)| Item {
            id: Set(p.id),
            purchase_id: Set(id),
            position: Set(index),
            sku_code: Set(input.sku_code.clone()),
            supplier_id: Set(input.supplier_id),
            supplier_name_snapshot: Set(p.supplier_name),
            quantity: Set(input.quantity),
            unit_price: Set(p.price),
            line_amount: Set(p.amount),
            ..Default::default()
        });
    Lines::insert_many(rows).exec_without_returning(tx).await?;
    Ok(())
}

/// 一次写入所有表头及归单快照，避免按行往返。按原行、采购、供应商三者共同匹配。
pub(super) async fn assign_orders(tx: &Tx, preview: &Preview) -> Result<()> {
    let mut orders = Vec::with_capacity(preview.groups.len());
    let mut rows = Vec::new();
    for group in &preview.groups {
        let id = Uuid::now_v7();
        orders.push(Order {
            id: Set(id),
            purchase_id: Set(preview.purchase_id),
            supplier_id: Set(group.supplier_id),
            supplier_name_snapshot: Set(group.supplier_name.clone()),
            amount: Set(parse_money(&group.amount)?),
            ..Default::default()
        });
        for line in &group.lines {
            rows.push(serde_json::json!({
                "id": line.id, "order_id": id, "goods": line.goods_name,
                "category": line.goods_category_id, "sku": line.sku_name,
                "model": line.model, "unit": line.unit,
            }));
        }
    }
    Orders::insert_many(orders)
        .exec_without_returning(tx)
        .await?;
    let expected = rows.len() as u64;
    let result = tx
        .execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE purchase_lines AS l
         SET order_id = o.id, goods_name_snapshot = a.goods, goods_category_id = a.category,
             sku_name_snapshot = a.sku, model_snapshot = a.model, unit_snapshot = a.unit
         FROM jsonb_to_recordset($1::jsonb) AS a(
             id uuid, order_id uuid, goods text, category uuid, sku text, model text, unit text
         ) JOIN purchase_orders o ON o.id = a.order_id
         WHERE l.id = a.id AND l.order_id IS NULL AND l.supplier_id = o.supplier_id
           AND l.purchase_id = o.purchase_id AND o.purchase_id = $2",
            [
                serde_json::Value::Array(rows).into(),
                preview.purchase_id.into(),
            ],
        ))
        .await?;
    if result.rows_affected() != expected {
        return Err(DbErr::Custom("purchase assignment count mismatch".into()).into());
    }
    verify_totals(tx, preview).await
}

/// 从落表数据独立检查未归单行和逐单金额，包括联查遗漏的原始行。
async fn verify_totals(tx: &Tx, preview: &Preview) -> Result<()> {
    let ok: bool = tx
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT NOT EXISTS (
             SELECT 1 FROM purchase_lines WHERE purchase_id = $1 AND order_id IS NULL
         ) AND sum(o.amount) = $2 AND bool_and(o.amount = coalesce(items.subtotal, 0)) AS valid
         FROM purchase_orders o
         LEFT JOIN (
             SELECT order_id, sum(line_amount) AS subtotal
             FROM purchase_lines WHERE purchase_id = $1 GROUP BY order_id
         ) items ON items.order_id = o.id
         WHERE o.purchase_id = $1",
            [
                preview.purchase_id.into(),
                parse_money(&preview.total_amount)?.into(),
            ],
        ))
        .await?
        .ok_or_else(|| DbErr::Custom("missing purchase totals".into()))?
        .try_get("", "valid")?;
    if !ok {
        return Err(DbErr::Custom("purchase totals mismatch".into()).into());
    }
    Ok(())
}

pub(super) async fn finish(tx: &Tx, p: &Locked, actor: Uuid, total: &str) -> Result<()> {
    let at = now();
    Purchase {
        id: Unchanged(p.id),
        confirmed_from_version: Set(Some(p.version)),
        version: Set(p.version + 1),
        confirmed_by: Set(Some(actor)),
        confirmed_at: Set(Some(at)),
        updated_at: Set(at),
        total_amount: Set(Some(parse_money(total)?)),
        status: Set("confirmed".into()),
        ..Default::default()
    }
    .update(tx)
    .await?;
    Ok(())
}

pub(super) async fn order_purchase_id(tx: &Tx, order: Uuid) -> Result<Uuid> {
    let o = Orders::find_by_id(order)
        .one(tx)
        .await?
        .ok_or(PurchaseError::OrderMissing)?;
    Ok(o.purchase_id)
}

pub(super) async fn save_review(
    tx: &Tx,
    order_id: Uuid,
    actor: Uuid,
    input: &ReviewInput,
) -> Result<bool> {
    let existing = Reviews::find_by_id(order_id).one(tx).await?;
    if let Some(old) = existing {
        if input.score != old.score || input.comment != old.comment {
            Review {
                order_id: Unchanged(order_id),
                score: Set(input.score),
                comment: Set(input.comment.clone()),
                reviewer_id: Set(actor),
                updated_at: Set(now()),
                ..Default::default()
            }
            .update(tx)
            .await?;
        }
        return Ok(false);
    }
    Review {
        order_id: Set(order_id),
        score: Set(input.score),
        comment: Set(input.comment.clone()),
        reviewer_id: Set(actor),
        ..Default::default()
    }
    .insert(tx)
    .await?;
    Ok(true)
}
