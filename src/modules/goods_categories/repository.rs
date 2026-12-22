//! 类目记录的查询、树路径、写锁和持久化。

use std::time::SystemTime;

use sea_orm::{
    entity::prelude::*,
    sea_query::{NullOrdering, Order},
    ActiveValue::{Set, Unchanged},
    DatabaseTransaction, DbBackend, QueryOrder, QuerySelect, Select, Statement,
};

use crate::{
    database::{error::violates_unique_key, search::postgres_substring_pattern},
    models::_entities::{
        goods_categories::{ActiveModel, Column, Entity, Model},
        sea_orm_active_enums::{
            GoodsCategoryNodeType as DbNodeType, GoodsCategoryStatus as DbStatus,
        },
    },
};

use super::{
    error::{GoodsCategoryError, GoodsCategoryResult},
    types::{
        CreateGoodsCategory, GoodsCategoryNode, GoodsCategoryNodeType, GoodsCategoryProfile,
        GoodsCategorySearch, GoodsCategoryStatus, UpdateGoodsCategory,
    },
};

#[derive(DerivePartialModel)]
#[sea_orm(entity = "Entity")]
struct TreeRow {
    id: Uuid,
    parent_id: Option<Uuid>,
    name: String,
    node_type: DbNodeType,
    status: DbStatus,
    code: String,
}

fn live() -> Select<Entity> {
    Entity::find().filter(Column::DeletedAt.is_null())
}

fn tree_order() -> Select<Entity> {
    live()
        .order_by_with_nulls(Column::SortOrder, Order::Asc, NullOrdering::Last)
        .order_by_desc(Column::CreatedAt)
        .order_by_asc(Column::Id)
}

pub(super) async fn list(
    db: &impl ConnectionTrait,
    filters: GoodsCategorySearch,
) -> GoodsCategoryResult<Vec<GoodsCategoryNode>> {
    let keyword = filters
        .keyword
        .as_deref()
        .map(|keyword| postgres_substring_pattern(keyword.trim(), "keyword"))
        .transpose()
        .map_err(|issue| GoodsCategoryError::InvalidParameters(vec![issue]))?;
    let node_type = filters
        .node_type
        .map(|kind| DbNodeType::from(kind).to_value().value.into_owned());
    let mut query = tree_order();
    if keyword.is_some() || node_type.is_some() {
        // 筛选条件仅用于直接命中的节点，沿 parent_id 补祖先时保留所有未删除的上级。
        // 因此筛选货物节点仍会保留分类祖先。一条查询使用同一快照，UNION 去除重复祖先。
        query = query.filter(Expr::cust_with_values(
            "id IN (
                WITH RECURSIVE included AS (
                    SELECT id, parent_id FROM goods_categories
                    WHERE deleted_at IS NULL
                        AND ($1::text IS NULL OR name ILIKE $1 ESCAPE '!' OR code ILIKE $1 ESCAPE '!')
                        AND ($2::text IS NULL OR node_type = $2::text::goods_category_node_type)
                    UNION
                    SELECT parent.id, parent.parent_id FROM goods_categories AS parent
                    JOIN included AS child ON parent.id = child.parent_id
                    WHERE parent.deleted_at IS NULL
                )
                SELECT id FROM included
            )",
            [keyword, node_type],
        ));
    }
    read_tree_nodes(db, query).await
}

pub(super) async fn list_options(
    db: &impl ConnectionTrait,
) -> GoodsCategoryResult<Vec<GoodsCategoryNode>> {
    // 启用节点的祖先也处于启用状态，按状态过滤后仍能组成完整路径。
    read_tree_nodes(
        db,
        tree_order().filter(Column::Status.eq(DbStatus::Enabled)),
    )
    .await
}

async fn read_tree_nodes(
    db: &impl ConnectionTrait,
    query: Select<Entity>,
) -> GoodsCategoryResult<Vec<GoodsCategoryNode>> {
    Ok(query
        .into_partial_model::<TreeRow>()
        .all(db)
        .await?
        .into_iter()
        .map(|row| GoodsCategoryNode {
            id: row.id,
            name: row.name,
            node_type: row.node_type.into(),
            status: row.status.into(),
            code: row.code,
            parent_id: row.parent_id,
            children: Vec::new(),
        })
        .collect())
}

pub(super) async fn get(
    db: &impl ConnectionTrait,
    id: Uuid,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    read_profile(Entity::find_by_id(id), db).await
}

pub(super) async fn lock_live(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    read_profile(live().filter(Column::Id.eq(id)).lock_shared(), txn).await
}

async fn read_profile(
    query: Select<Entity>,
    db: &impl ConnectionTrait,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    let node = query.one(db).await?.ok_or(GoodsCategoryError::NotFound)?;
    profile(node)
}

// 新增、删除和级联启停共用表锁，使父级停用能覆盖先提交的子节点。普通查询可读取已提交的树。
pub(super) async fn lock_writes(txn: &DatabaseTransaction) -> GoodsCategoryResult<()> {
    txn.execute_unprepared("LOCK TABLE goods_categories IN SHARE ROW EXCLUSIVE MODE")
        .await?;
    Ok(())
}

pub(super) async fn parent_depth(
    txn: &DatabaseTransaction,
    parent_id: Uuid,
    limit: i32,
) -> GoodsCategoryResult<i32> {
    // 从指定上级起计数，沿实际父子关系追溯。数到上限时即可判定新增下级会超限。
    let depth = txn
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "WITH RECURSIVE ancestors(parent_id, depth) AS (
                SELECT parent_id, 1 FROM goods_categories WHERE id = $1
                UNION ALL
                SELECT node.parent_id, child.depth + 1 FROM goods_categories AS node
                JOIN ancestors AS child ON node.id = child.parent_id WHERE child.depth < $2
            )
            SELECT max(depth) AS depth FROM ancestors",
            [parent_id.into(), limit.into()],
        ))
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("goods category ancestor depth".to_owned()))?
        .try_get("", "depth")?;
    Ok(depth)
}

pub(super) async fn has_children(txn: &DatabaseTransaction, id: Uuid) -> GoodsCategoryResult<bool> {
    Ok(live()
        .filter(Column::ParentId.eq(id))
        .select_only()
        .column(Column::Id)
        .into_tuple::<Uuid>()
        .one(txn)
        .await?
        .is_some())
}

pub(super) async fn insert(
    txn: &DatabaseTransaction,
    input: CreateGoodsCategory,
    parent_code: Option<&str>,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    // 所有节点共用序列。事务回滚也会消耗号段，编码按至少五位补零。
    let number = txn
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT nextval('goods_categories_code_seq') AS number",
        ))
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("goods category code sequence".to_owned()))?
        .try_get::<i64>("", "number")?;
    let code = parent_code.map_or_else(
        || format!("C{number:05}"),
        |parent| format!("{parent}-{number:05}"),
    );
    let node = ActiveModel {
        parent_id: Set(input.parent_id),
        name: Set(input.name),
        node_type: Set(input.node_type.into()),
        code: Set(code),
        sort_order: Set(input.sort_order),
        stat_unit: Set(input.stat_unit),
        default_skus: Set(serde_json::to_value(input.default_skus)
            .map_err(|error| DbErr::Json(error.to_string()))?),
        default_track_production_month: Set(input.default_track_production_month),
        ..Default::default()
    }
    .insert(txn)
    .await
    .map_err(write_error)?;
    profile(node)
}

pub(super) async fn update(
    txn: &DatabaseTransaction,
    node: GoodsCategoryProfile,
    input: UpdateGoodsCategory,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    let name = input.name.filter(|name| name != &node.name);
    let sort_order = input
        .sort_order
        .filter(|sort_order| *sort_order != node.sort_order);
    let stat_unit = input
        .stat_unit
        .filter(|stat_unit| stat_unit != &node.stat_unit);
    let default_skus = input
        .default_skus
        .filter(|defaults| *defaults != node.default_skus);
    let default_track_production_month = input
        .default_track_production_month
        .filter(|track| *track != node.default_track_production_month);
    if name.is_none()
        && sort_order.is_none()
        && stat_unit.is_none()
        && default_skus.is_none()
        && default_track_production_month.is_none()
    {
        return Ok(node);
    }
    let mut active = for_update(&node);
    if let Some(name) = name {
        active.name = Set(name);
    }
    if let Some(sort_order) = sort_order {
        active.sort_order = Set(sort_order);
    }
    if let Some(stat_unit) = stat_unit {
        active.stat_unit = Set(stat_unit);
    }
    if let Some(defaults) = default_skus {
        active.default_skus =
            Set(serde_json::to_value(defaults).map_err(|error| DbErr::Json(error.to_string()))?);
    }
    if let Some(track) = default_track_production_month {
        active.default_track_production_month = Set(track);
    }
    profile(active.update(txn).await.map_err(write_error)?)
}

pub(super) async fn set_status(
    txn: &DatabaseTransaction,
    node: &GoodsCategoryProfile,
    status: GoodsCategoryStatus,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    let cascade = node.node_type == GoodsCategoryNodeType::Category;
    // 递归遍历全部未删除后代，状态筛选放在最终更新中。
    // 批量更新绕过保存钩子，使用 GREATEST 保证发生变化的行的更新时间递增。
    txn.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "WITH RECURSIVE affected AS (
            SELECT id FROM goods_categories WHERE id = $1
            UNION ALL
            SELECT child.id FROM goods_categories AS child
            JOIN affected AS parent ON child.parent_id = parent.id
            WHERE $3 AND child.deleted_at IS NULL
        )
        UPDATE goods_categories AS node
        SET status = $2::text::goods_category_status,
            updated_at = GREATEST(statement_timestamp(), node.updated_at + INTERVAL '1 microsecond')
        WHERE node.id IN (SELECT id FROM affected) AND node.deleted_at IS NULL
            AND node.status <> $2::text::goods_category_status",
        [
            node.id.into(),
            DbStatus::from(status).to_value().value.into_owned().into(),
            cascade.into(),
        ],
    ))
    .await?;
    get(txn, node.id).await
}

pub(super) async fn soft_delete(
    txn: &DatabaseTransaction,
    node: &GoodsCategoryProfile,
) -> GoodsCategoryResult<()> {
    let mut active = for_update(node);
    active.deleted_at = Set(Some(DateTimeUtc::from(SystemTime::now()).fixed_offset()));
    active.update(txn).await?;
    Ok(())
}

fn for_update(node: &GoodsCategoryProfile) -> ActiveModel {
    ActiveModel {
        id: Unchanged(node.id),
        updated_at: Unchanged(node.updated_at),
        ..Default::default()
    }
}

fn write_error(error: DbErr) -> GoodsCategoryError {
    if violates_unique_key(&error, "goods_categories_live_name_key") {
        GoodsCategoryError::DuplicateName
    } else {
        error.into()
    }
}

fn profile(node: Model) -> GoodsCategoryResult<GoodsCategoryProfile> {
    Ok(GoodsCategoryProfile {
        id: node.id,
        name: node.name,
        node_type: node.node_type.into(),
        status: node.status.into(),
        code: node.code,
        parent_id: node.parent_id,
        sort_order: node.sort_order,
        stat_unit: node.stat_unit,
        default_skus: serde_json::from_value(node.default_skus)
            .map_err(|error| DbErr::Json(error.to_string()))?,
        default_track_production_month: node.default_track_production_month,
        created_at: node.created_at,
        updated_at: node.updated_at,
        deleted_at: node.deleted_at,
    })
}

impl From<DbNodeType> for GoodsCategoryNodeType {
    fn from(kind: DbNodeType) -> Self {
        match kind {
            DbNodeType::Category => Self::Category,
            DbNodeType::Goods => Self::Goods,
        }
    }
}

impl From<GoodsCategoryNodeType> for DbNodeType {
    fn from(kind: GoodsCategoryNodeType) -> Self {
        match kind {
            GoodsCategoryNodeType::Category => Self::Category,
            GoodsCategoryNodeType::Goods => Self::Goods,
        }
    }
}

impl From<DbStatus> for GoodsCategoryStatus {
    fn from(status: DbStatus) -> Self {
        match status {
            DbStatus::Enabled => Self::Enabled,
            DbStatus::Disabled => Self::Disabled,
        }
    }
}

impl From<GoodsCategoryStatus> for DbStatus {
    fn from(status: GoodsCategoryStatus) -> Self {
        match status {
            GoodsCategoryStatus::Enabled => Self::Enabled,
            GoodsCategoryStatus::Disabled => Self::Disabled,
        }
    }
}
