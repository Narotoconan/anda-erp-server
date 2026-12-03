//! PostgreSQL 子串筛选共用的字面值转义。

use crate::shared::validation::{FieldIssue, NUL_RULE};

/// 将子串作为字面值用于 PostgreSQL 的 `LIKE` 或 `ILIKE`，配合 `ESCAPE '!'`。
pub fn postgres_substring_pattern(value: &str, field: &'static str) -> Result<String, FieldIssue> {
    if value.contains('\0') {
        return Err(FieldIssue::new(field, NUL_RULE));
    }
    let value = value
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    Ok(format!("%{value}%"))
}
