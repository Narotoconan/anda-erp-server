//! 接口响应的日期时间统一格式化为 UTC，精确到秒。

use sea_orm::prelude::DateTimeWithTimeZone;

pub(super) fn format_date_time(value: DateTimeWithTimeZone) -> String {
    value.to_utc().format("%Y-%m-%d %H:%M:%S").to_string()
}

#[cfg(test)]
mod tests {
    use super::{format_date_time, DateTimeWithTimeZone};

    #[test]
    fn formats_date_time_as_utc_to_the_second() {
        let timestamp =
            DateTimeWithTimeZone::parse_from_rfc3339("2026-11-25T22:31:44.662652+08:00").unwrap();
        assert_eq!(format_date_time(timestamp), "2026-11-25 14:31:44");
    }
}
