pub mod auth;
pub mod brands;
pub mod customers;
pub mod goods;
pub mod goods_categories;
pub mod inventory;
pub mod purchases;
pub mod skus;
pub mod suppliers;
pub mod users;

use crate::views::{pagination::Pagination, response::ApiError};

fn validated_query<F>(
    pagination: Result<Pagination, ApiError>,
    filters: Result<F, ApiError>,
) -> Result<(Pagination, F), ApiError> {
    match (pagination, filters) {
        (Ok(pagination), Ok(filters)) => Ok((pagination, filters)),
        (Err(ApiError::InvalidFields(mut issues)), Err(ApiError::InvalidFields(filter_issues))) => {
            issues.extend(filter_issues);
            Err(ApiError::InvalidFields(issues))
        }
        (Err(error), _) | (_, Err(error)) => Err(error),
    }
}
