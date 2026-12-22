use std::collections::HashSet;

use validator::Validate;

use crate::{
    modules::skus::{normalize_specification, SkuSpecification},
    shared::validation::{append_field_issues, no_nul, FieldIssue},
};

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
    normalize_default_skus(input.node_type, &mut input.default_skus)?;
    validate_default_track_production_month(input.node_type, input.default_track_production_month)?;
    Ok(input)
}

pub(super) fn normalize_update(
    mut input: UpdateGoodsCategory,
) -> GoodsCategoryResult<UpdateGoodsCategory> {
    if input.name.is_none()
        && input.sort_order.is_none()
        && input.stat_unit.is_none()
        && input.default_skus.is_none()
        && input.default_track_production_month.is_none()
    {
        return Err(invalid_field(
            "请求体",
            "须至少提供 name、sort_order、stat_unit、default_skus 或 default_track_production_month 中的一项",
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

pub(super) fn normalize_default_skus(
    node_type: GoodsCategoryNodeType,
    defaults: &mut [SkuSpecification],
) -> GoodsCategoryResult<()> {
    if node_type == GoodsCategoryNodeType::Category && !defaults.is_empty() {
        return Err(invalid_field("default_skus", "仅货物节点可维护默认规格"));
    }
    let mut names = HashSet::with_capacity(defaults.len());
    for specification in defaults {
        normalize_specification(specification).map_err(|mut issues| {
            for issue in &mut issues {
                issue.field = if issue.field == "name" {
                    "default_skus[].name"
                } else {
                    "default_skus[].model"
                };
            }
            GoodsCategoryError::InvalidParameters(issues)
        })?;
        if !names.insert(specification.name.to_ascii_lowercase()) {
            return Err(invalid_field(
                "default_skus[].name",
                "同一货物节点下不能重复",
            ));
        }
    }
    Ok(())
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

pub(super) fn validate_default_track_production_month(
    node_type: GoodsCategoryNodeType,
    track: bool,
) -> GoodsCategoryResult<()> {
    if node_type == GoodsCategoryNodeType::Category && track {
        return Err(invalid_field(
            "default_track_production_month",
            "仅货物节点可默认启用生产年月管理",
        ));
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
