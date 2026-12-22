#![allow(elided_lifetimes_in_paths)]
#![allow(clippy::wildcard_imports)]
pub use sea_orm_migration::prelude::*;
mod m20220101_000001_users;
mod m20261123_153148_remove_unused_user_auth_fields;

mod m20261124_152156_redesign_users;
mod m20261124_162935_remove_auth_version_and_document_users;
mod m20261126_135840_brands;
mod m20261126_142915_document_brands;
mod m20261128_155507_suppliers;
mod m20261130_165447_goods_categories;
mod m20261202_151829_customers;
mod m20261203_173116_goods;
mod m20261207_123853_add_company_name_to_brands;
mod m20261207_130725_add_brands_company_name_unique_index;
mod m20261210_152214_skus;
mod m20261210_161103_add_default_skus_to_goods_categories;
mod m20261212_154548_purchases;
mod m20261213_092514_document_purchase_tables;
mod m20261222_150000_inventory;
mod m20261222_160000_add_sku_prices;
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20220101_000001_users::Migration),
            Box::new(m20261123_153148_remove_unused_user_auth_fields::Migration),
            Box::new(m20261124_152156_redesign_users::Migration),
            Box::new(m20261124_162935_remove_auth_version_and_document_users::Migration),
            Box::new(m20261126_135840_brands::Migration),
            Box::new(m20261126_142915_document_brands::Migration),
            Box::new(m20261128_155507_suppliers::Migration),
            Box::new(m20261130_165447_goods_categories::Migration),
            Box::new(m20261202_151829_customers::Migration),
            Box::new(m20261203_173116_goods::Migration),
            Box::new(m20261207_123853_add_company_name_to_brands::Migration),
            Box::new(m20261207_130725_add_brands_company_name_unique_index::Migration),
            Box::new(m20261210_152214_skus::Migration),
            Box::new(m20261210_161103_add_default_skus_to_goods_categories::Migration),
            Box::new(m20261212_154548_purchases::Migration),
            Box::new(m20261213_092514_document_purchase_tables::Migration),
            Box::new(m20261222_150000_inventory::Migration),
            Box::new(m20261222_160000_add_sku_prices::Migration),
            // inject-above（Loco 生成器会在此行上方注册迁移，请保留此标记。）
        ]
    }
}
