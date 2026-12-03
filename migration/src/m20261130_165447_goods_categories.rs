use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TYPE goods_category_node_type AS ENUM ('category', 'goods');
                 CREATE TYPE goods_category_status AS ENUM ('enabled', 'disabled');
                 CREATE SEQUENCE goods_categories_code_seq AS bigint;
                 CREATE TABLE goods_categories (
                     id uuid PRIMARY KEY,
                     parent_id uuid REFERENCES goods_categories (id),
                     name varchar(50) NOT NULL,
                     node_type goods_category_node_type NOT NULL,
                     status goods_category_status NOT NULL DEFAULT 'enabled',
                     code varchar(128) NOT NULL UNIQUE,
                     sort_order integer,
                     stat_unit varchar(10),
                     deleted_at timestamptz,
                     created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
                     CONSTRAINT goods_categories_id_uuid_v7 CHECK (id::text ~ '^.{14}7.{4}[89ab]'),
                     CONSTRAINT goods_categories_name_length CHECK (char_length(name) BETWEEN 2 AND 50),
                     CONSTRAINT goods_categories_root_type CHECK (parent_id IS NOT NULL OR node_type = 'category'),
                     CONSTRAINT goods_categories_parent_not_self CHECK (parent_id IS DISTINCT FROM id),
                     CONSTRAINT goods_categories_sort_order CHECK (sort_order >= 0),
                     CONSTRAINT goods_categories_stat_unit CHECK (
                         (stat_unit IS NULL AND node_type = 'category') OR
                         (stat_unit IS NOT NULL AND btrim(stat_unit) <> '')
                     ),
                     CONSTRAINT goods_categories_deleted_status CHECK (deleted_at IS NULL OR status = 'disabled')
                 );
                 ALTER SEQUENCE goods_categories_code_seq OWNED BY goods_categories.code;
                 CREATE UNIQUE INDEX goods_categories_live_name_key
                     ON goods_categories (lower(name)) WHERE deleted_at IS NULL;
                 CREATE INDEX goods_categories_live_parent_idx
                     ON goods_categories (parent_id) WHERE deleted_at IS NULL;

                 COMMENT ON TABLE goods_categories IS '货物类目树';
                 COMMENT ON COLUMN goods_categories.id IS '货物类目 ID（UUIDv7）';
                 COMMENT ON COLUMN goods_categories.parent_id IS '直接上级类目 ID，空值表示一级类目';
                 COMMENT ON COLUMN goods_categories.name IS '类目名称，未删除时在所有类目中唯一';
                 COMMENT ON COLUMN goods_categories.node_type IS '节点类型，分类节点可挂下级，货物节点可被货物引用';
                 COMMENT ON COLUMN goods_categories.status IS '类目状态，启用或停用';
                 COMMENT ON COLUMN goods_categories.code IS '包含上级编码和序列号的唯一类目编码';
                 COMMENT ON COLUMN goods_categories.sort_order IS '同级排序编码，越小越靠前，空值排最后';
                 COMMENT ON COLUMN goods_categories.stat_unit IS '当前统计单位，货物节点必填';
                 COMMENT ON COLUMN goods_categories.deleted_at IS '软删除时间，空值表示未删除';
                 COMMENT ON COLUMN goods_categories.created_at IS '创建时间';
                 COMMENT ON COLUMN goods_categories.updated_at IS '最后更新时间';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "DROP TABLE goods_categories;
                 DROP TYPE goods_category_node_type, goods_category_status;",
            )
            .await?;
        Ok(())
    }
}
