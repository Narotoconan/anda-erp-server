//! 将 HTTP 查询参数转换为已校验的分页请求，并构造分页响应。

use axum::{extract::FromRequestParts, http::request::Parts};
use loco_rs::prelude::Query;
use serde::{de::Error, Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::shared::pagination::PageRequest;

use super::{parameters::query_error, response::ApiError};

#[derive(Debug)]
pub struct Pagination(PageRequest);

#[derive(Debug, Default, Deserialize, IntoParams)]
#[serde(default)]
#[into_params(parameter_in = Query)]
pub struct PaginationParams {
    /// 页码，省略或传空白时默认 1
    #[param(default = json!(PageRequest::DEFAULT_PAGE), minimum = 1)]
    #[serde(deserialize_with = "deserialize_page_number")]
    page: Option<u64>,
    /// 每页条数，省略或传空白时默认 20，最大 100
    #[param(default = json!(PageRequest::DEFAULT_PAGE_SIZE), minimum = 1, maximum = 100)]
    #[serde(deserialize_with = "deserialize_page_number")]
    page_size: Option<u64>,
}

fn deserialize_page_number<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    let value = Option::<String>::deserialize(deserializer)?;
    value
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.parse().map_err(D::Error::custom))
        .transpose()
}

impl Pagination {
    pub(crate) const fn request(&self) -> PageRequest {
        self.0
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Pagination {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(params) = Query::<PaginationParams>::from_request_parts(parts, state)
            .await
            .map_err(|error| query_error(&error, &["page", "page_size"]))?;
        let page = params.page.unwrap_or(PageRequest::DEFAULT_PAGE);
        let page_size = params.page_size.unwrap_or(PageRequest::DEFAULT_PAGE_SIZE);
        PageRequest::new(page, page_size)
            .map(Self)
            .map_err(ApiError::InvalidFields)
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Page<T> {
    items: Vec<T>,
    #[serde(rename = "page")]
    number: u64,
    #[serde(rename = "page_size")]
    size: u64,
    total: u64,
    total_pages: u64,
    has_next: bool,
    has_prev: bool,
}

impl<T> Page<T> {
    /// `total` 是筛选后的记录总数。页码超过最后一页时，`items` 传入空列表。
    #[must_use]
    pub const fn new(items: Vec<T>, pagination: PageRequest, total: u64) -> Self {
        let page = pagination.page();
        let page_size = pagination.page_size();
        let total_pages = total.div_ceil(page_size);
        Self {
            items,
            number: page,
            size: page_size,
            total,
            total_pages,
            has_next: page < total_pages,
            // 请求的是末页之后的紧邻一页时，仍可返回末页。
            has_prev: page > 1 && page - 1 <= total_pages,
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::http::Request;
    use serde_json::json;

    use super::*;
    use crate::views::response::ApiResponse;

    async fn extract(uri: &str) -> Result<Pagination, ApiError> {
        let (mut parts, _) = Request::builder().uri(uri).body(()).unwrap().into_parts();
        Pagination::from_request_parts(&mut parts, &()).await
    }

    #[tokio::test]
    async fn pagination_defaults_and_validates_query_parameters() {
        for (uri, page, page_size) in [
            ("/", 1, 20),
            ("/?page=&page_size=", 1, 20),
            ("/?page=%20&page_size=%E3%80%80", 1, 20),
            ("/?page=&page_size=100", 1, 100),
            ("/?page=2&page_size=", 2, 20),
            ("/?page=2&page_size=100", 2, 100),
        ] {
            let pagination = extract(uri).await.unwrap();
            assert_eq!(pagination.request().page(), page, "{uri}");
            assert_eq!(pagination.request().page_size(), page_size, "{uri}");
        }

        for query in [
            "page=0",
            "page=-1",
            "page=abc",
            "page_size=0",
            "page_size=101",
            "page_size=1.5",
            "page=1&page=2",
        ] {
            assert!(matches!(
                extract(&format!("/?{query}")).await,
                Err(ApiError::InvalidFields(_))
            ));
        }
    }

    #[tokio::test]
    async fn pagination_body_describes_the_page_and_its_neighbors() {
        let pagination = extract("/?page=3").await.unwrap();
        let page = Page::new(vec!["张三"], pagination.request(), 41);
        assert_eq!(
            serde_json::to_value(ApiResponse::success("查询成功", page)).unwrap(),
            json!({
                "code": 0,
                "message": "查询成功",
                "data": {
                    "items": ["张三"], "page": 3, "page_size": 20, "total": 41,
                    "total_pages": 3, "has_next": false, "has_prev": true
                }
            })
        );

        for (number, total, expected_pages, next, previous) in [
            (1, 41, 3, true, false),
            (2, 41, 3, true, true),
            (4, 41, 3, false, true),
            (5, 41, 3, false, false),
            (2, 0, 0, false, false),
        ] {
            let pagination = extract(&format!("/?page={number}")).await.unwrap();
            let page = Page::<()>::new(Vec::new(), pagination.request(), total);
            assert_eq!(page.total_pages, expected_pages);
            assert_eq!(page.has_next, next);
            assert_eq!(page.has_prev, previous);
        }
    }
}
