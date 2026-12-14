//! 集成测试通过已注册任务准备账号，并使用 SQL 断言其持久化结果。

use anda_erp_api::app::App;
use loco_rs::{app::AppContext, boot::run_task, task::Vars};
use sea_orm::{
    entity::prelude::DateTimeWithTimeZone, ConnectionTrait, DbBackend, FromQueryResult, Statement,
};
use uuid::Uuid;

pub const PASSWORD: &str = "test-password1";

/// 测试专用的查询结果，允许核对密码哈希和软删除状态。
#[derive(FromQueryResult)]
pub struct AccountRow {
    pub id: Uuid,
    pub username: String,
    pub nickname: String,
    pub role: String,
    pub status: String,
    pub password_hash: String,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
    pub deleted_at: Option<DateTimeWithTimeZone>,
}

impl AccountRow {
    pub async fn by_username(db: &impl ConnectionTrait, username: &str) -> Self {
        Self::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT id, username, nickname, role::text, status::text, password_hash,
                    created_at, updated_at, deleted_at FROM users
             WHERE username = $1 AND deleted_at IS NULL",
            [username.into()],
        ))
        .one(db)
        .await
        .unwrap()
        .expect("expected live account")
    }

    pub async fn by_id(db: &impl ConnectionTrait, id: Uuid) -> Self {
        Self::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT id, username, nickname, role::text, status::text, password_hash,
                    created_at, updated_at, deleted_at FROM users WHERE id = $1",
            [id.into()],
        ))
        .one(db)
        .await
        .unwrap()
        .expect("expected stored account")
    }
}

pub async fn create_account(
    ctx: &AppContext,
    username: &str,
    nickname: &str,
    password: &str,
    role: &str,
) -> loco_rs::Result<()> {
    let args = Vars::from_args(
        [
            ("username", username),
            ("nickname", nickname),
            ("password", password),
            ("role", role),
        ]
        .map(|(key, value)| format!("{key}:{value}"))
        .into(),
    );
    run_task::<App>(ctx, Some(&"user:create".to_owned()), &args).await
}

pub async fn insert_user(ctx: &AppContext, username: &str, role: &str) -> AccountRow {
    create_account(
        ctx,
        username,
        &format!("Profile {username}"),
        PASSWORD,
        role,
    )
    .await
    .unwrap();
    AccountRow::by_username(&ctx.db, username).await
}
