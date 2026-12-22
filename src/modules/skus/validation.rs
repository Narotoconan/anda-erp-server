use sea_orm::prelude::Decimal;
use validator::Validate;

use crate::{
    modules::{
        inventory::DEFAULT_STOCK_BASELINE,
        money::{parse_positive_money, POSITIVE_MONEY_RULE},
    },
    shared::validation::{
        append_field_issues, no_nul, normalize_optional_text, trim_in_place, FieldIssue,
    },
};

use super::{
    error::{SkuError, SkuResult},
    types::{NormalizedUpdateSku, SkuSpecification, UpdateSku},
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

pub(super) fn normalize_optional_price(
    field: &'static str,
    raw: Option<String>,
) -> Result<Option<Decimal>, Vec<FieldIssue>> {
    let Some(text) = normalize_optional_text(raw) else {
        return Ok(None);
    };
    parse_positive_money(&text)
        .map(Some)
        .ok_or_else(|| vec![FieldIssue::new(field, POSITIVE_MONEY_RULE)])
}

pub(super) fn normalize_update(mut input: UpdateSku) -> SkuResult<NormalizedUpdateSku> {
    if input.name.is_none()
        && input.model.is_none()
        && input.stock_baseline.is_none()
        && input.retail_price.is_none()
        && input.sale_price.is_none()
    {
        return Err(SkuError::InvalidParameters(vec![FieldIssue::new(
            "请求体",
            "须至少提供 name、model、stock_baseline、retail_price 或 sale_price 中的一项",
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
    let retail_price = input
        .retail_price
        .map(|value| normalize_optional_price("retail_price", value))
        .transpose()
        .map_err(SkuError::InvalidParameters)?;
    let sale_price = input
        .sale_price
        .map(|value| normalize_optional_price("sale_price", value))
        .transpose()
        .map_err(SkuError::InvalidParameters)?;
    Ok(NormalizedUpdateSku {
        name: input.name,
        model: input.model,
        stock_baseline: input.stock_baseline,
        retail_price,
        sale_price,
    })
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
