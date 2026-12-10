use anda_erp_api::app::App;
use loco_rs::{testing::prelude::*, TestServer};
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{
    assert_api_error,
    goods::{
        brand, combination, create, id, ids, leaf, root, set_status, token, uri,
        wait_for_blocked_queries,
    },
};

const GOODS: &str = "/api/goods";
const CATEGORIES: &str = "/api/goods-categories";
const SKUS: &str = "/api/skus";

async fn archive(server: &TestServer, admin: &str, brand_name: &str) -> Value {
    let branch = root(server, admin).await;
    let node = leaf(server, admin, &branch, "消防水带").await;
    let brand = brand(server, admin, brand_name).await;
    create(server, admin, GOODS, &combination(&brand, &node)).await
}

fn sku_input(goods: &Value, name: &str, model: Option<&str>) -> Value {
    json!({
        "goods_id": id(goods),
        "expected_brand_id": goods["brand"]["id"],
        "expected_goods_category_id": goods["goods_category"]["id"],
        "name": name,
        "model": model,
    })
}

pub(super) async fn get(server: &TestServer, token: &str, path: &str) -> Value {
    let response = server.get(path).authorization_bearer(token).await;
    response.assert_status_ok();
    response.json::<Value>()["data"].take()
}

async fn stored(db: &impl ConnectionTrait, sku: &Value) -> Value {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT to_jsonb(skus) AS record FROM skus WHERE id = $1",
        [Uuid::parse_str(id(sku)).unwrap().into()],
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "record")
    .unwrap()
}

#[tokio::test]
#[serial]
async fn lists_all_undeleted_skus_on_one_goods_archive() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let reader = token(&server, &ctx, "sku-reader", "user").await;
        let goods = archive(&server, &admin, "安达").await;
        let path = format!("{}/skus", uri(GOODS, &goods));
        assert_api_error!(server.get(&path).await, 401, 40102);
        assert_eq!(get(&server, &reader, &path).await, json!([]));

        let other_brand = brand(&server, &admin, "港安").await;
        let other_goods = create(
            &server,
            &admin,
            GOODS,
            &combination(&other_brand, &goods["goods_category"]),
        )
        .await;
        let other_sku = create(
            &server,
            &admin,
            SKUS,
            &sku_input(&other_goods, "其他档案的规格", None),
        )
        .await;

        // 超过跨档案检索默认的 20 条，仍应返回整个数组。
        let mut created = Vec::new();
        for index in 1..=22 {
            let input = sku_input(&goods, &format!("DN65 × {index} 米"), None);
            created.push(create(&server, &admin, SKUS, &input).await);
        }
        set_status(&server, &admin, SKUS, &created[0], "disabled").await;
        server
            .delete(&uri(SKUS, &created[0]))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        set_status(&server, &admin, SKUS, &created[1], "disabled").await;

        let data = get(&server, &reader, &path).await;
        let expected: Vec<_> = created[1..].iter().rev().map(id).collect();
        assert_eq!(ids(&data), expected);
        assert_eq!(data[0]["goods"]["id"], id(&goods));
        assert_eq!(data[0]["available_for_new_reference"], true);
        assert_eq!(data[20]["status"], "disabled");
        assert_eq!(data[20]["available_for_new_reference"], false);

        set_status(&server, &admin, GOODS, &goods, "disabled").await;
        let data = get(&server, &reader, &path).await;
        assert_eq!(ids(&data), expected);
        assert!(data
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["available_for_new_reference"].as_bool() == Some(false)));

        set_status(&server, &admin, SKUS, &other_sku, "disabled").await;
        server
            .delete(&uri(SKUS, &other_sku))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        set_status(&server, &admin, GOODS, &other_goods, "disabled").await;
        let other_path = uri(GOODS, &other_goods);
        server
            .delete(&other_path)
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        assert_api_error!(
            server
                .get(&format!("{other_path}/skus"))
                .authorization_bearer(&reader)
                .await,
            404,
            40408
        );
        assert_api_error!(
            server
                .get("/api/goods/invalid/skus")
                .authorization_bearer(&reader)
                .await,
            400,
            40002
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn validates_names_and_models_and_enforces_archive_local_uniqueness() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let goods = archive(&server, &admin, "安达").await;
        let long = "口".repeat(51);
        for (name, model, field) in [
            ("　 ", None, "name"),
            (long.as_str(), Some(long.as_str()), "name"),
            ("DN65", Some(long.as_str()), "model"),
            ("DN\0", None, "name"),
        ] {
            let response = server
                .post(SKUS)
                .authorization_bearer(&admin)
                .json(&sku_input(&goods, name, model))
                .await;
            assert_api_error!(response, 400, 40002);
            assert!(response.json::<Value>()["message"]
                .as_str()
                .unwrap()
                .starts_with(field));
        }

        let first = create(
            &server,
            &admin,
            SKUS,
            &sku_input(&goods, "　DN65  ", Some(" SD65　")),
        )
        .await;
        assert_eq!(first["code"], "SKU000001");
        assert_eq!(Uuid::parse_str(id(&first)).unwrap().get_version_num(), 7);
        assert_eq!(first["name"], "DN65");
        assert_eq!(first["model"], "SD65");
        assert_eq!(first["status"], "enabled");
        assert!(first.get("unit").is_none());
        assert_eq!(first["stat_unit"], "具");
        assert_eq!(first["available_for_new_reference"], true);
        assert_eq!(first["goods"]["id"], id(&goods));
        assert_eq!(first["goods"]["brand_id"], goods["brand"]["id"]);
        assert_eq!(
            first["goods"]["goods_category_id"],
            goods["goods_category"]["id"]
        );
        assert_eq!(first["goods"]["name"], "安达 · 消防水带");

        set_status(&server, &admin, SKUS, &first, "disabled").await;
        let duplicate = server
            .post(SKUS)
            .authorization_bearer(&admin)
            .json(&sku_input(&goods, "dn65", None))
            .await;
        assert_api_error!(duplicate, 409, 40921);
        let second = create(
            &server,
            &admin,
            SKUS,
            &sku_input(&goods, "DN50", Some("SD65")),
        )
        .await;
        let other_brand = brand(&server, &admin, "淮海").await;
        let other = create(
            &server,
            &admin,
            GOODS,
            &combination(&other_brand, &goods["goods_category"]),
        )
        .await;
        create(&server, &admin, SKUS, &sku_input(&other, "dn65", None)).await;
        // 名称去重只折叠 ASCII 字母，保留其他文字和内部空格。
        for name in ["Ä 65", "ä 65", "DN 65", "DN  65"] {
            create(&server, &admin, SKUS, &sku_input(&goods, name, Some("　 "))).await;
        }

        let path = uri(SKUS, &second);
        let duplicate = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"name":"dn65", "model":"应回滚"}))
            .await;
        assert_api_error!(duplicate, 409, 40921);
        assert_eq!(get(&server, &admin, &path).await, second);
        for (payload, field) in [
            (json!({}), "请求体"),
            (json!({"name":null}), "name"),
            (json!({"name":"　"}), "name"),
            (json!({"model":long}), "model"),
            (json!({"goods_id":id(&other)}), "请求体"),
            (json!({"code":"SKU000999"}), "请求体"),
        ] {
            let response = server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&payload)
                .await;
            assert_api_error!(response, 400, 40002);
            assert!(response.json::<Value>()["message"]
                .as_str()
                .unwrap()
                .starts_with(field));
        }
        let path = uri(SKUS, &first);
        let changed = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"name": format!(" {}  ", "水".repeat(50))}))
            .await;
        changed.assert_status_ok();
        let data = changed.json::<Value>()["data"].take();
        assert_eq!(data["name"], "水".repeat(50));
        assert_eq!(data["model"], first["model"]);
        assert_eq!(data["code"], first["code"]);
        assert_eq!(data["status"], "disabled");
        for empty in [json!(null), json!("　 ")] {
            let fill = server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"model":"型号二"}))
                .await;
            fill.assert_status_ok();
            let cleared = server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"model":empty}))
                .await;
            cleared.assert_status_ok();
            let cleared = cleared.json::<Value>()["data"].take();
            assert!(cleared["model"].is_null());
            assert_eq!(cleared["name"], data["name"]);
        }

        let input = sku_input(&goods, "并发同名", None);
        let (one, two) = tokio::join!(
            server.post(SKUS).authorization_bearer(&admin).json(&input),
            server.post(SKUS).authorization_bearer(&admin).json(&input),
        );
        let (created, duplicate) = if one.status_code() == 201 {
            (one, two)
        } else {
            (two, one)
        };
        assert_eq!(created.status_code(), 201, "{}", created.text());
        assert_api_error!(duplicate, 409, 40921);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn searches_and_pages_with_current_goods_and_sku_states() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let reader = token(&server, &ctx, "sku-reader", "user").await;
        let goods = archive(&server, &admin, "ACME%_!").await;
        let other_brand = brand(&server, &admin, "ACMEx").await;
        let other = create(
            &server,
            &admin,
            GOODS,
            &combination(&other_brand, &goods["goods_category"]),
        )
        .await;
        let first = create(
            &server,
            &admin,
            SKUS,
            &sku_input(&goods, "DN50 × 20 米", Some("SD50-A")),
        )
        .await;
        let second = create(
            &server,
            &admin,
            SKUS,
            &sku_input(&goods, "DN65 × 25 米", None),
        )
        .await;
        let third = create(
            &server,
            &admin,
            SKUS,
            &sku_input(&other, "DN80 × 30 米", None),
        )
        .await;
        set_status(&server, &admin, SKUS, &second, "disabled").await;
        set_status(&server, &admin, GOODS, &other, "disabled").await;

        let page = get(
            &server,
            &reader,
            "/api/skus?goods_id=&status=%20&keyword=%20&available_for_new_reference=&page_size=2",
        )
        .await;
        assert_eq!(ids(&page["items"]), [id(&third), id(&second)]);
        assert_eq!(page["total"], 3);
        assert_eq!(page["has_next"], true);
        assert_eq!(page["items"][0]["status"], "enabled");
        assert_eq!(page["items"][0]["available_for_new_reference"], false);
        let page = get(&server, &reader, "/api/skus?page=2&page_size=2").await;
        assert_eq!(ids(&page["items"]), [id(&first)]);
        assert_eq!(page["has_prev"], true);
        assert_eq!(
            get(&server, &reader, "/api/skus?page=3&page_size=2").await["items"],
            json!([])
        );
        for (query, expected) in [
            ("status=disabled", vec![id(&second)]),
            (
                "status=enabled&available_for_new_reference=false",
                vec![id(&third)],
            ),
            (
                "available_for_new_reference=false",
                vec![id(&third), id(&second)],
            ),
            ("available_for_new_reference=true", vec![id(&first)]),
        ] {
            let page = get(&server, &reader, &format!("{SKUS}?{query}")).await;
            assert_eq!(ids(&page["items"]), expected);
        }
        let page = get(
            &server,
            &reader,
            &format!("{SKUS}?goods_id={}&status=enabled", id(&goods)),
        )
        .await;
        assert_eq!(ids(&page["items"]), [id(&first)]);
        for (keyword, expected) in [
            (" acme%_! · 消防水带 ", vec![id(&second), id(&first)]),
            ("25 米", vec![id(&second)]),
            (" sd50-a ", vec![id(&first)]),
            (third["code"].as_str().unwrap(), vec![id(&third)]),
        ] {
            let response = server
                .get(SKUS)
                .authorization_bearer(&reader)
                .add_query_param("keyword", keyword)
                .await;
            response.assert_status_ok();
            assert_eq!(ids(&response.json::<Value>()["data"]["items"]), expected);
        }

        let category_path = uri(CATEGORIES, &goods["goods_category"]);
        server
            .patch(&category_path)
            .authorization_bearer(&admin)
            .json(&json!({"name":"新消防水带", "stat_unit":"条"}))
            .await
            .assert_status_ok();
        let path = uri(SKUS, &first);
        let updated = get(&server, &reader, &path).await;
        assert_eq!(updated["goods"]["name"], "ACME%_! · 新消防水带");
        assert_eq!(updated["stat_unit"], "条");
        assert_eq!(updated["code"], first["code"]);

        set_status(&server, &admin, GOODS, &goods, "disabled").await;
        let page = get(
            &server,
            &reader,
            "/api/skus?available_for_new_reference=true",
        )
        .await;
        assert_eq!(page["total"], 0);
        set_status(&server, &admin, GOODS, &goods, "enabled").await;
        let page = get(
            &server,
            &reader,
            "/api/skus?available_for_new_reference=true",
        )
        .await;
        assert_eq!(ids(&page["items"]), [id(&first)]);
        set_status(&server, &admin, SKUS, &second, "enabled").await;
        assert_eq!(
            get(&server, &reader, &uri(SKUS, &second)).await["available_for_new_reference"],
            true
        );

        for (query, field) in [
            ("goods_id=bad", "goods_id"),
            ("status=other", "status"),
            (
                "available_for_new_reference=1",
                "available_for_new_reference",
            ),
            ("keyword=%00", "keyword"),
            ("page_size=101", "page_size"),
        ] {
            let response = server
                .get(&format!("{SKUS}?{query}"))
                .authorization_bearer(&reader)
                .await;
            assert_api_error!(response, 400, 40002);
            assert!(response.json::<Value>()["message"]
                .as_str()
                .unwrap()
                .starts_with(field));
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn preserves_identity_and_protects_the_archive_through_soft_deletion() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let goods = archive(&server, &admin, "安达").await;
        let goods_path = uri(GOODS, &goods);
        let old_input = sku_input(&goods, "DN65", Some("SD65"));
        let sku = create(&server, &admin, SKUS, &old_input).await;
        let path = uri(SKUS, &sku);
        let status_path = format!("{path}/status");
        let replacement_brand = brand(&server, &admin, "另一品牌").await;
        let reassign = json!({"brand_id":id(&replacement_brand), "remark":"不应保存"});
        assert_api_error!(
            server
                .patch(&goods_path)
                .authorization_bearer(&admin)
                .json(&reassign)
                .await,
            409,
            40919
        );
        assert!(get(&server, &admin, &goods_path).await["remark"].is_null());
        assert_api_error!(
            server.delete(&path).authorization_bearer(&admin).await,
            409,
            40922
        );

        set_status(&server, &admin, GOODS, &goods, "disabled").await;
        assert_api_error!(
            server
                .post(SKUS)
                .authorization_bearer(&admin)
                .json(&sku_input(&goods, "DN50", None))
                .await,
            409,
            40923
        );
        assert_api_error!(
            server
                .delete(&goods_path)
                .authorization_bearer(&admin)
                .await,
            409,
            40926
        );
        let response = server
            .put(&status_path)
            .authorization_bearer(&admin)
            .json(&json!({"status":"disabled"}))
            .await;
        response.assert_status_ok();
        assert_eq!(response.json::<Value>()["data"], Value::Null);
        let disabled = stored(&ctx.db, &sku).await;
        set_status(&server, &admin, SKUS, &sku, "disabled").await;
        assert_eq!(stored(&ctx.db, &sku).await, disabled);
        assert_api_error!(
            server
                .delete(&goods_path)
                .authorization_bearer(&admin)
                .await,
            409,
            40926
        );

        let deleted = server.delete(&path).authorization_bearer(&admin).await;
        deleted.assert_status_ok();
        assert_eq!(deleted.json::<Value>()["data"], Value::Null);
        for response in [
            server.get(&path).authorization_bearer(&admin).await,
            server.delete(&path).authorization_bearer(&admin).await,
            server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"name":"改名"}))
                .await,
            server
                .put(&status_path)
                .authorization_bearer(&admin)
                .json(&json!({"status":"enabled"}))
                .await,
        ] {
            assert_api_error!(response, 404, 40409);
        }
        assert_eq!(get(&server, &admin, SKUS).await["total"], 0);
        assert_api_error!(
            server
                .patch(&goods_path)
                .authorization_bearer(&admin)
                .json(&reassign)
                .await,
            409,
            40919
        );
        let remark = server
            .patch(&goods_path)
            .authorization_bearer(&admin)
            .json(&json!({"brand_id":goods["brand"]["id"],"remark":"允许维护备注"}))
            .await;
        remark.assert_status_ok();
        assert_eq!(remark.json::<Value>()["data"]["remark"], "允许维护备注");

        set_status(&server, &admin, GOODS, &goods, "enabled").await;
        let same_name = create(&server, &admin, SKUS, &old_input).await;
        assert_ne!(id(&same_name), id(&sku));
        assert_ne!(same_name["code"], sku["code"]);
        let old_row = stored(&ctx.db, &sku).await;
        assert_eq!(old_row["code"], sku["code"]);
        assert!(!old_row["deleted_at"].is_null());
        set_status(&server, &admin, SKUS, &same_name, "disabled").await;
        server
            .delete(&uri(SKUS, &same_name))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        set_status(&server, &admin, GOODS, &goods, "disabled").await;
        server
            .delete(&goods_path)
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        assert_api_error!(
            server
                .post(SKUS)
                .authorization_bearer(&admin)
                .json(&old_input)
                .await,
            404,
            40408
        );
        let rebuilt = create(
            &server,
            &admin,
            GOODS,
            &combination(&goods["brand"], &goods["goods_category"]),
        )
        .await;
        let new_sku = create(&server, &admin, SKUS, &sku_input(&rebuilt, "DN65", None)).await;
        assert_ne!(new_sku["code"], sku["code"]);
        assert_eq!(new_sku["goods"]["id"], id(&rebuilt));
        assert_eq!(stored(&ctx.db, &sku).await, old_row);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn requires_a_valid_session_and_an_admin_for_writes() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-super", "super_admin").await;
        let reader = token(&server, &ctx, "sku-reader", "user").await;
        let goods = archive(&server, &admin, "安达").await;
        let input = sku_input(&goods, "DN65", None);
        let sku = create(&server, &admin, SKUS, &input).await;
        let path = uri(SKUS, &sku);
        let status_path = format!("{path}/status");
        assert_api_error!(server.get(SKUS).await, 401, 40102);
        assert_api_error!(server.get(&path).await, 401, 40102);
        assert_eq!(get(&server, &reader, &path).await, sku);
        for response in [
            server
                .post(SKUS)
                .authorization_bearer(&reader)
                .json(&input)
                .await,
            server
                .patch(&path)
                .authorization_bearer(&reader)
                .json(&json!({"name":"其他名称"}))
                .await,
            server
                .put(&status_path)
                .authorization_bearer(&reader)
                .json(&json!({"status":"disabled"}))
                .await,
            server.delete(&path).authorization_bearer(&reader).await,
        ] {
            assert_api_error!(response, 403, 40301);
        }
        assert_api_error!(
            server
                .get("/api/skus/bad-id")
                .authorization_bearer(&admin)
                .await,
            400,
            40002
        );
        assert_api_error!(
            server
                .put(&status_path)
                .authorization_bearer(&admin)
                .json(&json!({"status":"other"}))
                .await,
            400,
            40002
        );
        assert_eq!(get(&server, &admin, &path).await, sku);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn first_sku_and_archive_reassignment_follow_the_goods_row_lock() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let branch = root(&server, &admin).await;
        let brand = brand(&server, &admin, "安达").await;
        for create_first in [true, false] {
            let old_node = leaf(&server, &admin, &branch, &format!("原节点-{create_first}")).await;
            let new_node = leaf(&server, &admin, &branch, &format!("新节点-{create_first}")).await;
            let goods = create(&server, &admin, GOODS, &combination(&brand, &old_node)).await;
            let path = uri(GOODS, &goods);
            let gate = ctx.db.begin().await.unwrap();
            gate.query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "SELECT id FROM goods WHERE id = $1 FOR UPDATE",
                [Uuid::parse_str(id(&goods)).unwrap().into()],
            ))
            .await
            .unwrap();
            let create_sku = server
                .post(SKUS)
                .authorization_bearer(&admin)
                .json(&sku_input(&goods, "DN65", None));
            let edit_goods = server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"goods_category_id":id(&new_node)}));
            let (first, second) = if create_first {
                (create_sku, edit_goods)
            } else {
                (edit_goods, create_sku)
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
            let page = get(&server, &admin, &format!("{SKUS}?goods_id={}", id(&goods))).await;
            let updated = get(&server, &admin, &path).await;
            if create_first {
                assert_eq!(first.status_code(), 201, "{}", first.text());
                assert_api_error!(second, 409, 40919);
                assert_eq!(page["total"], 1);
                assert_eq!(updated["goods_category"]["id"], id(&old_node));
            } else {
                first.assert_status_ok();
                assert_api_error!(second, 409, 40924);
                assert_eq!(page["total"], 0);
                assert_eq!(updated["goods_category"]["id"], id(&new_node));
                create(&server, &admin, SKUS, &sku_input(&updated, "DN65", None)).await;
            }
        }
    })
    .await;
}
