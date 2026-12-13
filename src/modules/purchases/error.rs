use crate::{
    database::error::DatabaseFailure, modules::users::SessionError, shared::validation::FieldIssue,
};
use sea_orm::DbErr;

#[derive(Debug, thiserror::Error)]
pub enum PurchaseError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Database(#[from] DatabaseFailure),
    #[error("invalid field")]
    Invalid(FieldIssue),
    #[error("invalid line field")]
    Line(usize, FieldIssue),
    #[error("invalid match field")]
    Item(usize, FieldIssue),
    #[error("forbidden")]
    Forbidden,
    #[error("purchase not found")]
    Missing,
    #[error("order not found")]
    OrderMissing,
    #[error("supplier not found")]
    SupplierMissing,
    #[error("customer not found")]
    CustomerMissing,
    #[error("SKU not found")]
    SkuMissing,
    #[error("SKU unavailable")]
    Unavailable,
    #[error("supplier disabled")]
    SupplierDisabled,
    #[error("customer disabled")]
    CustomerDisabled,
    #[error("stale draft")]
    Stale,
    #[error("purchase locked")]
    Confirmed,
    #[error("draft incomplete")]
    Incomplete(i32, &'static str),
}
impl From<DbErr> for PurchaseError {
    fn from(e: DbErr) -> Self {
        Self::Database(e.into())
    }
}
pub(super) type Result<T> = std::result::Result<T, PurchaseError>;
