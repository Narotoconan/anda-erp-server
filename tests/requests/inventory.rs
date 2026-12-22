use std::time::SystemTime;

use anda_erp_api::app::App;
use loco_rs::{testing::prelude::*, TestServer};
use sea_orm::prelude::DateTimeUtc;
use serde_json::{json, Value};
use serial_test::serial;

use super::{
    assert_api_error,
    support::{
        brand, create, get, id, leaf, root, set_status, token, uri, CATEGORIES, GOODS, SKUS,
    },
};

const MOVEMENTS: &str = "/api/inventory/movements";
const GOODS_SEARCH: &str = "/api/goods/search";

/// 按东八区（UTC+8）当前自然月往前偏移 `months_ago` 个月，返回 `(year, month, "YYYY-MM")`。
/// 负数表示未来月份。
fn relative_utc8_month(months_ago: i32) -> (i32, u32, String) {
    let now_utc = DateTimeUtc::from(SystemTime::now());
    let cst_secs = now_utc.timestamp().saturating_add(8 * 3600);
    let cst = DateTimeUtc::from_timestamp(cst_secs, 0).unwrap();
    let formatted = cst.format("%Y-%m").to_string();
    let cur_year: i32 = formatted[..4].parse().unwrap();
    let cur_month: i32 = formatted[5..].parse().unwrap();
    let total = cur_year * 12 + (cur_month - 1) - months_ago;
    let year = total.div_euclid(12);
    let month = u32::try_from(total.rem_euclid(12) + 1).unwrap();
    (year, month, format!("{year:04}-{month:02}"))
}

fn today_utc8() -> String {
    let now_utc = DateTimeUtc::from(SystemTime::now());
    let cst_secs = now_utc.timestamp().saturating_add(8 * 3600);
    DateTimeUtc::from_timestamp(cst_secs, 0)
        .unwrap()
        .format("%Y-%m-%d")
        .to_string()
}

async fn post_movements(server: &TestServer, auth: &str, body: &Value) -> Value {
    let response = server
        .post(MOVEMENTS)
        .authorization_bearer(auth)
        .json(body)
        .await;
    assert_eq!(response.status_code(), 201, "{}", response.text());
    response.json::<Value>()["data"].take()
}

fn sku_payload(goods: &Value, name: &str, model: Option<&str>, baseline: Option<i64>) -> Value {
    let mut payload = json!({
        "goods_id": id(goods),
        "expected_brand_id": goods["brand"]["id"],
        "expected_goods_category_id": goods["goods_category"]["id"],
        "name": name,
        "model": model,
    });
    if let Some(baseline) = baseline {
        payload["stock_baseline"] = json!(baseline);
    }
    payload
}

#[tokio::test]
#[serial]
async fn inherits_production_month_tracking_and_evaluates_stock_baseline_statuses() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "inv-cfg-admin", "admin").await;
        let user = token(&server, &ctx, "inv-cfg-user", "user").await;

        // I01: 分类节点不允许开启 default_track_production_month
        assert_api_error!(
            server
                .post(CATEGORIES)
                .authorization_bearer(&admin)
                .json(&json!({
                    "name": "非法分类",
                    "node_type": "category",
                    "parent_id": null,
                    "default_track_production_month": true
                }))
                .await,
            400,
            40002
        );

        let branch = root(&server, &admin, "消防主材").await;
        assert_eq!(branch["default_track_production_month"], false);

        // 分类节点 PATCH 开启也拒绝
        assert_api_error!(
            server
                .patch(&uri(CATEGORIES, &branch))
                .authorization_bearer(&admin)
                .json(&json!({"default_track_production_month": true}))
                .await,
            400,
            40002
        );

        let tracked_node = create(
            &server,
            &admin,
            CATEGORIES,
            &json!({
                "name": "干粉灭火器",
                "node_type": "goods",
                "parent_id": id(&branch),
                "stat_unit": "具",
                "default_track_production_month": true
            }),
        )
        .await;
        assert_eq!(tracked_node["default_track_production_month"], true);

        let b1 = brand(&server, &admin, "金盾").await;
        let b2 = brand(&server, &admin, "洪湖").await;

        // 建档省略开关 -> 继承节点默认值 true
        let inherited = create(
            &server,
            &admin,
            GOODS,
            &json!({"brand_id": id(&b1), "goods_category_id": id(&tracked_node)}),
        )
        .await;
        assert_eq!(inherited["track_production_month"], true);

        // 建档显式传 false -> 覆盖节点默认值
        let overridden = create(
            &server,
            &admin,
            GOODS,
            &json!({
                "brand_id": id(&b2),
                "goods_category_id": id(&tracked_node),
                "track_production_month": false
            }),
        )
        .await;
        assert_eq!(overridden["track_production_month"], false);

        // I02: SKU 基准库存默认 100，支持自定义与编辑，拒绝非正整数
        assert_api_error!(
            server
                .post(SKUS)
                .authorization_bearer(&admin)
                .json(&sku_payload(&overridden, "无效基准", None, Some(0)))
                .await,
            400,
            40002
        );
        let default_sku = create(
            &server,
            &admin,
            SKUS,
            &sku_payload(&overridden, "4kg", Some("MFZ4"), None),
        )
        .await;
        assert_eq!(default_sku["stock_baseline"], 100);
        assert_eq!(default_sku["total_stock"], 0);
        assert_eq!(default_sku["stock_status"], "out_of_stock");

        // 19 -> shortage (<20%), 20 -> low (20%~40%), 40 -> low, 41 -> sufficient (>40%)
        let code = default_sku["code"].as_str().unwrap().to_owned();
        let date = today_utc8();
        post_movements(
            &server,
            &user,
            &json!({
                "movement_type": "opening",
                "business_date": date,
                "lines": [{"sku_code": code, "quantity": 19}]
            }),
        )
        .await;
        let s19 = get(&server, &user, &uri(SKUS, &default_sku)).await;
        assert_eq!(s19["total_stock"], 19);
        assert_eq!(s19["stock_status"], "shortage");

        post_movements(
            &server,
            &user,
            &json!({
                "movement_type": "adjustment_gain",
                "business_date": date,
                "lines": [{"sku_code": code, "quantity": 1}]
            }),
        )
        .await;
        let s20 = get(&server, &user, &uri(SKUS, &default_sku)).await;
        assert_eq!(s20["total_stock"], 20);
        assert_eq!(s20["stock_status"], "low");

        post_movements(
            &server,
            &user,
            &json!({
                "movement_type": "adjustment_gain",
                "business_date": date,
                "lines": [{"sku_code": code, "quantity": 20}]
            }),
        )
        .await;
        let s40 = get(&server, &user, &uri(SKUS, &default_sku)).await;
        assert_eq!(s40["total_stock"], 40);
        assert_eq!(s40["stock_status"], "low");

        post_movements(
            &server,
            &user,
            &json!({
                "movement_type": "adjustment_gain",
                "business_date": date,
                "lines": [{"sku_code": code, "quantity": 1}]
            }),
        )
        .await;
        let s41 = get(&server, &user, &uri(SKUS, &default_sku)).await;
        assert_eq!(s41["total_stock"], 41);
        assert_eq!(s41["stock_status"], "sufficient");

        // 将基准库存调大为 1000 后，41 (< 200) 实时变为 shortage
        let patched = server
            .patch(&uri(SKUS, &default_sku))
            .authorization_bearer(&admin)
            .json(&json!({"stock_baseline": 1000}))
            .await;
        patched.assert_status_ok();
        let data = patched.json::<Value>()["data"].take();
        assert_eq!(data["stock_baseline"], 1000);
        assert_eq!(data["stock_status"], "shortage");
    })
    .await;
}

#[tokio::test]
#[serial]
async fn supports_goods_list_detail_age_buckets_dropdown_and_protections() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "inv-flow-admin", "admin").await;
        let user = token(&server, &ctx, "inv-flow-user", "user").await;

        let branch = root(&server, &admin, "消防器材").await;
        let tracked_node = create(
            &server,
            &admin,
            CATEGORIES,
            &json!({
                "name": "水基灭火器",
                "node_type": "goods",
                "parent_id": id(&branch),
                "stat_unit": "具",
                "default_track_production_month": true
            }),
        )
        .await;
        let plain_node = leaf(&server, &admin, &branch, "灭火器箱").await;
        let b = brand(&server, &admin, "安达").await;

        let tracked_goods = create(
            &server,
            &admin,
            GOODS,
            &json!({"brand_id": id(&b), "goods_category_id": id(&tracked_node)}),
        )
        .await;
        let plain_goods = create(
            &server,
            &admin,
            GOODS,
            &json!({"brand_id": id(&b), "goods_category_id": id(&plain_node)}),
        )
        .await;

        let sku_a = create(
            &server,
            &admin,
            SKUS,
            &sku_payload(&tracked_goods, "3L", Some("MSWZ3"), Some(100)),
        )
        .await;
        let sku_b = create(
            &server,
            &admin,
            SKUS,
            &sku_payload(&tracked_goods, "6L", Some("MSWZ6"), Some(100)),
        )
        .await;
        let plain_sku = create(
            &server,
            &admin,
            SKUS,
            &sku_payload(&plain_goods, "双具箱", None, Some(100)),
        )
        .await;

        let code_a = sku_a["code"].as_str().unwrap().to_owned();
        let code_plain = plain_sku["code"].as_str().unwrap().to_owned();

        let (y0, _, m0) = relative_utc8_month(0);
        let (_, _, m2) = relative_utc8_month(2);
        let (_, _, m3) = relative_utc8_month(3);
        let (_, _, m12) = relative_utc8_month(12);
        let (y13, _, m13) = relative_utc8_month(13);
        let (_, _, future_m) = relative_utc8_month(-1);
        let date = today_utc8();

        // I03: 开关一致性与未来年月校验
        assert_api_error!(
            server
                .post(MOVEMENTS)
                .authorization_bearer(&user)
                .json(&json!({
                    "movement_type": "opening",
                    "business_date": date,
                    "lines": [{"sku_code": code_a, "quantity": 10}]
                }))
                .await,
            400,
            40002
        );
        assert_api_error!(
            server
                .post(MOVEMENTS)
                .authorization_bearer(&user)
                .json(&json!({
                    "movement_type": "opening",
                    "business_date": date,
                    "lines": [{"sku_code": code_a, "production_month": future_m, "quantity": 10}]
                }))
                .await,
            400,
            40002
        );
        assert_api_error!(
            server
                .post(MOVEMENTS)
                .authorization_bearer(&user)
                .json(&json!({
                    "movement_type": "opening",
                    "business_date": date,
                    "lines": [{"sku_code": code_plain, "production_month": m0, "quantity": 10}]
                }))
                .await,
            400,
            40002
        );

        // 批量期初建账：sku_a 覆盖 m0(10)、m2(20)、m3(5)、m12(8)、m13(7)，总计 50；plain_sku 15
        let created = post_movements(
            &server,
            &user,
            &json!({
                "movement_type": "opening",
                "business_date": date,
                "note": "上线期初",
                "lines": [
                    {"sku_code": code_a, "production_month": m0, "quantity": 10},
                    {"sku_code": code_a, "production_month": m2, "quantity": 20},
                    {"sku_code": code_a, "production_month": m3, "quantity": 5},
                    {"sku_code": code_a, "production_month": m12, "quantity": 8},
                    {"sku_code": code_a, "production_month": m13, "quantity": 7},
                    {"sku_code": code_plain, "quantity": 15}
                ]
            }),
        )
        .await;
        assert_eq!(created["items"].as_array().unwrap().len(), 6);
        assert!(created["items"][0]["code"]
            .as_str()
            .unwrap()
            .starts_with("IM"));

        // I04: 余额不足整批回滚（第一行合法，第二行超扣）
        assert_api_error!(
            server
                .post(MOVEMENTS)
                .authorization_bearer(&user)
                .json(&json!({
                    "movement_type": "adjustment_loss",
                    "business_date": date,
                    "lines": [
                        {"sku_code": code_a, "production_month": m0, "quantity": 5},
                        {"sku_code": code_a, "production_month": m13, "quantity": 99}
                    ]
                }))
                .await,
            409,
            40933
        );
        // 核对第一行未扣减
        let sku_a_inv = get(&server, &user, &format!("/api/inventory/skus/{code_a}")).await;
        assert_eq!(sku_a_inv["total_stock"], 50);

        // I05: 货物列表（场景 1）含总库存、各 SKU 状态与 stock_status 筛选
        let sufficient_page = server
            .post(GOODS_SEARCH)
            .authorization_bearer(&user)
            .json(&json!({"stock_status": "sufficient"}))
            .await;
        sufficient_page.assert_status_ok();
        let sufficient_items = sufficient_page.json::<Value>()["data"]["items"].take();
        assert_eq!(sufficient_items.as_array().unwrap().len(), 1);
        assert_eq!(sufficient_items[0]["id"], id(&tracked_goods));
        assert_eq!(sufficient_items[0]["total_stock"], 50);
        assert_eq!(sufficient_items[0]["skus"].as_array().unwrap().len(), 2);

        let shortage_page = server
            .post(GOODS_SEARCH)
            .authorization_bearer(&user)
            .json(&json!({"stock_status": "shortage"}))
            .await;
        shortage_page.assert_status_ok();
        let shortage_items = shortage_page.json::<Value>()["data"]["items"].take();
        assert_eq!(shortage_items.as_array().unwrap().len(), 1);
        assert_eq!(shortage_items[0]["id"], id(&plain_goods));
        assert_eq!(shortage_items[0]["total_stock"], 15);
        assert_eq!(shortage_items[0]["skus"][0]["stock_status"], "shortage");

        // I06: 货物详情库存面板（场景 2）校验近三月（m0+m2=30）、超一年（m13=7）及按年份筛选
        let inv_all = get(
            &server,
            &user,
            &format!("/api/goods/{}/inventory", id(&tracked_goods)),
        )
        .await;
        assert_eq!(inv_all["total_stock"], 50);
        assert_eq!(inv_all["track_production_month"], true);
        let sku_a_panel = inv_all["skus"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["code"] == code_a)
            .unwrap();
        assert_eq!(sku_a_panel["total_stock"], 50);
        assert_eq!(sku_a_panel["stock_status"], "sufficient");
        assert_eq!(sku_a_panel["recent_3m_stock"], 30);
        assert_eq!(sku_a_panel["over_1y_stock"], 7);
        assert!(sku_a_panel["available_years"]
            .as_array()
            .unwrap()
            .contains(&json!(y13)));

        // 按 y13 筛选只切 years 明细，不改顶部全量汇总
        let inv_y13 = get(
            &server,
            &user,
            &format!("/api/goods/{}/inventory?year={y13}", id(&tracked_goods)),
        )
        .await;
        let sku_a_y13 = inv_y13["skus"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["code"] == code_a)
            .unwrap();
        assert_eq!(sku_a_y13["total_stock"], 50);
        assert_eq!(sku_a_y13["recent_3m_stock"], 30);
        assert_eq!(sku_a_y13["over_1y_stock"], 7);
        assert_eq!(sku_a_y13["years"].as_array().unwrap().len(), 1);
        assert_eq!(sku_a_y13["years"][0]["year"], y13);
        assert!(y0 >= y13);

        // I07: 未启用生产年月的货物返回 null 与空数组
        let plain_inv = get(
            &server,
            &user,
            &format!("/api/goods/{}/inventory", id(&plain_goods)),
        )
        .await;
        assert_eq!(plain_inv["track_production_month"], false);
        assert_eq!(plain_inv["total_stock"], 15);
        assert_eq!(plain_inv["skus"][0]["recent_3m_stock"], Value::Null);
        assert_eq!(plain_inv["skus"][0]["over_1y_stock"], Value::Null);
        assert_eq!(plain_inv["skus"][0]["years"], json!([]));
        let plain_sku_inv = get(&server, &user, &format!("/api/inventory/skus/{code_plain}")).await;
        assert_eq!(plain_sku_inv["total_stock"], 15);
        assert_eq!(plain_sku_inv["months"], json!([]));

        // I08: 单 SKU 出货下拉按生产年月升序，扣至 0 后消失
        let months_before: Vec<&str> = sku_a_inv["months"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["production_month"].as_str().unwrap())
            .collect();
        assert_eq!(
            months_before,
            vec![
                m13.as_str(),
                m12.as_str(),
                m3.as_str(),
                m2.as_str(),
                m0.as_str()
            ]
        );

        post_movements(
            &server,
            &user,
            &json!({
                "movement_type": "adjustment_loss",
                "business_date": date,
                "lines": [{"sku_code": code_a, "production_month": m13, "quantity": 7}]
            }),
        )
        .await;
        let sku_a_after = get(&server, &user, &format!("/api/inventory/skus/{code_a}")).await;
        assert_eq!(sku_a_after["total_stock"], 43);
        let months_after: Vec<&str> = sku_a_after["months"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["production_month"].as_str().unwrap())
            .collect();
        assert_eq!(
            months_after,
            vec![m12.as_str(), m3.as_str(), m2.as_str(), m0.as_str()]
        );

        // I09 & I10: 有库存时拒绝切换 track_production_month 和删除停用 SKU；清零后均允许
        assert_api_error!(
            server
                .patch(&uri(GOODS, &plain_goods))
                .authorization_bearer(&admin)
                .json(&json!({"track_production_month": true}))
                .await,
            409,
            40907
        );
        set_status(&server, &admin, SKUS, &plain_sku, "disabled").await;
        assert_api_error!(
            server
                .delete(&uri(SKUS, &plain_sku))
                .authorization_bearer(&admin)
                .await,
            409,
            40904
        );

        // 清零 plain_sku 后，允许切换开关且允许软删除
        post_movements(
            &server,
            &user,
            &json!({
                "movement_type": "adjustment_loss",
                "business_date": date,
                "lines": [{"sku_code": code_plain, "quantity": 15}]
            }),
        )
        .await;
        let toggled = server
            .patch(&uri(GOODS, &plain_goods))
            .authorization_bearer(&admin)
            .json(&json!({"track_production_month": true}))
            .await;
        toggled.assert_status_ok();
        assert_eq!(
            toggled.json::<Value>()["data"]["track_production_month"],
            true
        );
        server
            .delete(&uri(SKUS, &plain_sku))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();

        // sku_b 无库存，可直接停用并软删除
        set_status(&server, &admin, SKUS, &sku_b, "disabled").await;
        server
            .delete(&uri(SKUS, &sku_b))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();

        // I12: 修改 SKU 名称和类目单位后，核对历史流水快照与当前统计单位
        server
            .patch(&uri(SKUS, &sku_a))
            .authorization_bearer(&admin)
            .json(&json!({"name": "3L 新名称"}))
            .await
            .assert_status_ok();
        server
            .patch(&uri(CATEGORIES, &tracked_node))
            .authorization_bearer(&admin)
            .json(&json!({"stat_unit": "瓶"}))
            .await
            .assert_status_ok();

        let movements_page = get(
            &server,
            &user,
            &format!("{MOVEMENTS}?sku_code={code_a}&production_month={m13}&page=1&page_size=10"),
        )
        .await;
        assert_eq!(movements_page["total"], 2);
        let first_item = &movements_page["items"][0];
        assert_eq!(first_item["movement_type"], "adjustment_loss");
        assert_eq!(first_item["delta_quantity"], -7);
        assert_eq!(first_item["balance_before"], 7);
        assert_eq!(first_item["balance_after"], 0);
        assert_eq!(first_item["sku_name"], "3L");
        assert_eq!(first_item["unit_snapshot"], "具");
        assert_eq!(first_item["stat_unit"], "瓶");
    })
    .await;
}

#[tokio::test]
#[serial]
async fn separates_public_retail_price_from_detail_only_sale_price() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "price-admin", "admin").await;
        let user = token(&server, &ctx, "price-user", "user").await;
        let branch = root(&server, &admin, "安防器材").await;
        let node = leaf(&server, &admin, &branch, "应急灯").await;
        let b = brand(&server, &admin, "敏华").await;
        let goods = create(
            &server,
            &admin,
            GOODS,
            &json!({"brand_id": id(&b), "goods_category_id": id(&node)}),
        )
        .await;

        // 校验非法价格：0、负数、超过三位小数均被拒绝
        for invalid_price in ["0", "-10", "12.3456"] {
            let mut bad = sku_payload(&goods, "非法价", None, None);
            bad["retail_price"] = json!(invalid_price);
            assert_api_error!(
                server
                    .post(SKUS)
                    .authorization_bearer(&admin)
                    .json(&bad)
                    .await,
                400,
                40002
            );
        }

        // 创建时同时填零售价与内部销售底价（允许仅填其一，或任意正数）
        let mut payload = sku_payload(&goods, "双头应急灯", Some("MH-200"), None);
        payload["retail_price"] = json!("45.5");
        payload["sale_price"] = json!("32.125");
        let sku = create(&server, &admin, SKUS, &payload).await;
        assert_eq!(sku["retail_price"], "45.500");
        assert_eq!(sku["sale_price"], "32.125");
        let code = sku["code"].as_str().unwrap();

        // 1. 公开列表（货物列表 + 跨档案 SKU 列表）：返回 retail_price，不返回 sale_price
        let goods_search = server
            .post(GOODS_SEARCH)
            .authorization_bearer(&user)
            .json(&json!({}))
            .await;
        goods_search.assert_status_ok();
        let listed_sku = &goods_search.json::<Value>()["data"]["items"][0]["skus"][0];
        assert_eq!(listed_sku["retail_price"], "45.500");
        assert!(listed_sku.get("sale_price").is_none());

        let skus_page = get(&server, &user, SKUS).await;
        assert_eq!(skus_page["items"][0]["retail_price"], "45.500");
        assert!(skus_page["items"][0].get("sale_price").is_none());

        // 2. 详情与内部接口：同时返回 retail_price 与 sale_price
        let goods_skus = get(&server, &user, &format!("/api/goods/{}/skus", id(&goods))).await;
        assert_eq!(goods_skus[0]["retail_price"], "45.500");
        assert_eq!(goods_skus[0]["sale_price"], "32.125");

        let goods_inv = get(
            &server,
            &user,
            &format!("/api/goods/{}/inventory", id(&goods)),
        )
        .await;
        assert_eq!(goods_inv["skus"][0]["retail_price"], "45.500");
        assert_eq!(goods_inv["skus"][0]["sale_price"], "32.125");

        let sku_detail = get(&server, &user, &uri(SKUS, &sku)).await;
        assert_eq!(sku_detail["retail_price"], "45.500");
        assert_eq!(sku_detail["sale_price"], "32.125");

        let sku_inv = get(&server, &user, &format!("/api/inventory/skus/{code}")).await;
        assert_eq!(sku_inv["retail_price"], "45.500");
        assert_eq!(sku_inv["sale_price"], "32.125");

        // 3. 局部编辑：仅清空 sale_price 保留 retail_price；再更新两者
        let cleared = server
            .patch(&uri(SKUS, &sku))
            .authorization_bearer(&admin)
            .json(&json!({"sale_price": null}))
            .await;
        cleared.assert_status_ok();
        let cleared_data = cleared.json::<Value>()["data"].take();
        assert_eq!(cleared_data["retail_price"], "45.500");
        assert_eq!(cleared_data["sale_price"], Value::Null);

        let updated = server
            .patch(&uri(SKUS, &sku))
            .authorization_bearer(&admin)
            .json(&json!({"retail_price": " ", "sale_price": "38"}))
            .await;
        updated.assert_status_ok();
        let updated_data = updated.json::<Value>()["data"].take();
        assert_eq!(updated_data["retail_price"], Value::Null);
        assert_eq!(updated_data["sale_price"], "38.000");
    })
    .await;
}
