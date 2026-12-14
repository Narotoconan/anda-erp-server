use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use serde_json::{json, Value};
use serial_test::serial;

use super::{assert_api_error, insert_user, login, PASSWORD};
use crate::support::{create_account, AccountRow};

#[tokio::test]
#[serial]
async fn http_and_cli_share_account_field_validation() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = insert_user(&ctx, "manager", "admin").await;
        let token = login!(server, admin.username, PASSWORD);
        let username = "甲".repeat(64);
        let nickname = "丽".repeat(128);
        let password = " A1甲乙 ";
        let created = server
            .post("/api/users")
            .authorization_bearer(&token)
            .json(&json!({
                "username": format!("　{username} "),
                "nickname": format!("  {nickname}　"),
                "role": "user",
                "password": password,
            }))
            .await;
        assert_eq!(created.status_code(), 201, "{}", created.text());
        let data = &created.json::<Value>()["data"];
        assert_eq!(data["username"], username);
        assert_eq!(data["nickname"], nickname);
        let _ = login!(server, format!("　{username} "), password);

        create_account(&ctx, " 乙丙　", "　丁丁 ", password, "user")
            .await
            .unwrap();
        let account = AccountRow::by_username(&ctx.db, "乙丙").await;
        assert_eq!(account.nickname, "丁丁");
        let _ = login!(server, account.username, password);

        for (username, nickname, password, message) in [
            ("甲", "乙", PASSWORD, "username 长度须为 2–64 个字符"),
            ("带\t控制符", "昵称", PASSWORD, "username 不能包含控制字符"),
            (
                "合法名称",
                "带\u{009f}控制符",
                PASSWORD,
                "nickname 不能包含控制字符",
            ),
            ("合法名称", "　", PASSWORD, "nickname 长度须为 2–128 个字符"),
            ("合法名称", "昵称", "太短", "password 长度须为 6–64 个字符"),
            (
                "合法名称",
                "昵称",
                "abcdef",
                "password 须同时包含英文字母和数字",
            ),
            (
                "合法名称",
                "昵称",
                "123456",
                "password 须同时包含英文字母和数字",
            ),
        ] {
            let response = server
                .post("/api/users")
                .authorization_bearer(&token)
                .json(&json!({
                    "username": username, "nickname": nickname,
                    "role": "user", "password": password,
                }))
                .await;
            assert_api_error!(response, 400, 40002);
            assert_eq!(response.json::<Value>()["message"], message);

            let error = create_account(&ctx, username, nickname, password, "user")
                .await
                .unwrap_err();
            assert_eq!(error.to_string(), "Invalid username, nickname, or password");
        }

        let list = server
            .get("/api/users?username=%E7%94%B2")
            .authorization_bearer(&token)
            .await;
        list.assert_status_ok();
        assert_eq!(list.json::<Value>()["data"]["total"], 1);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn user_writes_preserve_permission_and_validation_order() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = insert_user(&ctx, "manager", "admin").await;
        let target = insert_user(&ctx, "worker", "user").await;
        let token = login!(server, admin.username, PASSWORD);
        let path = format!("/api/users/{}", target.id);

        let response = server.post("/api/users")
            .authorization_bearer(&token)
            .json(&json!({"username": "甲", "nickname": "名字", "password": "short", "role": "admin"}))
            .await;
        assert_api_error!(response, 400, 40002);
        let response = server.post("/api/users")
            .authorization_bearer(&token)
            .json(&json!({"username": "新用户", "nickname": "名字", "password": "short", "role": "admin"}))
            .await;
        assert_api_error!(response, 403, 40301);

        let response = server.patch(&path).authorization_bearer(&token)
            .json(&json!({"username": "甲", "role": "admin"})).await;
        assert_api_error!(response, 403, 40301);
        for patch in [json!({}), json!({"username": "甲\0乙", "nickname": null})] {
            let response = server.patch(&path).authorization_bearer(&token).json(&patch).await;
            assert_api_error!(response, 400, 40002);
        }
        let updated = server.patch(&path).authorization_bearer(&token)
            .json(&json!({"username": "  新名称　", "nickname": null})).await;
        updated.assert_status_ok();
        assert_eq!(updated.json::<Value>()["data"]["username"], "新名称");
        assert_eq!(updated.json::<Value>()["data"]["nickname"], target.nickname);

        let owner_token = login!(server, "新名称", PASSWORD);
        let password_path = format!("{path}/password");
        let response = server.put(&password_path).authorization_bearer(&owner_token)
            .json(&json!({"old_password": "wrong", "new_password": "short"})).await;
        assert_api_error!(response, 400, 40002);
        assert_eq!(response.json::<Value>()["message"], "旧密码错误");

        let response = server.put(&password_path).authorization_bearer(&owner_token)
            .json(&json!({"old_password": PASSWORD, "new_password": "short"})).await;
        assert_api_error!(response, 400, 40002);
        assert_eq!(response.json::<Value>()["message"], "new_password 长度须为 6–64 个字符");

        let new_password = " a1甲乙 ";
        server.put(&password_path).authorization_bearer(&owner_token)
            .json(&json!({"old_password": PASSWORD, "new_password": new_password})).await
            .assert_status_ok();
        let trimmed = server.post("/api/auth/login")
            .json(&json!({"username": "新名称", "password": new_password.trim()})).await;
        assert_api_error!(trimmed, 401, 40101);
        let _ = login!(server, "新名称", new_password);
    })
    .await;
}
