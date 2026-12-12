//! 各校验入口共用的文本规范化和安全字段信息。

use validator::{ValidationErrors, ValidationErrorsKind};

const NUL_CODE: &str = "nul";
pub const NUL_RULE: &str = "不能包含空字符";

pub fn trim_in_place(value: &mut String) {
    let trimmed = value.trim();
    if trimmed.len() != value.len() {
        let trimmed = trimmed.to_owned();
        *value = trimmed;
    }
}

/// 去掉首尾空白，空字符串按未填写处理。
pub fn normalize_optional_text(value: Option<String>) -> Option<String> {
    let mut value = value?;
    trim_in_place(&mut value);
    (!value.is_empty()).then_some(value)
}

#[derive(Debug, Clone, Copy)]
pub struct FieldIssue {
    pub field: &'static str,
    pub rule: &'static str,
}

impl FieldIssue {
    pub const fn new(field: &'static str, rule: &'static str) -> Self {
        Self { field, rule }
    }
}

/// 按调用方的字段顺序追加错误，只使用校验规则代码，避免读取可能包含原始输入的参数。
pub fn append_field_issues(
    issues: &mut Vec<FieldIssue>,
    errors: &ValidationErrors,
    field: &str,
    label: &'static str,
    rule_for: impl Fn(&str) -> &'static str,
) {
    if let Some(ValidationErrorsKind::Field(errors)) = errors.errors().get(field) {
        issues.extend(errors.iter().map(|error| {
            let code = error.code.as_ref();
            let rule = if code == NUL_CODE {
                NUL_RULE
            } else {
                rule_for(code)
            };
            FieldIssue::new(label, rule)
        }));
    }
}

pub fn no_nul(value: &str) -> Result<(), validator::ValidationError> {
    if value.contains('\0') {
        Err(validator::ValidationError::new(NUL_CODE))
    } else {
        Ok(())
    }
}
