//! 基础档案共用的管理员写事务。

use std::{error::Error, future::Future, pin::Pin};

use sea_orm::{DatabaseConnection, DatabaseTransaction, DbErr, TransactionError, TransactionTrait};

use crate::authentication::VerifiedSession;

use super::users::{self, SessionError};

type WriteFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// 先锁定操作者账号并复核管理权限，再由各模块取得档案行锁或类目表锁。
pub(super) async fn authorize<E: From<SessionError>>(
    txn: &DatabaseTransaction,
    session: VerifiedSession,
    forbidden: E,
) -> Result<(), E> {
    let actor = users::validate_session_for_write(txn, session).await?;
    if !actor.role().is_admin_or_super_admin() {
        return Err(forbidden);
    }
    Ok(())
}

pub(super) async fn run<T, E>(
    db: &DatabaseConnection,
    session: VerifiedSession,
    forbidden: E,
    operation: impl for<'a> FnOnce(&'a DatabaseTransaction) -> WriteFuture<'a, T, E> + Send + 'static,
) -> Result<T, E>
where
    T: Send,
    E: Error + From<SessionError> + From<DbErr> + Send + 'static,
{
    db.transaction(move |txn| {
        Box::pin(async move {
            authorize(txn, session, forbidden).await?;
            operation(txn).await
        })
    })
    .await
    .map_err(|error| match error {
        TransactionError::Connection(error) => error.into(),
        TransactionError::Transaction(error) => error,
    })
}
