//! 共用的分页参数和校验。

use validator::Validate;

use super::validation::FieldIssue;

/// 已校验的分页参数。页码从 1 开始，每页条数为 1 至 100。
#[derive(Clone, Copy, Debug, Validate)]
pub struct PageRequest {
    #[validate(range(min = 1))]
    page: u64,
    #[validate(range(min = 1, max = 100))]
    page_size: u64,
}

impl PageRequest {
    pub(crate) const DEFAULT_PAGE: u64 = 1;
    pub(crate) const DEFAULT_PAGE_SIZE: u64 = 20;

    pub(crate) fn new(page: u64, page_size: u64) -> Result<Self, Vec<FieldIssue>> {
        let request = Self { page, page_size };
        request.validate().map_err(|error| {
            [
                FieldIssue::new("page", "须为大于等于 1 的整数"),
                FieldIssue::new("page_size", "须为 1–100 的整数"),
            ]
            .into_iter()
            .filter(|issue| error.errors().contains_key(issue.field))
            .collect::<Vec<_>>()
        })?;
        Ok(request)
    }

    pub(crate) const fn page(self) -> u64 {
        self.page
    }

    pub(crate) const fn page_size(self) -> u64 {
        self.page_size
    }
}
