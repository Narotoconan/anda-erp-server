//! 货物模块拥有货物档案的业务读写。

mod error;
mod queries;
pub(super) mod reference;
mod repository;
mod service;
mod types;
mod validation;

pub use error::GoodsError;
pub(super) use queries::DISPLAY_NAME_SQL;
pub use service::{create, delete, get, list_options, search, set_status, update};
pub use types::{
    CreateGoods, GoodsOption, GoodsProfile, GoodsReference, GoodsSearch, GoodsSearchEntry,
    GoodsStatus, ReferenceStatus, UpdateGoods,
};
