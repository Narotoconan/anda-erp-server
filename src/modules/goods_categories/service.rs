//! 类目用例负责授权、树规则和事务边界。

use std::{collections::HashMap, future::Future, pin::Pin};

use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, IsolationLevel, TransactionTrait,
};
use uuid::Uuid;

use crate::{
    authentication::VerifiedSession,
    modules::{admin_write, users},
};

use super::{
    error::{GoodsCategoryError, GoodsCategoryResult},
    reference, repository,
    types::{
        CreateGoodsCategory, GoodsCategoryNode, GoodsCategoryNodeType, GoodsCategoryProfile,
        GoodsCategorySearch, GoodsCategoryStatus, UpdateGoodsCategory,
    },
    validation::{
        normalize_create, normalize_default_skus, normalize_update, require_stat_unit,
        validate_default_track_production_month,
    },
};

const MAX_DEPTH: i32 = 6;

pub async fn list(
    db: &DatabaseConnection,
    session: VerifiedSession,
    filters: GoodsCategorySearch,
) -> GoodsCategoryResult<Vec<GoodsCategoryNode>> {
    users::validate_session(db, session).await?;
    Ok(build_tree(repository::list(db, filters).await?))
}

pub async fn list_options(
    db: &DatabaseConnection,
    session: VerifiedSession,
) -> GoodsCategoryResult<Vec<GoodsCategoryNode>> {
    users::validate_session(db, session).await?;
    Ok(build_tree(repository::list_options(db).await?))
}

pub async fn get(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    users::validate_session(db, session).await?;
    get_live(db, id).await
}

pub async fn create(
    db: &DatabaseConnection,
    session: VerifiedSession,
    input: CreateGoodsCategory,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    write(db, session, move |txn| {
        Box::pin(async move {
            let input = normalize_create(input)?;
            let parent = if let Some(id) = input.parent_id {
                let parent = enabled_parent(txn, id).await?;
                if repository::parent_depth(txn, id, MAX_DEPTH).await? >= MAX_DEPTH {
                    return Err(GoodsCategoryError::DepthLimit);
                }
                Some(parent)
            } else {
                None
            };
            repository::insert(txn, input, parent.as_ref().map(|node| node.code.as_str())).await
        })
    })
    .await
}

pub async fn update(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    input: UpdateGoodsCategory,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    write(db, session, move |txn| {
        Box::pin(async move {
            let mut input = normalize_update(input)?;
            let node = get_live(txn, id).await?;
            // 省略单位时保留原值。显式清空须根据已保存的节点类型判断。
            if let Some(unit) = &input.stat_unit {
                require_stat_unit(node.node_type, unit.as_deref())?;
            }
            if let Some(defaults) = &mut input.default_skus {
                normalize_default_skus(node.node_type, defaults)?;
            }
            if let Some(track) = input.default_track_production_month {
                validate_default_track_production_month(node.node_type, track)?;
            }
            repository::update(txn, node, input).await
        })
    })
    .await
}

pub async fn set_status(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    status: GoodsCategoryStatus,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    write(db, session, move |txn| {
        Box::pin(async move {
            let node = get_live(txn, id).await?;
            // 父级实际切换才会触发级联。对已启用的父级重复提交启用时，保留单独停用的后代。
            if node.status == status {
                return Ok(node);
            }
            if status == GoodsCategoryStatus::Enabled {
                if let Some(parent_id) = node.parent_id {
                    // 启用节点的直接上级必定启用，此约束逐级保障完整路径可用。
                    enabled_parent(txn, parent_id).await?;
                }
            }
            repository::set_status(txn, &node, status).await
        })
    })
    .await
}

pub async fn delete(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> GoodsCategoryResult<()> {
    write(db, session, move |txn| {
        Box::pin(async move {
            let node = get_live(txn, id).await?;
            if node.status == GoodsCategoryStatus::Enabled {
                return Err(GoodsCategoryError::DeleteEnabled);
            }
            // 空分类也算子节点。逐级删除保证未删除后代始终可以沿上级回到根。
            if repository::has_children(txn, id).await? {
                return Err(GoodsCategoryError::HasChildren);
            }
            repository::soft_delete(txn, &node).await
        })
    })
    .await
}

async fn get_live(
    db: &impl ConnectionTrait,
    id: Uuid,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    let node = reference::get(db, id).await?;
    if node.deleted_at.is_some() {
        return Err(GoodsCategoryError::NotFound);
    }
    Ok(node)
}

async fn enabled_parent(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> GoodsCategoryResult<GoodsCategoryProfile> {
    reference::lock_enabled(txn, id, GoodsCategoryNodeType::Category)
        .await
        .map_err(|error| match error {
            GoodsCategoryError::NotFound => GoodsCategoryError::ParentNotFound,
            error => error,
        })
}

fn build_tree(nodes: Vec<GoodsCategoryNode>) -> Vec<GoodsCategoryNode> {
    // 按父 ID 分组后只按键取子列表，组内沿用数据库的排序。
    let mut by_parent = HashMap::new();
    for node in nodes {
        by_parent
            .entry(node.parent_id)
            .or_insert_with(Vec::new)
            .push(node);
    }
    take_children(&mut by_parent, None)
}

fn take_children(
    by_parent: &mut HashMap<Option<Uuid>, Vec<GoodsCategoryNode>>,
    parent_id: Option<Uuid>,
) -> Vec<GoodsCategoryNode> {
    let mut children = by_parent.remove(&parent_id).unwrap_or_default();
    for child in &mut children {
        child.children = take_children(by_parent, Some(child.id));
    }
    children
}

type WriteFuture<'a, T> = Pin<Box<dyn Future<Output = GoodsCategoryResult<T>> + Send + 'a>>;

async fn write<T: Send>(
    db: &DatabaseConnection,
    session: VerifiedSession,
    operation: impl for<'a> FnOnce(&'a DatabaseTransaction) -> WriteFuture<'a, T> + Send + 'static,
) -> GoodsCategoryResult<T> {
    db.transaction_with_config(
        move |txn| {
            Box::pin(async move {
                admin_write::authorize(txn, session, GoodsCategoryError::Forbidden).await?;
                repository::lock_writes(txn).await?;
                operation(txn).await
            })
        },
        // READ COMMITTED 让加锁后的查询看到等待期间提交的数据。
        // 例如先提交的子节点会被后续父级停用级联覆盖。
        Some(IsolationLevel::ReadCommitted),
        None,
    )
    .await
    .map_err(GoodsCategoryError::from)
}
