use sea_orm_migration::{
    prelude::*,
    sea_orm::{DbBackend, Statement},
};
use uuid::Uuid;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "ALTER TABLE users
                    DROP COLUMN api_key,
                    DROP COLUMN reset_token,
                    DROP COLUMN reset_sent_at,
                    DROP COLUMN email_verification_token,
                    DROP COLUMN email_verification_sent_at,
                    DROP COLUMN email_verified_at,
                    DROP COLUMN magic_link_token,
                    DROP COLUMN magic_link_expiration",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared(
            "ALTER TABLE users
                ADD COLUMN api_key varchar,
                ADD COLUMN reset_token varchar,
                ADD COLUMN reset_sent_at timestamptz,
                ADD COLUMN email_verification_token varchar,
                ADD COLUMN email_verification_sent_at timestamptz,
                ADD COLUMN email_verified_at timestamptz,
                ADD COLUMN magic_link_token varchar,
                ADD COLUMN magic_link_expiration timestamptz",
        )
        .await?;

        // 旧令牌已丢弃。回滚时为每个现有用户生成新的 API 密钥。
        let users = db
            .query_all_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT id FROM users",
            ))
            .await?;
        let mut ids = Vec::with_capacity(users.len());
        let mut api_keys = Vec::with_capacity(users.len());
        for user in users {
            ids.push(user.try_get_by_index::<i64>(0)?);
            api_keys.push(format!("lo-{}", Uuid::now_v7()));
        }
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE users SET api_key = keys.api_key
             FROM unnest($1::bigint[], $2::text[]) AS keys(id, api_key)
             WHERE users.id = keys.id",
            [ids.into(), api_keys.into()],
        ))
        .await?;
        db.execute_unprepared(
            "ALTER TABLE users ALTER COLUMN api_key SET NOT NULL, ADD UNIQUE (api_key)",
        )
        .await?;
        Ok(())
    }
}
