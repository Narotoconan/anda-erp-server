use validator::Validate;

use crate::shared::validation::{append_field_issues, no_nul, FieldIssue};

use super::{
    error::{GoodsCategoryError, GoodsCategoryResult},
    types::{CreateGoodsCategory, GoodsCategoryNodeType, UpdateGoodsCategory},
};

#[derive(Validate)]
struct CategoryFields<'a> {
    #[validate(length(min = 2, max = 50), custom(function = "no_nul"))]
    name: Option<&'a str>,
    #[validate(range(min = 0))]
    sort_order: Option<i32>,
    #[validate(length(min = 1, max = 10), custom(function = "no_nul"))]
    stat_unit: Option<&'a str>,
}

pub(super) fn normalize_create(
    mut input: CreateGoodsCategory,
) -> GoodsCategoryResult<CreateGoodsCategory> {
    input.name = input.name.trim().to_owned();
    input.stat_unit = input.stat_unit.map(|unit| unit.trim().to_owned());
    validate_fields(&CategoryFields {
        name: Some(&input.name),
        sort_order: input.sort_order,
        stat_unit: input.stat_unit.as_deref(),
    })?;
    if input.parent_id.is_none() && input.node_type == GoodsCategoryNodeType::Goods {
        return Err(invalid_field("node_type", "在一级类目须为分类节点"));
    }
    require_stat_unit(input.node_type, input.stat_unit.as_deref())?;
    Ok(input)
}

pub(super) fn normalize_update(
    mut input: UpdateGoodsCategory,
) -> GoodsCategoryResult<UpdateGoodsCategory> {
    if input.name.is_none() && input.sort_order.is_none() && input.stat_unit.is_none() {
        return Err(invalid_field(
            "请求体",
            "须至少提供 name、sort_order 或 stat_unit",
        ));
    }
    input.name = input.name.map(|name| name.trim().to_owned());
    input.stat_unit = input
        .stat_unit
        .map(|unit| unit.map(|unit| unit.trim().to_owned()));
    validate_fields(&CategoryFields {
        name: input.name.as_deref(),
        sort_order: input.sort_order.flatten(),
        stat_unit: input.stat_unit.as_ref().and_then(Option::as_deref),
    })?;
    Ok(input)
}

pub(super) fn require_stat_unit(
    node_type: GoodsCategoryNodeType,
    stat_unit: Option<&str>,
) -> GoodsCategoryResult<()> {
    if node_type == GoodsCategoryNodeType::Goods && stat_unit.is_none() {
        return Err(invalid_field("stat_unit", "在货物节点为必填项"));
    }
    Ok(())
}

fn invalid_field(field: &'static str, rule: &'static str) -> GoodsCategoryError {
    GoodsCategoryError::InvalidParameters(vec![FieldIssue::new(field, rule)])
}

fn validate_fields(fields: &CategoryFields<'_>) -> GoodsCategoryResult<()> {
    fields.validate().map_err(|error| {
        let mut issues = Vec::new();
        // 按固定字段顺序收集错误，保证接口每次返回同一个首项。
        for (field, field_rule) in [
            ("name", "长度须为 2–50 个字符"),
            ("sort_order", "须为非负整数"),
            ("stat_unit", "长度须为 1–10 个字符"),
        ] {
            append_field_issues(&mut issues, &error, field, field, |_| field_rule);
        }
        GoodsCategoryError::InvalidParameters(issues)
    })
}
