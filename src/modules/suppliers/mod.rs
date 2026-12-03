//! 供应商模块拥有供应商资料的业务读写。

#![allow(clippy::redundant_pub_crate)]

mod error;
mod repository;
mod service;
mod types;
mod validation;

pub(crate) use error::SupplierError;
pub(crate) use service::{create, delete, get, list, list_options, set_status, update};
pub(crate) use types::{
    SupplierContact, SupplierDetails, SupplierProfile, SupplierSearch, SupplierSource,
    SupplierStatus, UpdateSupplier,
};
