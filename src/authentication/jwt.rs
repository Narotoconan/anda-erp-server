//! JWT 签发、验签和会话快照。账号状态与业务授权由用例校验。

use jsonwebtoken::{
    decode, encode, errors::Error as JwtError, Algorithm, DecodingKey, EncodingKey, Header,
    Validation,
};
use loco_rs::config::JWT;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// Claim 名称及微秒精度与已发布的 JWT 契约一致。
#[derive(Serialize, Deserialize)]
struct Claims {
    sub: Uuid,
    exp: u64,
    updated_at_micros: i64,
}

/// 以登录时读到的账号时间戳签发令牌。
pub fn issue(config: &JWT, id: Uuid, updated_at_micros: i64) -> Result<String, JwtError> {
    let claims = Claims {
        sub: id,
        exp: jsonwebtoken::get_current_timestamp().saturating_add(config.expiration),
        updated_at_micros,
    };
    let key = EncodingKey::from_secret(config.secret.as_bytes())?;
    encode(&Header::new(Algorithm::HS256), &claims, &key)
}

pub enum VerificationError {
    InvalidKey(JwtError),
    InvalidToken,
}

/// 已通过签名与有效期检查的会话，供用户模块继续核对账号记录。
#[derive(Clone, Copy)]
pub struct VerifiedSession {
    id: Uuid,
    updated_at_micros: i64,
}

impl VerifiedSession {
    pub(crate) const fn id(self) -> Uuid {
        self.id
    }

    pub(crate) const fn updated_at_micros(self) -> i64 {
        self.updated_at_micros
    }

    /// 只在 JWT 签名和有效期均通过检查后构造会话。
    pub fn verify(config: &JWT, token: &str) -> Result<Self, VerificationError> {
        let mut validation = Validation::new(Algorithm::HS256);
        // 沿用零宽限期的过期规则，以服务端时钟为准。
        validation.leeway = 0;
        let key = DecodingKey::from_secret(config.secret.as_bytes())
            .map_err(VerificationError::InvalidKey)?;
        let claims = decode::<Claims>(token, &key, &validation)
            .map_err(|_| VerificationError::InvalidToken)?
            .claims;
        Ok(Self {
            id: claims.sub,
            updated_at_micros: claims.updated_at_micros,
        })
    }
}
