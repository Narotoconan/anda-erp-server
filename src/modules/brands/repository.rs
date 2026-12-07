//! 品牌表的查询、行锁、写入和约束错误映射。

use std::time::SystemTime;

use sea_orm::{
    entity::prelude::*, sea_query::LockType, ActiveValue::Set, DatabaseTransaction,
    IntoActiveModel, PaginatorTrait, QueryOrder, QuerySelect,
};

use crate::{
    database::{
        error::violates_unique_key, pagination::fetch_page, search::postgres_substring_pattern,
    },
    models::_entities::{
        brands::{ActiveModel, Column, Entity, Model},
        sea_orm_active_enums::BrandStatus as DbStatus,
    },
    modules::AssociationOption,
    shared::pagination::PageRequest,
};

use super::{
    error::{BrandError, BrandResult},
    types::{BrandProfile, BrandSearch, BrandStatus, CreateBrand, UpdateBrand},
};

pub(super) struct Brand(Model);

impl Brand {
    pub(super) fn status(&self) -> BrandStatus {
        self.0.status.into()
    }
}

impl From<Brand> for BrandProfile {
    fn from(Brand(brand): Brand) -> Self {
        Self {
            id: brand.id,
            name: brand.name,
            company_name: brand.company_name,
            code: brand.code,
            status: brand.status.into(),
            remark: brand.remark,
            created_at: brand.created_at,
            updated_at: brand.updated_at,
        }
    }
}

// 管理查询和关联选项共用软删除筛选，由调用方决定是否保留停用档案。
fn live() -> sea_orm::Select<Entity> {
    Entity::find().filter(Column::DeletedAt.is_null())
}

pub(super) async fn list(
    db: &impl ConnectionTrait,
    filters: BrandSearch,
    page: PageRequest,
) -> BrandResult<(Vec<BrandProfile>, u64)> {
    let mut query = live();
    if let Some(keyword) = filters.keyword {
        let pattern = postgres_substring_pattern(keyword.trim(), "keyword")
            .map_err(|issue| BrandError::InvalidParameters(vec![issue]))?;
        query = query.filter(Expr::cust_with_values(
            "(name ILIKE $1 ESCAPE '!' OR company_name ILIKE $1 ESCAPE '!'
              OR code ILIKE $1 ESCAPE '!' OR remark ILIKE $1 ESCAPE '!')",
            [pattern],
        ));
    }
    if let Some(status) = filters.status {
        query = query.filter(Column::Status.eq(DbStatus::from(status)));
    }
    let paginator = query
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
        .paginate(db, page.page_size());
    let (items, total) = fetch_page(&paginator, page).await?;
    let items = items.into_iter().map(|brand| Brand(brand).into()).collect();
    Ok((items, total))
}

pub(super) async fn list_options(db: &impl ConnectionTrait) -> BrandResult<Vec<AssociationOption>> {
    live()
        .filter(Column::Status.eq(DbStatus::Enabled))
        .select_only()
        .columns([Column::Id, Column::Name])
        .order_by_desc(Column::CreatedAt)
        .order_by_asc(Column::Name)
        .into_model::<AssociationOption>()
        .all(db)
        .await
        .map_err(BrandError::from)
}

pub(super) async fn get(db: &impl ConnectionTrait, id: Uuid) -> BrandResult<BrandProfile> {
    live()
        .filter(Column::Id.eq(id))
        .one(db)
        .await?
        .map(|brand| Brand(brand).into())
        .ok_or(BrandError::NotFound)
}

// 编辑、启停和删除共用此行锁，状态判断以取锁后读到的记录为准。
pub(super) async fn lock_live(txn: &DatabaseTransaction, id: Uuid) -> BrandResult<Brand> {
    lock_reference(txn, id, LockType::Update)
        .await?
        .ok_or(BrandError::NotFound)
}

pub(super) async fn lock_reference(
    txn: &DatabaseTransaction,
    id: Uuid,
    lock: LockType,
) -> Result<Option<Brand>, DbErr> {
    let brand = live().filter(Column::Id.eq(id)).lock(lock).one(txn).await?;
    Ok(brand.map(Brand))
}

pub(super) async fn insert(
    txn: &DatabaseTransaction,
    input: CreateBrand,
) -> BrandResult<BrandProfile> {
    let brand = ActiveModel {
        name: Set(input.name),
        company_name: Set(input.company_name),
        remark: Set(input.remark),
        ..Default::default()
    }
    .insert(txn)
    .await
    .map_err(write_error)?;
    Ok(Brand(brand).into())
}

pub(super) async fn update(
    txn: &DatabaseTransaction,
    Brand(brand): Brand,
    input: UpdateBrand,
) -> BrandResult<BrandProfile> {
    let name = input.name.filter(|name| name != &brand.name);
    let company_name = input
        .company_name
        .filter(|name| name != &brand.company_name);
    let remark = input.remark.filter(|remark| remark != &brand.remark);
    if name.is_none() && company_name.is_none() && remark.is_none() {
        return Ok(Brand(brand).into());
    }
    let mut active = brand.into_active_model();
    if let Some(name) = name {
        active.name = Set(name);
    }
    if let Some(company_name) = company_name {
        active.company_name = Set(company_name);
    }
    if let Some(remark) = remark {
        active.remark = Set(remark);
    }
    let brand = active.update(txn).await.map_err(write_error)?;
    Ok(Brand(brand).into())
}

pub(super) async fn set_status(
    txn: &DatabaseTransaction,
    Brand(brand): Brand,
    status: BrandStatus,
) -> BrandResult<BrandProfile> {
    let mut active = brand.into_active_model();
    active.status = Set(status.into());
    Ok(Brand(active.update(txn).await?).into())
}

// 保留原档案和 ID，供既有关联继续引用。
pub(super) async fn soft_delete(txn: &DatabaseTransaction, Brand(brand): Brand) -> BrandResult<()> {
    let mut active = brand.into_active_model();
    active.deleted_at = Set(Some(DateTimeUtc::from(SystemTime::now()).fixed_offset()));
    active.update(txn).await?;
    Ok(())
}

// 由唯一索引裁决并发重名，按索引名识别品牌名称和企业名称的冲突。
fn write_error(error: DbErr) -> BrandError {
    if violates_unique_key(&error, "brands_live_name_key") {
        BrandError::DuplicateName
    } else if violates_unique_key(&error, "brands_live_company_name_key") {
        BrandError::DuplicateCompanyName
    } else {
        error.into()
    }
}

impl From<DbStatus> for BrandStatus {
    fn from(status: DbStatus) -> Self {
        match status {
            DbStatus::Enabled => Self::Enabled,
            DbStatus::Disabled => Self::Disabled,
        }
    }
}

impl From<BrandStatus> for DbStatus {
    fn from(status: BrandStatus) -> Self {
        match status {
            BrandStatus::Enabled => Self::Enabled,
            BrandStatus::Disabled => Self::Disabled,
        }
    }
}
