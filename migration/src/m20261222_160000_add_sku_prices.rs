use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP_SQL: &str = r"
ALTER TABLE skus
    ADD COLUMN retail_price numeric(20, 3)
        CONSTRAINT skus_retail_price_check CHECK (retail_price IS NULL OR retail_price > 0),
    ADD COLUMN sale_price numeric(20, 3)
        CONSTRAINT skus_sale_price_check CHECK (sale_price IS NULL OR sale_price > 0);
COMMENT ON COLUMN skus.retail_price IS '对外展示的参考零售价（人民币，精确到 0.001 元），未定价时为空';
COMMENT ON COLUMN skus.sale_price IS '仅在详情展示的内部销售底价（人民币，精确到 0.001 元），未定价时为空';
";

const DOWN_SQL: &str = r"
ALTER TABLE skus DROP COLUMN sale_price, DROP COLUMN retail_price;
";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(UP_SQL).await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(DOWN_SQL)
            .await?;
        Ok(())
    }
}
