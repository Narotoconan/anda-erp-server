use sea_orm::FromQueryResult;
use uuid::Uuid;

mod admin_write;
pub mod brands;
pub mod customers;
pub mod goods;
pub mod goods_categories;
pub mod inventory;
pub mod money;
pub mod skus;
pub mod suppliers;
pub mod users;

#[derive(FromQueryResult)]
pub struct AssociationOption {
    pub id: Uuid,
    pub name: String,
}

pub mod purchases;
