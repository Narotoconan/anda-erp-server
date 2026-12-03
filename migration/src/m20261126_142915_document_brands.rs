use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "COMMENT ON TABLE brands IS '货物品牌资料';
                 COMMENT ON COLUMN brands.id IS '品牌 ID（UUIDv7）';
                 COMMENT ON COLUMN brands.name IS '品牌名称';
                 COMMENT ON COLUMN brands.code IS '自动生成的唯一品牌编号';
                 COMMENT ON COLUMN brands.status IS '品牌状态，启用或停用';
                 COMMENT ON COLUMN brands.remark IS '品牌备注';
                 COMMENT ON COLUMN brands.deleted_at IS '软删除时间，空值表示未删除';
                 COMMENT ON COLUMN brands.created_at IS '创建时间';
                 COMMENT ON COLUMN brands.updated_at IS '最后更新时间';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "COMMENT ON TABLE brands IS NULL;
                 COMMENT ON COLUMN brands.id IS NULL;
                 COMMENT ON COLUMN brands.name IS NULL;
                 COMMENT ON COLUMN brands.code IS NULL;
                 COMMENT ON COLUMN brands.status IS NULL;
                 COMMENT ON COLUMN brands.remark IS NULL;
                 COMMENT ON COLUMN brands.deleted_at IS NULL;
                 COMMENT ON COLUMN brands.created_at IS NULL;
                 COMMENT ON COLUMN brands.updated_at IS NULL;",
            )
            .await?;
        Ok(())
    }
}
