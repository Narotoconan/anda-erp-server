use validator::Validate;

use crate::shared::validation::{append_field_issues, no_nul, trim_in_place, FieldIssue};

use super::{
    error::{BrandError, BrandResult},
    types::{CreateBrand, UpdateBrand},
};

#[derive(Validate)]
struct BrandFields<'a> {
    #[validate(length(min = 2, max = 50), custom(function = "no_nul"))]
    name: Option<&'a str>,
    #[validate(length(max = 100), custom(function = "no_nul"))]
    company_name: Option<&'a str>,
    #[validate(length(max = 255), custom(function = "no_nul"))]
    remark: Option<&'a str>,
}

pub(super) fn normalize_create(mut input: CreateBrand) -> BrandResult<CreateBrand> {
    trim_in_place(&mut input.name);
    input.company_name = normalize_optional_text(input.company_name);
    input.remark = normalize_optional_text(input.remark);
    validate(&BrandFields {
        name: Some(&input.name),
        company_name: input.company_name.as_deref(),
        remark: input.remark.as_deref(),
    })?;
    Ok(input)
}

pub(super) fn normalize_update(mut input: UpdateBrand) -> BrandResult<UpdateBrand> {
    if input.name.is_none() && input.company_name.is_none() && input.remark.is_none() {
        return Err(BrandError::InvalidParameters(vec![FieldIssue::new(
            "请求体",
            "须至少提供 name、company_name 或 remark 中的一项",
        )]));
    }
    if let Some(name) = &mut input.name {
        trim_in_place(name);
    }
    input.company_name = input.company_name.map(normalize_optional_text);
    input.remark = input.remark.map(normalize_optional_text);
    validate(&BrandFields {
        name: input.name.as_deref(),
        company_name: input.company_name.as_ref().and_then(|name| name.as_deref()),
        remark: input.remark.as_ref().and_then(|remark| remark.as_deref()),
    })?;
    Ok(input)
}

fn normalize_optional_text(value: Option<String>) -> Option<String> {
    let mut value = value?;
    trim_in_place(&mut value);
    (!value.is_empty()).then_some(value)
}

fn validate(fields: &BrandFields<'_>) -> BrandResult<()> {
    fields.validate().map_err(|error| {
        let mut issues = Vec::new();
        for (field, length_rule) in [
            ("name", "长度须为 2–50 个字符"),
            ("company_name", "长度最多为 100 个字符"),
            ("remark", "长度最多为 255 个字符"),
        ] {
            append_field_issues(&mut issues, &error, field, field, |_| length_rule);
        }
        BrandError::InvalidParameters(issues)
    })
}
