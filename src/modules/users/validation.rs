//! 账号字段规则由用户 Service 调用，HTTP DTO 和 CLI 负责解析输入。

use validator::{Validate, ValidationError};

use crate::shared::validation::append_field_issues;

use super::error::{UserError, UserResult};

// 每个调用阶段只提供当前要检查的字段，保留字段校验与授权之间的顺序。
#[derive(Validate)]
struct AccountNames<'a> {
    #[validate(length(min = 2, max = 64), custom(function = "no_control_characters"))]
    username: Option<&'a str>,
    #[validate(length(min = 2, max = 128), custom(function = "no_control_characters"))]
    nickname: Option<&'a str>,
}

#[derive(Validate)]
struct NewPassword<'a> {
    #[validate(length(min = 6, max = 64))]
    password: &'a str,
}

pub(super) fn normalize_username(value: &str) -> UserResult<String> {
    let username = value.trim();
    validate_names(Some(username), None)?;
    Ok(username.to_owned())
}

/// 长度按修剪后的 Unicode 字符计数。固定字段顺序，避免哈希表迭代顺序影响首条提示。
pub(super) fn validate_names(username: Option<&str>, nickname: Option<&str>) -> UserResult<()> {
    AccountNames { username, nickname }
        .validate()
        .map_err(|error| {
            let mut issues = Vec::new();
            for (field, length_rule) in [
                ("username", "长度须为 2–64 个字符"),
                ("nickname", "长度须为 2–128 个字符"),
            ] {
                append_field_issues(&mut issues, &error, field, field, |code| {
                    if code == "control_character" {
                        "不能包含控制字符"
                    } else {
                        length_rule
                    }
                });
            }
            UserError::InvalidParameters(issues)
        })
}

pub(super) fn validate_new_password(password: &str, field: &'static str) -> UserResult<()> {
    // 密码按原样检查，首尾空白也计入长度。
    NewPassword { password }
        .validate()
        .map_err(|_| UserError::invalid_field(field, "长度须为 6–64 个字符"))?;
    if !password.bytes().any(|byte| byte.is_ascii_alphabetic())
        || !password.bytes().any(|byte| byte.is_ascii_digit())
    {
        return Err(UserError::invalid_field(field, "须同时包含英文字母和数字"));
    }
    Ok(())
}

fn no_control_characters(value: &str) -> Result<(), ValidationError> {
    if value.chars().any(char::is_control) {
        Err(ValidationError::new("control_character"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_username, validate_names, validate_new_password, UserError};

    #[test]
    fn account_text_is_trimmed_and_validated_in_characters() {
        assert_eq!(normalize_username("\t　甲乙 \n").unwrap(), "甲乙");
        assert_eq!(
            normalize_username(&"甲".repeat(64)).unwrap(),
            "甲".repeat(64)
        );
        assert!(validate_names(None, Some(&"甲".repeat(128))).is_ok());
        for invalid in [" ", "甲", "甲\t乙", "甲\u{009f}乙", &"甲".repeat(65)] {
            assert!(matches!(
                normalize_username(invalid),
                Err(UserError::InvalidParameters(_))
            ));
        }
        for invalid in ["　", "甲", "甲\0乙", &"甲".repeat(129)] {
            assert!(matches!(
                validate_names(None, Some(invalid.trim())),
                Err(UserError::InvalidParameters(_))
            ));
        }
        let Err(UserError::InvalidParameters(issues)) = validate_names(Some("甲"), Some("乙"))
        else {
            panic!("expected two invalid fields");
        };
        assert_eq!(
            issues.iter().map(|issue| issue.field).collect::<Vec<_>>(),
            ["username", "nickname"]
        );
    }

    #[test]
    fn accepts_new_password_length_boundaries_including_whitespace() {
        assert!(validate_new_password(" A1甲! ", "password").is_ok());
        assert!(validate_new_password(&format!("{}z0", "甲".repeat(62)), "password").is_ok());
    }

    #[test]
    fn requires_ascii_letters_and_digits_in_new_passwords() {
        for password in ["abcdef", "123456", "甲乙丙丁戊1", "Ａ12345", "abcde１"] {
            assert!(matches!(
                validate_new_password(password, "password"),
                Err(UserError::InvalidParameters(_))
            ));
        }
    }
}
