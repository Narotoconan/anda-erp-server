use sea_orm::prelude::Decimal;
use std::collections::HashSet;
use uuid::Uuid;
use validator::Validate;

use super::{error::Result, Draft, PricedLine, PurchaseError as Error};
use crate::shared::validation::{normalize_optional_text, trim_in_place, FieldIssue};

pub(super) const fn invalid(field: &'static str, rule: &'static str) -> Error {
    Error::Invalid(FieldIssue::new(field, rule))
}

fn money(raw: &str) -> Option<Decimal> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, "000"));
    if !digits(whole)
        || !digits(fraction)
        || fraction.len() > 3
        || whole.trim_start_matches('0').len() > 17
    {
        return None;
    }
    Decimal::from_str_exact(raw)
        .ok()
        .filter(|n| *n > Decimal::ZERO)
}

pub(super) fn parse_money(s: &str) -> Result<Decimal> {
    money(s).ok_or_else(|| sea_orm::DbErr::Custom("invalid persisted amount".into()).into())
}

pub(super) fn normalize(draft: &mut Draft, creating: bool) -> Result<Vec<PricedLine>> {
    trim_in_place(&mut draft.name);
    draft.note = normalize_optional_text(draft.note.take());
    if let Err(errors) = draft.validate() {
        let fields = errors.errors();
        return Err(if fields.contains_key("name") {
            invalid("name", "须为 1–100 个非空字符且不含空字符")
        } else if fields.contains_key("note") {
            invalid("note", "不能包含空字符")
        } else {
            invalid("lines", "须包含 1–500 行")
        });
    }
    if creating && draft.version.is_some() || !creating && draft.version.is_none_or(|v| v < 1) {
        return Err(invalid("version", "创建时省略，更新时须提交当前正整数版本"));
    }
    let mut ids = HashSet::new();
    let mut total = Decimal::ZERO;
    let mut priced = Vec::with_capacity(draft.lines.len());
    for (i, line) in draft.lines.iter_mut().enumerate() {
        let problem = |name, rule| Error::Line(i, FieldIssue::new(name, rule));
        trim_in_place(&mut line.sku_code);
        let id = line.id.unwrap_or_else(Uuid::now_v7);
        if creating && line.id.is_some() || !ids.insert(id) {
            return Err(problem("id", "新行不得指定 ID，已有行不可重复"));
        }
        if let Err(errors) = line.validate() {
            return Err(if errors.errors().contains_key("sku_code") {
                problem("sku_code", "须为有效的规格编号")
            } else {
                problem("quantity", "须为正整数")
            });
        }
        let price = line
            .unit_price
            .as_deref()
            .map(|s| {
                money(s).ok_or_else(|| problem("unit_price", "须为正数，最多 17 位整数和 3 位小数"))
            })
            .transpose()?;
        line.unit_price = price.map(|n| format!("{n:.3}"));
        let amount = if let (Some(q), Some(p)) = (line.quantity, price) {
            let overflow = || problem("unit_price", "金额超出范围");
            let amount = p.checked_mul(Decimal::from(q)).ok_or_else(overflow)?;
            total = total.checked_add(amount).ok_or_else(overflow)?;
            if total >= Decimal::from(100_000_000_000_000_000_u64) {
                return Err(overflow());
            }
            Some(amount)
        } else {
            None
        };
        priced.push(PricedLine {
            id,
            price,
            amount,
            supplier_name: None,
        });
    }
    Ok(priced)
}
