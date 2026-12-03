use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TYPE brand_status AS ENUM ('enabled', 'disabled');
                 CREATE SEQUENCE brands_code_seq AS bigint;
                 CREATE TABLE brands (
                     id uuid PRIMARY KEY,
                     name varchar(50) NOT NULL,
                     code varchar(20) NOT NULL UNIQUE
                         DEFAULT replace(format('B%5s', nextval('brands_code_seq')), ' ', '0'),
                     status brand_status NOT NULL DEFAULT 'enabled',
                     remark varchar(255),
                     deleted_at timestamptz,
                     created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     CONSTRAINT brands_id_uuid_v7 CHECK (id::text ~ '^.{14}7.{4}[89ab]'),
                     CONSTRAINT brands_name_length CHECK (char_length(name) BETWEEN 2 AND 50),
                     CONSTRAINT brands_deleted_status CHECK (deleted_at IS NULL OR status = 'disabled')
                 );
                 ALTER SEQUENCE brands_code_seq OWNED BY brands.code;
                 CREATE UNIQUE INDEX brands_live_name_key
                     ON brands (lower(name)) WHERE deleted_at IS NULL;
                 CREATE INDEX brands_live_created_id_idx
                     ON brands (created_at DESC, id DESC) WHERE deleted_at IS NULL;",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE brands; DROP TYPE brand_status;")
            .await?;
        Ok(())
    }
}
