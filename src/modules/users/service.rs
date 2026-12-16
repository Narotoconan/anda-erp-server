//! 用户会话、操作权限和写入事务由本模块统一处理。

use std::{future::Future, pin::Pin};

use loco_rs::hash;
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, TransactionError, TransactionTrait,
};
use tokio::{sync::Semaphore, task::spawn_blocking};
use uuid::Uuid;

use crate::{authentication::VerifiedSession, shared::pagination::PageRequest};

use super::{
    error::{SessionError, UserError, UserResult},
    repository::{self, Account},
    types::{
        CreateUser, LoginSnapshot, SetPassword, UpdateUser, UserProfile, UserRole, UserSearch,
        UserStatus, UserVisibility,
    },
    validation::{normalize_username, validate_names, validate_new_password},
};

// Argon2 同时消耗 CPU 和内存。登录、建号和改密共用进程内的并发限额。
static PASSWORD_JOBS: Semaphore = Semaphore::const_new(2);

/// 数据库本次会话校验读取到的账号身份。写入时须在持锁事务内重新校验。
pub struct Actor {
    id: Uuid,
    role: UserRole,
}

impl Actor {
    pub(crate) const fn id(&self) -> Uuid {
        self.id
    }

    pub(crate) const fn role(&self) -> UserRole {
        self.role
    }

    fn can_manage(&self, role: UserRole) -> bool {
        self.role() == UserRole::SuperAdmin
            || (self.role() == UserRole::Admin && role == UserRole::User)
    }
    fn from_account(account: &Account) -> Self {
        Self {
            id: account.id(),
            role: account.role(),
        }
    }
}

// 需要用户资料或验密时复用这次读取，避免校验通过后再次查询账号。
async fn session_account(
    db: &impl ConnectionTrait,
    session: VerifiedSession,
) -> Result<Account, SessionError> {
    check_session(repository::find_live(db, session.id()).await?, session)
}

fn check_session(
    account: Option<Account>,
    session: VerifiedSession,
) -> Result<Account, SessionError> {
    let account = account.ok_or(SessionError::NotFound)?;
    if account.status() != UserStatus::Enabled
        || account.updated_at_micros() != session.updated_at_micros()
    {
        return Err(SessionError::Invalid);
    }
    Ok(account)
}

/// 以数据库当前记录核对已验签会话，返回账号 ID 和当前角色。
pub async fn validate_session(
    db: &impl ConnectionTrait,
    session: VerifiedSession,
) -> Result<Actor, SessionError> {
    Ok(Actor::from_account(&session_account(db, session).await?))
}

/// 跨模块写入先锁定操作者，再锁业务记录，使撤权与写入按取得账号保护的顺序生效。
pub async fn validate_session_for_write(
    db: &DatabaseTransaction,
    session: VerifiedSession,
) -> Result<Actor, SessionError> {
    let account = repository::lock_live_account(db, session.id()).await?;
    Ok(Actor::from_account(&check_session(account, session)?))
}

pub async fn login(
    db: &DatabaseConnection,
    username: &str,
    password: String,
) -> UserResult<LoginSnapshot> {
    // 用户名无效、账号缺失、禁用或验密失败统一映射为登录失败。
    let username = normalize_username(username).map_err(|_| UserError::InvalidCredentials)?;
    let account = repository::find_by_username(db, &username)
        .await?
        .ok_or(UserError::InvalidCredentials)?;
    if account.status() != UserStatus::Enabled {
        return Err(UserError::InvalidCredentials);
    }
    // 历史密码按已存哈希验证，新密码规则仅用于建号和改密。
    let (account, verified) = verify_password(account, password).await?;
    if !verified {
        return Err(UserError::InvalidCredentials);
    }
    Ok(account.into())
}

pub async fn current_user(
    db: &DatabaseConnection,
    session: VerifiedSession,
) -> Result<UserProfile, SessionError> {
    Ok(session_account(db, session).await?.into())
}

pub async fn list_users(
    db: &DatabaseConnection,
    session: VerifiedSession,
    filters: UserSearch,
    page: PageRequest,
) -> UserResult<(Vec<UserProfile>, u64)> {
    let actor: Actor = validate_session(db, session).await?;
    let visibility = match actor.role() {
        UserRole::SuperAdmin => UserVisibility::All,
        UserRole::Admin => UserVisibility::RegularUsers,
        UserRole::User => return Err(UserError::Forbidden),
    };
    repository::list(db, visibility, filters, page).await
}

pub async fn get_user(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> UserResult<UserProfile> {
    let account = session_account(db, session).await?;
    let actor = Actor::from_account(&account);
    if actor.id() == id {
        return Ok(account.into());
    }
    // 先确认目标存在，再检查查看权限，沿用接口的错误返回顺序。
    let target = find_target(db, id).await?;
    if !actor.can_manage(target.role()) {
        return Err(UserError::Forbidden);
    }
    Ok(target.into())
}

enum CreateAccess {
    Session(VerifiedSession),
    Cli,
}

pub async fn create_user(
    db: &DatabaseConnection,
    session: VerifiedSession,
    params: CreateUser,
) -> UserResult<UserProfile> {
    create(db, CreateAccess::Session(session), params).await
}

/// 由 Loco 注册的运维任务调用，可用于初始化首个超管账号。
pub async fn create_user_from_cli(
    db: &DatabaseConnection,
    params: CreateUser,
) -> UserResult<UserProfile> {
    create(db, CreateAccess::Cli, params).await
}

async fn create(
    db: &DatabaseConnection,
    access: CreateAccess,
    params: CreateUser,
) -> UserResult<UserProfile> {
    // 建号先校验名称。角色授权和密码校验在获得写锁后按原顺序执行。
    let username = params.username.trim().to_owned();
    let nickname = params.nickname.trim().to_owned();
    validate_names(Some(&username), Some(&nickname))?;
    write(db, move |txn| {
        Box::pin(async move {
            if let CreateAccess::Session(session) = access {
                let actor = validate_session(txn, session).await?;
                if !actor.can_manage(params.role) {
                    return Err(UserError::Forbidden);
                }
            }
            let password_hash = new_password_hash(params.password, "password").await?;
            repository::insert(txn, username, nickname, password_hash, params.role).await
        })
    })
    .await
}

pub async fn update_user(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    mut params: UpdateUser,
) -> UserResult<UserProfile> {
    write(db, move |txn| {
        Box::pin(async move {
            let (actor, target) = managed_target(txn, session, id).await?;
            if params.username.is_none() && params.nickname.is_none() && params.role.is_none() {
                return Err(UserError::invalid_field(
                    "请求体",
                    "须至少提供 username、nickname 或 role 中的一项",
                ));
            }
            if let Some(role) = params.role {
                if !actor.can_manage(role) {
                    return Err(UserError::Forbidden);
                }
                if role != UserRole::SuperAdmin {
                    require_another_super_admin(txn, &target).await?;
                }
            }
            params.username = params.username.map(|username| username.trim().to_owned());
            params.nickname = params.nickname.map(|nickname| nickname.trim().to_owned());
            validate_names(params.username.as_deref(), params.nickname.as_deref())?;
            repository::update_profile(txn, target, params).await
        })
    })
    .await
}

pub async fn set_user_status(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    status: UserStatus,
) -> UserResult<UserProfile> {
    write(db, move |txn| {
        Box::pin(async move {
            let (_, target) = managed_target(txn, session, id).await?;
            if status == target.status() {
                // 重复设置沿用原时间戳，避免触发保存钩子及会话失效。
                return Ok(target.into());
            }
            if status == UserStatus::Disabled {
                require_another_super_admin(txn, &target).await?;
            }
            repository::set_status(txn, target, status).await
        })
    })
    .await
}

pub async fn delete_user(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
) -> UserResult<()> {
    write(db, move |txn| {
        Box::pin(async move {
            let (_, target) = managed_target(txn, session, id).await?;
            if target.status() != UserStatus::Disabled {
                return Err(UserError::DeleteEnabled);
            }
            repository::soft_delete(txn, target).await
        })
    })
    .await
}

pub async fn set_user_password(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    params: SetPassword,
) -> UserResult<()> {
    write(db, move |txn| {
        Box::pin(async move {
            let account = session_account(txn, session).await?;
            let actor = Actor::from_account(&account);
            let target = if actor.id() == id {
                // 本人改密沿用本次会话校验读到的账号，在锁内验证旧密码。
                let old_password = params
                    .old_password
                    .ok_or_else(|| UserError::invalid_field("old_password", "为必填项"))?;
                let (account, verified) = verify_password(account, old_password).await?;
                if !verified {
                    return Err(UserError::InvalidOldPassword);
                }
                account
            } else {
                let target = find_target(txn, id).await?;
                if actor.role() != UserRole::SuperAdmin {
                    return Err(UserError::Forbidden);
                }
                target
            };
            let password_hash = new_password_hash(params.new_password, "new_password").await?;
            repository::set_password(txn, target, password_hash).await
        })
    })
    .await
}

async fn find_target(db: &impl ConnectionTrait, id: Uuid) -> UserResult<Account> {
    repository::find_live(db, id)
        .await?
        .ok_or(UserError::NotFound)
}

async fn managed_target(
    db: &DatabaseTransaction,
    session: VerifiedSession,
    id: Uuid,
) -> UserResult<(Actor, Account)> {
    let actor = validate_session(db, session).await?;
    let target = find_target(db, id).await?;
    if !actor.can_manage(target.role()) {
        return Err(UserError::Forbidden);
    }
    Ok((actor, target))
}

async fn require_another_super_admin(db: &DatabaseTransaction, target: &Account) -> UserResult<()> {
    // 降级或停用启用超管时共用此检查，并由同一把写锁保护。
    if target.role() == UserRole::SuperAdmin
        && target.status() == UserStatus::Enabled
        && !repository::has_another_enabled_super_admin(db, target.id()).await?
    {
        return Err(UserError::LastSuperAdmin);
    }
    Ok(())
}

type WriteFuture<'txn, T> = Pin<Box<dyn Future<Output = UserResult<T>> + Send + 'txn>>;

async fn write<T: Send>(
    db: &DatabaseConnection,
    operation: impl for<'txn> FnOnce(&'txn DatabaseTransaction) -> WriteFuture<'txn, T> + Send + 'static,
) -> UserResult<T> {
    db.transaction(move |txn| {
        Box::pin(async move {
            // 锁先于操作者和目标的读取，使排队中的请求看到前一笔已提交的撤权结果。
            repository::lock_writes(txn).await?;
            operation(txn).await
        })
    })
    .await
    .map_err(|error| match error {
        TransactionError::Connection(error) => error.into(),
        TransactionError::Transaction(error) => error,
    })
}

async fn new_password_hash(password: String, field: &'static str) -> UserResult<String> {
    validate_new_password(&password, field)?;
    compute_password(move || {
        hash::hash_password(&password).map_err(|_| UserError::PasswordComputation)
    })
    .await?
}

async fn verify_password(account: Account, password: String) -> UserResult<(Account, bool)> {
    compute_password(move || {
        let verified = account.verify_password(&password);
        (account, verified)
    })
    .await
}

async fn compute_password<T: Send + 'static>(
    operation: impl FnOnce() -> T + Send + 'static,
) -> UserResult<T> {
    let permit = PASSWORD_JOBS
        .acquire()
        .await
        .map_err(|_| UserError::PasswordComputation)?;
    spawn_blocking(move || {
        // 请求取消后阻塞任务仍可能继续运行，限额在计算结束后才释放。
        let _permit = permit;
        operation()
    })
    .await
    .map_err(|_| UserError::PasswordComputation)
}

#[cfg(test)]
mod tests {
    use super::{new_password_hash, UserError};

    #[tokio::test]
    async fn rejects_passwords_outside_the_new_password_range() {
        for invalid in ["abc12", &format!("{}A1", "甲".repeat(63))] {
            assert!(matches!(
                new_password_hash(invalid.to_owned(), "new_password").await,
                Err(UserError::InvalidParameters(_))
            ));
        }
    }
}
