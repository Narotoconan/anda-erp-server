use validator::Validate;

use crate::shared::validation::{append_field_issues, no_nul, FieldIssue};

use super::{
    error::{BrandError, BrandResult},
    types::{CreateBrand, UpdateBrand},
};

#[derive(Validate)]
struct BrandFields<'a> {
    #[validate(length(min = 2, max = 50), custom(function = "no_nul"))]
    name: Option<&'a str>,
    #[validate(length(max = 255), custom(function = "no_nul"))]
    remark: Option<&'a str>,
}

pub(super) fn normalize_create(mut input: CreateBrand) -> BrandResult<CreateBrand> {
    input.name = input.name.trim().to_owned();
    input.remark = normalize_remark(input.remark);
    validate(Some(&input.name), input.remark.as_deref())?;
    Ok(input)
}

pub(super) fn normalize_update(mut input: UpdateBrand) -> BrandResult<UpdateBrand> {
    if input.name.is_none() && input.remark.is_none() {
        return Err(BrandError::InvalidParameters(vec![FieldIssue::new(
            "请求体",
            "须至少提供 name 或 remark",
        )]));
    }
    input.name = input.name.map(|name| name.trim().to_owned());
    input.remark = input.remark.map(normalize_remark);
    validate(
        input.name.as_deref(),
        input.remark.as_ref().and_then(|remark| remark.as_deref()),
    )?;
    Ok(input)
}

fn normalize_remark(value: Option<String>) -> Option<String> {
    value
        .map(|remark| remark.trim().to_owned())
        .filter(|remark| !remark.is_empty())
}

fn validate(name: Option<&str>, remark: Option<&str>) -> BrandResult<()> {
    BrandFields { name, remark }.validate().map_err(|error| {
        let mut issues = Vec::new();
        for (field, length_rule) in [
            ("name", "长度须为 2–50 个字符"),
            ("remark", "长度最多为 255 个字符"),
        ] {
            append_field_issues(&mut issues, &error, field, field, |_| length_rule);
        }
        BrandError::InvalidParameters(issues)
    })
}
