//! Loco 运维建号入口，解析 CLI 参数并转换用户业务错误。

use loco_rs::prelude::*;

use crate::modules::users::{self, CreateUser, UserError, UserRole};

/// 注册为 `user:create`，可在空库初始化首个超管。
pub struct UserCreate;

#[async_trait]
impl Task for UserCreate {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "user:create".to_string(),
            detail: "Create a user with a username, nickname, password, and role.".to_string(),
        }
    }

    async fn run(&self, app_context: &AppContext, vars: &task::Vars) -> Result<()> {
        let argument = |key| {
            vars.cli_arg(key)
                .map(str::to_owned)
                .map_err(|_| Error::string(&format!("{key} is mandatory")))
        };
        // 角色沿用业务枚举的外部取值，与 HTTP 请求保持一致。
        let role = serde_json::from_value::<UserRole>(serde_json::Value::String(argument("role")?))
            .map_err(|_| Error::string("role must be super_admin, admin, or user"))?;
        let params = CreateUser {
            username: argument("username")?,
            nickname: argument("nickname")?,
            password: argument("password")?,
            role,
        };
        let user = users::create_user_from_cli(&app_context.db, params)
            .await
            .map_err(|error| match error {
                UserError::DuplicateUsername => Error::string("Username already exists"),
                UserError::InvalidParameters(_) => {
                    Error::string("Invalid username, nickname, or password")
                }
                UserError::Database(error) => {
                    Error::string(&format!("Failed to save user: {error}"))
                }
                _ => Error::string("Failed to create user"),
            })?;
        println!("Created user {} ({})", user.username, user.id);
        Ok(())
    }
}
