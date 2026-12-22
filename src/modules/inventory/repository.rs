//! 库存余额与不可变流水的持久化、加锁和一致性检查。

use std::{collections::BTreeSet, time::SystemTime};

use sea_orm::{
    entity::prelude::*,
    ActiveValue::{Set, Unchanged},
    DatabaseTransaction, DbBackend, QueryOrder, QuerySelect, Statement,
};

use crate::models::_entities::{
    inventory_balances::{ActiveModel as BalanceActive, Column as BalanceCol, Entity as Balances},
    inventory_movements::ActiveModel as MovementActive,
};

use super::{
    error::{InventoryError, InventoryResult},
    types::{InventoryMovementSource, MovementType},
};

fn now() -> DateTimeWithTimeZone {
    DateTimeUtc::from(SystemTime::now()).fixed_offset()
}

pub(super) struct LockedBalance {
    pub id: Uuid,
    pub quantity: i64,
}

pub(super) struct NewMovement {
    pub movement_type: MovementType,
    pub sku_code: String,
    pub production_month: Option<String>,
    pub delta_quantity: i64,
    pub balance_before: i64,
    pub balance_after: i64,
    pub goods_name_snapshot: String,
    pub goods_category_id: Uuid,
    pub sku_name_snapshot: String,
    pub model_snapshot: Option<String>,
    pub unit_snapshot: Option<String>,
    pub source: Option<InventoryMovementSource>,
    pub source_line_id: Option<Uuid>,
    pub operator_id: Uuid,
    pub business_date: Date,
    pub note: Option<String>,
}

/// 在持有上游货物/规格行锁的事务内，按稳定顺序锁定并检查指定 SKU 集合是否存在正库存。
pub async fn has_positive_stock(
    tx: &DatabaseTransaction,
    sku_codes: &[String],
) -> Result<bool, DbErr> {
    if sku_codes.is_empty() {
        return Ok(false);
    }
    let mut codes: Vec<String> = sku_codes
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    codes.sort();
    let rows = Balances::find()
        .filter(BalanceCol::SkuCode.is_in(codes))
        .order_by_asc(BalanceCol::SkuCode)
        .order_by_asc(BalanceCol::ProductionMonth)
        .lock_exclusive()
        .all(tx)
        .await?;
    Ok(rows.into_iter().any(|row| row.quantity > 0))
}

/// 按排序后的 `(sku_code, production_month)` 键确保余额行存在（用于入库/调增），并锁定返回当前余额。
pub(super) async fn ensure_and_lock_balance(
    tx: &DatabaseTransaction,
    sku_code: &str,
    production_month: Option<&str>,
    create_if_missing: bool,
) -> InventoryResult<Option<LockedBalance>> {
    if create_if_missing {
        let id = Uuid::now_v7();
        tx.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO inventory_balances (id, sku_code, production_month, quantity)
             VALUES ($1, $2, $3, 0)
             ON CONFLICT (sku_code, production_month) DO NOTHING",
            [id.into(), sku_code.into(), production_month.into()],
        ))
        .await?;
    }

    let mut query = Balances::find().filter(BalanceCol::SkuCode.eq(sku_code));
    query = match production_month {
        Some(month) => query.filter(BalanceCol::ProductionMonth.eq(month)),
        None => query.filter(BalanceCol::ProductionMonth.is_null()),
    };
    let row = query.lock_exclusive().one(tx).await?;
    Ok(row.map(|model| LockedBalance {
        id: model.id,
        quantity: model.quantity,
    }))
}

pub(super) async fn update_balance(
    tx: &DatabaseTransaction,
    id: Uuid,
    quantity: i64,
) -> InventoryResult<()> {
    BalanceActive {
        id: Unchanged(id),
        quantity: Set(quantity),
        updated_at: Set(now()),
        ..Default::default()
    }
    .update(tx)
    .await?;
    Ok(())
}

pub(super) async fn insert_movement(
    tx: &DatabaseTransaction,
    input: NewMovement,
) -> InventoryResult<(Uuid, String, DateTimeWithTimeZone)> {
    let id = Uuid::now_v7();
    let (source_type, source_id, source_code) = match input.source {
        Some(source) => (Some(source.kind), Some(source.id), Some(source.code)),
        None => (None, None, None),
    };
    let row = MovementActive {
        id: Set(id),
        movement_type: Set(input.movement_type.as_str().to_owned()),
        sku_code: Set(input.sku_code),
        production_month: Set(input.production_month),
        delta_quantity: Set(input.delta_quantity),
        balance_before: Set(input.balance_before),
        balance_after: Set(input.balance_after),
        goods_name_snapshot: Set(input.goods_name_snapshot),
        goods_category_id: Set(input.goods_category_id),
        sku_name_snapshot: Set(input.sku_name_snapshot),
        model_snapshot: Set(input.model_snapshot),
        unit_snapshot: Set(input.unit_snapshot),
        source_type: Set(source_type),
        source_id: Set(source_id),
        source_code: Set(source_code),
        source_line_id: Set(input.source_line_id),
        operator_id: Set(input.operator_id),
        business_date: Set(input.business_date),
        note: Set(input.note),
        ..Default::default()
    }
    .insert(tx)
    .await
    .map_err(InventoryError::from)?;
    Ok((row.id, row.code, row.occurred_at))
}
