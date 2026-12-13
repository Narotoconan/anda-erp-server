//! 客户模块拥有客户档案的业务读写。

#![allow(clippy::redundant_pub_crate)]

mod error;
mod repository;
mod service;
mod types;
mod validation;

pub(crate) use error::CustomerError;
pub(crate) use service::{create, delete, get, list, list_options, set_status, update};
pub(crate) use types::{
    CustomerContact, CustomerDetails, CustomerOption, CustomerProfile, CustomerSearch,
    CustomerStatus, CustomerType, UpdateCustomer,
};

pub(super) use repository::lock_reference;
