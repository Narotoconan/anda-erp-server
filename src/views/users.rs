//! 用户管理的 HTTP 数据结构，以及业务输入、输出和错误的转换。

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::modules::users::{
    CreateUser, SetPassword, UpdateUser, UserError, UserProfile, UserRole, UserSearch, UserStatus,
};

use super::{
    date_time::format_date_time, parameters::deserialize_optional_filter, response::ApiError,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateUserParams {
    pub username: String,
    pub nickname: String,
    /// 须同时包含英文字母和数字，首尾空白计入长度。
    #[schema(
        format = "password",
        write_only,
        min_length = 6,
        max_length = 64,
        pattern = r"[A-Za-z][\s\S]*[0-9]|[0-9][\s\S]*[A-Za-z]"
    )]
    pub password: String,
    pub role: UserRole,
}

// PATCH 中缺省字段和显式 null 都表示沿用当前值。
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateUserParams {
    pub username: Option<String>,
    pub nickname: Option<String>,
    pub role: Option<UserRole>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetStatusParams {
    pub status: UserStatus,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPasswordParams {
    #[schema(format = "password", write_only)]
    pub old_password: Option<String>,
    /// 须同时包含英文字母和数字，首尾空白计入长度。
    #[schema(
        format = "password",
        write_only,
        min_length = 6,
        max_length = 64,
        pattern = r"[A-Za-z][\s\S]*[0-9]|[0-9][\s\S]*[A-Za-z]"
    )]
    pub new_password: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct UserFilters {
    /// 用户 ID。省略、空字符串和纯空白均表示跳过此筛选。
    #[param(value_type = Option<String>, format = "uuid")]
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub id: Option<Uuid>,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub username: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub nickname: Option<String>,
    /// 用户角色。省略、空字符串和纯空白均表示查询所有可见角色。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub role: Option<UserRole>,
    /// 账号状态。省略、空字符串和纯空白均表示查询所有状态。
    #[serde(default, deserialize_with = "deserialize_optional_filter")]
    pub status: Option<UserStatus>,
}

#[derive(Serialize, ToSchema)]
pub struct UserResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub username: String,
    pub nickname: String,
    pub role: UserRole,
    pub status: UserStatus,
    /// 创建时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-11-25 14:31:44")]
    pub created_at: String,
    /// 更新时间，格式为 YYYY-MM-DD HH:mm:ss（UTC）。
    #[schema(example = "2026-11-25 14:31:44")]
    pub updated_at: String,
}

impl From<UserProfile> for UserResponse {
    fn from(user: UserProfile) -> Self {
        Self {
            id: user.id,
            username: user.username,
            nickname: user.nickname,
            role: user.role,
            status: user.status,
            created_at: format_date_time(user.created_at),
            updated_at: format_date_time(user.updated_at),
        }
    }
}

impl From<CreateUserParams> for CreateUser {
    fn from(input: CreateUserParams) -> Self {
        Self {
            username: input.username,
            nickname: input.nickname,
            password: input.password,
            role: input.role,
        }
    }
}

impl From<UpdateUserParams> for UpdateUser {
    fn from(input: UpdateUserParams) -> Self {
        Self {
            username: input.username,
            nickname: input.nickname,
            role: input.role,
        }
    }
}

impl From<SetPasswordParams> for SetPassword {
    fn from(input: SetPasswordParams) -> Self {
        Self {
            old_password: input.old_password,
            new_password: input.new_password,
        }
    }
}

impl From<UserFilters> for UserSearch {
    fn from(input: UserFilters) -> Self {
        Self {
            id: input.id,
            username: input.username,
            nickname: input.nickname,
            role: input.role,
            status: input.status,
        }
    }
}

impl From<UserError> for ApiError {
    fn from(error: UserError) -> Self {
        match error {
            UserError::InvalidParameters(issues) => Self::InvalidFields(issues),
            UserError::InvalidOldPassword => Self::InvalidOldPassword,
            UserError::InvalidCredentials => Self::InvalidCredentials,
            // 会话错误沿用鉴权适配层的同一套 HTTP 映射。
            UserError::Session(error) => error.into(),
            UserError::Forbidden => Self::Forbidden,
            UserError::NotFound => Self::NotFound("用户不存在"),
            UserError::DuplicateUsername => Self::DuplicateName("用户名称已存在"),
            UserError::DeleteEnabled => Self::DisableBeforeDelete("请先停用用户"),
            UserError::LastSuperAdmin => Self::StateConflict("至少保留一个启用的超管"),
            UserError::Database(error) => Self::internal(error),
            UserError::PasswordComputation => Self::internal(error),
        }
    }
}
