use url::Url;
use validator::{Validate, ValidationError, ValidationErrors};

use crate::shared::validation::{append_field_issues, trim_in_place, FieldIssue};

use super::{
    error::{SupplierError, SupplierResult},
    types::{SupplierDetails, SupplierSource, UpdateSupplier},
};

pub(super) fn normalize(mut details: SupplierDetails) -> SupplierResult<SupplierDetails> {
    trim_in_place(&mut details.name);
    for value in [&mut details.purchase_platform, &mut details.shop_url]
        .into_iter()
        .flatten()
    {
        trim_in_place(value);
    }
    for contact in &mut details.contacts {
        trim_in_place(&mut contact.name);
        trim_in_place(&mut contact.contact_info);
    }

    let fields = details.validate().err().unwrap_or_default();
    let mut issues = Vec::new();
    append_issues(&mut issues, &fields, "name", "name", "长度须为 2–50 个字符");
    for (field, provided, rule) in [
        (
            "purchase_platform",
            details.purchase_platform.is_some(),
            "长度须为 1–10 个字符",
        ),
        (
            "shop_url",
            details.shop_url.is_some(),
            "长度最多为 2048 个字符",
        ),
    ] {
        match (details.source == SupplierSource::OnlineShop, provided) {
            (true, false) => issues.push(FieldIssue::new(field, "为线上店铺的必填项")),
            (false, true) => issues.push(FieldIssue::new(field, "仅线上店铺可填写")),
            _ => append_issues(&mut issues, &fields, field, field, rule),
        }
    }
    append_issues(
        &mut issues,
        &fields,
        "contacts",
        "contacts",
        "最多 5 位联系人",
    );
    for contact in &details.contacts {
        if let Err(errors) = contact.validate() {
            append_issues(
                &mut issues,
                &errors,
                "name",
                "contacts[].name",
                "长度须为 1–10 个字符",
            );
            append_issues(
                &mut issues,
                &errors,
                "contact_info",
                "contacts[].contact_info",
                "长度须为 1–100 个字符",
            );
        }
    }

    if issues.is_empty() {
        Ok(details)
    } else {
        Err(SupplierError::InvalidParameters(issues))
    }
}

pub(super) fn apply_patch(
    current: &SupplierDetails,
    patch: UpdateSupplier,
) -> SupplierResult<SupplierDetails> {
    let UpdateSupplier {
        name,
        source,
        purchase_platform,
        shop_url,
        contacts,
    } = patch;
    if name.is_none()
        && source.is_none()
        && purchase_platform.is_none()
        && shop_url.is_none()
        && contacts.is_none()
    {
        return Err(SupplierError::InvalidParameters(vec![FieldIssue::new(
            "请求体",
            "须至少提供一个可编辑字段",
        )]));
    }

    let source = source.unwrap_or(current.source);
    // 来源改变时原采购渠道失效，由 normalize 按新来源校验本次提交的平台和链接。
    let (purchase_platform, shop_url) = if source == current.source {
        (
            purchase_platform.or_else(|| current.purchase_platform.clone()),
            shop_url.or_else(|| current.shop_url.clone()),
        )
    } else {
        (purchase_platform, shop_url)
    };
    normalize(SupplierDetails {
        name: name.unwrap_or_else(|| current.name.clone()),
        source,
        purchase_platform,
        shop_url,
        contacts: contacts.unwrap_or_else(|| current.contacts.clone()),
    })
}

fn append_issues(
    issues: &mut Vec<FieldIssue>,
    errors: &ValidationErrors,
    field: &str,
    label: &'static str,
    length_rule: &'static str,
) {
    append_field_issues(issues, errors, field, label, |code| {
        if code == "http_shop_url" {
            "须为完整的 HTTP 或 HTTPS 链接"
        } else {
            length_rule
        }
    });
}

pub(super) fn http_shop_url(value: &str) -> Result<(), ValidationError> {
    let has_authority = value
        .split_once("://")
        .is_some_and(|(_, rest)| !rest.is_empty() && !rest.starts_with(['/', '\\', '?', '#']));
    if has_authority
        && !value.chars().any(char::is_whitespace)
        && Url::parse(value)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
    {
        Ok(())
    } else {
        Err(ValidationError::new("http_shop_url"))
    }
}
