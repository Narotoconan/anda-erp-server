use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TYPE goods_status AS ENUM ('enabled', 'disabled');
                 CREATE SEQUENCE goods_code_seq AS bigint;
                 CREATE TABLE goods (
                     id uuid PRIMARY KEY,
                     code varchar(20) NOT NULL UNIQUE
                         DEFAULT replace(format('G%5s', nextval('goods_code_seq')), ' ', '0'),
                     brand_id uuid NOT NULL,
                     goods_category_id uuid NOT NULL,
                     remark varchar(255),
                     status goods_status NOT NULL DEFAULT 'enabled',
                     created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     deleted_at timestamptz,
                     CONSTRAINT goods_id_uuid_v7 CHECK (id::text ~ '^.{14}7.{4}[89ab]'),
                     CONSTRAINT goods_deleted_status CHECK (deleted_at IS NULL OR status = 'disabled')
                 );
                 ALTER SEQUENCE goods_code_seq OWNED BY goods.code;
                 CREATE UNIQUE INDEX goods_live_brand_category_key
                     ON goods (brand_id, goods_category_id) WHERE deleted_at IS NULL;
                 CREATE INDEX goods_live_created_id_idx
                     ON goods (created_at DESC, id DESC) WHERE deleted_at IS NULL;

                 COMMENT ON TABLE goods IS '货物档案，由品牌和货物节点组成';
                 COMMENT ON COLUMN goods.id IS '货物 ID（UUIDv7）';
                 COMMENT ON COLUMN goods.code IS '自动生成的唯一货物编码，软删除后保留';
                 COMMENT ON COLUMN goods.brand_id IS '关联品牌 ID，逻辑外键';
                 COMMENT ON COLUMN goods.goods_category_id IS '关联货物节点 ID，逻辑外键';
                 COMMENT ON COLUMN goods.remark IS '货物档案备注，空值表示未填写';
                 COMMENT ON COLUMN goods.status IS '货物档案状态，启用或停用';
                 COMMENT ON COLUMN goods.created_at IS '货物档案创建时间';
                 COMMENT ON COLUMN goods.updated_at IS '货物档案最后更新时间';
                 COMMENT ON COLUMN goods.deleted_at IS '软删除时间，空值表示未删除';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE goods; DROP TYPE goods_status;")
            .await?;
        Ok(())
    }
}
