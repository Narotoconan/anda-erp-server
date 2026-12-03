//! 数据库错误保留原始错误链，对日志仅公开操作类别和 SQLSTATE。

use std::fmt;

use sea_orm::{sqlx::error::DatabaseError, DbErr, RuntimeErr};
use thiserror::Error;

#[derive(Debug, Error)]
pub struct DatabaseFailure(#[from] DbErr);

impl fmt::Display for DatabaseFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (operation, error) = match &self.0 {
            DbErr::Conn(error) => ("database connection", error),
            DbErr::Exec(error) => ("database execution", error),
            DbErr::Query(error) => ("database query", error),
            DbErr::ConnectionAcquire(_) => {
                return f.write_str("database connection acquisition failed")
            }
            _ => return f.write_str("database operation failed"),
        };
        write!(f, "{operation} failed")?;
        if let RuntimeErr::SqlxError(source) = error {
            if let Some(code) = source.as_database_error().and_then(DatabaseError::code) {
                write!(f, " (SQLSTATE {code})")?;
            }
        }
        Ok(())
    }
}

pub fn violates_unique_key(error: &DbErr, key: &str) -> bool {
    match error {
        DbErr::Exec(RuntimeErr::SqlxError(source))
        | DbErr::Query(RuntimeErr::SqlxError(source)) => source
            .as_database_error()
            .is_some_and(|source| source.is_unique_violation() && source.constraint() == Some(key)),
        _ => false,
    }
}
