//! 用户业务模块，对调用方提供用例、会话校验和业务类型。

// 保留显式的 Crate 内重导出，子模块通过各自的可见性约束内部实现。
#![allow(clippy::redundant_pub_crate)]

mod error;
mod repository;
mod service;
mod types;
mod validation;

pub(crate) use error::{SessionError, UserError};
pub(crate) use service::{
    create_user, create_user_from_cli, current_user, delete_user, get_user, list_users, login,
    set_user_password, set_user_status, update_user,
};
// 其他业务模块可通过此入口取得校验后的操作者，再按各自的业务规则授权。
#[allow(unused_imports)]
pub(crate) use service::Actor;
pub(crate) use service::{validate_session, validate_session_for_write};
pub(crate) use types::{
    CreateUser, LoginSnapshot, SetPassword, UpdateUser, UserProfile, UserRole, UserSearch,
    UserStatus,
};
