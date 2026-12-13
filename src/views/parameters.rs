//! 共用参数解析与反序列化错误中的公开字段名提取。

use std::{error::Error, fmt::Display, str::FromStr};

use axum::extract::{
    rejection::{JsonRejection, PathRejection, QueryRejection},
    Path,
};
use serde::{
    de::{value, IntoDeserializer},
    Deserialize, Deserializer,
};
use serde_path_to_error::Segment;
use uuid::Uuid;

use super::response::ApiError;
use crate::shared::validation::FieldIssue;

pub fn uuid_path(path: Result<Path<Uuid>, PathRejection>) -> Result<Uuid, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::invalid_field("id", "须为有效的 UUID"))?;
    Ok(id)
}

pub fn deserialize_optional_filter<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<String>::deserialize(deserializer)?
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| T::deserialize(value.into_deserializer()))
        .transpose()
}

/// URL 中的数字、布尔值先跳过空白，再按各自的字符串格式解析。
pub fn parse_optional_filter<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: FromStr,
    T::Err: Display,
{
    let value: Option<String> = deserialize_optional_filter(deserializer)?;
    value
        .map(|s| s.parse().map_err(serde::de::Error::custom))
        .transpose()
}

/// 区分字段缺省和显式 null，由字段类型决定是否允许 null。
pub fn deserialize_present_value<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    T::deserialize(deserializer).map(Some)
}

pub fn json_error(error: loco_rs::Error, fields: &[&'static str]) -> ApiError {
    map_json_error(error, fields, false)
}

/// 需要逐行纠错的表单保留数组下标。旧接口仍用原来的通用数组字段名。
pub fn indexed_json_error(error: loco_rs::Error, fields: &[&'static str]) -> ApiError {
    map_json_error(error, fields, true)
}

fn map_json_error(error: loco_rs::Error, fields: &[&'static str], indexed: bool) -> ApiError {
    if let loco_rs::Error::JsonRejection(JsonRejection::JsonDataError(rejection)) = &error {
        if let Some(details) = find_deserialization_error::<serde_json::Error>(rejection) {
            return invalid_input(details, fields, "请求体", indexed);
        }
    }
    error.into()
}

pub fn query_error(error: &QueryRejection, fields: &[&'static str]) -> ApiError {
    find_deserialization_error::<value::Error>(error)
        .map_or(ApiError::InvalidParameters, |details| {
            invalid_input(details, fields, "查询参数", false)
        })
}

fn find_deserialization_error<'a, T: Error + 'static>(
    mut error: &'a (dyn Error + 'static),
) -> Option<&'a serde_path_to_error::Error<T>> {
    loop {
        if let Some(details) = error.downcast_ref::<serde_path_to_error::Error<T>>() {
            return Some(details);
        }
        error = error.source()?;
    }
}

fn invalid_input<T: Error>(
    error: &serde_path_to_error::Error<T>,
    fields: &[&'static str],
    input: &'static str,
    indexed: bool,
) -> ApiError {
    // Serde 的原始错误可能包含参数值。这里只识别错误类型和 DTO 声明的字段。
    let description = error.inner().to_string();
    let mut path = error.path().iter();
    let field_from_path = match path.next() {
        Some(Segment::Map { key }) => Some(key.as_str()),
        _ => None,
    };
    let item_path = path.next();
    let nested_field = match path.next() {
        Some(Segment::Map { key }) => Some(key.as_str()),
        _ => None,
    };
    let (field, rule) = if let Some(field) = quoted_field(&description, "missing field ") {
        (Some(field), "为必填项")
    } else if let Some(field) = quoted_field(&description, "duplicate field ") {
        (Some(field), "重复传入")
    } else if description.starts_with("unknown field ") {
        return ApiError::invalid_field(input, "包含未知字段");
    } else if description.starts_with("invalid type: null,") {
        (nested_field.or(field_from_path), "不能为 null")
    } else {
        (nested_field.or(field_from_path), "值或格式有误")
    };
    if let (Some(root), Some(Segment::Seq { index })) = (field_from_path, item_path) {
        let item = format!("{root}[]");
        let nested = field.map(|name| format!("{item}.{name}"));
        let declared = [nested.as_deref(), Some(item.as_str()), Some(root)]
            .into_iter()
            .flatten()
            .find_map(|candidate| fields.iter().copied().find(|name| *name == candidate));
        if let Some(field) = declared {
            if let Some((list, name)) = field.split_once("[]").filter(|_| indexed) {
                let issue = FieldIssue::new(name.trim_start_matches('.'), rule);
                return ApiError::InvalidElement(list, *index, issue);
            }
            return ApiError::invalid_field(field, rule);
        }
    }

    let field = fields.iter().copied().find(|name| Some(*name) == field);
    field.map_or_else(
        || ApiError::invalid_field(input, "结构或格式有误"),
        |name| ApiError::invalid_field(name, rule),
    )
}

fn quoted_field<'a>(error: &'a str, prefix: &str) -> Option<&'a str> {
    error
        .strip_prefix(prefix)?
        .strip_prefix('`')?
        .split_once('`')
        .map(|(field, _)| field)
}
