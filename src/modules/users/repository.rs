//! 用户表的查询和持久化。写入使用 `SeaORM` 保存钩子维护账号时间戳和会话失效规则。

use std::time::SystemTime;

use sea_orm::{
    entity::prelude::*, ActiveValue::Set, DatabaseTransaction, IntoActiveModel, PaginatorTrait,
    QueryOrder, QuerySelect,
};

use crate::{
    database::{
        error::violates_unique_key, pagination::fetch_page, search::postgres_substring_pattern,
    },
    models::_entities::{
        sea_orm_active_enums::{UserRole as DbRole, UserStatus as DbStatus},
        users::{ActiveModel, Column, Entity, Model},
    },
    shared::pagination::PageRequest,
};

use super::{
    error::{UserError, UserResult},
    types::{
        LoginSnapshot, UpdateUser, UserProfile, UserRole, UserSearch, UserStatus, UserVisibility,
    },
};

/// 用户模块内部读取的账号记录，包含验密所需的数据。业务输出转换为专用快照。
pub(super) struct Account(Model);

impl Account {
    pub(super) const fn id(&self) -> Uuid {
        self.0.id
    }

    pub(super) fn role(&self) -> UserRole {
        self.0.role.into()
    }

    pub(super) fn status(&self) -> UserStatus {
        self.0.status.into()
    }

    pub(super) const fn updated_at_micros(&self) -> i64 {
        self.0.updated_at.timestamp_micros()
    }

    pub(super) fn verify_password(&self, password: &str) -> bool {
        self.0.verify_password(password)
    }
}

impl From<Account> for UserProfile {
    fn from(Account(user): Account) -> Self {
        Self {
            id: user.id,
            username: user.username,
            nickname: user.nickname,
            role: user.role.into(),
            status: user.status.into(),
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}

impl From<Account> for LoginSnapshot {
    fn from(Account(user): Account) -> Self {
        Self {
            id: user.id,
            username: user.username,
            nickname: user.nickname,
            updated_at_micros: user.updated_at.timestamp_micros(),
        }
    }
}

fn live() -> sea_orm::Select<Entity> {
    Entity::find().filter(Column::DeletedAt.is_null())
}

pub(super) async fn find_live(
    db: &impl ConnectionTrait,
    id: Uuid,
) -> Result<Option<Account>, DbErr> {
    live()
        .filter(Column::Id.eq(id))
        .one(db)
        .await
        .map(|user| user.map(Account))
}

pub(super) async fn lock_live_account(
    db: &DatabaseTransaction,
    id: Uuid,
) -> Result<Option<Account>, DbErr> {
    live()
        .filter(Column::Id.eq(id))
        .lock_shared()
        .one(db)
        .await
        .map(|user| user.map(Account))
}

pub(super) async fn find_by_username(
    db: &impl ConnectionTrait,
    username: &str,
) -> Result<Option<Account>, DbErr> {
    // 与活跃用户名唯一索引使用相同的数据库大小写规则。
    live()
        .filter(Expr::cust_with_values(
            "lower(username) = lower($1)",
            [username],
        ))
        .one(db)
        .await
        .map(|user| user.map(Account))
}

pub(super) async fn list(
    db: &impl ConnectionTrait,
    visibility: UserVisibility,
    filters: UserSearch,
    page: PageRequest,
) -> UserResult<(Vec<UserProfile>, u64)> {
    let mut query = live();
    if matches!(visibility, UserVisibility::RegularUsers) {
        query = query.filter(Column::Role.eq(DbRole::User));
    }
    if let Some(id) = filters.id {
        query = query.filter(Column::Id.eq(id));
    }
    if let Some(username) = filters.username {
        query = query.filter(Expr::cust_with_values(
            "username ILIKE $1 ESCAPE '!'",
            [substring_pattern(username.trim(), "username")?],
        ));
    }
    if let Some(nickname) = filters.nickname {
        query = query.filter(Expr::cust_with_values(
            "nickname ILIKE $1 ESCAPE '!'",
            [substring_pattern(nickname.trim(), "nickname")?],
        ));
    }
    if let Some(role) = filters.role {
        query = query.filter(Column::Role.eq(DbRole::from(role)));
    }
    if let Some(status) = filters.status {
        query = query.filter(Column::Status.eq(DbStatus::from(status)));
    }
    // 创建时间可能相同，UUID 作为第二排序键保证分页顺序稳定。
    let paginator = query
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
        .paginate(db, page.page_size());
    let (items, total) = fetch_page(&paginator, page).await?;
    let items = items.into_iter().map(|user| Account(user).into()).collect();
    Ok((items, total))
}

fn substring_pattern(value: &str, field: &'static str) -> UserResult<String> {
    postgres_substring_pattern(value, field)
        .map_err(|issue| UserError::InvalidParameters(vec![issue]))
}

pub(super) async fn lock_writes(db: &DatabaseTransaction) -> Result<(), DbErr> {
    // 账号写入共享此锁，串行处理撤权和最后一个启用超管的保护，同时允许普通查询。
    db.execute_unprepared("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
        .await?;
    Ok(())
}

pub(super) async fn has_another_enabled_super_admin(
    db: &DatabaseTransaction,
    id: Uuid,
) -> Result<bool, DbErr> {
    Ok(live()
        .filter(Column::Id.ne(id))
        .filter(Column::Role.eq(DbRole::SuperAdmin))
        .filter(Column::Status.eq(DbStatus::Enabled))
        .one(db)
        .await?
        .is_some())
}

pub(super) async fn insert(
    db: &DatabaseTransaction,
    username: String,
    nickname: String,
    password_hash: String,
    role: UserRole,
) -> UserResult<UserProfile> {
    // 缺省 ID 由保存钩子生成，状态沿用数据库默认值。
    let user = ActiveModel {
        username: Set(username),
        nickname: Set(nickname),
        password_hash: Set(password_hash),
        role: Set(role.into()),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_err(write_error)?;
    Ok(Account(user).into())
}

pub(super) async fn update_profile(
    db: &DatabaseTransaction,
    Account(user): Account,
    changes: UpdateUser,
) -> UserResult<UserProfile> {
    let mut active = user.into_active_model();
    if let Some(username) = changes.username {
        active.username = Set(username);
    }
    if let Some(nickname) = changes.nickname {
        active.nickname = Set(nickname);
    }
    if let Some(role) = changes.role {
        active.role = Set(role.into());
    }
    let user = active.update(db).await.map_err(write_error)?;
    Ok(Account(user).into())
}

pub(super) async fn set_status(
    db: &DatabaseTransaction,
    Account(user): Account,
    status: UserStatus,
) -> UserResult<UserProfile> {
    let mut active = user.into_active_model();
    active.status = Set(status.into());
    Ok(Account(active.update(db).await?).into())
}

pub(super) async fn soft_delete(
    db: &DatabaseTransaction,
    Account(user): Account,
) -> UserResult<()> {
    let mut active = user.into_active_model();
    // 设置删除时间后，该行退出活跃用户名唯一索引，名称可以重新使用。
    active.deleted_at = Set(Some(DateTimeUtc::from(SystemTime::now()).fixed_offset()));
    active.update(db).await?;
    Ok(())
}

pub(super) async fn set_password(
    db: &DatabaseTransaction,
    Account(user): Account,
    password_hash: String,
) -> UserResult<()> {
    let mut active = user.into_active_model();
    active.password_hash = Set(password_hash);
    active.update(db).await?;
    Ok(())
}

fn write_error(error: DbErr) -> UserError {
    if violates_unique_key(&error, "users_live_username_key") {
        UserError::DuplicateUsername
    } else {
        error.into()
    }
}

impl From<DbRole> for UserRole {
    fn from(role: DbRole) -> Self {
        match role {
            DbRole::SuperAdmin => Self::SuperAdmin,
            DbRole::Admin => Self::Admin,
            DbRole::User => Self::User,
        }
    }
}

impl From<UserRole> for DbRole {
    fn from(role: UserRole) -> Self {
        match role {
            UserRole::SuperAdmin => Self::SuperAdmin,
            UserRole::Admin => Self::Admin,
            UserRole::User => Self::User,
        }
    }
}

impl From<DbStatus> for UserStatus {
    fn from(status: DbStatus) -> Self {
        match status {
            DbStatus::Enabled => Self::Enabled,
            DbStatus::Disabled => Self::Disabled,
        }
    }
}

impl From<UserStatus> for DbStatus {
    fn from(status: UserStatus) -> Self {
        match status {
            UserStatus::Enabled => Self::Enabled,
            UserStatus::Disabled => Self::Disabled,
        }
    }
}
