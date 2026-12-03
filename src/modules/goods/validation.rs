use validator::Validate;

use crate::shared::validation::{append_field_issues, no_nul, trim_in_place};

use super::error::{GoodsError, GoodsResult};

#[derive(Validate)]
struct Remark {
    #[validate(length(max = 255), custom(function = "no_nul"))]
    remark: Option<String>,
}

pub(super) fn normalize_remark(remark: Option<String>) -> GoodsResult<Option<String>> {
    let input = Remark {
        remark: remark.and_then(|mut value| {
            trim_in_place(&mut value);
            (!value.is_empty()).then_some(value)
        }),
    };
    if let Err(errors) = input.validate() {
        let mut issues = Vec::new();
        append_field_issues(&mut issues, &errors, "remark", "remark", |_| {
            "最多 255 个字符"
        });
        return Err(GoodsError::InvalidParameters(issues));
    }
    Ok(input.remark)
}
