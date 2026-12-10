use std::time::Duration;

use anda_erp_api::app::App;
use axum::http::header;
use loco_rs::{app::AppContext, testing::prelude::*, TestServer};
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use crate::support::AccountRow;

use super::{assert_api_error, insert_user, login, PASSWORD};

const GOODS: &str = "/api/goods";
const SEARCH: &str = "/api/goods/search";
const OPTIONS: &str = "/api/goods/options";
const BRANDS: &str = "/api/brands";
const CATEGORIES: &str = "/api/goods-categories";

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

pub(super) async fn root(server: &TestServer, admin: &str) -> Value {
    create(
        server,
        admin,
        CATEGORIES,
        &json!({"name": "消防物资", "node_type": "category", "parent_id": null}),
    )
    .await
}

pub(super) fn combination(brand: &Value, node: &Value) -> Value {
    json!({"brand_id": id(brand), "goods_category_id": id(node)})
}

pub(super) async fn set_status(
    server: &TestServer,
    admin: &str,
    base: &str,
    record: &Value,
    status: &str,
) {
    let response = server
        .put(&format!("{}/status", uri(base, record)))
        .authorization_bearer(admin)
        .json(&json!({"status":status}))
        .await;
    response.assert_status_ok();
    if base == GOODS {
        assert_eq!(
            response.json::<Value>(),
            json!({"code":0,"message":"设置成功","data":null})
        );
    }
}

async fn search(server: &TestServer, token: &str, path: &str, filters: &Value) -> Value {
    let response = server
        .post(path)
        .authorization_bearer(token)
        .json(filters)
        .await;
    response.assert_status_ok();
    response.json::<Value>()["data"].take()
}

async fn detail(server: &TestServer, token: &str, goods: &Value) -> Value {
    let response = server
        .get(&uri(GOODS, goods))
        .authorization_bearer(token)
        .await;
    response.assert_status_ok();
    response.json::<Value>()["data"].take()
}

pub(super) fn ids(items: &Value) -> Vec<&str> {
    items.as_array().unwrap().iter().map(id).collect()
}

async fn stored(db: &impl ConnectionTrait, goods: &Value) -> Value {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT to_jsonb(goods) AS record FROM goods WHERE id = $1",
        [Uuid::parse_str(id(goods)).unwrap().into()],
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "record")
    .unwrap()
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

#[tokio::test]
#[serial]
async fn searches_with_json_arrays_and_url_pagination() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "goods-admin", "admin").await;
        let reader = token(&server, &ctx, "goods-reader", "user").await;
        let branch = root(&server, &admin).await;
        let extinguisher = leaf(&server, &admin, &branch, "手提式干粉灭火器").await;
        let hose = leaf(&server, &admin, &branch, "橡胶衬里消防水带").await;
        let lamp = leaf(&server, &admin, &branch, "消防应急照明灯").await;
        let first = brand(&server, &admin, "ACME% 甲牌").await;
        let second = brand(&server, &admin, "ACMEx 乙牌").await;
        let third = brand(&server, &admin, "其他品牌").await;
        let a = create(&server, &admin, GOODS, &combination(&first, &extinguisher)).await;
        let b = create(&server, &admin, GOODS, &combination(&second, &hose)).await;
        create(&server, &admin, GOODS, &combination(&first, &lamp)).await;
        create(&server, &admin, GOODS, &combination(&third, &extinguisher)).await;
        create(&server, &admin, GOODS, &combination(&second, &extinguisher)).await;
        assert_eq!(a["code"], "G00001");
        assert_eq!(a["name"], "ACME% 甲牌 · 手提式干粉灭火器");
        assert_eq!(a["stat_unit"], "具");
        assert_eq!(detail(&server, &reader, &a).await, a);

        set_status(&server, &admin, GOODS, &a, "disabled").await;
        set_status(&server, &admin, GOODS, &b, "disabled").await;
        let filters = json!({
            "brand_ids": [id(&first), id(&second), id(&first), Uuid::now_v7()],
            "goods_category_ids": [id(&extinguisher), id(&hose)],
            "status": "disabled",
        });
        let page = search(
            &server,
            &reader,
            &format!("{SEARCH}?page=2&page_size=1"),
            &filters,
        )
        .await;
        assert_eq!(page["total"], 2);
        assert_eq!(page["page"], 2);
        assert_eq!(page["page_size"], 1);
        assert_eq!(page["has_prev"], true);
        assert_eq!(ids(&page["items"]), [id(&a)]);
        assert!(page["items"][0].get("remark").is_none());

        for (keyword, expected) in [
            (" acme% ", vec![id(&a)]),
            ("消防水带", vec![id(&b)]),
            ("G00001", vec![]),
        ] {
            let mut search_filters = filters.clone();
            search_filters["keyword"] = json!(keyword);
            let page = search(&server, &reader, SEARCH, &search_filters).await;
            assert_eq!(ids(&page["items"]), expected);
        }
        let empty = search(
            &server,
            &reader,
            SEARCH,
            &json!({"goods_category_ids": [id(&branch)]}),
        )
        .await;
        assert_eq!(empty["total"], 0);
        let default = search(&server, &reader, SEARCH, &json!({})).await;
        assert_eq!(default["total"], 5);
        let empty_filters = search(
            &server,
            &reader,
            SEARCH,
            &json!({"brand_ids":[], "goods_category_ids":null,"status":" ","keyword":" "}),
        )
        .await;
        assert_eq!(default, empty_filters);
        let overflow = search(
            &server,
            &reader,
            &format!("{SEARCH}?page=4&page_size=1"),
            &filters,
        )
        .await;
        assert_eq!(overflow["items"], json!([]));
        assert_eq!(overflow["total"], 2);
        let options = server.get(OPTIONS).authorization_bearer(&reader).await;
        options.assert_status_ok();
        let options = options.json::<Value>()["data"].take();
        assert_eq!(options.as_array().unwrap().len(), 3);
        assert!(!ids(&options).contains(&id(&a)));
        assert!(!ids(&options).contains(&id(&b)));
        assert_eq!(options[0].as_object().unwrap().len(), 3);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn enforces_query_and_write_permissions_and_validates_request_fields() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "goods-admin", "admin").await;
        let reader = token(&server, &ctx, "goods-reader", "user").await;
        let super_admin = token(&server, &ctx, "goods-owner", "super_admin").await;
        let branch = root(&server, &admin).await;
        let node = leaf(&server, &admin, &branch, "手提式灭火器").await;
        let brand = brand(&server, &admin, "甲牌").await;
        let input = combination(&brand, &node);
        let goods = create(&server, &admin, GOODS, &input).await;
        let path = uri(GOODS, &goods);
        let status_path = format!("{path}/status");
        let disabled = json!({"status": "disabled"});
        assert_api_error!(server.post(SEARCH).json(&json!({})).await, 401, 40102);
        assert_api_error!(
            server
                .post(GOODS)
                .authorization_bearer(&reader)
                .json(&input)
                .await,
            403,
            40301
        );
        assert_api_error!(
            server
                .patch(&path)
                .authorization_bearer(&reader)
                .json(&json!({"remark":"拒绝"}))
                .await,
            403,
            40301
        );
        assert_api_error!(
            server
                .put(&status_path)
                .authorization_bearer(&reader)
                .json(&disabled)
                .await,
            403,
            40301
        );
        assert_api_error!(
            server.delete(&path).authorization_bearer(&reader).await,
            403,
            40301
        );
        assert_api_error!(
            server
                .get("/api/goods/not-a-uuid")
                .authorization_bearer(&reader)
                .await,
            400,
            40002
        );
        assert_api_error!(
            server
                .post(&format!("{SEARCH}?page_size=101"))
                .authorization_bearer(&reader)
                .json(&json!({}))
                .await,
            400,
            40002
        );

        for invalid in [
            json!({"brand_ids": id(&brand)}),
            json!({"brand_ids": [null]}),
            json!({"brand_ids": [""]}),
            json!({"goods_category_ids": [id(&node), "bogus"]}),
            json!({"status": "deleted"}),
            json!({"page": 2}),
            json!({"keyword": "\u{0000}"}),
        ] {
            assert_api_error!(
                server
                    .post(SEARCH)
                    .authorization_bearer(&reader)
                    .json(&invalid)
                    .await,
                400,
                40002
            );
        }
        for invalid in [
            json!({}),
            json!({"brand_id": null}),
            json!({"goods_category_id": ""}),
            json!({"remark": "过".repeat(256)}),
            json!({"code": "G99999"}),
        ] {
            assert_api_error!(
                server
                    .patch(&path)
                    .authorization_bearer(&admin)
                    .json(&invalid)
                    .await,
                400,
                40002
            );
        }
        let remark = "长".repeat(255);
        let changed = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"remark":format!("  {remark} ")}))
            .await;
        changed.assert_status_ok();
        assert_eq!(changed.json::<Value>()["data"]["remark"], remark);
        let unchanged = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&input)
            .await;
        unchanged.assert_status_ok();
        assert_eq!(unchanged.json::<Value>()["data"]["remark"], remark);
        let cleared = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"remark":"  "}))
            .await;
        cleared.assert_status_ok();
        assert!(cleared.json::<Value>()["data"]["remark"].is_null());

        let user = AccountRow::by_username(&ctx.db, "goods-admin").await;
        server
            .put(&format!("/api/users/{}/status", user.id))
            .authorization_bearer(&super_admin)
            .json(&disabled)
            .await
            .assert_status_ok();
        assert_api_error!(
            server
                .put(&status_path)
                .authorization_bearer(&admin)
                .json(&disabled)
                .await,
            401,
            40102
        );
        assert_eq!(stored(&ctx.db, &goods).await["status"], "enabled");
    })
    .await;
}

#[tokio::test]
#[serial]
async fn preserves_original_associations_and_rolls_back_conflicting_edits() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "goods-admin", "admin").await;
        let branch = root(&server, &admin).await;
        let node = leaf(&server, &admin, &branch, "手提式灭火器").await;
        let other = leaf(&server, &admin, &branch, "推车式灭火器").await;
        let old_brand_name = "测试消防器材有限公司";
        let original = brand(&server, &admin, old_brand_name).await;
        let goods = create(&server, &admin, GOODS, &combination(&original, &node)).await;
        let occupied = create(&server, &admin, GOODS, &combination(&original, &other)).await;
        set_status(&server, &admin, GOODS, &occupied, "disabled").await;
        let path = uri(GOODS, &goods);
        let before = stored(&ctx.db, &goods).await;
        assert_api_error!(
            server.patch(&path).authorization_bearer(&admin)
                .json(&json!({"goods_category_id":id(&other),"remark":"随冲突回滚"})).await, 409, 40914
        );
        assert_eq!(stored(&ctx.db, &goods).await, before);
        server.patch(&uri(BRANDS, &original)).authorization_bearer(&admin)
            .json(&json!({"name":"淮海","company_name":old_brand_name})).await.assert_status_ok();
        let renamed = detail(&server, &admin, &goods).await;
        assert_eq!(renamed["name"], "淮海 · 手提式灭火器");
        assert_eq!(renamed["brand"]["id"], id(&original));
        assert_eq!(stored(&ctx.db, &goods).await, before);
        for (payload, status, code) in [
            (combination(&original, &branch), 409, 40918),
            (json!({"brand_id": Uuid::now_v7(), "goods_category_id": id(&node)}), 404, 40403),
            (json!({"brand_id": id(&original), "goods_category_id": Uuid::now_v7()}), 404, 40405),
        ] {
            let response = server.post(GOODS).authorization_bearer(&admin).json(&payload).await;
            assert_eq!(response.status_code(), status);
            assert_eq!(response.json::<Value>()["code"], code);
        }
        server.patch(&uri(CATEGORIES, &node)).authorization_bearer(&admin)
            .json(&json!({"name":"改名后的灭火器","stat_unit":"箱"})).await.assert_status_ok();
        set_status(&server, &admin, CATEGORIES, &node, "disabled").await;
        assert_api_error!(server.post(GOODS).authorization_bearer(&admin).json(&combination(&original, &node)).await, 409, 40917);
        server.delete(&uri(CATEGORIES, &node)).authorization_bearer(&admin).await.assert_status_ok();
        set_status(&server, &admin, BRANDS, &original, "disabled").await;
        assert_api_error!(server.post(GOODS).authorization_bearer(&admin).json(&combination(&original, &other)).await, 409, 40916);
        server.delete(&uri(BRANDS, &original)).authorization_bearer(&admin).await.assert_status_ok();
        let new_node = leaf(&server, &admin, &branch, "改名后的灭火器").await;
        let new_brand = brand(&server, &admin, "淮海").await;
        assert_ne!(id(&node), id(&new_node));
        assert_ne!(id(&original), id(&new_brand));

        let read_back = detail(&server, &admin, &goods).await;
        assert_eq!(read_back["name"], "淮海 · 改名后的灭火器");
        assert_eq!(read_back["stat_unit"], "箱");
        assert_eq!(read_back["brand"]["id"], id(&original));
        assert_eq!(read_back["brand"]["status"], "deleted");
        assert_eq!(read_back["goods_category"]["id"], id(&node));
        assert_eq!(read_back["goods_category"]["status"], "deleted");
        let page = search(&server, &admin, SEARCH, &json!({"brand_ids":[id(&original)],"goods_category_ids":[id(&node)],"keyword":"改名"})).await;
        assert_eq!(ids(&page["items"]), [id(&goods)]);
        assert_eq!(page["total"], 1);
        let options = server.get(OPTIONS).authorization_bearer(&admin).await;
        options.assert_status_ok();
        assert_eq!(ids(&options.json::<Value>()["data"]), [id(&goods)]);

        let keep = server.patch(&path).authorization_bearer(&admin)
            .json(&json!({"brand_id":id(&original),"goods_category_id":id(&node),"remark":"保留关联"})).await;
        keep.assert_status_ok();
        assert_eq!(keep.json::<Value>()["data"]["remark"], "保留关联");
        let move_brand = server.patch(&path).authorization_bearer(&admin).json(&json!({"brand_id":id(&new_brand)})).await;
        move_brand.assert_status_ok();
        let moved = move_brand.json::<Value>()["data"].clone();
        assert_eq!(moved["brand"]["id"], id(&new_brand));
        assert_eq!(moved["goods_category"]["id"], id(&node));
        assert_eq!(moved["goods_category"]["status"], "deleted");
        assert_eq!(moved["code"], goods["code"]);
    }).await;
}

#[tokio::test]
#[serial]
async fn preserves_stable_identity_across_state_changes_and_recreation() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "goods-admin", "admin").await;
        let branch = root(&server, &admin).await;
        let node = leaf(&server, &admin, &branch, "橡胶消防水带").await;
        let brand = brand(&server, &admin, "甲牌").await;
        let input = combination(&brand, &node);
        let goods = create(&server, &admin, GOODS, &input).await;
        let path = uri(GOODS, &goods);
        assert_api_error!(
            server.delete(&path).authorization_bearer(&admin).await,
            409,
            40915
        );
        set_status(&server, &admin, GOODS, &goods, "disabled").await;
        let disabled = stored(&ctx.db, &goods).await;
        set_status(&server, &admin, GOODS, &goods, "disabled").await;
        assert_eq!(stored(&ctx.db, &goods).await, disabled);
        assert_api_error!(
            server
                .post(GOODS)
                .authorization_bearer(&admin)
                .json(&input)
                .await,
            409,
            40914
        );
        let deleted = server.delete(&path).authorization_bearer(&admin).await;
        deleted.assert_status_ok();
        assert!(deleted.json::<Value>()["data"].is_null());
        let rebuilt = create(&server, &admin, GOODS, &input).await;
        assert_ne!(rebuilt["id"], goods["id"]);
        assert_ne!(rebuilt["code"], goods["code"]);
        assert!(!stored(&ctx.db, &goods).await["deleted_at"].is_null());
        assert_api_error!(
            server.get(&path).authorization_bearer(&admin).await,
            404,
            40408
        );
        assert_api_error!(
            server.delete(&path).authorization_bearer(&admin).await,
            404,
            40408
        );
        assert_api_error!(
            server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"remark":"旧货物"}))
                .await,
            404,
            40408
        );
        assert_api_error!(
            server
                .put(&format!("{path}/status"))
                .authorization_bearer(&admin)
                .json(&json!({"status":"enabled"}))
                .await,
            404,
            40408
        );
        let page = search(&server, &admin, SEARCH, &json!({})).await;
        assert_eq!(ids(&page["items"]), [id(&rebuilt)]);
        assert_eq!(detail(&server, &admin, &rebuilt).await, rebuilt);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn serializes_creation_edits_and_state_changes() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "goods-admin", "admin").await;
        let branch = root(&server, &admin).await;
        let node = leaf(&server, &admin, &branch, "手提式灭火器").await;
        let other = leaf(&server, &admin, &branch, "推车式灭火器").await;
        let brand = brand(&server, &admin, "甲牌").await;
        let input = combination(&brand, &node);
        let (one, two) = tokio::join!(
            server.post(GOODS).authorization_bearer(&admin).json(&input),
            server.post(GOODS).authorization_bearer(&admin).json(&input),
        );
        let (created, duplicate) = if one.status_code() == 201 {
            (one, two)
        } else {
            (two, one)
        };
        assert_eq!(created.status_code(), 201, "{}", created.text());
        assert_api_error!(duplicate, 409, 40914);
        let goods = created.json::<Value>()["data"].clone();
        let path = uri(GOODS, &goods);
        let (one, two) = tokio::join!(
            server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"remark":"并发备注"})),
            server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"goods_category_id":id(&other)})),
        );
        one.assert_status_ok();
        two.assert_status_ok();
        let updated = detail(&server, &admin, &goods).await;
        assert_eq!(updated["remark"], "并发备注");
        assert_eq!(updated["goods_category"]["id"], id(&other));
    })
    .await;
}

#[tokio::test]
#[serial]
async fn reenable_and_delete_follow_the_goods_row_lock_in_both_orders() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "goods-admin", "admin").await;
        let branch = root(&server, &admin).await;
        let brand = brand(&server, &admin, "甲牌").await;
        for enable_first in [true, false] {
            let node = leaf(&server, &admin, &branch, &format!("消防灯-{enable_first}")).await;
            let goods = create(&server, &admin, GOODS, &combination(&brand, &node)).await;
            set_status(&server, &admin, GOODS, &goods, "disabled").await;
            let gate = ctx.db.begin().await.unwrap();
            gate.query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "SELECT id FROM goods WHERE id = $1 FOR UPDATE",
                [Uuid::parse_str(id(&goods)).unwrap().into()],
            ))
            .await
            .unwrap();
            let path = uri(GOODS, &goods);
            let status_path = format!("{path}/status");
            let enable = server
                .put(&status_path)
                .authorization_bearer(&admin)
                .json(&json!({"status":"enabled"}));
            let delete = server.delete(&path).authorization_bearer(&admin);
            let (first, second) = if enable_first {
                (enable, delete)
            } else {
                (delete, enable)
            };
            let (first, second, ()) = tokio::join!(
                first,
                async {
                    wait_for_blocked_queries(&ctx.db, r#"FROM "goods""#, "FOR UPDATE", 1).await;
                    second.await
                },
                async {
                    wait_for_blocked_queries(&ctx.db, r#"FROM "goods""#, "FOR UPDATE", 2).await;
                    gate.commit().await.unwrap();
                },
            );
            first.assert_status_ok();
            if enable_first {
                assert_api_error!(second, 409, 40915);
                assert_eq!(detail(&server, &admin, &goods).await["status"], "enabled");
            } else {
                assert_api_error!(second, 404, 40408);
                assert!(!stored(&ctx.db, &goods).await["deleted_at"].is_null());
            }
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn upstream_state_changes_and_creation_follow_the_reference_locks() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "goods-admin", "admin").await;
        let branch = root(&server, &admin).await;
        for (table, upstream_path, conflict) in [
            ("brands", BRANDS, 40916),
            ("goods_categories", CATEGORIES, 40917),
        ] {
            let brand = brand(&server, &admin, &format!("品牌-{table}")).await;
            let node = leaf(&server, &admin, &branch, &format!("节点-{table}")).await;
            let upstream = if table == "brands" { &brand } else { &node };
            let input = combination(&brand, &node);
            let (stop_query, stop_lock) = if table == "brands" {
                (r#"FROM "brands""#, "FOR UPDATE")
            } else {
                // 类目先读取状态，真正与关联共享锁冲突的是级联更新语句。
                ("UPDATE goods_categories AS node", "")
            };
            let gate = ctx.db.begin().await.unwrap();
            gate.execute_unprepared("LOCK TABLE goods IN ACCESS EXCLUSIVE MODE")
                .await
                .unwrap();
            let (created, (), ()) = tokio::join!(
                server.post(GOODS).authorization_bearer(&admin).json(&input),
                async {
                    wait_for_blocked_queries(&ctx.db, r#"INSERT INTO "goods""#, "", 1).await;
                    set_status(&server, &admin, upstream_path, upstream, "disabled").await;
                },
                async {
                    wait_for_blocked_queries(&ctx.db, stop_query, stop_lock, 1).await;
                    gate.commit().await.unwrap();
                },
            );
            assert_eq!(created.status_code(), 201, "{}", created.text());
            let goods = created.json::<Value>()["data"].clone();
            let details = detail(&server, &admin, &goods).await;
            let field = if table == "brands" {
                "brand"
            } else {
                "goods_category"
            };
            assert_eq!(details[field]["status"], "disabled");

            // 下一组以停用先提交。另一侧换成新档案，排除已存在组合的冲突。
            set_status(&server, &admin, upstream_path, upstream, "enabled").await;
            let input = if table == "brands" {
                let next_node = leaf(&server, &admin, &branch, "下一节点").await;
                combination(&brand, &next_node)
            } else {
                let next_brand = self::brand(&server, &admin, "下一品牌").await;
                combination(&next_brand, &node)
            };
            let gate = ctx.db.begin().await.unwrap();
            gate.execute_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                format!("UPDATE {table} SET status = 'disabled' WHERE id = $1"),
                [Uuid::parse_str(id(upstream)).unwrap().into()],
            ))
            .await
            .unwrap();
            let (rejected, ()) = tokio::join!(
                server.post(GOODS).authorization_bearer(&admin).json(&input),
                async {
                    wait_for_blocked_queries(&ctx.db, &format!("FROM \"{table}\""), "FOR SHARE", 1)
                        .await;
                    gate.commit().await.unwrap();
                },
            );
            assert_eq!(rejected.status_code(), 409, "{}", rejected.text());
            assert_eq!(rejected.json::<Value>()["code"], conflict);
            let page = search(&server, &admin, SEARCH, &json!({
                "brand_ids":[input["brand_id"]],"goods_category_ids":[input["goods_category_id"]]
            })).await;
            assert_eq!(page["total"], 0);
        }
    })
    .await;
}
