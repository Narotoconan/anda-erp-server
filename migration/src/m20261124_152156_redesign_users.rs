use sea_orm_migration::{
    prelude::*,
    sea_orm::{DbBackend, Statement},
};
use uuid::Uuid;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared(
            "CREATE TYPE user_role AS ENUM ('super_admin', 'admin', 'user');
             CREATE TYPE user_status AS ENUM ('enabled', 'disabled');
             ALTER TABLE users
                ADD COLUMN uuid_id uuid,
                ADD COLUMN username varchar,
                ADD COLUMN nickname varchar,
                ADD COLUMN role user_role NOT NULL DEFAULT 'user',
                ADD COLUMN status user_status NOT NULL DEFAULT 'enabled',
                ADD COLUMN deleted_at timestamptz,
                ADD COLUMN auth_version bigint NOT NULL DEFAULT 0;
             WITH ranked AS (
                 SELECT id, pid, row_number() OVER (PARTITION BY pid ORDER BY id) AS position
                 FROM users
                 WHERE pid::text ~ '^.{14}7.{4}[89ab]'
             )
             UPDATE users SET uuid_id = ranked.pid FROM ranked
             WHERE users.id = ranked.id AND ranked.position = 1;",
        )
        .await?;

        // Reuse public UUIDv7 values. Older or duplicate identifiers receive new UUIDv7 values.
        for row in db
            .query_all_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT id FROM users WHERE uuid_id IS NULL",
            ))
            .await?
        {
            db.execute_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "UPDATE users SET uuid_id = $1 WHERE id = $2",
                [
                    Uuid::now_v7().into(),
                    row.try_get_by_index::<i64>(0)?.into(),
                ],
            ))
            .await?;
        }

        db.execute_unprepared(
            r"WITH names AS (
                 SELECT id, btrim(name, U&' \0009\000A\000B\000C\000D\0085\00A0\1680\2000\2001\2002\2003\2004\2005\2006\2007\2008\2009\200A\2028\2029\202F\205F\3000') AS name
                 FROM users
             ), ranked AS (
                 SELECT id, name, row_number() OVER (PARTITION BY lower(name) ORDER BY id) AS position
                 FROM names
             )
             UPDATE users SET
                 username = CASE WHEN ranked.position = 1 AND char_length(ranked.name) BETWEEN 2 AND 64
                                      AND ranked.name !~ U&'[\0001-\001F\007F-\009F]'
                                      AND lower(ranked.name) !~ '^legacy-[0-9a-f-]{36}$'
                                 THEN ranked.name ELSE 'legacy-' || users.uuid_id::text END,
                 nickname = COALESCE(NULLIF(ranked.name, ''), 'legacy-' || users.uuid_id::text)
             FROM ranked WHERE users.id = ranked.id;
             ALTER TABLE users
                DROP COLUMN id,
                DROP COLUMN pid,
                DROP COLUMN email,
                DROP COLUMN name,
                ALTER COLUMN username SET NOT NULL,
                ALTER COLUMN nickname SET NOT NULL,
                ALTER COLUMN role DROP DEFAULT,
                ADD PRIMARY KEY (uuid_id),
                ADD CONSTRAINT users_id_uuid_v7 CHECK (uuid_id::text ~ '^.{14}7.{4}[89ab]');
             ALTER TABLE users RENAME COLUMN uuid_id TO id;
             ALTER TABLE users RENAME COLUMN password TO password_hash;
             CREATE UNIQUE INDEX users_live_username_key ON users (lower(username)) WHERE deleted_at IS NULL;
             CREATE INDEX users_live_created_id_idx ON users (created_at DESC, id DESC) WHERE deleted_at IS NULL;",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        if db
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT 1 FROM users LIMIT 1",
            ))
            .await?
            .is_some()
        {
            return Err(DbErr::Custom(
                "Cannot restore legacy user identifiers and email addresses. Restore the pre-migration backup."
                    .to_owned(),
            ));
        }
        db.execute_unprepared(
            "ALTER TABLE users
                DROP COLUMN id,
                DROP COLUMN username,
                DROP COLUMN nickname,
                DROP COLUMN role,
                DROP COLUMN status,
                DROP COLUMN deleted_at,
                DROP COLUMN auth_version,
                ADD COLUMN id bigserial PRIMARY KEY,
                ADD COLUMN pid uuid NOT NULL,
                ADD COLUMN email varchar NOT NULL UNIQUE,
                ADD COLUMN name varchar NOT NULL;
             ALTER TABLE users RENAME COLUMN password_hash TO password;
             DROP TYPE user_status;
             DROP TYPE user_role;",
        )
        .await?;
        Ok(())
    }
}
