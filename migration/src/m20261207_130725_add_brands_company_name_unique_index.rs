use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE UNIQUE INDEX brands_live_company_name_key ON brands (lower(company_name))
                    WHERE deleted_at IS NULL AND company_name IS NOT NULL;
                 COMMENT ON COLUMN brands.company_name IS '品牌所属企业全称，空值表示未填写，未删除品牌的非空值忽略大小写后唯一';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "DROP INDEX brands_live_company_name_key;
                 COMMENT ON COLUMN brands.company_name IS '品牌所属企业的全称，空值表示未填写';",
            )
            .await?;
        Ok(())
    }
}
