use anda_erp_api::app::App;
use loco_rs::{testing::prelude::*, TestServer};
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{
    assert_api_error,
    goods::{
        brand, combination, create, id, leaf, root, set_status, token, uri,
        wait_for_blocked_queries,
    },
    skus::get,
};

const CATEGORIES: &str = "/api/goods-categories";
const GOODS: &str = "/api/goods";
const SKUS: &str = "/api/skus";

async fn set_defaults(server: &TestServer, admin: &str, node: &Value, defaults: Value) -> Value {
    let response = server
        .patch(&uri(CATEGORIES, node))
        .authorization_bearer(admin)
        .json(&json!({"default_skus": defaults}))
        .await;
    response.assert_status_ok();
    response.json::<Value>()["data"]["default_skus"].take()
}

async fn goods_skus(server: &TestServer, token: &str, goods: &Value) -> Value {
    get(server, token, &format!("{}/skus", uri(GOODS, goods))).await
}

#[tokio::test]
#[serial]
async fn copies_defaults_only_on_creation_and_keeps_each_archives_skus_independent() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let branch = root(&server, &admin).await;
        let node = leaf(&server, &admin, &branch, "手提式干粉灭火器").await;
        let old_brand = brand(&server, &admin, "原档案品牌").await;
        let old = create(&server, &admin, GOODS, &combination(&old_brand, &node)).await;

        let original_defaults = set_defaults(
            &server,
            &admin,
            &node,
            json!([
                {"name":"　4kg ", "model":" MFZ4　"}, {"name":"2kg"}
            ]),
        )
        .await;
        assert_eq!(
            original_defaults,
            json!([{"name":"4kg","model":"MFZ4"},{"name":"2kg","model":null}])
        );
        assert_eq!(goods_skus(&server, &admin, &old).await, json!([]));

        let jindun = brand(&server, &admin, "金盾").await;
        let honghu = brand(&server, &admin, "洪湖").await;
        let first = create(&server, &admin, GOODS, &combination(&jindun, &node)).await;
        let second = create(&server, &admin, GOODS, &combination(&honghu, &node)).await;
        let first_skus = goods_skus(&server, &admin, &first).await;
        let second_skus = goods_skus(&server, &admin, &second).await;
        assert_eq!(first_skus.as_array().unwrap().len(), 2);
        assert_eq!(second_skus.as_array().unwrap().len(), 2);
        assert_eq!(first_skus[0]["name"], "2kg");
        assert_eq!(first_skus[1]["name"], "4kg");
        assert_eq!(first_skus[1]["model"], "MFZ4");
        assert_eq!(first_skus[0]["model"], Value::Null);
        for (a, b) in first_skus
            .as_array()
            .unwrap()
            .iter()
            .zip(second_skus.as_array().unwrap())
        {
            assert_eq!(a["goods"]["id"], id(&first));
            assert_eq!(b["goods"]["id"], id(&second));
            assert_eq!(a["name"], b["name"]);
            assert_eq!(a["model"], b["model"]);
            assert_eq!(a["status"], "enabled");
            assert_eq!(b["status"], "enabled");
            assert_eq!(a["stat_unit"], "具");
            assert_ne!(a["code"], b["code"]);
            assert_ne!(id(a), id(b));
        }
        let brand_change = json!({"brand_id":id(&old_brand)});
        assert_api_error!(
            server
                .patch(&uri(GOODS, &first))
                .authorization_bearer(&admin)
                .json(&brand_change)
                .await,
            409,
            40919
        );

        server
            .patch(&uri(SKUS, &first_skus[1]))
            .authorization_bearer(&admin)
            .json(&json!({"name":"4kg 定制","model":"JD4"}))
            .await
            .assert_status_ok();
        set_status(&server, &admin, SKUS, &first_skus[0], "disabled").await;
        server
            .delete(&uri(SKUS, &first_skus[0]))
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        let first_edited = goods_skus(&server, &admin, &first).await;
        assert_eq!(first_edited.as_array().unwrap().len(), 1);
        assert_eq!(first_edited[0]["name"], "4kg 定制");
        assert_eq!(first_edited[0]["code"], first_skus[1]["code"]);
        assert_eq!(goods_skus(&server, &admin, &second).await, second_skus);
        assert_eq!(
            get(&server, &admin, &uri(CATEGORIES, &node)).await["default_skus"],
            original_defaults
        );

        let changed = set_defaults(
            &server,
            &admin,
            &node,
            json!([{"name":"5kg","model":"MFZ5"}]),
        )
        .await;
        assert_eq!(changed, json!([{"name":"5kg","model":"MFZ5"}]));
        let new_brand = brand(&server, &admin, "淮海").await;
        let next = create(&server, &admin, GOODS, &combination(&new_brand, &node)).await;
        let next_skus = goods_skus(&server, &admin, &next).await;
        assert_eq!(next_skus.as_array().unwrap().len(), 1);
        assert_eq!(next_skus[0]["name"], "5kg");
        assert_eq!(next_skus[0]["model"], "MFZ5");

        let previous_node = leaf(&server, &admin, &branch, "原节点").await;
        let moved_brand = brand(&server, &admin, "更正归属的品牌").await;
        let moved = create(
            &server,
            &admin,
            GOODS,
            &combination(&moved_brand, &previous_node),
        )
        .await;
        server
            .patch(&uri(GOODS, &moved))
            .authorization_bearer(&admin)
            .json(&json!({"goods_category_id":id(&node)}))
            .await
            .assert_status_ok();
        assert_eq!(goods_skus(&server, &admin, &moved).await, json!([]));

        assert_eq!(
            set_defaults(&server, &admin, &node, json!([])).await,
            json!([])
        );
        let last_brand = brand(&server, &admin, "清空后建档的品牌").await;
        let last = create(&server, &admin, GOODS, &combination(&last_brand, &node)).await;
        assert_eq!(goods_skus(&server, &admin, &last).await, json!([]));
        assert_eq!(goods_skus(&server, &admin, &old).await, json!([]));
        assert_eq!(goods_skus(&server, &admin, &first).await, first_edited);
        assert_eq!(goods_skus(&server, &admin, &second).await, second_skus);
        assert_eq!(goods_skus(&server, &admin, &next).await, next_skus);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn validates_default_specs_and_uses_category_permissions() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let reader = token(&server, &ctx, "sku-reader", "user").await;
        let branch = root(&server, &admin).await;
        let branch_with_default = json!({
            "name":"其他目录", "node_type":"category", "parent_id":null,
            "default_skus":[{"name":"4kg"}],
        });
        let bad = server
            .post(CATEGORIES)
            .authorization_bearer(&admin)
            .json(&branch_with_default)
            .await;
        assert_api_error!(bad, 400, 40002);
        assert!(bad.json::<Value>()["message"]
            .as_str()
            .unwrap()
            .starts_with("default_skus "));

        let node = create(
            &server,
            &admin,
            CATEGORIES,
            &json!({
                "name":"消防水带", "node_type":"goods", "parent_id":id(&branch), "stat_unit":"条",
                "default_skus":[{"name":"　DN65 ","model":"　 "},{"name":"DN50", "model":null}],
            }),
        )
        .await;
        let path = uri(CATEGORIES, &node);
        let defaults = json!([{"name":"DN65","model":null},{"name":"DN50","model":null}]);
        assert_eq!(node["default_skus"], defaults);
        assert_eq!(get(&server, &reader, &path).await["default_skus"], defaults);
        assert_api_error!(
            server
                .patch(&path)
                .authorization_bearer(&reader)
                .json(&json!({"default_skus":[]}))
                .await,
            403,
            40301
        );

        for (list, field) in [
            (Value::Null, "default_skus"),
            (json!([null]), "default_skus[]"),
            (json!([{"model":"M1"}]), "default_skus[].name"),
            (json!([{"name":"　 "}]), "default_skus[].name"),
            (json!([{"name":"径".repeat(51)}]), "default_skus[].name"),
            (
                json!([{"name":"DN65","model":"M".repeat(51)}]),
                "default_skus[].model",
            ),
            (json!([{"name":"DN65\0"}]), "default_skus[].name"),
            (
                json!([{"name":"DN65"},{"name":" dn65 "}]),
                "default_skus[].name",
            ),
        ] {
            let response = server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"default_skus":list,"stat_unit":"箱"}))
                .await;
            assert_api_error!(response, 400, 40002);
            let body = response.json::<Value>();
            assert!(
                body["message"]
                    .as_str()
                    .unwrap()
                    .starts_with(&format!("{field} ")),
                "{body}"
            );
        }
        let detail = get(&server, &reader, &path).await;
        assert_eq!(detail["default_skus"], defaults);
        assert_eq!(detail["stat_unit"], "条");
        let update = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"stat_unit":"卷"}))
            .await;
        update.assert_status_ok();
        assert_eq!(update.json::<Value>()["data"]["default_skus"], defaults);

        let branch_path = uri(CATEGORIES, &branch);
        assert_api_error!(
            server
                .patch(&branch_path)
                .authorization_bearer(&admin)
                .json(&json!({"default_skus":[{"name":"4kg"}]}))
                .await,
            400,
            40002
        );
        assert_eq!(
            get(&server, &reader, &branch_path).await["default_skus"],
            json!([])
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn default_edit_and_archive_creation_observe_the_category_row_lock_in_both_orders() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let branch = root(&server, &admin).await;
        let brand = brand(&server, &admin, "安达").await;
        for create_first in [true, false] {
            let node = leaf(&server, &admin, &branch, &format!("灭火器-{create_first}")).await;
            set_defaults(&server, &admin, &node, json!([{"name":"原规格"}])).await;
            let new_defaults = json!([{"name":"新规格","model":null}]);
            let input = combination(&brand, &node);
            let gate = ctx.db.begin().await.unwrap();
            let create_goods = server.post(GOODS).authorization_bearer(&admin).json(&input);
            let created = if create_first {
                gate.execute_unprepared("LOCK TABLE goods IN ACCESS EXCLUSIVE MODE")
                    .await
                    .unwrap();
                let (created, replaced, ()) = tokio::join!(
                    create_goods,
                    async {
                        wait_for_blocked_queries(&ctx.db, r#"INSERT INTO "goods""#, "", 1).await;
                        set_defaults(&server, &admin, &node, new_defaults.clone()).await
                    },
                    async {
                        wait_for_blocked_queries(&ctx.db, r#"UPDATE "goods_categories""#, "", 1)
                            .await;
                        gate.commit().await.unwrap();
                    },
                );
                assert_eq!(replaced, new_defaults);
                created
            } else {
                gate.execute_raw(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    "UPDATE goods_categories SET default_skus = $2 WHERE id = $1",
                    [
                        Uuid::parse_str(id(&node)).unwrap().into(),
                        new_defaults.clone().into(),
                    ],
                ))
                .await
                .unwrap();
                let (created, ()) = tokio::join!(create_goods, async {
                    wait_for_blocked_queries(&ctx.db, r#"FROM "goods_categories""#, "FOR SHARE", 1)
                        .await;
                    gate.commit().await.unwrap();
                },);
                created
            };
            assert_eq!(created.status_code(), 201, "{}", created.text());
            let goods = created.json::<Value>()["data"].take();
            let records = goods_skus(&server, &admin, &goods).await;
            assert_eq!(records.as_array().unwrap().len(), 1);
            assert_eq!(
                records[0]["name"],
                if create_first {
                    "原规格"
                } else {
                    "新规格"
                }
            );
            assert_eq!(
                get(&server, &admin, &uri(CATEGORIES, &node)).await["default_skus"],
                new_defaults
            );
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn rolls_back_the_archive_and_all_copies_when_a_default_insert_fails() {
    request::<App, _, _>(|server, ctx| async move {
        let admin = token(&server, &ctx, "sku-admin", "admin").await;
        let branch = root(&server, &admin).await;
        let node = leaf(&server, &admin, &branch, "干粉灭火器").await;
        set_defaults(
            &server,
            &admin,
            &node,
            json!([{"name":"4kg"},{"name":"8kg"}]),
        )
        .await;
        let brand = brand(&server, &admin, "安达").await;
        let input = combination(&brand, &node);
        ctx.db
            .execute_unprepared(
                "ALTER TABLE skus ADD CONSTRAINT reject_test_default CHECK (name <> '8kg')",
            )
            .await
            .unwrap();

        let failed = server
            .post(GOODS)
            .authorization_bearer(&admin)
            .json(&input)
            .await;
        assert_api_error!(failed, 500, 50001);
        let row = ctx.db.query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT (SELECT count(*) FROM goods) AS archives, (SELECT count(*) FROM skus) AS skus"
        )).await.unwrap().unwrap();
        for table in ["archives", "skus"] {
            assert_eq!(row.try_get::<i64>("", table).unwrap(), 0);
        }

        ctx.db
            .execute_unprepared("ALTER TABLE skus DROP CONSTRAINT reject_test_default")
            .await
            .unwrap();
        let goods = create(&server, &admin, GOODS, &input).await;
        let records = goods_skus(&server, &admin, &goods).await;
        let mut names: Vec<_> = records
            .as_array()
            .unwrap()
            .iter()
            .map(|sku| sku["name"].as_str().unwrap())
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["4kg", "8kg"]);
    })
    .await;
}
