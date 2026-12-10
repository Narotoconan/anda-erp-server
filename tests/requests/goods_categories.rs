use std::time::Duration;

use anda_erp_api::app::App;
use axum::http::header;
use loco_rs::{app::AppContext, testing::prelude::*, TestServer};
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{assert_api_error, insert_user, login, PASSWORD};

const CATEGORIES: &str = "/api/goods-categories";
const OPTIONS: &str = "/api/goods-categories/options";

async fn token(server: &TestServer, ctx: &AppContext, username: &str, role: &str) -> String {
    insert_user(ctx, username, role).await;
    login!(server, username, PASSWORD)
}

fn id(node: &Value) -> &str {
    node["id"].as_str().unwrap()
}

fn detail(node: &Value) -> String {
    format!("{CATEGORIES}/{}", id(node))
}

fn status_path(node: &Value) -> String {
    format!("{}/status", detail(node))
}

fn ids(nodes: &Value) -> Vec<&str> {
    nodes.as_array().unwrap().iter().map(id).collect()
}

async fn create(server: &TestServer, token: &str, body: &Value) -> Value {
    let response = server
        .post(CATEGORIES)
        .authorization_bearer(token)
        .json(body)
        .await;
    assert_eq!(response.status_code(), 201, "{}", response.text());
    let node = response.json::<Value>()["data"].clone();
    response.assert_header(header::LOCATION, detail(&node));
    node
}

async fn root(server: &TestServer, token: &str, name: &str) -> Value {
    create(
        server,
        token,
        &json!({"name": name, "node_type": "category", "parent_id": null}),
    )
    .await
}

async fn goods(
    server: &TestServer,
    token: &str,
    parent: &Value,
    name: &str,
    sort_order: Option<i32>,
) -> Value {
    create(
        server,
        token,
        &json!({
            "name": name, "node_type": "goods", "parent_id": id(parent),
            "stat_unit": "具", "sort_order": sort_order,
        }),
    )
    .await
}

async fn set_status(server: &TestServer, token: &str, node: &Value, status: &str) -> Value {
    let response = server
        .put(&status_path(node))
        .authorization_bearer(token)
        .json(&json!({"status": status}))
        .await;
    assert_eq!(response.status_code(), 200, "{}", response.text());
    let data = response.json::<Value>()["data"].clone();
    assert_eq!(data["status"], status);
    data
}

#[tokio::test]
#[serial]
async fn serves_details_and_controls_all_category_operations() {
    request::<App, _, _>(|server, ctx| async move {
        for path in [CATEGORIES, OPTIONS] {
            assert_api_error!(server.get(path).await, 401, 40102);
        }
        let admin = token(&server, &ctx, "category-super", "super_admin").await;
        let reader = token(&server, &ctx, "category-reader", "user").await;
        let empty = server.get(CATEGORIES).authorization_bearer(&reader).await;
        empty.assert_status_ok();
        assert_eq!(empty.json::<Value>()["data"], json!([]));

        let node = create(
            &server,
            &admin,
            &json!({
                "name": "　消防目录  ", "node_type": "category", "parent_id": null,
                "sort_order": 0, "stat_unit": " 箱 ",
            }),
        )
        .await;
        assert_eq!(Uuid::parse_str(id(&node)).unwrap().get_version_num(), 7);
        assert_eq!(node.as_object().unwrap().len(), 11);
        assert_eq!(node["default_skus"], json!([]));
        assert_eq!(node["name"], "消防目录");
        assert_eq!(node["code"], "C00001");
        assert_eq!(node["status"], "enabled");
        assert_eq!(node["stat_unit"], "箱");
        assert_eq!(node["sort_order"], 0);
        assert!(node["parent_id"].is_null());
        for field in ["created_at", "updated_at"] {
            sea_orm::prelude::DateTime::parse_from_str(
                node[field].as_str().unwrap(),
                "%Y-%m-%d %H:%M:%S",
            )
            .unwrap();
        }

        let path = detail(&node);
        for path in [CATEGORIES, OPTIONS, &path] {
            server
                .get(path)
                .authorization_bearer(&reader)
                .await
                .assert_status_ok();
        }
        assert_eq!(
            server
                .get(&path)
                .authorization_bearer(&reader)
                .await
                .json::<Value>()["data"],
            node,
        );
        for response in [
            server
                .post(CATEGORIES)
                .authorization_bearer(&reader)
                .json(&json!({"name": "备用类目", "node_type": "category", "parent_id": null}))
                .await,
            server
                .patch(&path)
                .authorization_bearer(&reader)
                .json(&json!({"name": "目录改名"}))
                .await,
            server
                .put(&status_path(&node))
                .authorization_bearer(&reader)
                .json(&json!({"status": "disabled"}))
                .await,
            server.delete(&path).authorization_bearer(&reader).await,
        ] {
            assert_api_error!(response, 403, 40301);
        }

        let leaf = goods(&server, &admin, &node, "干粉灭火器", Some(2)).await;
        assert_eq!(leaf["node_type"], "goods");
        assert_eq!(leaf["parent_id"], node["id"]);
        assert_eq!(leaf["code"], "C00001-00002");
        let edited = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"name": "灭火器材"}))
            .await;
        edited.assert_status_ok();
        let edited = edited.json::<Value>()["data"].clone();
        assert_eq!(edited["name"], "灭火器材");
        for field in [
            "id",
            "code",
            "node_type",
            "parent_id",
            "sort_order",
            "stat_unit",
            "created_at",
        ] {
            assert_eq!(edited[field], node[field]);
        }
        let cleared = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"sort_order": null, "stat_unit": null}))
            .await;
        cleared.assert_status_ok();
        assert!(cleared.json::<Value>()["data"]["sort_order"].is_null());
        assert!(cleared.json::<Value>()["data"]["stat_unit"].is_null());
        let leaf_path = detail(&leaf);
        let updated_leaf = server
            .patch(&leaf_path)
            .authorization_bearer(&admin)
            .json(&json!({"stat_unit": " 箱 "}))
            .await;
        updated_leaf.assert_status_ok();
        let detail = server.get(&leaf_path).authorization_bearer(&reader).await;
        detail.assert_status_ok();
        let detail = detail.json::<Value>()["data"].clone();
        assert_eq!(detail["stat_unit"], "箱");
        assert_eq!(detail["sort_order"], 2);
        assert_eq!(detail["code"], leaf["code"]);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn validates_fields_and_enforces_the_six_level_tree() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "category-admin", "admin").await;
        let base = root(&server, &admin, "消防根类").await;
        let item = goods(&server, &admin, &base, "货物节点", None).await;
        for (body, field) in [
            (json!({"name": "遗漏父级", "node_type": "category"}), "parent_id"),
            (json!({"name": "错误父级", "node_type": "category", "parent_id": "invalid"}), "parent_id"),
            (json!({"name": "缺少类型", "parent_id": null}), "node_type"),
            (json!({"name": "错误类型", "node_type": "leaf", "parent_id": null}), "node_type"),
            (json!({"name": "一级货物", "node_type": "goods", "parent_id": null, "stat_unit": "具"}), "node_type"),
            (json!({"name": " 一 ", "node_type": "category", "parent_id": null}), "name"),
            (json!({"name": "类".repeat(51), "node_type": "category", "parent_id": null}), "name"),
            (json!({"name": "负数排序", "node_type": "category", "parent_id": null, "sort_order": -1}), "sort_order"),
            (json!({"name": "小数排序", "node_type": "category", "parent_id": null, "sort_order": 0.5}), "sort_order"),
            (json!({"name": "排序溢出", "node_type": "category", "parent_id": null, "sort_order": 2_147_483_648_i64}), "sort_order"),
            (json!({"name": "无单位叶子", "node_type": "goods", "parent_id": id(&base)}), "stat_unit"),
            (json!({"name": "空单位目录", "node_type": "category", "parent_id": null, "stat_unit": "　 "}), "stat_unit"),
            (json!({"name": "单位过长", "node_type": "category", "parent_id": null, "stat_unit": "具".repeat(11)}), "stat_unit"),
        ] {
            let response = server.post(CATEGORIES).authorization_bearer(&admin).json(&body).await;
            assert_api_error!(response, 400, 40002);
            assert!(response.json::<Value>()["message"].as_str().unwrap().starts_with(field), "{}", response.text());
        }
        for (body, field) in [
            (json!({}), "请求体"),
            (json!({"stat_unit": null}), "stat_unit"),
            (json!({"name": null}), "name"),
            (json!({"sort_order": -1}), "sort_order"),
            (json!({"parent_id": null}), "请求体"),
            (json!({"node_type": "category"}), "请求体"),
            (json!({"code": "C99999"}), "请求体"),
            (json!({"status": "disabled"}), "请求体"),
        ] {
            let response = server.patch(&detail(&item)).authorization_bearer(&admin).json(&body).await;
            assert_api_error!(response, 400, 40002);
            assert!(response.json::<Value>()["message"].as_str().unwrap().starts_with(field), "{}", response.text());
        }

        assert_api_error!(
            server.get(&format!("{CATEGORIES}/invalid")).authorization_bearer(&admin).await, 400, 40002
        );
        assert_api_error!(
            server.post(CATEGORIES).authorization_bearer(&admin).json(&json!({
                "name": "父级不存在", "node_type": "category", "parent_id": Uuid::nil()
            })).await, 404, 40406
        );
        assert_api_error!(
            server.post(CATEGORIES).authorization_bearer(&admin).json(&json!({
                "name": "货物下级", "node_type": "category", "parent_id": id(&item)
            })).await, 409, 40907
        );

        let mut parent = base;
        for depth in 2..=6 {
            let child = create(&server, &admin, &json!({
                "name": format!("第{depth}级分类"), "node_type": "category", "parent_id": id(&parent),
            })).await;
            assert_eq!(child["code"].as_str().unwrap().split('-').count(), depth);
            parent = child;
        }
        assert_api_error!(
            server.post(CATEGORIES).authorization_bearer(&admin).json(&json!({
                "name": "第七级分类", "node_type": "category", "parent_id": id(&parent)
            })).await, 409, 40909
        );
    }).await;
}

#[tokio::test]
#[serial]
async fn enforces_global_names_across_types_and_branches_until_soft_delete() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "category-admin", "admin").await;
        let left = root(&server, &admin, "消防器材").await;
        let right = root(&server, &admin, "应急器材").await;
        let (first, second) = tokio::join!(
            server.post(CATEGORIES).authorization_bearer(&admin).json(&json!({
                "name": "Acme配件", "node_type": "goods", "parent_id": id(&left), "stat_unit": "件",
            })),
            server.post(CATEGORIES).authorization_bearer(&admin).json(&json!({
                "name": "  acme配件 ", "node_type": "goods", "parent_id": id(&right), "stat_unit": "件",
            })),
        );
        let (created, duplicate) = if first.status_code() == 201 { (first, second) } else { (second, first) };
        assert_eq!(created.status_code(), 201, "{}", created.text());
        assert_api_error!(duplicate, 409, 40906);
        let original = created.json::<Value>()["data"].clone();
        assert_api_error!(
            server.patch(&detail(&right)).authorization_bearer(&admin)
                .json(&json!({"name": "ACME配件"})).await, 409, 40906
        );
        set_status(&server, &admin, &original, "disabled").await;
        assert_api_error!(
            server.post(CATEGORIES).authorization_bearer(&admin).json(&json!({
                "name": "ACME配件", "node_type": "category", "parent_id": null,
            })).await, 409, 40906
        );
        let removed = server.delete(&detail(&original)).authorization_bearer(&admin).await;
        removed.assert_status_ok();
        removed.assert_json(&json!({"code": 0, "message": "删除成功", "data": null}));
        let rebuilt = root(&server, &admin, "ACME配件").await;
        assert_ne!(rebuilt["id"], original["id"]);
        assert_ne!(rebuilt["code"], original["code"]);
        let tree = server.get(CATEGORIES).authorization_bearer(&admin).add_query_param("keyword", "acme").await;
        assert_eq!(ids(&tree.json::<Value>()["data"]), vec![id(&rebuilt)]);
    }).await;
}

#[tokio::test]
#[serial]
async fn searches_complete_paths_and_sorts_each_tree_by_created_time_after_sort_order() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "category-admin", "admin").await;
        let base = root(&server, &admin, "消防器材").await;
        let other = root(&server, &admin, "应急照明").await;
        let branch = create(
            &server,
            &admin,
            &json!({
                "name": "灭火类", "node_type": "category", "parent_id": id(&base)
            }),
        )
        .await;
        let low = goods(&server, &admin, &branch, "优先货物", Some(0)).await;
        let older = goods(&server, &admin, &branch, "Acme旧货", Some(5)).await;
        let newer = goods(&server, &admin, &branch, "Acme新货%_!", Some(5)).await;
        let tied = goods(&server, &admin, &branch, "Acme同一时间", Some(5)).await;
        let null_old = goods(&server, &admin, &branch, "空序号旧货", None).await;
        let null_new = goods(&server, &admin, &branch, "空序号新货", None).await;
        // 固定数据库时间，覆盖创建时间倒序和同一时刻的 ID 顺序。
        for (node, date) in [
            (&base, "2026-11-01 01:00:00+00"),
            (&other, "2026-11-01 02:00:00+00"),
            (&older, "2026-11-01 01:00:00+00"),
            (&newer, "2026-11-01 02:00:00+00"),
            (&tied, "2026-11-01 02:00:00+00"),
            (&null_old, "2026-11-01 01:00:00+00"),
            (&null_new, "2026-11-01 02:00:00+00"),
        ] {
            ctx.db
                .execute_raw(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    "UPDATE goods_categories SET created_at = $2::text::timestamptz WHERE id = $1",
                    [Uuid::parse_str(id(node)).unwrap().into(), date.into()],
                ))
                .await
                .unwrap();
        }
        let mut equal_time = [id(&newer), id(&tied)];
        equal_time.sort_unstable();
        set_status(&server, &admin, &older, "disabled").await;
        let full = server.get(CATEGORIES).authorization_bearer(&admin).await;
        full.assert_status_ok();
        let full = full.json::<Value>()["data"].clone();
        assert_eq!(ids(&full), vec![id(&other), id(&base)]);
        let group = &full[1]["children"][0];
        assert_eq!(
            ids(&group["children"]),
            vec![
                id(&low),
                equal_time[0],
                equal_time[1],
                id(&older),
                id(&null_new),
                id(&null_old),
            ]
        );
        assert_eq!(group.as_object().unwrap().len(), 6);
        assert_eq!(group["children"][3]["status"], "disabled");
        assert_eq!(group["children"][0]["children"], json!([]));

        let options = server.get(OPTIONS).authorization_bearer(&admin).await;
        options.assert_status_ok();
        let options = options.json::<Value>()["data"].clone();
        assert_eq!(ids(&options), vec![id(&other), id(&base)]);
        let group = &options[1]["children"][0];
        assert_eq!(
            ids(&group["children"]),
            vec![
                id(&low),
                equal_time[0],
                equal_time[1],
                id(&null_new),
                id(&null_old),
            ]
        );
        assert_eq!(group.as_object().unwrap().len(), 5);
        assert_eq!(group["children"][0]["children"], json!([]));

        let filtered = server
            .get(CATEGORIES)
            .authorization_bearer(&admin)
            .add_query_param("keyword", "aCME")
            .add_query_param("node_type", "goods")
            .await;
        filtered.assert_status_ok();
        let data = filtered.json::<Value>()["data"].clone();
        assert_eq!(ids(&data), vec![id(&base)]);
        assert_eq!(ids(&data[0]["children"]), vec![id(&branch)]);
        assert_eq!(
            ids(&data[0]["children"][0]["children"]),
            vec![equal_time[0], equal_time[1], id(&older)]
        );

        let literal = server
            .get(CATEGORIES)
            .authorization_bearer(&admin)
            .add_query_param("keyword", "%_!")
            .await;
        literal.assert_status_ok();
        assert_eq!(
            ids(&literal.json::<Value>()["data"][0]["children"][0]["children"]),
            vec![id(&newer)]
        );
        let parent_name = server
            .get(CATEGORIES)
            .authorization_bearer(&admin)
            .add_query_param("keyword", "消防器材")
            .await;
        assert_eq!(
            parent_name.json::<Value>()["data"][0]["children"],
            json!([])
        );
        let prefix = server
            .get(CATEGORIES)
            .authorization_bearer(&admin)
            .add_query_param("keyword", base["code"].as_str().unwrap().to_lowercase())
            .await;
        assert_eq!(prefix.json::<Value>()["data"], json!([full[1].clone()]));
        let kind_only = server
            .get(CATEGORIES)
            .authorization_bearer(&admin)
            .add_query_param("node_type", "goods")
            .await;
        assert_eq!(kind_only.json::<Value>()["data"], json!([full[1].clone()]));
        let blank = server
            .get(CATEGORIES)
            .authorization_bearer(&admin)
            .add_query_param("keyword", "　 ")
            .add_query_param("node_type", "")
            .await;
        assert_eq!(blank.json::<Value>()["data"], full);
        let missing = server
            .get(CATEGORIES)
            .authorization_bearer(&admin)
            .add_query_param("keyword", "无匹配结果")
            .await;
        missing.assert_status_ok();
        assert_eq!(missing.json::<Value>()["data"], json!([]));
        assert_api_error!(
            server
                .get(CATEGORIES)
                .authorization_bearer(&admin)
                .add_query_param("node_type", "invalid")
                .await,
            400,
            40002
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn cascades_status_and_requires_bottom_up_deletion_even_for_empty_categories() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "category-admin", "admin").await;
        let base = root(&server, &admin, "消防器材").await;
        let empty = create(
            &server,
            &admin,
            &json!({
                "name": "空分类", "node_type": "category", "parent_id": id(&base),
            }),
        )
        .await;
        let branch = create(
            &server,
            &admin,
            &json!({
                "name": "灭火类", "node_type": "category", "parent_id": id(&base),
            }),
        )
        .await;
        let manual = goods(&server, &admin, &branch, "手动停用", None).await;
        let removed = goods(&server, &admin, &branch, "待删除货物", None).await;
        assert_api_error!(
            server
                .delete(&detail(&removed))
                .authorization_bearer(&admin)
                .await,
            409,
            40910
        );
        set_status(&server, &admin, &manual, "disabled").await;
        assert_eq!(set_status(&server, &admin, &base, "enabled").await, base);
        let still_disabled = server
            .get(&detail(&manual))
            .authorization_bearer(&admin)
            .await;
        assert_eq!(still_disabled.json::<Value>()["data"]["status"], "disabled");
        set_status(&server, &admin, &removed, "disabled").await;
        server
            .delete(&detail(&removed))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();

        let disabled = set_status(&server, &admin, &base, "disabled").await;
        assert_eq!(
            set_status(&server, &admin, &base, "disabled").await,
            disabled
        );
        for node in [&empty, &branch, &manual] {
            let response = server.get(&detail(node)).authorization_bearer(&admin).await;
            assert_eq!(response.json::<Value>()["data"]["status"], "disabled");
        }
        let options = server.get(OPTIONS).authorization_bearer(&admin).await;
        assert_eq!(options.json::<Value>()["data"], json!([]));
        assert_api_error!(
            server
                .put(&status_path(&manual))
                .authorization_bearer(&admin)
                .json(&json!({"status": "enabled"}))
                .await,
            409,
            40908
        );
        assert_api_error!(
            server
                .post(CATEGORIES)
                .authorization_bearer(&admin)
                .json(&json!({
                    "name": "停用下级", "node_type": "category", "parent_id": id(&base),
                }))
                .await,
            409,
            40908
        );

        set_status(&server, &admin, &base, "enabled").await;
        for node in [&empty, &branch, &manual] {
            let response = server.get(&detail(node)).authorization_bearer(&admin).await;
            assert_eq!(response.json::<Value>()["data"]["status"], "enabled");
        }
        let removed_path = detail(&removed);
        for response in [
            server.get(&removed_path).authorization_bearer(&admin).await,
            server
                .patch(&removed_path)
                .authorization_bearer(&admin)
                .json(&json!({"name": "删除后改名"}))
                .await,
            server
                .put(&status_path(&removed))
                .authorization_bearer(&admin)
                .json(&json!({"status": "enabled"}))
                .await,
            server
                .delete(&removed_path)
                .authorization_bearer(&admin)
                .await,
        ] {
            assert_api_error!(response, 404, 40405);
        }

        set_status(&server, &admin, &base, "disabled").await;
        assert_api_error!(
            server
                .delete(&detail(&branch))
                .authorization_bearer(&admin)
                .await,
            409,
            40911
        );
        for node in [&manual, &branch] {
            server
                .delete(&detail(node))
                .authorization_bearer(&admin)
                .await
                .assert_status_ok();
        }
        assert_api_error!(
            server
                .delete(&detail(&base))
                .authorization_bearer(&admin)
                .await,
            409,
            40911
        );
        server
            .delete(&detail(&empty))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        assert_api_error!(
            server
                .post(CATEGORIES)
                .authorization_bearer(&admin)
                .json(&json!({
                    "name": "删除后加下级", "node_type": "category", "parent_id": id(&empty),
                }))
                .await,
            404,
            40406
        );
        server
            .delete(&detail(&base))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        assert_eq!(
            server
                .get(CATEGORIES)
                .authorization_bearer(&admin)
                .await
                .json::<Value>()["data"],
            json!([])
        );
    })
    .await;
}

async fn wait_for_category_writers(db: &impl ConnectionTrait, count: i64) {
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let waiting: i64 = db
                .query_one_raw(Statement::from_string(
                    DbBackend::Postgres,
                    "SELECT count(*) AS waiting FROM pg_locks
                 WHERE relation = 'goods_categories'::regclass
                    AND mode = 'ShareRowExclusiveLock' AND NOT granted",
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
    .expect("category writers must reach the table lock");
}

#[tokio::test]
#[serial]
async fn serializes_child_creation_and_parent_disable_in_both_orders() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "category-admin", "admin").await;
        for create_first in [true, false] {
            let base = root(&server, &admin, &format!("并发分类-{create_first}")).await;
            let blocker = ctx.db.begin().await.unwrap();
            blocker
                .execute_unprepared("LOCK TABLE goods_categories IN SHARE ROW EXCLUSIVE MODE")
                .await
                .unwrap();

            let create = server
                .post(CATEGORIES)
                .authorization_bearer(&admin)
                .json(&json!({
                    "name": format!("并发货物-{create_first}"), "node_type": "goods",
                    "parent_id": id(&base), "stat_unit": "具",
                }));
            let disable = server
                .put(&status_path(&base))
                .authorization_bearer(&admin)
                .json(&json!({"status": "disabled"}));
            let (first, second) = if create_first {
                (create, disable)
            } else {
                (disable, create)
            };
            // 等第一条请求进入锁队列后再发第二条。确认两条都在排队后释放阻塞锁。
            let (first, second, ()) = tokio::join!(
                first,
                async {
                    wait_for_category_writers(&ctx.db, 1).await;
                    second.await
                },
                async {
                    wait_for_category_writers(&ctx.db, 2).await;
                    blocker.commit().await.unwrap();
                },
            );
            if create_first {
                assert_eq!(first.status_code(), 201, "{}", first.text());
                second.assert_status_ok();
                let child = first.json::<Value>()["data"].clone();
                let response = server
                    .get(&detail(&child))
                    .authorization_bearer(&admin)
                    .await;
                assert_eq!(response.json::<Value>()["data"]["status"], "disabled");
            } else {
                first.assert_status_ok();
                assert_api_error!(second, 409, 40908);
                let tree = server
                    .get(CATEGORIES)
                    .authorization_bearer(&admin)
                    .add_query_param("keyword", base["code"].as_str().unwrap())
                    .await;
                assert_eq!(tree.json::<Value>()["data"][0]["children"], json!([]));
            }
        }
    })
    .await;
}
