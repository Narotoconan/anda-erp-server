use validator::Validate;

use crate::{
    modules::inventory::DEFAULT_STOCK_BASELINE,
    shared::validation::{
        append_field_issues, no_nul, normalize_optional_text, trim_in_place, FieldIssue,
    },
};

use super::{
    error::{SkuError, SkuResult},
    types::{SkuSpecification, UpdateSku},
};

#[derive(Validate)]
struct SkuFields<'a> {
    #[validate(length(min = 1, max = 50), custom(function = "no_nul"))]
    name: Option<&'a str>,
    #[validate(length(min = 1, max = 50), custom(function = "no_nul"))]
    model: Option<&'a str>,
}

pub(in crate::modules) fn normalize_specification(
    specification: &mut SkuSpecification,
) -> Result<(), Vec<FieldIssue>> {
    trim_in_place(&mut specification.name);
    specification.model = normalize_optional_text(specification.model.take());
    validate(Some(&specification.name), specification.model.as_deref())
}

pub(super) fn normalize_stock_baseline(baseline: Option<i64>) -> Result<i64, Vec<FieldIssue>> {
    let value = baseline.unwrap_or(DEFAULT_STOCK_BASELINE);
    if value <= 0 {
        return Err(vec![FieldIssue::new("stock_baseline", "须为正整数")]);
    }
    Ok(value)
}

pub(super) fn normalize_update(mut input: UpdateSku) -> SkuResult<UpdateSku> {
    if input.name.is_none() && input.model.is_none() && input.stock_baseline.is_none() {
        return Err(SkuError::InvalidParameters(vec![FieldIssue::new(
            "请求体",
            "须至少提供 name、model 或 stock_baseline 中的一项",
        )]));
    }
    if let Some(name) = &mut input.name {
        trim_in_place(name);
    }
    input.model = input.model.map(normalize_optional_text);
    validate(
        input.name.as_deref(),
        input.model.as_ref().and_then(|model| model.as_deref()),
    )
    .map_err(SkuError::InvalidParameters)?;
    if let Some(baseline) = input.stock_baseline {
        normalize_stock_baseline(Some(baseline)).map_err(SkuError::InvalidParameters)?;
    }
    Ok(input)
}

fn validate(name: Option<&str>, model: Option<&str>) -> Result<(), Vec<FieldIssue>> {
    SkuFields { name, model }.validate().map_err(|error| {
        let mut issues = Vec::new();
        for field in ["name", "model"] {
            append_field_issues(&mut issues, &error, field, field, |_| {
                "长度须为 1–50 个字符"
            });
        }
        issues
    })
}
