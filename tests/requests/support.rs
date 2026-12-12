//! 请求测试共用的档案夹具、HTTP 操作与并发等待方法。

use std::time::Duration;

use axum::http::header;
use loco_rs::{app::AppContext, TestServer};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde_json::{json, Value};

use super::{insert_user, login, PASSWORD};

pub(super) const BRANDS: &str = "/api/brands";
pub(super) const CATEGORIES: &str = "/api/goods-categories";
pub(super) const GOODS: &str = "/api/goods";
pub(super) const SKUS: &str = "/api/skus";

/// 通过建号任务创建指定角色的账号，再经登录接口取得令牌。
pub(super) async fn token(
    server: &TestServer,
    ctx: &AppContext,
    username: &str,
    role: &str,
) -> String {
    insert_user(ctx, username, role).await;
    login!(server, username, PASSWORD)
}

pub(super) fn id(record: &Value) -> &str {
    record["id"].as_str().unwrap()
}

pub(super) fn uri(base: &str, record: &Value) -> String {
    format!("{base}/{}", id(record))
}

pub(super) async fn create(server: &TestServer, token: &str, base: &str, input: &Value) -> Value {
    let response = server
        .post(base)
        .authorization_bearer(token)
        .json(input)
        .await;
    assert_eq!(response.status_code(), 201, "{}", response.text());
    let data = response.json::<Value>()["data"].take();
    response.assert_header(header::LOCATION, uri(base, &data));
    data
}

pub(super) async fn get(server: &TestServer, token: &str, path: &str) -> Value {
    let response = server.get(path).authorization_bearer(token).await;
    response.assert_status_ok();
    response.json::<Value>()["data"].take()
}

pub(super) fn ids(items: &Value) -> Vec<&str> {
    items.as_array().unwrap().iter().map(id).collect()
}

pub(super) async fn set_status(
    server: &TestServer,
    admin: &str,
    base: &str,
    record: &Value,
    status: &str,
) -> Value {
    let response = server
        .put(&format!("{}/status", uri(base, record)))
        .authorization_bearer(admin)
        .json(&json!({"status":status}))
        .await;
    response.assert_status_ok();
    let mut body = response.json::<Value>();
    if matches!(base, GOODS | SKUS) {
        assert_eq!(
            body,
            json!({"code": 0, "message": "设置成功", "data": null})
        );
    } else {
        assert_eq!(body["data"]["status"], status);
    }
    body["data"].take()
}

pub(super) async fn brand(server: &TestServer, admin: &str, name: &str) -> Value {
    create(server, admin, BRANDS, &json!({"name": name})).await
}

pub(super) async fn leaf(server: &TestServer, admin: &str, root: &Value, name: &str) -> Value {
    create(
        server,
        admin,
        CATEGORIES,
        &json!({"name": name, "node_type": "goods", "parent_id": id(root), "stat_unit": "具"}),
    )
    .await
}

pub(super) async fn root(server: &TestServer, admin: &str, name: &str) -> Value {
    create(
        server,
        admin,
        CATEGORIES,
        &json!({"name": name, "node_type": "category", "parent_id": null}),
    )
    .await
}

pub(super) fn combination(brand: &Value, node: &Value) -> Value {
    json!({"brand_id": id(brand), "goods_category_id": id(node)})
}

pub(super) async fn wait_for_blocked_queries(
    db: &impl ConnectionTrait,
    fragment: &str,
    lock: &str,
    count: i64,
) {
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let waiting: i64 = db
                .query_one_raw(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    "SELECT count(*) AS waiting FROM pg_stat_activity
                     WHERE datname = current_database() AND wait_event_type = 'Lock'
                       AND position($1 IN query) > 0 AND ($2 = '' OR position($2 IN query) > 0)",
                    [fragment.into(), lock.into()],
                ))
                .await
                .unwrap()
                .unwrap()
                .try_get("", "waiting")
                .unwrap();
            if waiting == count {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("expected {count} blocked queries matching {fragment} {lock}"));
}
