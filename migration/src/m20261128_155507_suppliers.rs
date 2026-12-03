use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TYPE supplier_status AS ENUM ('enabled', 'disabled');
                 CREATE TYPE supplier_source AS ENUM
                     ('regional_agent', 'manufacturer_direct', 'online_shop', 'other');
                 CREATE SEQUENCE suppliers_code_seq AS bigint;
                 CREATE TABLE suppliers (
                     id uuid PRIMARY KEY,
                     name varchar(50) NOT NULL,
                     code varchar(20) NOT NULL UNIQUE
                         DEFAULT replace(format('S%5s', nextval('suppliers_code_seq')), ' ', '0'),
                     status supplier_status NOT NULL DEFAULT 'enabled',
                     source supplier_source NOT NULL,
                     purchase_platform varchar(10),
                     shop_url varchar(2048),
                     contacts jsonb NOT NULL DEFAULT '[]'::jsonb,
                     deleted_at timestamptz,
                     created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     CONSTRAINT suppliers_id_uuid_v7 CHECK (id::text ~ '^.{14}7.{4}[89ab]'),
                     CONSTRAINT suppliers_name_length CHECK (char_length(name) BETWEEN 2 AND 50),
                     CONSTRAINT suppliers_shop_details CHECK (
                         (source = 'online_shop' AND purchase_platform IS NOT NULL
                            AND shop_url IS NOT NULL AND btrim(purchase_platform) <> ''
                            AND btrim(shop_url) <> '')
                         OR (source <> 'online_shop' AND purchase_platform IS NULL AND shop_url IS NULL)
                     ),
                     CONSTRAINT suppliers_contacts_array CHECK (
                         CASE WHEN jsonb_typeof(contacts) = 'array'
                              THEN jsonb_array_length(contacts) <= 5 ELSE false END
                     ),
                     CONSTRAINT suppliers_deleted_status CHECK (deleted_at IS NULL OR status = 'disabled')
                 );
                 ALTER SEQUENCE suppliers_code_seq OWNED BY suppliers.code;
                 CREATE UNIQUE INDEX suppliers_live_name_key
                     ON suppliers (lower(name)) WHERE deleted_at IS NULL;
                 CREATE INDEX suppliers_live_created_id_idx
                     ON suppliers (created_at DESC, id DESC) WHERE deleted_at IS NULL;

                 COMMENT ON TABLE suppliers IS '货物供应商资料';
                 COMMENT ON COLUMN suppliers.id IS '供应商 ID（UUIDv7）';
                 COMMENT ON COLUMN suppliers.name IS '供应商名称';
                 COMMENT ON COLUMN suppliers.code IS '自动生成的唯一供应商编号';
                 COMMENT ON COLUMN suppliers.status IS '供应商状态，启用或停用';
                 COMMENT ON COLUMN suppliers.source IS '供应商主要来源';
                 COMMENT ON COLUMN suppliers.purchase_platform IS '线上店铺的采购平台，其他来源为空';
                 COMMENT ON COLUMN suppliers.shop_url IS '线上店铺链接，其他来源为空';
                 COMMENT ON COLUMN suppliers.contacts IS '联系人数组，每项包含姓名和联系方式';
                 COMMENT ON COLUMN suppliers.deleted_at IS '软删除时间，空值表示未删除';
                 COMMENT ON COLUMN suppliers.created_at IS '创建时间';
                 COMMENT ON COLUMN suppliers.updated_at IS '最后更新时间';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE suppliers; DROP TYPE supplier_source, supplier_status;")
            .await?;
        Ok(())
    }
}
