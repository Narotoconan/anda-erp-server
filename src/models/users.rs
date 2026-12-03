//! 为 `SeaORM` 生成的用户实体实现局部行为，保证重新生成实体时仍保留这些规则。

use std::time::SystemTime;

use loco_rs::hash;
use sea_orm::{entity::prelude::*, ActiveValue};

use super::_entities::users::{ActiveModel, Model};

#[async_trait::async_trait]
impl ActiveModelBehavior for ActiveModel {
    async fn before_save<C>(mut self, _db: &C, insert: bool) -> Result<Self, DbErr>
    where
        C: ConnectionTrait,
    {
        if insert && self.id.is_not_set() {
            self.id = ActiveValue::Set(Uuid::now_v7());
        }
        if !insert {
            let mut updated_at = now();
            if let ActiveValue::Unchanged(previous) = &self.updated_at {
                // 在 PostgreSQL 的微秒精度下至少推进一微秒，保证旧 JWT 快照失效。
                let minimum = previous.timestamp_micros().saturating_add(1);
                if updated_at.timestamp_micros() < minimum {
                    updated_at = DateTimeUtc::from_timestamp_micros(minimum)
                        .ok_or_else(|| DbErr::Custom("Invalid user update timestamp".to_owned()))?
                        .fixed_offset();
                }
            }
            self.updated_at = ActiveValue::Set(updated_at);
        }
        Ok(self)
    }
}

impl Model {
    #[must_use]
    pub(crate) fn verify_password(&self, password: &str) -> bool {
        hash::verify_password(password, &self.password_hash)
    }
}

fn now() -> DateTimeWithTimeZone {
    DateTimeUtc::from(SystemTime::now()).fixed_offset()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn save_hook_defaults_to_uuid_v7_and_advances_a_future_timestamp() {
        let db = DatabaseConnection::default();
        let new_account: ActiveModel = Default::default();
        let inserted = new_account.before_save(&db, true).await.unwrap();
        assert_eq!(inserted.id.unwrap().get_version_num(), 7);

        let future = DateTimeUtc::from_timestamp(4_102_444_800, 123_456_000)
            .unwrap()
            .fixed_offset();
        let updated = ActiveModel {
            updated_at: ActiveValue::Unchanged(future),
            ..Default::default()
        }
        .before_save(&db, false)
        .await
        .unwrap();
        assert_eq!(
            updated.updated_at.unwrap().timestamp_micros(),
            future.timestamp_micros() + 1
        );
    }
}
