//! 登录请求和响应的 HTTP 字段与 `OpenAPI` 定义。

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::modules::users::LoginSnapshot;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(title = "登录请求")]
pub struct LoginParams {
    #[schema(example = "erp_admin")]
    pub username: String,
    #[schema(format = "password", write_only)]
    pub password: String,
}

#[derive(Serialize, ToSchema)]
#[schema(title = "登录结果")]
pub struct LoginResponse {
    /// 调用需要登录的接口时，在请求头中发送 Authorization: Bearer <token>。
    pub token: String,
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub username: String,
    pub nickname: String,
}

impl LoginResponse {
    pub(crate) fn new(user: LoginSnapshot, token: String) -> Self {
        Self {
            token,
            id: user.id,
            username: user.username,
            nickname: user.nickname,
        }
    }
}
