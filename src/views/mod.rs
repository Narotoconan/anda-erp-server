pub mod association_options;
pub mod auth;
pub mod brands;
pub mod customers;
mod date_time;
pub mod goods;
pub mod goods_categories;
pub mod inventory;
// Utoipa 为泛型推导结构定义时会生成 `if let` 表达式。
#[allow(clippy::option_if_let_else)]
pub mod pagination;
pub mod parameters;
#[allow(clippy::option_if_let_else)]
pub mod response;
pub mod skus;
pub mod suppliers;
pub mod users;

pub mod purchases;
