use sea_orm::DbErr;
use thiserror::Error;

use crate::{
    database::error::DatabaseFailure,
    modules::{
        brands::reference::BrandReferenceError, goods_categories::GoodsCategoryError,
        skus::SkuError, users::SessionError,
    },
    shared::validation::FieldIssue,
};

#[derive(Debug, Error)]
pub enum GoodsError {
    #[error("invalid parameters")]
    InvalidParameters(Vec<FieldIssue>),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("forbidden")]
    Forbidden,
    #[error("goods not found")]
    NotFound,
    #[error("goods with the same brand and category already exists")]
    DuplicateCombination,
    #[error("enabled goods cannot be deleted")]
    DeleteEnabled,
    #[error("the goods archive has SKU history")]
    HasSkuHistory,
    #[error("the goods archive has SKUs that have not been deleted")]
    HasLiveSkus,
    #[error("the goods archive has positive stock and cannot change production month tracking")]
    HasStockForTrackingChange,
    #[error(transparent)]
    Brand(#[from] BrandReferenceError),
    #[error(transparent)]
    Category(#[from] GoodsCategoryError),
    #[error("default SKU creation failed: {0}")]
    DefaultSku(#[from] SkuError),
    #[error("goods database operation failed")]
    Database(#[from] DatabaseFailure),
}

impl From<DbErr> for GoodsError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.into())
    }
}

pub(super) type GoodsResult<T> = Result<T, GoodsError>;
