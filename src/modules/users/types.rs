//! 用户用例的输入和输出，以及对外使用的角色与状态枚举。

use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UserRole {
    SuperAdmin,
    Admin,
    User,
}

impl UserRole {
    pub(crate) const fn is_admin_or_super_admin(self) -> bool {
        matches!(self, Self::Admin | Self::SuperAdmin)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UserStatus {
    Enabled,
    Disabled,
}

/// HTTP 与 CLI 共用的建号参数，交由 Service 校验和哈希密码。
pub struct CreateUser {
    pub username: String,
    pub nickname: String,
    pub password: String,
    pub role: UserRole,
}

/// 用户资料的局部更新。缺省字段沿用数据库当前值。
pub struct UpdateUser {
    pub username: Option<String>,
    pub nickname: Option<String>,
    pub role: Option<UserRole>,
}

/// 本人改密需要旧密码，超管重置他人密码时可省略。
pub struct SetPassword {
    pub old_password: Option<String>,
    pub new_password: String,
}

/// 调用方提交的筛选条件，与 Service 决定的可见范围取交集。
pub struct UserSearch {
    pub id: Option<Uuid>,
    pub username: Option<String>,
    pub nickname: Option<String>,
    pub role: Option<UserRole>,
    pub status: Option<UserStatus>,
}

/// 用户用例向外返回的资料，时间格式由适配层决定。
pub struct UserProfile {
    pub id: Uuid,
    pub username: String,
    pub nickname: String,
    pub role: UserRole,
    pub status: UserStatus,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

/// 验密成功时的账号快照。令牌使用同一条记录的更新时间戳签发。
pub struct LoginSnapshot {
    pub id: Uuid,
    pub username: String,
    pub nickname: String,
    pub updated_at_micros: i64,
}

/// 根据操作者角色确定的列表范围，由 Repository 写入 SQL 查询条件。
pub(super) enum UserVisibility {
    All,
    RegularUsers,
}
