use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "COMMENT ON TABLE purchases IS '采购任务，记录采购目的、负责人和确认状态';
                 COMMENT ON TABLE purchase_orders IS '采购单，由采购任务确认时按供应商拆分生成';
                 COMMENT ON TABLE purchase_lines IS '采购明细，记录商品规格、数量、单价及确认后所属的采购单';
                 COMMENT ON TABLE purchase_supplier_reviews IS '供应商评价，记录采购负责人对每张采购单的评分和评论';
                 COMMENT ON TABLE supplier_skus IS '手动维护的供应商供货规格，历史成交规格从采购明细查询';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "COMMENT ON TABLE purchases IS NULL;
                 COMMENT ON TABLE purchase_orders IS NULL;
                 COMMENT ON TABLE purchase_lines IS NULL;
                 COMMENT ON TABLE purchase_supplier_reviews IS NULL;
                 COMMENT ON TABLE supplier_skus IS NULL;",
            )
            .await?;
        Ok(())
    }
}
