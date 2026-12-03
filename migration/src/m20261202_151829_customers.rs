use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TYPE customer_type AS ENUM ('organization', 'individual');
                 CREATE TYPE customer_status AS ENUM ('enabled', 'disabled');
                 CREATE SEQUENCE customers_code_seq AS bigint;
                 CREATE TABLE customers (
                     id uuid PRIMARY KEY,
                     name varchar(50) NOT NULL,
                     customer_type customer_type NOT NULL,
                     code varchar(21) NOT NULL UNIQUE
                         DEFAULT replace(format('CU%4s', nextval('customers_code_seq')), ' ', '0'),
                     status customer_status NOT NULL DEFAULT 'enabled',
                     contacts jsonb NOT NULL DEFAULT '[]'::jsonb,
                     created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     deleted_at timestamptz,
                     CONSTRAINT customers_id_uuid_v7 CHECK (id::text ~ '^.{14}7.{4}[89ab]'),
                     CONSTRAINT customers_name_length CHECK (char_length(name) BETWEEN 2 AND 50),
                     CONSTRAINT customers_contacts_array CHECK (
                         CASE WHEN jsonb_typeof(contacts) = 'array'
                              THEN jsonb_array_length(contacts) <= 3 ELSE false END
                     ),
                     CONSTRAINT customers_deleted_status CHECK (deleted_at IS NULL OR status = 'disabled')
                 );
                 ALTER SEQUENCE customers_code_seq OWNED BY customers.code;
                 CREATE UNIQUE INDEX customers_live_organization_name_key
                     ON customers (lower(name))
                     WHERE deleted_at IS NULL AND customer_type = 'organization';
                 CREATE INDEX customers_live_created_id_idx
                     ON customers (created_at DESC, id DESC) WHERE deleted_at IS NULL;

                 COMMENT ON TABLE customers IS '客户档案';
                 COMMENT ON COLUMN customers.id IS '客户 ID（UUIDv7）';
                 COMMENT ON COLUMN customers.name IS '客户名称，未删除的单位客户之间名称唯一';
                 COMMENT ON COLUMN customers.customer_type IS '客户类型，单位或个人';
                 COMMENT ON COLUMN customers.code IS '自动生成的唯一客户编码';
                 COMMENT ON COLUMN customers.status IS '客户状态，启用或停用';
                 COMMENT ON COLUMN customers.contacts IS '联系人数组，最多三位，可填写姓名、描述和联系方式';
                 COMMENT ON COLUMN customers.created_at IS '创建时间';
                 COMMENT ON COLUMN customers.updated_at IS '最后更新时间';
                 COMMENT ON COLUMN customers.deleted_at IS '软删除时间，空值表示未删除';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE customers; DROP TYPE customer_type, customer_status;")
            .await?;
        Ok(())
    }
}
