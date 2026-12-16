use std::{rc::Rc, time::Duration};

use anda_erp_api::app::App;
use axum::http::header;
use loco_rs::testing::prelude::*;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement, TransactionTrait};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{assert_api_error, insert_user, login, PASSWORD};
use crate::support::{create_account, AccountRow};

#[tokio::test]
#[serial]
async fn demotion_revokes_old_session_and_preserves_read_access_for_fresh_session() {
    use super::support::{brand, get, root, token, uri, BRANDS, CATEGORIES};

    request::<App, _, _>(|server, ctx| async move {
        let supervisor = token(&server, &ctx, "supervisor", "super_admin").await;
        let admin = insert_user(&ctx, "archive-admin", "admin").await;
        let old = login!(server, &admin.username, PASSWORD);
        let label = brand(&server, &old, "原品牌").await;
        let category = root(&server, &old, "原分类").await;
        server
            .patch(&format!("/api/users/{}", admin.id))
            .authorization_bearer(&supervisor)
            .json(&json!({"role": "user"}))
            .await
            .assert_status_ok();

        let fresh = login!(server, &admin.username, PASSWORD);
        // 普通档案和类目树的写事务不同，撤权后都必须检查最新会话与角色。
        for (base, record) in [(BRANDS, label), (CATEGORIES, category)] {
            let path = uri(base, &record);
            let rename = |session: &str| {
                server
                    .patch(&path)
                    .authorization_bearer(session)
                    .json(&json!({"name": "越权修改"}))
            };
            assert_api_error!(rename(&old).await, 401, 40102);
            assert_api_error!(rename(&fresh).await, 403, 40301);
            assert_eq!(get(&server, &fresh, &path).await, record);
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn manages_users_and_reuses_only_deleted_usernames() {
    request::<App, _, _>(|server, ctx| async move {
        assert_api_error!(server.get("/api/users").await, 401, 40102);
        let root = insert_user(&ctx, "root", "super_admin").await;
        let token = login!(server, &root.username, PASSWORD);
        let input = json!({
            "username": "  A_lice  ", "nickname": "Warehouse One",
            "role": "user", "password": PASSWORD
        });
        let created = server.post("/api/users").authorization_bearer(&token).json(&input).await;
        assert_eq!(created.status_code(), 201, "{}", created.text());
        let data: Value = created.json::<Value>()["data"].clone();
        let id: Uuid = serde_json::from_value(data["id"].clone()).unwrap();
        let path = format!("/api/users/{id}");
        created.assert_header(header::LOCATION, &path);
        assert_eq!(id.get_version_num(), 7);
        assert_eq!(data["username"], "A_lice");
        assert_eq!(data["status"], "enabled");
        assert_eq!(data.as_object().unwrap().len(), 7);
        let user_token = login!(server, "A_lice", PASSWORD);

        let task_error = create_account(&ctx, "  a_LICE  ", "Duplicate", PASSWORD, "user").await.unwrap_err();
        assert_eq!(task_error.to_string(), "Username already exists");

        let before_edit = AccountRow::by_id(&ctx.db, id).await;
        let changed = server.patch(&path).authorization_bearer(&token)
            .json(&json!({"nickname": "Warehouse Two"})).await;
        changed.assert_status_ok();
        let changed: Value = changed.json::<Value>()["data"].clone();
        assert_eq!(changed["nickname"], "Warehouse Two");
        let after_edit = AccountRow::by_id(&ctx.db, id).await;
        assert!(after_edit.updated_at > before_edit.updated_at);
        assert_eq!(
            changed["updated_at"],
            after_edit.updated_at.to_utc().format("%Y-%m-%d %H:%M:%S").to_string()
        );

        let query = format!("/api/users?id={id}&username=%5FLI&nickname=two&role=user&status=enabled&page_size=1");
        let list = server.get(&query).authorization_bearer(&token).await;
        list.assert_status_ok();
        let list: Value = list.json();
        assert_eq!(list["data"]["total"], 1);
        assert_eq!(list["data"]["items"], json!([changed]));

        let before = AccountRow::by_id(&ctx.db, id).await;
        let blocked = server.delete(&path).authorization_bearer(&token).await;
        assert_api_error!(blocked, 409, 40903);
        assert_eq!(blocked.json::<Value>()["message"], "请先停用用户");
        let unchanged = AccountRow::by_id(&ctx.db, id).await;
        assert!(unchanged.deleted_at.is_none());
        assert_eq!(unchanged.updated_at, before.updated_at);

        let status_path = format!("{path}/status");
        let disabled = server.put(&status_path).authorization_bearer(&token)
            .json(&json!({"status": "disabled"})).await;
        disabled.assert_status_ok();
        let disabled_again = server.put(&status_path).authorization_bearer(&token)
            .json(&json!({"status": "disabled"})).await;
        disabled_again.assert_json(&disabled.json::<Value>());

        let unfiltered = server.get("/api/users?page=1&page_size=10")
            .authorization_bearer(&token).await;
        unfiltered.assert_status_ok();
        for filters in [
            "id=&username=&nickname=&role=&status=",
            "id=%20&username=%09&nickname=%E3%80%80&role=%09&status=%E3%80%80",
        ] {
            let response = server.get(&format!("/api/users?{filters}&page=1&page_size=10"))
                .authorization_bearer(&token).await;
            response.assert_status_ok();
            response.assert_json(&unfiltered.json::<Value>());
        }
        let disabled_only = server.get("/api/users?id=%20&role=&status=disabled")
            .authorization_bearer(&token).await;
        disabled_only.assert_status_ok();
        assert_eq!(disabled_only.json::<Value>()["data"]["items"], json!([disabled.json::<Value>()["data"]]));
        let default_page = server.get("/api/users?page=&page_size=%20")
            .authorization_bearer(&token).await;
        default_page.assert_status_ok();
        let default_page = default_page.json::<Value>();
        assert_eq!(default_page["data"]["page"], 1);
        assert_eq!(default_page["data"]["page_size"], 20);
        for (query, message) in [
            ("id=not-a-uuid", "id 值或格式有误"),
            ("role=unknown", "role 值或格式有误"),
            ("status=unknown", "status 值或格式有误"),
            ("page=0&page_size=101&status=unknown", "page 须为大于等于 1 的整数"),
            ("page_size=101", "page_size 须为 1–100 的整数"),
            ("page_size=x", "page_size 值或格式有误"),
        ] {
            let response = server.get(&format!("/api/users?{query}"))
                .authorization_bearer(&token).await;
            assert_api_error!(response, 400, 40002);
            assert_eq!(response.json::<Value>()["message"], message);
        }
        let invalid_path = server.get("/api/users/not-a-uuid").authorization_bearer(&token).await;
        assert_api_error!(invalid_path, 400, 40002);
        assert_eq!(invalid_path.json::<Value>()["message"], "id 须为有效的 UUID");

        let duplicate = server.post("/api/users").authorization_bearer(&token)
            .json(&json!({"username": "a_LICE", "nickname": "Duplicate", "role": "user", "password": PASSWORD}))
            .await;
        assert_api_error!(duplicate, 409, 40902);
        assert_eq!(duplicate.json::<Value>()["message"], "用户名称已存在");
        let rename_root = server.patch(&format!("/api/users/{}", root.id)).authorization_bearer(&token)
            .json(&json!({"username": "A_LICE", "nickname": "Should roll back"})).await;
        assert_api_error!(rename_root, 409, 40902);
        let unchanged_root = AccountRow::by_id(&ctx.db, root.id).await;
        assert_eq!(unchanged_root.username, root.username);
        assert_eq!(unchanged_root.nickname, root.nickname);
        assert_eq!(unchanged_root.updated_at, root.updated_at);

        let before_delete = AccountRow::by_id(&ctx.db, id).await;
        let removed = server.delete(&path).authorization_bearer(&token).await;
        removed.assert_status_ok();
        removed.assert_json(&json!({"code": 0, "message": "删除成功", "data": null}));
        let deleted = AccountRow::by_id(&ctx.db, id).await;
        assert!(deleted.deleted_at.is_some());
        assert!(deleted.updated_at > before_delete.updated_at);
        assert_api_error!(server.get("/api/auth/current").authorization_bearer(&user_token).await, 404, 40402);
        assert_api_error!(server.get("/api/users").authorization_bearer(&user_token).await, 404, 40402);
        assert_api_error!(server.post("/api/users").authorization_bearer(&user_token)
            .json(&input).await, 404, 40402);
        assert_api_error!(server.get("/api/brands").authorization_bearer(&user_token).await, 401, 40102);
        assert_api_error!(server.get(&path).authorization_bearer(&token).await, 404, 40402);
        assert_api_error!(server.delete(&path).authorization_bearer(&token).await, 404, 40402);
        assert_api_error!(server.patch(&path).authorization_bearer(&token)
            .json(&json!({"nickname": "Changed"})).await, 404, 40402);
        assert_api_error!(server.put(&status_path).authorization_bearer(&token)
            .json(&json!({"status": "enabled"})).await, 404, 40402);
        assert_api_error!(server.put(&format!("{path}/password")).authorization_bearer(&token)
            .json(&json!({"new_password": "new-password1"})).await, 404, 40402);
        create_account(&ctx, "  a_LICE  ", "Replacement", PASSWORD, "user").await.unwrap();
        assert_ne!(AccountRow::by_username(&ctx.db, "a_LICE").await.id, id);
        let duplicate = server.post("/api/users").authorization_bearer(&token).json(&input).await;
        assert_api_error!(duplicate, 409, 40902);
        let accounts = server.get("/api/users?username=a%5Flice").authorization_bearer(&token).await;
        accounts.assert_status_ok();
        assert_eq!(accounts.json::<Value>()["data"]["total"], 1);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn pagination_escapes_patterns_and_breaks_timestamp_ties_by_id() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = insert_user(&ctx, "manager", "admin").await;
        let first = insert_user(&ctx, "item%!_first", "user").await;
        let second = insert_user(&ctx, "item%!_second", "user").await;
        insert_user(&ctx, "itemxyz", "user").await;
        insert_user(&ctx, "item%!_admin", "admin").await;
        ctx.db
            .execute_unprepared("UPDATE users SET created_at = '2024-01-01T00:00:00Z'")
            .await
            .unwrap();
        let token = login!(server, admin.username, PASSWORD);
        let mut sorted = [first.id, second.id];
        sorted.sort_unstable_by(|a, b| b.cmp(a));

        for (number, size, ids, next, prev) in [
            (1, 1, &sorted[..1], true, false),
            (2, 1, &sorted[1..], false, true),
            (3, 0, &sorted[2..], false, true),
            (u64::MAX, 0, &sorted[2..], false, false),
        ] {
            let path = format!(
                "/api/users?username=%25%21%5F&nickname=%25%21%5F&page={number}&page_size=1"
            );
            let response = server.get(&path).authorization_bearer(&token).await;
            response.assert_status_ok();
            let body = &response.json::<Value>()["data"];
            let items = body["items"].as_array().unwrap();
            assert_eq!(items.len(), size);
            for (item, id) in items.iter().zip(ids) {
                assert_eq!(item["id"], id.to_string());
            }
            assert_eq!(body["page"], number);
            assert_eq!(body["page_size"], 1);
            assert_eq!(body["total"], 2);
            assert_eq!(body["total_pages"], 2);
            assert_eq!(body["has_next"], next);
            assert_eq!(body["has_prev"], prev);
        }

        let empty = server
            .get("/api/users?role=admin&page=2")
            .authorization_bearer(token)
            .await;
        empty.assert_status_ok();
        assert_eq!(
            empty.json::<Value>()["data"],
            json!({
                "items": [], "page": 2, "page_size": 20, "total": 0,
                "total_pages": 0, "has_next": false, "has_prev": false
            })
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn concurrent_creation_across_http_and_cli_leaves_one_account() {
    request::<App, _, _>(|server, ctx| async move {
        let root = insert_user(&ctx, "root", "super_admin").await;
        let token = login!(server, root.username, PASSWORD);
        let input =
            json!({"username": "Race", "nickname": "HTTP", "role": "user", "password": PASSWORD});
        let (http, cli) = tokio::join!(
            server
                .post("/api/users")
                .authorization_bearer(&token)
                .json(&input),
            create_account(&ctx, "  rACE  ", "CLI", PASSWORD, "user"),
        );
        if let Err(error) = cli {
            assert_eq!(error.to_string(), "Username already exists");
            assert_eq!(http.status_code(), 201);
        } else {
            assert_api_error!(http, 409, 40902);
            assert_eq!(http.json::<Value>()["message"], "用户名称已存在");
        }
        let list = server
            .get("/api/users?username=race")
            .authorization_bearer(token)
            .await;
        list.assert_status_ok();
        assert_eq!(list.json::<Value>()["data"]["total"], 1);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn other_unique_constraints_return_internal_errors_and_roll_back() {
    request::<App, _, _>(|server, ctx| async move {
        let root = insert_user(&ctx, "root", "super_admin").await;
        let target = insert_user(&ctx, "target", "user").await;
        let token = login!(server, root.username, PASSWORD);
        ctx.db
            .execute_unprepared(
                "CREATE UNIQUE INDEX other_users_live_username_key ON users (nickname)",
            )
            .await
            .unwrap();

        let path = format!("/api/users/{}", target.id);
        let rejected = server
            .patch(&path)
            .authorization_bearer(&token)
            .json(&json!({"username": "new_name", "nickname": root.nickname}))
            .await;
        assert_api_error!(rejected, 500, 50001);
        assert_eq!(rejected.json::<Value>()["message"], "服务暂时不可用");
        let unchanged = AccountRow::by_id(&ctx.db, target.id).await;
        assert_eq!(unchanged.username, target.username);
        assert_eq!(unchanged.nickname, target.nickname);
        assert_eq!(unchanged.updated_at, target.updated_at);

        server
            .patch(&path)
            .authorization_bearer(token)
            .json(&json!({"username": "new_name", "nickname": "Renamed"}))
            .await
            .assert_status_ok();
        assert_eq!(
            AccountRow::by_id(&ctx.db, target.id).await.username,
            "new_name"
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn sensitive_writes_revalidate_the_actor_in_lock_order() {
    tokio::task::LocalSet::new()
        .run_until(request::<App, _, _>(|server, ctx| async move {
            let server = Rc::new(server);
            let root = insert_user(&ctx, "root", "super_admin").await;
            let root_token = login!(server, root.username, PASSWORD);

            for revoke_first in [true, false] {
                let admin = insert_user(&ctx, &format!("admin_{revoke_first}"), "admin").await;
                let target = insert_user(&ctx, &format!("target_{revoke_first}"), "user").await;
                let admin_token = login!(server, admin.username, PASSWORD);
                // 先占住表锁，再按测试顺序让两个 HTTP 请求进入 PostgreSQL 的锁等待队列。
                let gate = ctx.db.begin().await.unwrap();
                gate.execute_unprepared("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
                    .await
                    .unwrap();

                let revoke = {
                    let server = Rc::clone(&server);
                    let token = root_token.clone();
                    async move {
                        server
                            .put(&format!("/api/users/{}/status", admin.id))
                            .authorization_bearer(token)
                            .json(&json!({"status": "disabled"}))
                            .await
                    }
                };
                let update = {
                    let server = Rc::clone(&server);
                    async move {
                        server
                            .patch(&format!("/api/users/{}", target.id))
                            .authorization_bearer(admin_token)
                            .json(&json!({"nickname": "Sensitive write"}))
                            .await
                    }
                };
                let (revoke, update) = if revoke_first {
                    let revoke = tokio::task::spawn_local(revoke);
                    wait_for_user_writers(&ctx.db, 1).await;
                    (revoke, tokio::task::spawn_local(update))
                } else {
                    let update = tokio::task::spawn_local(update);
                    wait_for_user_writers(&ctx.db, 1).await;
                    (tokio::task::spawn_local(revoke), update)
                };

                wait_for_user_writers(&ctx.db, 2).await;
                gate.commit().await.unwrap();
                revoke.await.unwrap().assert_status_ok();
                let response = update.await.unwrap();
                let after = AccountRow::by_id(&ctx.db, target.id).await;
                if revoke_first {
                    assert_api_error!(response, 401, 40102);
                    assert_eq!(after.nickname, target.nickname);
                    assert_eq!(after.updated_at, target.updated_at);
                } else {
                    response.assert_status_ok();
                    assert_eq!(after.nickname, "Sensitive write");
                    assert!(after.updated_at > target.updated_at);
                }
                assert_eq!(
                    AccountRow::by_id(&ctx.db, admin.id).await.status,
                    "disabled"
                );
            }
        }))
        .await;
}

async fn wait_for_user_writers(db: &DatabaseConnection, expected: i64) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let waiting = db
                .query_one_raw(Statement::from_string(
                    DbBackend::Postgres,
                    "SELECT count(*) AS waiting FROM pg_locks
                     WHERE relation = 'users'::regclass AND database =
                       (SELECT oid FROM pg_database WHERE datname = current_database())
                     AND mode = 'ShareRowExclusiveLock' AND NOT granted",
                ))
                .await
                .unwrap()
                .unwrap()
                .try_get::<i64>("", "waiting")
                .unwrap();
            if waiting == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("expected independent transactions to queue on users");
}

#[tokio::test]
#[serial]
async fn enforces_role_boundaries_and_revokes_changed_or_disabled_credentials() {
    request::<App, _, _>(|server, ctx| async move {
        let root = insert_user(&ctx, "root", "super_admin").await;
        let admin = insert_user(&ctx, "control", "admin").await;
        let user = insert_user(&ctx, "employee", "user").await;
        let root_token = login!(server, &root.username, PASSWORD);
        let admin_token = login!(server, &admin.username, PASSWORD);
        let user_token = login!(server, &user.username, PASSWORD);
        let user_path = format!("/api/users/{}", user.id);
        let root_path = format!("/api/users/{}", root.id);
        let admin_path = format!("/api/users/{}", admin.id);
        let password_path = format!("{user_path}/password");
        let status_path = format!("{user_path}/status");

        server.get(&user_path).authorization_bearer(&user_token).await.assert_status_ok();
        server.get(&admin_path).authorization_bearer(&admin_token).await.assert_status_ok();
        server.get(&user_path).authorization_bearer(&admin_token).await.assert_status_ok();
        assert_api_error!(server.get(&format!("/api/users/{}", Uuid::now_v7()))
            .authorization_bearer(&user_token).await, 404, 40402);
        assert_api_error!(server.get(&root_path).authorization_bearer(&user_token).await, 403, 40301);
        assert_api_error!(server.get("/api/users").authorization_bearer(&user_token).await, 403, 40301);
        let list = server.get("/api/users").authorization_bearer(&admin_token).await;
        list.assert_status_ok();
        let list: Value = list.json();
        assert_eq!(list["data"]["total"], 1);
        assert_eq!(list["data"]["items"][0]["id"], user.id.to_string());
        assert_api_error!(server.post("/api/users").authorization_bearer(&user_token)
            .json(&json!({"username": "new_user", "nickname": "Other", "role": "user", "password": PASSWORD}))
            .await, 403, 40301);
        assert_api_error!(server.patch(&user_path).authorization_bearer(&user_token)
            .json(&json!({"nickname": "Changed"})).await, 403, 40301);
        assert_api_error!(server.put(&status_path).authorization_bearer(&user_token)
            .json(&json!({"status": "disabled"})).await, 403, 40301);
        assert_api_error!(server.delete(&user_path).authorization_bearer(&user_token).await, 403, 40301);
        assert_api_error!(server.patch(&user_path).authorization_bearer(&admin_token)
            .json(&json!({"role": "admin"})).await, 403, 40301);
        assert_api_error!(server.patch(&root_path).authorization_bearer(&admin_token)
            .json(&json!({"nickname": "Changed"})).await, 403, 40301);
        assert_api_error!(server.post("/api/users").authorization_bearer(&admin_token)
            .json(&json!({"username": "new_root", "nickname": "Other", "role": "super_admin", "password": PASSWORD}))
            .await, 403, 40301);
        assert_api_error!(server.put(&password_path).authorization_bearer(&admin_token)
            .json(&json!({"new_password": "new-password1"})).await, 403, 40301);
        assert_api_error!(server.delete(&root_path).authorization_bearer(&admin_token).await, 403, 40301);
        assert_api_error!(server.put(&format!("{root_path}/status")).authorization_bearer(&admin_token)
            .json(&json!({"status": "disabled"})).await, 403, 40301);

        let created = server.post("/api/users").authorization_bearer(&admin_token)
            .json(&json!({"username": "new_user", "nickname": "Other", "role": "user", "password": PASSWORD}))
            .await;
        assert_eq!(created.status_code(), 201);
        let location = format!("/api/users/{}", created.json::<Value>()["data"]["id"].as_str().unwrap());
        server.put(&format!("{location}/status")).authorization_bearer(&admin_token)
            .json(&json!({"status": "disabled"})).await.assert_status_ok();
        server.delete(&location).authorization_bearer(&admin_token).await.assert_status_ok();

        assert_api_error!(server.put(&password_path).authorization_bearer(&user_token)
            .json(&json!({"old_password": "wrong", "new_password": "new-password1"})).await, 400, 40002);
        assert_eq!(AccountRow::by_id(&ctx.db, user.id).await.updated_at, user.updated_at);
        server.put(&password_path).authorization_bearer(&user_token)
            .json(&json!({"old_password": PASSWORD, "new_password": "new-password1"})).await.assert_status_ok();
        assert_api_error!(server.get(&user_path).authorization_bearer(&user_token).await, 401, 40102);
        let changed_token = login!(server, &user.username, "new-password1");

        server.put(&status_path).authorization_bearer(&admin_token)
            .json(&json!({"status": "disabled"})).await.assert_status_ok();
        assert_api_error!(server.get("/api/auth/current").authorization_bearer(&changed_token).await, 401, 40102);
        let disabled_login = server.post("/api/auth/login")
            .json(&json!({"username": user.username, "password": "new-password1"})).await;
        assert_api_error!(disabled_login, 401, 40101);
        server.put(&status_path).authorization_bearer(&root_token)
            .json(&json!({"status": "enabled"})).await.assert_status_ok();
        assert_api_error!(server.get(&user_path).authorization_bearer(&changed_token).await, 401, 40102);
        let enabled_token = login!(server, &user.username, "new-password1");
        let invalid = server.put(&password_path).authorization_bearer(&root_token)
            .json(&json!({"new_password": "abcdef"})).await;
        assert_api_error!(invalid, 400, 40002);
        assert_eq!(invalid.json::<Value>()["message"], "new_password 须同时包含英文字母和数字");
        server.get(&user_path).authorization_bearer(&enabled_token).await.assert_status_ok();
        server.put(&password_path).authorization_bearer(&root_token)
            .json(&json!({"new_password": "reset-password2"})).await.assert_status_ok();
        assert_api_error!(server.get(&user_path).authorization_bearer(&enabled_token).await, 401, 40102);
        let reset_token = login!(server, &user.username, "reset-password2");
        server.get(&user_path).authorization_bearer(&reset_token).await.assert_status_ok();
        server.patch(&user_path).authorization_bearer(&admin_token)
            .json(&json!({"nickname": "Updated profile"})).await.assert_status_ok();
        assert_api_error!(server.get(&user_path).authorization_bearer(&reset_token).await, 401, 40102);
        let profile_token = login!(server, &user.username, "reset-password2");
        server.get(&user_path).authorization_bearer(&profile_token).await.assert_status_ok();
        assert_api_error!(server.patch(&user_path).authorization_bearer(&root_token)
            .json(&json!({"username": null, "nickname": null, "role": null})).await, 400, 40002);
        server.get(&user_path).authorization_bearer(&profile_token).await.assert_status_ok();
        server.patch(&user_path).authorization_bearer(&root_token)
            .json(&json!({"role": "admin"})).await.assert_status_ok();
        let promoted = AccountRow::by_id(&ctx.db, user.id).await;
        assert_eq!(promoted.role, "admin");
        assert_api_error!(server.get("/api/auth/current").authorization_bearer(&profile_token).await, 401, 40102);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn preserves_one_enabled_super_admin_even_during_concurrent_changes() {
    request::<App, _, _>(|server, ctx| async move {
        let root = insert_user(&ctx, "root", "super_admin").await;
        let root_token = login!(server, &root.username, PASSWORD);
        let root_path = format!("/api/users/{}", root.id);
        assert_api_error!(
            server
                .patch(&root_path)
                .authorization_bearer(&root_token)
                .json(&json!({"role": "admin"}))
                .await,
            409,
            40907
        );
        assert_api_error!(
            server
                .delete(&root_path)
                .authorization_bearer(&root_token)
                .await,
            409,
            40903
        );

        let other_root = insert_user(&ctx, "other_root", "super_admin").await;
        let other_token = login!(server, &other_root.username, PASSWORD);
        let root_status_path = format!("{root_path}/status");
        let other_status_path = format!("/api/users/{}/status", other_root.id);
        let disabled = json!({"status": "disabled"});
        let (first, second) = tokio::join!(
            server
                .put(&root_status_path)
                .authorization_bearer(&root_token)
                .json(&disabled),
            server
                .put(&other_status_path)
                .authorization_bearer(&other_token)
                .json(&disabled),
        );
        let (applied, rejected) = if first.status_code() == 200 {
            (first, second)
        } else {
            (second, first)
        };
        applied.assert_status_ok();
        assert_api_error!(rejected, 409, 40907);
        assert_eq!(
            rejected.json::<Value>()["message"],
            "至少保留一个启用的超管"
        );
        let root = AccountRow::by_id(&ctx.db, root.id).await;
        let other_root = AccountRow::by_id(&ctx.db, other_root.id).await;
        assert_eq!(
            [root.status, other_root.status]
                .iter()
                .filter(|status| *status == "enabled")
                .count(),
            1
        );
        assert_eq!(
            (root.role.as_str(), other_root.role.as_str()),
            ("super_admin", "super_admin")
        );
    })
    .await;
}
