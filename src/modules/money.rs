//! 人民币十进制金额的统一解析与三位小数格式化规则。

use sea_orm::prelude::Decimal;

pub(super) const POSITIVE_MONEY_RULE: &str = "须为正数，最多 17 位整数和 3 位小数";

/// 解析正数人民币金额：允许纯数字或最多 3 位小数，整数部分不超过 17 位且严格大于 0。
pub(super) fn parse_positive_money(raw: &str) -> Option<Decimal> {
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

/// 统一格式化为固定三位小数的十进制字符串。
#[must_use]
pub fn format_money(value: Decimal) -> String {
    format!("{value:.3}")
}

#[cfg(test)]
mod tests {
    use super::{format_money, parse_positive_money};

    #[test]
    fn parses_and_formats_positive_money_up_to_three_decimals() {
        let value = parse_positive_money("35.5").unwrap();
        assert_eq!(format_money(value), "35.500");
        assert_eq!(
            format_money(parse_positive_money("0.001").unwrap()),
            "0.001"
        );
        assert_eq!(
            format_money(parse_positive_money("99999999999999999.999").unwrap()),
            "99999999999999999.999"
        );
        for invalid in [
            "",
            "0",
            "0.000",
            "-1",
            "1.2345",
            "100000000000000000",
            "12.",
            ".5",
            "1e2",
            " 12.5",
        ] {
            assert!(parse_positive_money(invalid).is_none(), "{invalid}");
        }
    }
}
