use super::{
    assert_api_error,
    support::{
        brand, combination, create, get, id, leaf, root, set_status, token, uri, BRANDS, GOODS,
        SKUS,
    },
};
use anda_erp_api::app::App;
use loco_rs::{testing::prelude::*, TestServer};
use sea_orm::{ConnectionTrait, TransactionTrait};
use serde_json::{json, Value};
use serial_test::serial;

const SUPPLIERS: &str = "/api/suppliers";
const PURCHASES: &str = "/api/purchases";
const ORDERS: &str = "/api/purchase-orders";
const MATCH: &str = "/api/purchase-supplier-matches/search";
async fn supplier(s: &TestServer, t: &str, name: &str) -> Value {
    create(
        s,
        t,
        SUPPLIERS,
        &json!({"name":name,"source":"manufacturer_direct"}),
    )
    .await
}

async fn products(s: &TestServer, t: &str) -> [Value; 2] {
    let category = root(s, t, "消防").await;
    let node = leaf(s, t, &category, "灭火器").await;
    let label = brand(s, t, "金盾").await;
    let goods = create(s, t, GOODS, &combination(&label, &node)).await;
    let input = |name: &str| json!({"goods_id":id(&goods),"expected_brand_id":id(&label),"expected_goods_category_id":id(&node),"name":name});
    [
        create(s, t, SKUS, &input("4kg")).await,
        create(s, t, SKUS, &input("8kg")).await,
    ]
}
fn line(product: &Value, vendor: &Value, qty: i64, price: &str) -> Value {
    json!({"sku_code":product["code"],"supplier_id":vendor["id"],"quantity":qty,"unit_price":price})
}
fn draft(lines: Vec<Value>) -> Value {
    json!({"name":" 园区补货 ","purchase_date":"2026-12-12","lines":lines})
}
async fn confirm(s: &TestServer, t: &str, saved: &Value) -> Value {
    let r = s
        .post(&format!("{}/confirmations", uri(PURCHASES, saved)))
        .authorization_bearer(t)
        .json(&json!({"version":saved["version"]}))
        .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    r.json::<Value>()["data"].take()
}

#[tokio::test]
#[serial]
async fn split_and_trace_multiple_orders_and_retry_confirmation() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "p-admin", "admin").await;
        let user = token(&s, &ctx, "p-user", "user").await;
        let [a, b] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "金盾厂家").await;
        let y = supplier(&s, &admin, "安达厂家").await;
        let z = supplier(&s, &admin, "恒安消防").await;
        let input = draft(vec![
            line(&a, &x, 100, "35"),
            line(&b, &x, 20, "60.000"),
            line(&a, &y, 50, "40"),
            line(&b, &z, 30, "30"),
        ]);
        assert_api_error!(s.get(PURCHASES).await, 401, 40102);
        let saved = create(&s, &user, PURCHASES, &input).await;
        let path = uri(PURCHASES, &saved);
        assert_eq!(saved["priced_subtotal"], "7600.000");
        let pre = get(&s, &user, &format!("{path}/preview?version=1")).await;
        assert_eq!(pre["groups"].as_array().unwrap().len(), 3);
        assert_eq!(pre["total_amount"], "7600.000");
        assert_eq!(get(&s, &user, ORDERS).await["total"], 0);
        let (first, second) = tokio::join!(confirm(&s, &user, &saved), confirm(&s, &user, &saved));
        assert_eq!(first, second);
        assert_eq!(first["total_amount"], "7600.000");
        assert_eq!(first["status"], "confirmed");
        let query = format!("{ORDERS}?purchase_id={}&supplier_id={}", id(&saved), id(&x));
        let orders = get(&s, &user, &query).await;
        assert_eq!(orders["total"], 1);
        let order = &orders["items"][0];
        assert_eq!(order["amount"], "4700.000");
        let detail = get(&s, &admin, &uri(ORDERS, order)).await;
        assert_eq!(detail["lines"].as_array().unwrap().len(), 2);
        assert_eq!(detail["can_review"], false);
        assert_eq!(
            get(
                &s,
                &user,
                &format!("{ORDERS}?sku_code={}", a["code"].as_str().unwrap())
            )
            .await["total"],
            2
        );
        assert_eq!(
            get(
                &s,
                &user,
                &format!(
                    "{PURCHASES}?keyword=补货&status=confirmed&date_from=2026-12-01&date_to=%20"
                )
            )
            .await["total"],
            1
        );
        let review = format!("{}/review", uri(ORDERS, order));
        assert_api_error!(
            s.put(&review)
                .authorization_bearer(&admin)
                .json(&json!({"score":5}))
                .await,
            403,
            40301
        );
        for (score, status) in [(5, 201), (4, 200), (4, 200)] {
            let response = s
                .put(&review)
                .authorization_bearer(&user)
                .json(&json!({"score":score}))
                .await;
            assert_eq!(response.status_code(), status, "{}", response.text());
        }
        let code = a["code"].as_str().unwrap();
        let candidates = get(
            &s,
            &user,
            &format!("/api/purchase-supplier-candidates?sku_code={code}&sort=rating"),
        )
        .await;
        assert_eq!(candidates["total"], 2);
        let best = &candidates["items"][0];
        assert_eq!(best["id"], x["id"]);
        assert_eq!(best["rating"], 4.0);
        assert_eq!(best["last_purchase_unit"], detail["lines"][0]["unit"]);
        assert_eq!(best["rating_count"], 1);
        assert_eq!(best["last_purchase_price"], "35.000");
        let history = get(
            &s,
            &user,
            &format!(
                "/api/purchase-price-history?sku_code={code}&supplier_id={}",
                id(&x)
            ),
        )
        .await;
        assert_eq!(history["items"][0]["order_id"], order["id"]);
        assert_eq!(get(&s, &user, ORDERS).await["total"], 3);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn supply_scope_is_per_sku_and_independent_of_prices() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "supply-admin", "super_admin").await;
        let user = token(&s, &ctx, "supply-user", "user").await;
        let [a, b] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "金盾厂家").await;
        let y = supplier(&s, &admin, "另一厂家").await;
        let path = format!("{}/skus", uri(SUPPLIERS, &x));
        let manual = json!({"sku_codes":[a["code"],a["code"]]});
        assert_api_error!(
            s.post(&path)
                .authorization_bearer(&user)
                .json(&manual)
                .await,
            403,
            40301
        );
        for added in [1, 0] {
            let r = s
                .post(&path)
                .authorization_bearer(&admin)
                .json(&manual)
                .await;
            assert_eq!(r.status_code(), 200, "{}", r.text());
            assert_eq!(r.json::<Value>()["data"]["added"], added);
        }
        let query = json!({"items":[
          {"row_key":"a","sku_code":a["code"]},
          {"row_key":"b","sku_code":b["code"]},
          {"row_key":"c","sku_code":a["code"],"supplier_id":y["id"]}
        ]});
        let matches = || s.post(MATCH).authorization_bearer(&user).json(&query);
        let r = matches().await;
        assert_eq!(r.status_code(), 200, "{}", r.text());
        let items = r.json::<Value>()["data"]["items"].take();
        assert_eq!(items[0]["supplier_count"], 1);
        assert_eq!(items[0]["default_supplier"]["id"], x["id"]);
        assert!(items[0]["default_supplier"]["last_purchase_price"].is_null());
        assert_eq!(items[1]["supplier_count"], 0);
        assert_eq!(items[2]["selected_supplier"]["id"], y["id"]);
        let input = draft(vec![line(&a, &x, 3, "30.125"), line(&a, &y, 1, "0.001")]);
        let saved = create(&s, &user, PURCHASES, &input).await;
        assert_eq!(saved["lines"][0]["line_amount"], "90.375");
        let checked = confirm(&s, &user, &saved).await;
        assert_eq!(checked["total_amount"], "90.376");
        let bound = get(&s, &user, &path).await;
        assert_eq!(bound["total"], 1);
        assert_eq!(bound["items"][0]["manual"], true);
        assert_eq!(bound["items"][0]["from_purchase"], true);
        let items = matches().await.json::<Value>()["data"]["items"].take();
        assert_eq!(items[0]["supplier_count"], 2);
        assert!(items[0]["default_supplier"].is_null());
        assert_eq!(items[1]["supplier_count"], 0);
        set_status(&s, &admin, SUPPLIERS, &x, "disabled").await;
        let after = matches().await.json::<Value>();
        assert_eq!(after["data"]["items"][0]["default_supplier"]["id"], y["id"]);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn archive_edits_refresh_open_drafts_but_keep_confirmed_product_snapshots() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "archive-rename", "admin").await;
        let [sku, _] = products(&s, &admin).await;
        let vendor = supplier(&s, &admin, "供货厂家").await;
        let body = draft(vec![line(&sku, &vendor, 1, "15")]);
        let saved = create(&s, &admin, PURCHASES, &body).await;
        let done = confirm(&s, &admin, &saved).await;
        let open = create(&s, &admin, PURCHASES, &body).await;
        let brand_id = sku["goods"]["brand_id"].as_str().unwrap();
        s.patch(&format!("{BRANDS}/{brand_id}"))
            .authorization_bearer(&admin)
            .json(&json!({"name": "金盾新牌", "company_name": "金盾消防有限公司"}))
            .await
            .assert_status_ok();
        s.patch(&uri(SKUS, &sku))
            .authorization_bearer(&admin)
            .json(&json!({"name": "4kg 新名称", "model": "MFZ4"}))
            .await
            .assert_status_ok();

        let updated = get(&s, &admin, &uri(PURCHASES, &open)).await;
        let current = &updated["lines"][0];
        assert_eq!(current["sku_code"], sku["code"]);
        assert_eq!(current["goods_name"], "金盾新牌 · 灭火器");
        assert_eq!(current["sku_name"], "4kg 新名称");
        assert_eq!(current["model"], "MFZ4");
        let order = get(&s, &admin, &uri(ORDERS, &done["orders"][0])).await;
        let original = &order["lines"][0];
        assert_eq!(original["sku_code"], sku["code"]);
        assert_eq!(original["goods_name"], "金盾 · 灭火器");
        assert_eq!(original["sku_name"], "4kg");
        assert_eq!(original["model"], Value::Null);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn saved_rows_survive_archive_changes_but_new_references_do_not() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "retain-admin", "admin").await;
        let [a, b] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "原供应商").await;
        let mut input = draft(vec![line(&a, &x, 2, "12.999")]);
        let saved = create(&s, &admin, PURCHASES, &input).await;
        let path = uri(PURCHASES, &saved);
        s.patch(&uri(SUPPLIERS, &x))
            .authorization_bearer(&admin)
            .json(&json!({"name":"现供应商"}))
            .await
            .assert_status_ok();
        set_status(&s, &admin, SUPPLIERS, &x, "disabled").await;
        assert_api_error!(
            s.post(PURCHASES)
                .authorization_bearer(&admin)
                .json(&input)
                .await,
            409,
            40905
        );
        set_status(&s, &admin, SKUS, &a, "disabled").await;
        assert_api_error!(
            s.post(PURCHASES)
                .authorization_bearer(&admin)
                .json(&input)
                .await,
            409,
            40925
        );
        for url in [uri(SKUS, &a), uri(SUPPLIERS, &x)] {
            s.delete(&url)
                .authorization_bearer(&admin)
                .await
                .assert_status_ok();
        }
        let replacement = supplier(&s, &admin, "原供应商").await;
        input["version"] = json!(1);
        input["lines"][0]["id"] = saved["lines"][0]["id"].clone();
        input["lines"][0]["quantity"] = json!(3);
        let mut change = input.clone();
        change["lines"][0]["sku_code"] = b["code"].clone();
        assert_api_error!(
            s.put(&path)
                .authorization_bearer(&admin)
                .json(&change)
                .await,
            404,
            40402
        );
        let r = s.put(&path).authorization_bearer(&admin).json(&input).await;
        assert_eq!(r.status_code(), 200, "{}", r.text());
        let edited = r.json::<Value>()["data"].take();
        assert_eq!(edited["lines"][0]["id"], saved["lines"][0]["id"]);
        assert_eq!(edited["lines"][0]["supplier_status"], "deleted");
        assert_eq!(edited["lines"][0]["sku_status"], "deleted");
        assert_api_error!(
            s.put(&path).authorization_bearer(&admin).json(&input).await,
            409,
            40906
        );
        assert_api_error!(
            s.get(&format!("{path}/preview?version=1"))
                .authorization_bearer(&admin)
                .await,
            409,
            40906
        );
        let done = confirm(&s, &admin, &edited).await;
        assert_eq!(done["total_amount"], "38.997");
        let order = &done["orders"][0];
        assert_eq!(order["supplier_id"], x["id"]);
        assert_eq!(order["supplier_name"], "原供应商");
        let review = format!("{}/review", uri(ORDERS, order));
        let r = s
            .put(&review)
            .authorization_bearer(&admin)
            .json(&json!({"score":5}))
            .await;
        assert_eq!(r.status_code(), 201, "{}", r.text());
        assert_eq!(get(&s, &admin, &path).await["orders"][0]["score"], 5);
        let old = uri(SUPPLIERS, &x);
        assert_eq!(
            get(&s, &admin, &format!("{old}/rating")).await["rating"],
            5.0
        );
        let history = get(&s, &admin, &format!("{old}/reviews")).await;
        assert_eq!(history["items"][0]["supplier_name"], "原供应商");
        assert_eq!(history["items"][0]["products"][0]["sku_code"], a["code"]);
        let new = uri(SUPPLIERS, &replacement);
        assert_eq!(
            get(&s, &admin, &format!("{new}/rating")).await["rating_count"],
            0
        );
        assert_eq!(get(&s, &admin, &format!("{new}/reviews")).await["total"], 0);
        assert_eq!(
            get(
                &s,
                &admin,
                &format!("{}/skus", uri(SUPPLIERS, &replacement))
            )
            .await["total"],
            0
        );
        assert_api_error!(
            s.put(&path).authorization_bearer(&admin).json(&input).await,
            409,
            40907
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn draft_validation_and_concurrent_version_conflicts() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "draft-admin", "admin").await;
        let [a, _] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "供货厂家").await;
        let mut input = draft(vec![json!({"sku_code":a["code"]})]);
        let send = |body: &Value| s.post(PURCHASES).authorization_bearer(&admin).json(body);
        for (bad, field) in [
            (
                json!({"sku_code":a["code"],"quantity":"invalid"}),
                "lines[1].quantity",
            ),
            (json!({"quantity":2}), "lines[1].sku_code"),
            (
                json!({"sku_code":a["code"],"quantity":-1}),
                "lines[1].quantity",
            ),
            (
                json!({"sku_code":a["code"],"quantity":2,"unit_price":"99999999999999999.999"}),
                "lines[1].unit_price",
            ),
        ] {
            let response = send(&draft(vec![input["lines"][0].clone(), bad])).await;
            assert_api_error!(response, 400, 40002);
            assert!(
                response.json::<Value>()["message"]
                    .as_str()
                    .unwrap()
                    .starts_with(field),
                "{}",
                response.text()
            );
        }
        let duplicate = json!({"row_key":"same","sku_code":a["code"]});
        let response = s
            .post(MATCH)
            .authorization_bearer(&admin)
            .json(&json!({"items":[duplicate,duplicate]}))
            .await;
        assert_api_error!(response, 400, 40002);
        assert!(response.json::<Value>()["message"]
            .as_str()
            .unwrap()
            .starts_with("items[1].row_key"));
        let saved = create(&s, &admin, PURCHASES, &input).await;
        assert_eq!(saved["incomplete_line_count"], 1);
        assert!(saved["lines"][0]["line_amount"].is_null());
        let path = uri(PURCHASES, &saved);
        assert_api_error!(
            s.post(&format!("{path}/confirmations"))
                .authorization_bearer(&admin)
                .json(&json!({"version":1}))
                .await,
            409,
            40932
        );
        assert_api_error!(
            s.get(&format!("{path}/preview?version=1"))
                .authorization_bearer(&admin)
                .await,
            409,
            40932
        );
        input["lines"][0] = line(&a, &x, 1, "30.125");
        for price in ["30.1251", "0", "-1", "1e3", "100000000000000000"] {
            input["lines"][0]["unit_price"] = json!(price);
            let r = send(&input).await;
            assert_api_error!(r, 400, 40002);
            assert!(r.json::<Value>()["message"]
                .as_str()
                .unwrap()
                .contains("lines[0].unit_price"));
        }
        input["lines"][0] = line(&a, &x, 2, "12.001");
        input["lines"][0]["id"] = saved["lines"][0]["id"].clone();
        input["version"] = json!(1);
        let put = || s.put(&path).authorization_bearer(&admin).json(&input);
        let (left, right) = tokio::join!(async { put().await }, async { put().await });
        let mut statuses = [left.status_code().as_u16(), right.status_code().as_u16()];
        statuses.sort();
        assert_eq!(statuses, [200, 409]);
        let current = get(&s, &admin, &path).await;
        assert_eq!(current["version"], 2);
        assert_eq!(current["priced_subtotal"], "24.002");
        assert_eq!(get(&s, &admin, PURCHASES).await["total"], 1);
        assert_eq!(get(&s, &admin, ORDERS).await["total"], 0);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn failed_confirmation_leaves_no_orders_or_supply_history() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "rollback-admin", "admin").await;
        let [a, _] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "第一厂家").await;
        let y = supplier(&s, &admin, "第二厂家").await;
        let input = draft(vec![line(&a, &x, 1, "10"), line(&a, &y, 1, "12")]);
        let saved = create(&s, &admin, PURCHASES, &input).await;
        let path = uri(PURCHASES, &saved);
        // 第一张单可写入，第二张触发约束。撤销测试约束后用相同草稿版本重试。
        ctx.db
            .execute_unprepared(
                "CREATE UNIQUE INDEX reject_second_order ON purchase_orders(purchase_id)",
            )
            .await
            .unwrap();
        assert_api_error!(
            s.post(&format!("{path}/confirmations"))
                .authorization_bearer(&admin)
                .json(&json!({"version":1}))
                .await,
            500,
            50001
        );
        assert_eq!(get(&s, &admin, ORDERS).await["total"], 0);
        assert_eq!(get(&s, &admin, &path).await, saved);
        assert_eq!(
            get(&s, &admin, &format!("{}/skus", uri(SUPPLIERS, &x))).await["total"],
            0
        );
        ctx.db
            .execute_unprepared("DROP INDEX reject_second_order")
            .await
            .unwrap();
        // 已归单但状态更新失败时，整笔事务回滚，查询不应看到供货历史。
        ctx.db
            .execute_unprepared(
                "ALTER TABLE purchases ADD CONSTRAINT reject_finish CHECK (status='draft')",
            )
            .await
            .unwrap();
        assert_api_error!(
            s.post(&format!("{path}/confirmations"))
                .authorization_bearer(&admin)
                .json(&json!({"version":1}))
                .await,
            500,
            50001
        );
        assert_eq!(get(&s, &admin, &path).await, saved);
        for vendor in [&x, &y] {
            let scope = format!("{}/skus", uri(SUPPLIERS, vendor));
            assert_eq!(get(&s, &admin, &scope).await["total"], 0);
        }
        ctx.db
            .execute_unprepared("ALTER TABLE purchases DROP CONSTRAINT reject_finish")
            .await
            .unwrap();
        let done = confirm(&s, &admin, &saved).await;
        assert_eq!(done["orders"].as_array().unwrap().len(), 2);
        assert_eq!(done["total_amount"], "22.000");
    })
    .await;
}

#[tokio::test]
#[serial]
async fn new_supplier_reference_rechecks_after_concurrent_disable() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "reference-admin", "admin").await;
        let [a, _] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "并发供货").await;
        let body = draft(vec![line(&a, &x, 1, "9")]);
        let saved = create(&s, &admin, PURCHASES, &body).await;
        let gate = ctx.db.begin().await.unwrap();
        gate.execute_unprepared(&format!(
            "UPDATE suppliers SET status='disabled' WHERE id='{}'",
            id(&x)
        ))
        .await
        .unwrap();
        let (response, ()) = tokio::join!(
            async {
                s.post(PURCHASES)
                    .authorization_bearer(&admin)
                    .json(&body)
                    .await
            },
            async {
                super::support::wait_for_blocked_queries(&ctx.db, "suppliers", "FOR SHARE", 1)
                    .await;
                gate.commit().await.unwrap();
            }
        );
        assert_api_error!(response, 409, 40905);
        assert_eq!(get(&s, &admin, PURCHASES).await["total"], 1);
        let original = confirm(&s, &admin, &saved).await;
        assert_eq!(original["lines"][0]["supplier_status"], "disabled");
    })
    .await;
}

#[tokio::test]
#[serial]
async fn manual_and_order_sources_merge_and_latest_price_follows_confirmation() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "merge-admin", "super_admin").await;
        let [a, _] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "双来源").await;
        let scope = format!("{}/skus", uri(SUPPLIERS, &x));
        let path = format!(
            "/api/purchase-supplier-candidates?sku_code={}&sort=price",
            a["code"].as_str().unwrap()
        );
        let first = create(&s, &admin, PURCHASES, &draft(vec![line(&a, &x, 1, "20")])).await;
        let (manual, _) = tokio::join!(
            async {
                s.post(&scope)
                    .authorization_bearer(&admin)
                    .json(&json!({"sku_codes":[a["code"]]}))
                    .await
            },
            confirm(&s, &admin, &first)
        );
        manual.assert_status_ok();
        let mut second = draft(vec![line(&a, &x, 1, "19"), line(&a, &x, 2, "18.999")]);
        second["purchase_date"] = json!("2026-01-01");
        let next = create(&s, &admin, PURCHASES, &second).await;
        confirm(&s, &admin, &next).await;
        let bound = get(&s, &admin, &scope).await;
        assert_eq!(bound["total"], 1);
        assert_eq!(bound["items"][0]["manual"], true);
        assert_eq!(bound["items"][0]["from_purchase"], true);
        let offer = &get(&s, &admin, &path).await["items"][0];
        assert_eq!(offer["purchase_count"], 2);
        assert_eq!(offer["last_purchase_price"], "18.999");
        assert_eq!(offer["last_purchase_date"], "2026-01-01");
        assert!(offer["rating"].is_null());
        set_status(&s, &admin, SUPPLIERS, &x, "disabled").await;
        let request = json!({"items":[{"sku_code":a["code"],"supplier_id":x["id"],"row_key":"1"}]});
        assert_api_error!(
            s.post(MATCH)
                .authorization_bearer(&admin)
                .json(&request)
                .await,
            409,
            40905
        );
        s.delete(&uri(SUPPLIERS, &x))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        assert_api_error!(
            s.post(MATCH)
                .authorization_bearer(&admin)
                .json(&request)
                .await,
            404,
            40402
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn revoked_session_cannot_read_costs_or_confirm() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "revoke-admin", "admin").await;
        let user = token(&s, &ctx, "revoke-user", "user").await;
        let [a, _] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "撤权回归").await;
        let saved = create(&s, &user, PURCHASES, &draft(vec![line(&a, &x, 1, "3")])).await;
        let path = uri(PURCHASES, &saved);
        set_status(
            &s,
            &admin,
            "/api/users",
            &json!({"id":saved["owner_id"]}),
            "disabled",
        )
        .await;
        assert_api_error!(s.get(&path).authorization_bearer(&user).await, 401, 40102);
        let prices = format!(
            "/api/purchase-price-history?sku_code={}&supplier_id={}",
            a["code"].as_str().unwrap(),
            id(&x)
        );
        assert_api_error!(s.get(&prices).authorization_bearer(&user).await, 401, 40102);
        assert_api_error!(
            s.post(&format!("{path}/confirmations"))
                .authorization_bearer(&user)
                .json(&json!({"version":1}))
                .await,
            401,
            40102
        );
        assert_eq!(get(&s, &admin, &path).await, saved);
        assert_eq!(get(&s, &admin, ORDERS).await["total"], 0);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn identical_drafts_are_independent_and_keep_their_original_owner() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "creator-a", "admin").await;
        let user = token(&s, &ctx, "creator-b", "user").await;
        let [sku, _] = products(&s, &admin).await;
        let vendor = supplier(&s, &admin, "独立建单").await;
        let body = draft(vec![line(&sku, &vendor, 2, "10")]);
        let saved = create(&s, &admin, PURCHASES, &body).await;
        let other = create(&s, &admin, PURCHASES, &body).await;
        assert_ne!(id(&saved), id(&other));
        assert_ne!(saved["code"], other["code"]);

        let mut edited = body.clone();
        edited["version"] = saved["version"].clone();
        edited["lines"][0]["id"] = saved["lines"][0]["id"].clone();
        edited["lines"][0]["quantity"] = json!(3);
        let response = s
            .put(&uri(PURCHASES, &saved))
            .authorization_bearer(&user)
            .json(&edited)
            .await;
        response.assert_status_ok();
        let current = response.json::<Value>()["data"].take();
        let confirmed = confirm(&s, &user, &current).await;
        let owner_view = get(&s, &admin, &uri(PURCHASES, &saved)).await;
        assert_eq!(owner_view["orders"][0]["id"], confirmed["orders"][0]["id"]);
        assert_eq!(owner_view["orders"][0]["can_review"], true);
        assert_eq!(confirmed["orders"][0]["can_review"], false);
        assert_eq!(get(&s, &admin, &uri(PURCHASES, &other)).await, other);
        assert_eq!(get(&s, &admin, PURCHASES).await["total"], 2);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn confirmed_supply_is_derived_and_only_manual_entries_are_stored() {
    use sea_orm::{DbBackend, Statement};
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "scope-owner", "admin").await;
        let [sku, _] = products(&s, &admin).await;
        let vendor = supplier(&s, &admin, "供货历史").await;
        let scope = format!("{}/skus", uri(SUPPLIERS, &vendor));
        let body = draft(vec![
            line(&sku, &vendor, 1, "9"),
            line(&sku, &vendor, 2, "11"),
        ]);
        let saved = create(&s, &admin, PURCHASES, &body).await;
        let _ = get(
            &s,
            &admin,
            &format!("{}/preview?version=1", uri(PURCHASES, &saved)),
        )
        .await;
        assert_eq!(get(&s, &admin, &scope).await["total"], 0);
        let manual_rows = || async {
            ctx.db
                .query_one_raw(Statement::from_string(
                    DbBackend::Postgres,
                    "SELECT count(*) AS n FROM supplier_skus",
                ))
                .await
                .unwrap()
                .unwrap()
                .try_get::<i64>("", "n")
                .unwrap()
        };
        confirm(&s, &admin, &saved).await;
        assert_eq!(manual_rows().await, 0);
        let history = get(&s, &admin, &scope).await;
        assert_eq!(history["total"], 1);
        assert_eq!(history["items"][0]["manual"], false);
        assert_eq!(history["items"][0]["from_purchase"], true);
        for added in [1, 0] {
            let r = s
                .post(&scope)
                .authorization_bearer(&admin)
                .json(&json!({"sku_codes":[sku["code"]]}))
                .await;
            r.assert_status_ok();
            assert_eq!(
                r.json::<Value>()["data"],
                json!({"added":added,"existing":1-added})
            );
        }
        assert_eq!(manual_rows().await, 1);
        let merged = get(&s, &admin, &scope).await;
        assert_eq!(merged["total"], 1);
        assert_eq!(merged["items"][0]["manual"], true);
        assert_eq!(merged["items"][0]["from_purchase"], true);
        let r = s
            .post(MATCH)
            .authorization_bearer(&admin)
            .json(&json!({"items":[{"row_key":"one","sku_code":sku["code"]}]}))
            .await;
        r.assert_status_ok();
        let row = &r.json::<Value>()["data"]["items"][0];
        assert_eq!(row["supplier_count"], 1);
        assert_eq!(row["default_supplier"]["purchase_count"], 1);
        assert_eq!(row["default_supplier"]["last_purchase_price"], "11.000");
    })
    .await;
}

#[tokio::test]
#[serial]
async fn supplier_rating_counts_each_reviewed_order_once_and_filters_only_details() {
    request::<App, _, _>(|s, ctx| async move {
        let admin = token(&s, &ctx, "rate-admin", "admin").await;
        let owner = token(&s, &ctx, "rate-owner", "user").await;
        let root = token(&s, &ctx, "rate-root", "super_admin").await;
        let [a, b] = products(&s, &admin).await;
        let x = supplier(&s, &admin, "评分供应商").await;
        let path = uri(SUPPLIERS, &x);
        let rating = format!("{path}/rating");
        let reviews = format!("{path}/reviews");
        let empty = get(&s, &owner, &rating).await;
        assert_eq!(empty["rating"], Value::Null);
        assert_eq!(empty["rating_count"], 0);
        for suffix in ["reviews", "rating"] {
            assert_api_error!(s.get(&format!("{path}/{suffix}")).await, 401, 40102);
            let missing = format!("{SUPPLIERS}/{}/{suffix}", uuid::Uuid::now_v7());
            assert_api_error!(
                s.get(&missing).authorization_bearer(&owner).await,
                404,
                40402
            );
        }
        let mut orders = vec![];
        for (lines, review) in [
            (
                vec![
                    line(&a, &x, 2, "10"),
                    line(&b, &x, 1, "22"),
                    line(&a, &x, 3, "11"),
                ],
                Some(json!({"score":5,"comment":"  按时交货  "})),
            ),
            (
                vec![line(&b, &x, 100, "50")],
                Some(json!({"score":3,"comment":"  "})),
            ),
            (vec![line(&b, &x, 1, "2")], None),
        ] {
            let saved = create(&s, &owner, PURCHASES, &draft(lines)).await;
            let done = confirm(&s, &owner, &saved).await;
            let order = &done["orders"][0];
            if let Some(body) = review {
                let r = s
                    .put(&format!("{}/review", uri(ORDERS, order)))
                    .authorization_bearer(&owner)
                    .json(&body)
                    .await;
                assert_eq!(r.status_code(), 201, "{}", r.text());
            }
            orders.push(order["id"].clone());
        }
        let stats = get(&s, &root, &rating).await;
        let expected = json!({
            "supplier_id": x["id"], "rating": 4.0, "rating_count": 2,
            "five_star_count": 1, "four_star_count": 0, "three_star_count": 1,
            "two_star_count": 0, "one_star_count": 0
        });
        assert_eq!(stats, expected);
        let page = get(
            &s,
            &admin,
            &format!("{reviews}?page_size=1&score=%20&only_commented=&sku_code="),
        )
        .await;
        assert_eq!(page["total"], 2);
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["order_id"], orders[1]);
        assert!(page["items"][0]["comment"].is_null());
        let code = a["code"].as_str().unwrap();
        let by_sku = format!("sku_code={code}");
        for (query, total) in [
            ("page=2&page_size=1", 2),
            ("only_commented=true", 1),
            ("score=5", 1),
            (by_sku.as_str(), 1),
        ] {
            let details = get(&s, &owner, &format!("{reviews}?{query}")).await;
            assert_eq!(details["total"], total);
            let item = &details["items"][0];
            assert_eq!(item["order_id"], orders[0]);
            assert_eq!(item["purchase_name"], "园区补货");
            assert!(item["reviewer_name"].is_string());
            assert_eq!(item["score"], 5);
            assert_eq!(item["comment"], "按时交货");
            assert_eq!(item["products"].as_array().unwrap().len(), 3);
            assert_eq!(item["products"][1]["sku_code"], b["code"]);
        }
        assert_eq!(
            get(&s, &root, &format!("{reviews}?only_commented=true&score=3")).await["total"],
            0
        );
        let candidates = get(
            &s,
            &owner,
            &format!("/api/purchase-supplier-candidates?sku_code={code}"),
        )
        .await;
        assert_eq!(candidates["items"][0]["rating"], stats["rating"]);
        assert_eq!(candidates["items"][0]["rating_count"], 2);
        for invalid in ["score=0", "score=6", "only_commented=foo"] {
            assert_api_error!(
                s.get(&format!("{reviews}?{invalid}"))
                    .authorization_bearer(&owner)
                    .await,
                400,
                40002
            );
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn owner_replaces_score_and_optional_comment_on_the_same_order() {
    request::<App, _, _>(|s, ctx| async move {
        let t = token(&s, &ctx, "edit-review", "admin").await;
        let [a, _] = products(&s, &t).await;
        let x = supplier(&s, &t, "评价修改").await;
        let saved = create(&s, &t, PURCHASES, &draft(vec![line(&a, &x, 1, "12")])).await;
        let done = confirm(&s, &t, &saved).await;
        let order = uri(ORDERS, &done["orders"][0]);
        let review = format!("{order}/review");
        let history = format!("{}/reviews", uri(SUPPLIERS, &x));
        for invalid in [
            json!({"score":6}),
            json!({"score":4,"comment":"好".repeat(501)}),
            json!({"score":3,"comment":"a\0b"}),
        ] {
            assert_api_error!(
                s.put(&review).authorization_bearer(&t).json(&invalid).await,
                400,
                40002
            );
        }
        let body = json!({"score":4,"comment":"好".repeat(500)});
        let first = s.put(&review).authorization_bearer(&t).json(&body).await;
        assert_eq!(first.status_code(), 201, "{}", first.text());
        assert_eq!(first.json::<Value>()["data"]["comment"], body["comment"]);
        let original = get(&s, &t, &history).await;
        for _ in 0..2 {
            s.put(&review)
                .authorization_bearer(&t)
                .json(&json!({"score":4,"comment":"补充说明"}))
                .await
                .assert_status_ok();
        }
        assert_eq!(get(&s, &t, &order).await["comment"], "补充说明");
        assert_eq!(
            get(&s, &t, &uri(PURCHASES, &saved)).await["orders"][0]["comment"],
            "补充说明"
        );
        s.put(&review)
            .authorization_bearer(&t)
            .json(&json!({"score":2}))
            .await
            .assert_status_ok();
        let edited = get(&s, &t, &history).await;
        assert_eq!(edited["total"], 1);
        assert_eq!(
            edited["items"][0]["created_at"],
            original["items"][0]["created_at"]
        );
        assert_eq!(edited["items"][0]["comment"], Value::Null);
        let stats = get(&s, &t, &format!("{}/rating", uri(SUPPLIERS, &x))).await;
        assert_eq!(stats["rating"], 2.0);
        assert_eq!(stats["two_star_count"], 1);
        assert_eq!(stats["four_star_count"], 0);
    })
    .await;
}
