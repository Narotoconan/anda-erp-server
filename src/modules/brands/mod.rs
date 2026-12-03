//! 品牌模块拥有品牌资料的业务读写，通过用例对外提供访问。

#![allow(clippy::redundant_pub_crate)]

mod error;
pub(crate) mod reference;
mod repository;
mod service;
mod types;
mod validation;

pub(crate) use error::BrandError;
pub(crate) use service::{create, delete, get, list, list_options, set_status, update};
pub(crate) use types::{BrandProfile, BrandSearch, BrandStatus, CreateBrand, UpdateBrand};
