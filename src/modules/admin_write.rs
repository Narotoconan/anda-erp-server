//! 品牌、供应商和客户的管理员写事务。

use std::{error::Error, future::Future, pin::Pin};

use sea_orm::{DatabaseConnection, DatabaseTransaction, DbErr, TransactionError, TransactionTrait};

use crate::authentication::VerifiedSession;

use super::users::{self, SessionError};

type WriteFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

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
            // 账号撤权和档案写入按取得账号行锁的顺序生效。档案锁在账号锁之后获取。
            let actor = users::validate_session_for_write(txn, session).await?;
            if !actor.role().is_admin_or_super_admin() {
                return Err(forbidden);
            }
            operation(txn).await
        })
    })
    .await
    .map_err(|error| match error {
        TransactionError::Connection(error) => error.into(),
        TransactionError::Transaction(error) => error,
    })
}
