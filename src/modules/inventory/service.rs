//! 库存业务用例：授权、查询及统一的事务内库存记账引擎。

use std::collections::BTreeMap;

use sea_orm::{DatabaseConnection, DatabaseTransaction, TransactionTrait};
use uuid::Uuid;

use crate::{
    authentication::VerifiedSession,
    modules::{skus, users},
    shared::{pagination::PageRequest, validation::FieldIssue},
};

use super::{
    error::{InventoryError, InventoryResult},
    queries,
    repository::{self, LockedBalance, NewMovement},
    types::{
        GoodsInventory, InventoryMovementLineInput, InventoryMovementRecord,
        InventoryMovementSearch, PostMovements, SkuInventory,
    },
    validation::{normalize_movement_search, normalize_post, normalize_sku_code, validate_year},
};

pub async fn get_goods_inventory(
    db: &DatabaseConnection,
    session: VerifiedSession,
    goods_id: Uuid,
    year: Option<i32>,
) -> InventoryResult<GoodsInventory> {
    users::validate_session(db, session).await?;
    let year = year.map(validate_year).transpose()?;
    queries::goods_inventory(db, goods_id, year).await
}

pub async fn get_sku_inventory(
    db: &DatabaseConnection,
    session: VerifiedSession,
    sku_code: &str,
) -> InventoryResult<SkuInventory> {
    users::validate_session(db, session).await?;
    let code = normalize_sku_code(sku_code)
        .map_err(|issue| InventoryError::InvalidParameters(vec![issue]))?;
    queries::sku_inventory(db, &code).await
}

pub async fn list_movements(
    db: &DatabaseConnection,
    session: VerifiedSession,
    filters: InventoryMovementSearch,
    page: PageRequest,
) -> InventoryResult<(Vec<InventoryMovementRecord>, u64)> {
    users::validate_session(db, session).await?;
    let filters = normalize_movement_search(filters)?;
    queries::list_movements(db, filters, page).await
}

/// 手工过账库存变动（期初录入、盘盈调增、盘亏调减）。三种有效会话角色均可操作。
pub async fn post_manual_movements(
    db: &DatabaseConnection,
    session: VerifiedSession,
    input: PostMovements,
) -> InventoryResult<Vec<InventoryMovementRecord>> {
    let tx = db.begin().await?;
    let actor = users::validate_session_for_write(&tx, session).await?;
    let nickname = queries::operator_nickname(&tx, actor.id()).await?;
    let records = post_movements(&tx, actor.id(), nickname, input).await?;
    tx.commit().await?;
    Ok(records)
}

/// 统一事务内库存记账入口，供手工过账及后续进货/出货模块在各自事务内复用。
///
/// 加锁顺序严格遵循 `goods -> skus -> inventory_balances(sku_code, production_month)`，
/// 防止与货物开关切换、SKU 删除及并发出入库产生死锁。
pub async fn post_movements(
    tx: &DatabaseTransaction,
    actor_id: Uuid,
    actor_name: Option<String>,
    input: PostMovements,
) -> InventoryResult<Vec<InventoryMovementRecord>> {
    let input = normalize_post(input)?;
    let codes: Vec<String> = input
        .lines
        .iter()
        .map(|line| line.sku_code.clone())
        .collect();

    // 1. 按 goods -> skus 顺序加共享锁，核验 SKU 存在且未软删除，同时核验生产年月开关。
    let snapshots = skus::lock_live_for_inventory(tx, &codes).await?;
    for (index, line) in input.lines.iter().enumerate() {
        let Some(sku) = snapshots.get(&line.sku_code) else {
            return Err(InventoryError::SkuNotFound);
        };
        if sku.track_production_month && line.production_month.is_none() {
            return Err(InventoryError::InvalidLine(
                index,
                FieldIssue::new("production_month", "启用生产年月管理时为必填项"),
            ));
        }
        if !sku.track_production_month && line.production_month.is_some() {
            return Err(InventoryError::InvalidLine(
                index,
                FieldIssue::new(
                    "production_month",
                    "该货物未启用生产年月管理，不能填写生产年月",
                ),
            ));
        }
    }

    // 2. 按 (sku_code ASC, production_month ASC NULLS FIRST) 排序后逐键加排他锁，消除死锁。
    let is_increase = input.movement_type.is_increase();
    let locked = lock_balances_in_order(tx, &input.lines, is_increase).await?;

    // 3. 逐行校验余量与溢出，更新余额并追加不可变流水。
    let mut results = Vec::with_capacity(input.lines.len());
    for (index, balance) in locked {
        let line = &input.lines[index];
        let sku = &snapshots[&line.sku_code];
        let record =
            apply_movement_line(tx, &input, line, sku, balance, actor_id, actor_name.clone())
                .await?;
        results.push(record);
    }

    Ok(results)
}

async fn lock_balances_in_order(
    tx: &DatabaseTransaction,
    lines: &[InventoryMovementLineInput],
    create_if_missing: bool,
) -> InventoryResult<Vec<(usize, Option<LockedBalance>)>> {
    let mut order: BTreeMap<(String, Option<String>), usize> = BTreeMap::new();
    for (index, line) in lines.iter().enumerate() {
        order.insert(
            (line.sku_code.clone(), line.production_month.clone()),
            index,
        );
    }
    let mut locked = Vec::with_capacity(lines.len());
    for ((sku_code, production_month), index) in order {
        let balance = repository::ensure_and_lock_balance(
            tx,
            &sku_code,
            production_month.as_deref(),
            create_if_missing,
        )
        .await?;
        locked.push((index, balance));
    }
    locked.sort_by_key(|(index, _)| *index);
    Ok(locked)
}

async fn apply_movement_line(
    tx: &DatabaseTransaction,
    input: &PostMovements,
    line: &InventoryMovementLineInput,
    sku: &skus::SkuInventorySnapshot,
    balance: Option<LockedBalance>,
    actor_id: Uuid,
    actor_name: Option<String>,
) -> InventoryResult<InventoryMovementRecord> {
    let delta = if input.movement_type.is_increase() {
        line.quantity
    } else {
        line.quantity
            .checked_neg()
            .ok_or(InventoryError::QuantityOverflow)?
    };
    let balance = balance.ok_or(InventoryError::InsufficientStock)?;
    let balance_before = balance.quantity;
    let balance_after = balance_before
        .checked_add(delta)
        .ok_or(InventoryError::QuantityOverflow)?;
    if balance_after < 0 {
        return Err(InventoryError::InsufficientStock);
    }

    repository::update_balance(tx, balance.id, balance_after).await?;
    let note = line.note.clone().or_else(|| input.note.clone());
    let (id, code, occurred_at) = repository::insert_movement(
        tx,
        NewMovement {
            movement_type: input.movement_type,
            sku_code: line.sku_code.clone(),
            production_month: line.production_month.clone(),
            delta_quantity: delta,
            balance_before,
            balance_after,
            goods_name_snapshot: sku.goods_name.clone(),
            goods_category_id: sku.goods_category_id,
            sku_name_snapshot: sku.sku_name.clone(),
            model_snapshot: sku.model.clone(),
            unit_snapshot: sku.stat_unit.clone(),
            source: input.source.clone(),
            source_line_id: line.source_line_id,
            operator_id: actor_id,
            business_date: input.business_date,
            note: note.clone(),
        },
    )
    .await?;

    Ok(InventoryMovementRecord {
        id,
        code,
        movement_type: input.movement_type,
        sku_code: line.sku_code.clone(),
        production_month: line.production_month.clone(),
        delta_quantity: delta,
        balance_before,
        balance_after,
        goods_name: sku.goods_name.clone(),
        goods_category_id: sku.goods_category_id,
        sku_name: sku.sku_name.clone(),
        model: sku.model.clone(),
        unit_snapshot: sku.stat_unit.clone(),
        stat_unit: sku.stat_unit.clone(),
        source_type: input.source.as_ref().map(|s| s.kind.clone()),
        source_id: input.source.as_ref().map(|s| s.id),
        source_code: input.source.as_ref().map(|s| s.code.clone()),
        source_line_id: line.source_line_id,
        operator_id: actor_id,
        operator_name: actor_name,
        business_date: input.business_date,
        occurred_at,
        note,
    })
}
