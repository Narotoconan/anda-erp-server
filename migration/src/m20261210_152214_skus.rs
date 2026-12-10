use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TYPE sku_status AS ENUM ('enabled', 'disabled');
                 CREATE SEQUENCE sku_code_seq AS bigint;
                 CREATE TABLE skus (
                     id uuid PRIMARY KEY,
                     goods_id uuid NOT NULL,
                     code varchar(32) NOT NULL UNIQUE
                         DEFAULT replace(format('SKU%6s', nextval('sku_code_seq')), ' ', '0'),
                     name varchar(50) NOT NULL,
                     model varchar(50),
                     status sku_status NOT NULL DEFAULT 'enabled',
                     created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     deleted_at timestamptz,
                     CONSTRAINT skus_id_uuid_v7 CHECK (id::text ~ '^.{14}7.{4}[89ab]'),
                     CONSTRAINT skus_name_not_empty CHECK (name <> ''),
                     CONSTRAINT skus_deleted_status CHECK (deleted_at IS NULL OR status = 'disabled')
                 );
                 ALTER SEQUENCE sku_code_seq OWNED BY skus.code;
                 CREATE UNIQUE INDEX skus_live_goods_name_key ON skus (
                     goods_id, (translate(name, 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz') COLLATE \"C\")
                 ) WHERE deleted_at IS NULL;
                 CREATE INDEX skus_goods_id_idx ON skus (goods_id);
                 CREATE INDEX skus_live_created_id_idx
                     ON skus (created_at DESC, id DESC) WHERE deleted_at IS NULL;

                 COMMENT ON TABLE skus IS '货物档案下的规格型号';
                 COMMENT ON COLUMN skus.id IS '规格型号 ID（UUIDv7）';
                 COMMENT ON COLUMN skus.goods_id IS '所属货物档案 ID，逻辑外键，创建后固定';
                 COMMENT ON COLUMN skus.code IS '自动生成的唯一编号，创建后固定且软删除后保留';
                 COMMENT ON COLUMN skus.name IS '规格型号展示名称，同档案下未删除记录唯一';
                 COMMENT ON COLUMN skus.model IS '手填型号，空值表示未填写';
                 COMMENT ON COLUMN skus.status IS '自身状态，启用或停用';
                 COMMENT ON COLUMN skus.created_at IS '规格型号创建时间';
                 COMMENT ON COLUMN skus.updated_at IS '规格型号最后更新时间';
                 COMMENT ON COLUMN skus.deleted_at IS '软删除时间，空值表示未删除';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE skus; DROP TYPE sku_status;")
            .await?;
        Ok(())
    }
}
