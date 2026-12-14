use anda_erp_api::app::App;
use axum::http::header;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use loco_rs::testing::prelude::*;
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{assert_api_error, insert_user, PASSWORD};

const USERNAME: &str = "test_account";

#[tokio::test]
#[serial]
async fn can_login_and_get_current_user() {
    request::<App, _, _>(|server, ctx| async move {
        let user = insert_user(&ctx, USERNAME, "user").await;
        let login = server
            .post("/api/auth/login")
            .json(&json!({ "username": " TEST_ACCOUNT ", "password": PASSWORD }))
            .await;
        login.assert_status_ok();
        login.assert_header(header::CONTENT_TYPE, "application/json");
        let body: Value = login.json();
        let token = body["data"]["token"].as_str().expect("login token");
        login.assert_json(&json!({
            "code": 0,
            "message": "登录成功",
            "data": { "token": token, "id": user.id, "username": user.username, "nickname": user.nickname }
        }));
        let config = ctx.config.get_jwt_config().unwrap();
        let claims = decode::<Value>(
            token,
            &DecodingKey::from_secret(config.secret.as_bytes()).unwrap(),
            &Validation::new(Algorithm::HS256),
        )
        .unwrap()
        .claims;
        assert_eq!(claims["sub"], user.id.to_string());
        assert_eq!(claims["updated_at_micros"], user.updated_at.timestamp_micros());
        assert!(claims.get("pid").is_none());

        let current = server
            .get("/api/auth/current")
            .authorization_bearer(token)
            .await;
        current.assert_status_ok();
        current.assert_json(&json!({
            "code": 0,
            "message": "查询成功",
            "data": {
                "id": user.id, "username": user.username, "nickname": user.nickname,
                "role": "user", "status": "enabled",
                "created_at": user.created_at.to_utc().format("%Y-%m-%d %H:%M:%S").to_string(),
                "updated_at": user.updated_at.to_utc().format("%Y-%m-%d %H:%M:%S").to_string()
            }
        }));

        let old_claims = |expiration| {
            encode(
                &Header::new(Algorithm::HS256),
                &json!({
                    "sub": user.id,
                    "exp": expiration,
                    "updated_at_micros": user.updated_at.timestamp_micros()
                }),
                &EncodingKey::from_secret(config.secret.as_bytes()).unwrap(),
            )
            .unwrap()
        };
        let now = jsonwebtoken::get_current_timestamp();
        let compatible = server.get("/api/auth/current")
            .authorization_bearer(old_claims(now + 60)).await;
        compatible.assert_json(&current.json::<Value>());
        let expired = server.get("/api/auth/current")
            .authorization_bearer(old_claims(now - 60)).await;
        assert_api_error!(expired, 401, 40102);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn login_accepts_a_short_historical_password_hash() {
    use sea_orm::{ConnectionTrait, DbBackend, Statement};

    request::<App, _, _>(|server, ctx| async move {
        ctx.db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO users (id, username, nickname, password_hash, role) VALUES ($1, 'old_account', 'Legacy', $2, 'user')",
            [
                Uuid::now_v7().into(),
                loco_rs::hash::hash_password("old").unwrap().into(),
            ],
        )).await.unwrap();
        let response = server.post("/api/auth/login")
            .json(&json!({"username": " OLD_ACCOUNT ", "password": "old"}))
            .await;
        response.assert_status_ok();
        let data = &response.json::<Value>()["data"];
        assert_eq!(data["username"], "old_account");
        let path = format!("/api/users/{}/password", data["id"].as_str().unwrap());
        server.put(&path).authorization_bearer(data["token"].as_str().unwrap())
            .json(&json!({"old_password": "old", "new_password": "abc123"}))
            .await.assert_status_ok();
    })
    .await;
}

#[tokio::test]
#[serial]
async fn rejects_invalid_credentials() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, USERNAME, "user").await;
        for (username, password) in [
            (USERNAME, "wrong-password"),
            ("unknown_user", PASSWORD),
            ("甲", PASSWORD),
            ("账号\0名称", PASSWORD),
        ] {
            let response = server
                .post("/api/auth/login")
                .json(&json!({ "username": username, "password": password }))
                .await;
            assert_api_error!(response, 401, 40101);
            response.assert_json(&json!({
                "code": 40101,
                "message": "用户名或密码错误",
                "data": null
            }));
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn current_user_requires_a_valid_token() {
    request::<App, _, _>(|server, ctx| async move {
        let response = server.get("/api/auth/current").await;
        assert_api_error!(response, 401, 40102);
        response.assert_header(header::WWW_AUTHENTICATE, "Bearer");
        let response = server
            .get("/api/auth/current")
            .authorization_bearer("invalid-token")
            .await;
        assert_api_error!(response, 401, 40102);
        let config = ctx.config.get_jwt_config().unwrap();
        let legacy_token = loco_rs::auth::jwt::JWT::new(&config.secret)
            .generate_token(
                config.expiration,
                Uuid::now_v7().to_string(),
                serde_json::Map::new(),
            )
            .unwrap();
        let legacy = server
            .get("/api/auth/current")
            .authorization_bearer(legacy_token)
            .await;
        assert_api_error!(legacy, 401, 40102);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn current_user_reports_missing_account() {
    request::<App, _, _>(|server, ctx| async move {
        let config = ctx.config.get_jwt_config().unwrap();
        let token = encode(
            &Header::new(Algorithm::HS256),
            &json!({
                "sub": Uuid::now_v7(), "updated_at_micros": 0,
                "exp": jsonwebtoken::get_current_timestamp() + 60,
            }),
            &EncodingKey::from_secret(config.secret.as_bytes()).unwrap(),
        )
        .unwrap();
        let response = server
            .get("/api/auth/current")
            .authorization_bearer(token)
            .await;
        assert_api_error!(response, 404, 40402);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn login_uses_the_api_error_body_for_rejected_requests() {
    request::<App, _, _>(|server, _| async move {
        let login = "/api/auth/login";
        let invalid_json = server
            .post(login)
            .text("{")
            .content_type("application/json")
            .await;
        assert_api_error!(invalid_json, 400, 40001);
        let missing_field = server
            .post(login)
            .json(&json!({ "username": USERNAME }))
            .await;
        assert_api_error!(missing_field, 400, 40002);
        assert_eq!(
            missing_field.json::<Value>()["message"],
            "password 为必填项"
        );
        let wrong_type = server
            .post(login)
            .json(&json!({ "username": USERNAME, "password": 123 }))
            .await;
        assert_api_error!(wrong_type, 400, 40002);
        assert_eq!(
            wrong_type.json::<Value>()["message"],
            "password 值或格式有误"
        );
        let null_password = server
            .post(login)
            .json(&json!({ "username": USERNAME, "password": null }))
            .await;
        assert_api_error!(null_password, 400, 40002);
        assert_eq!(
            null_password.json::<Value>()["message"],
            "password 不能为 null"
        );
        let wrong_media_type = server.post(login).text("{}").await;
        assert_api_error!(wrong_media_type, 415, 41501);
        let oversized = server
            .post(login)
            .text(" ".repeat(2_000_001))
            .content_type("application/json")
            .await;
        assert_api_error!(oversized, 413, 41301);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn api_routing_errors_use_the_api_error_body() {
    request::<App, _, _>(|server, _| async move {
        assert_api_error!(server.get("/api").await, 404, 40401);
        assert_api_error!(server.get("/api/auth/missing").await, 404, 40401);
        let wrong_method = server.get("/api/auth/login").await;
        assert_api_error!(wrong_method, 405, 40501);
        wrong_method.assert_header(header::ALLOW, "POST");

        let head = server
            .method(axum::http::Method::HEAD, "/api/missing")
            .await;
        assert_eq!(head.status_code(), 404);
        assert!(head.text().is_empty());

        let health = server.get("/_health").await;
        health.assert_status_ok();
        health.assert_json(&json!({ "ok": true }));
    })
    .await;
}
