//! 库存过账与查询参数校验。

use std::collections::HashSet;

use crate::shared::validation::{normalize_optional_text, trim_in_place, FieldIssue};

use super::{
    error::{InventoryError, InventoryResult},
    types::{
        current_year_month_utc8, InventoryMovementSearch, PostMovements, ProductionMonth,
        MAX_PRODUCTION_YEAR, MIN_PRODUCTION_YEAR,
    },
};

const MAX_LINES: usize = 500;
const MAX_NOTE_CHARS: usize = 500;
const MAX_SKU_CODE_LEN: usize = 32;

pub(super) fn validate_year(year: i32) -> InventoryResult<i32> {
    if !(MIN_PRODUCTION_YEAR..=MAX_PRODUCTION_YEAR).contains(&year) {
        return Err(InventoryError::InvalidParameters(vec![FieldIssue::new(
            "year",
            "须为 2000–2100 之间的年份",
        )]));
    }
    Ok(year)
}

pub(super) fn normalize_sku_code(raw: &str) -> Result<String, FieldIssue> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.len() > MAX_SKU_CODE_LEN {
        return Err(FieldIssue::new("sku_code", "须为有效的规格编号"));
    }
    Ok(trimmed.to_owned())
}

pub(super) fn normalize_movement_search(
    mut filters: InventoryMovementSearch,
) -> InventoryResult<InventoryMovementSearch> {
    if let Some(code) = filters.sku_code.take() {
        filters.sku_code = Some(
            normalize_sku_code(&code)
                .map_err(|issue| InventoryError::InvalidParameters(vec![issue]))?,
        );
    }
    if let Some(month) = filters.production_month.take() {
        let parsed = ProductionMonth::parse(&month).ok_or_else(|| {
            InventoryError::InvalidParameters(vec![FieldIssue::new(
                "production_month",
                "须为 YYYY-MM 格式的有效年月",
            )])
        })?;
        filters.production_month = Some(parsed.to_string());
    }
    if let Some(code) = filters.code.take() {
        let trimmed = code.trim();
        if trimmed.contains('\0') || trimmed.len() > MAX_SKU_CODE_LEN {
            return Err(InventoryError::InvalidParameters(vec![FieldIssue::new(
                "code",
                "格式无效",
            )]));
        }
        if !trimmed.is_empty() {
            filters.code = Some(trimmed.to_owned());
        }
    }
    if let (Some(from), Some(to)) = (filters.date_from, filters.date_to) {
        if from > to {
            return Err(InventoryError::InvalidParameters(vec![FieldIssue::new(
                "date_from",
                "不能晚于 date_to",
            )]));
        }
    }
    Ok(filters)
}

pub(super) fn normalize_post(mut input: PostMovements) -> InventoryResult<PostMovements> {
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        return Err(InventoryError::InvalidParameters(vec![FieldIssue::new(
            "lines",
            "须包含 1–500 条明细",
        )]));
    }
    input.note = normalize_note(input.note)
        .map_err(|rule| InventoryError::InvalidParameters(vec![FieldIssue::new("note", rule)]))?;

    let current_month = current_year_month_utc8();
    let mut seen_keys: HashSet<(String, Option<String>)> =
        HashSet::with_capacity(input.lines.len());

    for (index, line) in input.lines.iter_mut().enumerate() {
        trim_in_place(&mut line.sku_code);
        if line.sku_code.is_empty()
            || line.sku_code.contains('\0')
            || line.sku_code.len() > MAX_SKU_CODE_LEN
        {
            return Err(InventoryError::InvalidLine(
                index,
                FieldIssue::new("sku_code", "须为有效的规格编号"),
            ));
        }
        if line.quantity <= 0 {
            return Err(InventoryError::InvalidLine(
                index,
                FieldIssue::new("quantity", "须为正整数"),
            ));
        }
        if let Some(raw_month) = line.production_month.take() {
            let trimmed = raw_month.trim();
            if !trimmed.is_empty() {
                let parsed = ProductionMonth::parse(trimmed).ok_or_else(|| {
                    InventoryError::InvalidLine(
                        index,
                        FieldIssue::new("production_month", "须为 YYYY-MM 格式的有效年月"),
                    )
                })?;
                if parsed > current_month {
                    return Err(InventoryError::InvalidLine(
                        index,
                        FieldIssue::new("production_month", "不能晚于当前年月"),
                    ));
                }
                line.production_month = Some(parsed.to_string());
            }
        }
        line.note = normalize_note(line.note.take())
            .map_err(|rule| InventoryError::InvalidLine(index, FieldIssue::new("note", rule)))?;

        if !seen_keys.insert((line.sku_code.clone(), line.production_month.clone())) {
            return Err(InventoryError::InvalidLine(
                index,
                FieldIssue::new("sku_code", "同一请求中不能重复提交相同的规格型号与生产年月"),
            ));
        }
    }

    Ok(input)
}

fn normalize_note(raw: Option<String>) -> Result<Option<String>, &'static str> {
    let Some(note) = normalize_optional_text(raw) else {
        return Ok(None);
    };
    if note.contains('\0') {
        return Err("不能包含空字符");
    }
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err("长度不能超过 500 个字符");
    }
    Ok(Some(note))
}
