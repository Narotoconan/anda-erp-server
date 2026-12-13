//! 客户档案查询、持久化和行锁。

use std::time::SystemTime;

use sea_orm::{
    entity::prelude::*,
    ActiveValue::{Set, Unchanged},
    DatabaseTransaction, PaginatorTrait, QueryOrder, QuerySelect,
};

use crate::{
    database::{
        error::violates_unique_key, pagination::fetch_page, search::postgres_substring_pattern,
    },
    models::_entities::{
        customers::{ActiveModel, Column, Entity, Model},
        sea_orm_active_enums::{CustomerStatus as DbStatus, CustomerType as DbType},
    },
    shared::pagination::PageRequest,
};

use super::{
    error::{CustomerError, CustomerResult},
    types::{
        CustomerDetails, CustomerOption, CustomerProfile, CustomerSearch, CustomerStatus,
        CustomerType,
    },
};

fn live() -> sea_orm::Select<Entity> {
    Entity::find().filter(Column::DeletedAt.is_null())
}

fn ordered_live() -> sea_orm::Select<Entity> {
    live()
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
}

pub(super) async fn list(
    db: &impl ConnectionTrait,
    filters: CustomerSearch,
    page: PageRequest,
) -> CustomerResult<(Vec<CustomerProfile>, u64)> {
    let mut query = ordered_live();
    if let Some(keyword) = filters.keyword {
        let pattern = postgres_substring_pattern(keyword.trim(), "keyword")
            .map_err(|issue| CustomerError::InvalidParameters(vec![issue]))?;
        query = query.filter(Expr::cust_with_values(
            "(name ILIKE $1 ESCAPE '!' OR code ILIKE $1 ESCAPE '!')",
            [pattern],
        ));
    }
    if let Some(customer_type) = filters.customer_type {
        query = query.filter(Column::CustomerType.eq(DbType::from(customer_type)));
    }
    if let Some(status) = filters.status {
        query = query.filter(Column::Status.eq(DbStatus::from(status)));
    }
    let paginator = query.paginate(db, page.page_size());
    let (items, total) = fetch_page(&paginator, page).await?;
    let items = items
        .into_iter()
        .map(profile)
        .collect::<CustomerResult<_>>()?;
    Ok((items, total))
}

pub(super) async fn list_options(db: &impl ConnectionTrait) -> CustomerResult<Vec<CustomerOption>> {
    let rows = ordered_live()
        .filter(Column::Status.eq(DbStatus::Enabled))
        .select_only()
        .columns([Column::Id, Column::Name, Column::CustomerType])
        .into_tuple::<(Uuid, String, DbType)>()
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, customer_type)| CustomerOption {
            id,
            name,
            customer_type: customer_type.into(),
        })
        .collect())
}

pub(super) async fn get(db: &impl ConnectionTrait, id: Uuid) -> CustomerResult<CustomerProfile> {
    profile(
        live()
            .filter(Column::Id.eq(id))
            .one(db)
            .await?
            .ok_or(CustomerError::NotFound)?,
    )
}

pub(super) async fn lock_live(
    txn: &DatabaseTransaction,
    id: Uuid,
) -> CustomerResult<CustomerProfile> {
    profile(
        live()
            .filter(Column::Id.eq(id))
            .lock_exclusive()
            .one(txn)
            .await?
            .ok_or(CustomerError::NotFound)?,
    )
}

pub(super) async fn insert(
    txn: &DatabaseTransaction,
    details: CustomerDetails,
) -> CustomerResult<CustomerProfile> {
    let active = with_details(<ActiveModel as Default>::default(), details)?;
    profile(active.insert(txn).await.map_err(write_error)?)
}

pub(super) async fn update(
    txn: &DatabaseTransaction,
    current: &CustomerProfile,
    details: CustomerDetails,
) -> CustomerResult<CustomerProfile> {
    let active = with_details(for_update(current), details)?;
    profile(active.update(txn).await.map_err(write_error)?)
}

pub(super) async fn set_status(
    txn: &DatabaseTransaction,
    current: &CustomerProfile,
    status: CustomerStatus,
) -> CustomerResult<CustomerProfile> {
    let mut active = for_update(current);
    active.status = Set(status.into());
    profile(active.update(txn).await?)
}

pub(super) async fn soft_delete(
    txn: &DatabaseTransaction,
    current: &CustomerProfile,
) -> CustomerResult<()> {
    let mut active = for_update(current);
    active.deleted_at = Set(Some(DateTimeUtc::from(SystemTime::now()).fixed_offset()));
    active.update(txn).await?;
    Ok(())
}

fn for_update(current: &CustomerProfile) -> ActiveModel {
    ActiveModel {
        id: Unchanged(current.id),
        updated_at: Unchanged(current.updated_at),
        ..Default::default()
    }
}

fn with_details(mut active: ActiveModel, details: CustomerDetails) -> CustomerResult<ActiveModel> {
    active.name = Set(details.name);
    active.customer_type = Set(details.customer_type.into());
    active.contacts =
        Set(serde_json::to_value(details.contacts)
            .map_err(|error| DbErr::Json(error.to_string()))?);
    Ok(active)
}

fn profile(model: Model) -> CustomerResult<CustomerProfile> {
    Ok(CustomerProfile {
        id: model.id,
        code: model.code,
        status: model.status.into(),
        details: CustomerDetails {
            name: model.name,
            customer_type: model.customer_type.into(),
            contacts: serde_json::from_value(model.contacts)
                .map_err(|error| DbErr::Json(error.to_string()))?,
        },
        created_at: model.created_at,
        updated_at: model.updated_at,
    })
}

fn write_error(error: DbErr) -> CustomerError {
    // 同一索引检查新增、改名及转为单位的并发写入。
    if violates_unique_key(&error, "customers_live_organization_name_key") {
        CustomerError::DuplicateName
    } else {
        error.into()
    }
}

impl From<DbType> for CustomerType {
    fn from(customer_type: DbType) -> Self {
        match customer_type {
            DbType::Organization => Self::Organization,
            DbType::Individual => Self::Individual,
        }
    }
}

impl From<CustomerType> for DbType {
    fn from(customer_type: CustomerType) -> Self {
        match customer_type {
            CustomerType::Organization => Self::Organization,
            CustomerType::Individual => Self::Individual,
        }
    }
}

impl From<DbStatus> for CustomerStatus {
    fn from(status: DbStatus) -> Self {
        match status {
            DbStatus::Enabled => Self::Enabled,
            DbStatus::Disabled => Self::Disabled,
        }
    }
}

impl From<CustomerStatus> for DbStatus {
    fn from(status: CustomerStatus) -> Self {
        match status {
            CustomerStatus::Enabled => Self::Enabled,
            CustomerStatus::Disabled => Self::Disabled,
        }
    }
}

pub(in crate::modules) async fn lock_reference(
    tx: &DatabaseTransaction,
    id: Uuid,
) -> Result<Option<bool>, DbErr> {
    Ok(Entity::find_by_id(id)
        .filter(Column::DeletedAt.is_null())
        .lock_shared()
        .one(tx)
        .await?
        .map(|row| row.status == DbStatus::Enabled))
}
