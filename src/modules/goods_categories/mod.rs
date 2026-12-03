//! 货物类目模块拥有树形档案，并提供关联校验和按原 ID 查询的能力。

#![allow(clippy::redundant_pub_crate)]

mod error;
pub(crate) mod reference;
mod repository;
mod service;
mod types;
mod validation;

pub(crate) use error::GoodsCategoryError;
pub(crate) use service::{create, delete, get, list, list_options, set_status, update};
pub(crate) use types::{
    CreateGoodsCategory, GoodsCategoryNode, GoodsCategoryNodeType, GoodsCategoryProfile,
    GoodsCategorySearch, GoodsCategoryStatus, UpdateGoodsCategory,
};
