//! 规格型号模块拥有规格型号档案及编号引用。

mod error;
mod queries;
mod repository;
mod service;
mod types;
mod validation;

pub use error::SkuError;
pub use queries::get_by_code;
pub(super) use repository::{has_any_for_goods, has_live_for_goods};
pub(super) use service::create_defaults_for_new_goods;
pub use service::{create, delete, get, list, list_for_goods, set_status, update};
pub use types::{
    CreateSku, SkuGoods, SkuProfile, SkuSearch, SkuSpecification, SkuStatus, UpdateSku,
};
pub(super) use validation::normalize_specification;

pub(super) use repository::lock_availability;
