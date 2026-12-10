use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE goods_categories
                     ADD COLUMN default_skus jsonb NOT NULL DEFAULT '[]'::jsonb,
                     ADD CONSTRAINT goods_categories_default_skus_check CHECK (
                         jsonb_typeof(default_skus) = 'array'
                         AND (node_type = 'goods' OR default_skus = '[]'::jsonb)
                     );
                 COMMENT ON COLUMN goods_categories.default_skus IS '建货物档案时复制的默认规格，空数组表示无默认规格';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("ALTER TABLE goods_categories DROP COLUMN default_skus;")
            .await?;
        Ok(())
    }
}
