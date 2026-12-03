use validator::Validate;

use crate::shared::validation::{append_field_issues, trim_in_place, FieldIssue};

use super::{
    error::{CustomerError, CustomerResult},
    types::{CustomerDetails, UpdateCustomer},
};

pub(super) fn normalize(mut details: CustomerDetails) -> CustomerResult<CustomerDetails> {
    trim_in_place(&mut details.name);
    // 全空行是表单占位。保留其余联系人的相对顺序，再校验实际保存的数量。
    details.contacts.retain_mut(|contact| {
        for field in [
            &mut contact.name,
            &mut contact.description,
            &mut contact.contact_info,
        ] {
            *field = field
                .take()
                .map(|mut value| {
                    trim_in_place(&mut value);
                    value
                })
                .filter(|value| !value.is_empty());
        }
        contact.name.is_some() || contact.description.is_some() || contact.contact_info.is_some()
    });

    let mut issues = Vec::new();
    if let Err(errors) = details.validate() {
        append_field_issues(&mut issues, &errors, "name", "name", |_| {
            "长度须为 2–50 个字符"
        });
        append_field_issues(&mut issues, &errors, "contacts", "contacts", |_| {
            "最多 3 位联系人"
        });
    }
    for contact in &details.contacts {
        if let Err(errors) = contact.validate() {
            for (field, path, rule) in [
                ("name", "contacts[].name", "长度须为 2–10 个字符"),
                (
                    "description",
                    "contacts[].description",
                    "长度须为 1–10 个字符",
                ),
                (
                    "contact_info",
                    "contacts[].contact_info",
                    "长度须为 1–15 个字符",
                ),
            ] {
                append_field_issues(&mut issues, &errors, field, path, |_| rule);
            }
        }
        if contact.name.is_some() && contact.contact_info.is_none() {
            issues.push(FieldIssue::new(
                "contacts[].contact_info",
                "填写联系人姓名时为必填项",
            ));
        }
    }

    if issues.is_empty() {
        Ok(details)
    } else {
        Err(CustomerError::InvalidParameters(issues))
    }
}

pub(super) fn apply_patch(
    current: &CustomerDetails,
    patch: UpdateCustomer,
) -> CustomerResult<CustomerDetails> {
    let UpdateCustomer {
        name,
        customer_type,
        contacts,
    } = patch;
    if name.is_none() && customer_type.is_none() && contacts.is_none() {
        return Err(CustomerError::InvalidParameters(vec![FieldIssue::new(
            "请求体",
            "须至少提供一个可编辑字段",
        )]));
    }

    normalize(CustomerDetails {
        name: name.unwrap_or_else(|| current.name.clone()),
        customer_type: customer_type.unwrap_or(current.customer_type),
        contacts: contacts.unwrap_or_else(|| current.contacts.clone()),
    })
}
