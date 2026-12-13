//! 供应商模块拥有供应商资料的业务读写。

#![allow(clippy::redundant_pub_crate)]

mod error;
mod queries;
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

pub(super) use queries::SUPPLY_SOURCES_SQL;
pub(super) use repository::lock_references;
pub mod supply;
