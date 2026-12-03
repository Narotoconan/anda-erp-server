use anda_erp_api::app::App;
use axum::http::header;
use loco_rs::{testing::prelude::*, TestServer};
use sea_orm::{ConnectionTrait, DbBackend, QueryResult, Statement};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{assert_api_error, insert_user, login, PASSWORD};

const CUSTOMERS: &str = "/api/customers";
const OPTIONS: &str = "/api/customers/options";

fn path(customer: &Value) -> String {
    format!("{CUSTOMERS}/{}", customer["id"].as_str().unwrap())
}

async fn create(server: &TestServer, token: &str, input: &Value) -> Value {
    let response = server
        .post(CUSTOMERS)
        .authorization_bearer(token)
        .json(input)
        .await;
    assert_eq!(response.status_code(), 201, "{}", response.text());
    let customer = response.json::<Value>()["data"].take();
    response.assert_header(header::LOCATION, path(&customer));
    customer
}

async fn set_status(server: &TestServer, token: &str, customer: &Value, status: &str) -> Value {
    let response = server
        .put(&format!("{}/status", path(customer)))
        .authorization_bearer(token)
        .json(&json!({ "status": status }))
        .await;
    response.assert_status_ok();
    let data = response.json::<Value>()["data"].take();
    assert_eq!(data["status"], status);
    data
}

async fn stored_customer(db: &impl ConnectionTrait, customer: &Value) -> QueryResult {
    let id: Uuid = serde_json::from_value(customer["id"].clone()).unwrap();
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT code, updated_at::text, deleted_at IS NOT NULL AS deleted
         FROM customers WHERE id = $1",
        [id.into()],
    ))
    .await
    .unwrap()
    .unwrap()
}

#[tokio::test]
#[serial]
async fn controls_access_and_filters_live_customers_and_options() {
    request::<App, _, _>(|server, ctx| async move {
        assert_api_error!(server.get(CUSTOMERS).await, 401, 40102);
        insert_user(&ctx, "customer-admin", "admin").await;
        insert_user(&ctx, "customer-reader", "user").await;
        let admin = login!(server, "customer-admin", PASSWORD);
        let reader = login!(server, "customer-reader", PASSWORD);

        let options = server.get(OPTIONS).authorization_bearer(&reader).await;
        options.assert_status_ok();
        assert_eq!(options.json::<Value>()["data"], json!([]));

        let person_input = json!({
            "name": "ACME%_! 档案",
            "customer_type": "individual",
            "contacts": [{ "contact_info": "0123456789" }]
        });
        let person = create(&server, &admin, &person_input).await;
        let same_name = create(&server, &admin, &person_input).await;
        let company = create(
            &server,
            &admin,
            &json!({
                "name": "ACME%_! 档案", "customer_type": "organization"
            }),
        )
        .await;
        let similar = create(
            &server,
            &admin,
            &json!({
                "name": "ACMEXY 档案", "customer_type": "individual"
            }),
        )
        .await;
        assert_eq!(similar["contacts"], json!([]));
        let person_path = path(&person);
        let status_path = format!("{person_path}/status");
        let disabled = json!({ "status": "disabled" });

        assert_api_error!(
            server
                .post(CUSTOMERS)
                .authorization_bearer(&reader)
                .json(&person_input)
                .await,
            403,
            40301
        );
        assert_api_error!(
            server
                .patch(&person_path)
                .authorization_bearer(&reader)
                .json(&json!({"name": "其他名称"}))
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
            server
                .delete(&person_path)
                .authorization_bearer(&reader)
                .await,
            403,
            40301
        );
        assert_api_error!(
            server
                .delete(&person_path)
                .authorization_bearer(&admin)
                .await,
            409,
            40913
        );
        let detail = server.get(&person_path).authorization_bearer(&reader).await;
        detail.assert_status_ok();
        assert_eq!(detail.json::<Value>()["data"], person);

        let default_page = server
            .get("/api/customers?keyword=%20&status=&customer_type=%20&page_size=")
            .authorization_bearer(&reader)
            .await;
        default_page.assert_status_ok();
        let data = default_page.json::<Value>()["data"].take();
        assert_eq!(data["page_size"], 20);
        let ids = data["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| &item["id"])
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            [
                &similar["id"],
                &company["id"],
                &same_name["id"],
                &person["id"]
            ]
        );

        let initial_options = server.get(OPTIONS).authorization_bearer(&reader).await;
        initial_options.assert_status_ok();
        let initial_options = initial_options.json::<Value>()["data"].take();
        assert_eq!(initial_options[2]["id"], same_name["id"]);
        assert_eq!(initial_options[3]["id"], person["id"]);

        for customer in [&person, &company, &similar] {
            set_status(&server, &admin, customer, "disabled").await;
        }
        let before = stored_customer(&ctx.db, &person).await;
        set_status(&server, &admin, &person, "disabled").await;
        let after = stored_customer(&ctx.db, &person).await;
        assert_eq!(
            before.try_get::<String>("", "updated_at").unwrap(),
            after.try_get::<String>("", "updated_at").unwrap()
        );
        let list_path =
            "/api/customers?keyword=acme%25_!&customer_type=individual&status=disabled&page_size=1";
        let list = server.get(list_path).authorization_bearer(&reader).await;
        list.assert_status_ok();
        let page = list.json::<Value>()["data"].take();
        assert_eq!(page["total"], 1);
        assert_eq!(
            page["items"][0],
            json!({
                "id": person["id"], "name": person["name"], "code": person["code"],
                "customer_type": "individual", "status": "disabled", "contacts": person["contacts"],
            })
        );

        let code_search = format!(
            "{CUSTOMERS}?keyword={}",
            person["code"].as_str().unwrap().to_lowercase()
        );
        let by_code = server.get(&code_search).authorization_bearer(&reader).await;
        by_code.assert_status_ok();
        assert_eq!(
            by_code.json::<Value>()["data"]["items"][0]["id"],
            person["id"]
        );

        let options = server.get(OPTIONS).authorization_bearer(&reader).await;
        options.assert_status_ok();
        assert_eq!(
            options.json::<Value>()["data"],
            json!([{
                "id": same_name["id"], "name": same_name["name"], "customer_type": "individual"
            }])
        );
        let removed = server
            .delete(&person_path)
            .authorization_bearer(&admin)
            .await;
        removed.assert_status_ok();
        assert_eq!(
            removed.json::<Value>(),
            json!({"code":0,"message":"删除成功","data":null})
        );
        let stored = stored_customer(&ctx.db, &person).await;
        assert!(stored.try_get::<bool>("", "deleted").unwrap());
        assert_eq!(
            stored.try_get::<String>("", "code").unwrap(),
            person["code"]
        );
        let empty = server.get(list_path).authorization_bearer(&reader).await;
        empty.assert_status_ok();
        assert_eq!(empty.json::<Value>()["data"]["items"], json!([]));

        assert_api_error!(
            server.get(&person_path).authorization_bearer(&reader).await,
            404,
            40407
        );
        assert_api_error!(
            server
                .patch(&person_path)
                .authorization_bearer(&admin)
                .json(&json!({"name":"已删除"}))
                .await,
            404,
            40407
        );
        assert_api_error!(
            server
                .put(&status_path)
                .authorization_bearer(&admin)
                .json(&json!({"status":"enabled"}))
                .await,
            404,
            40407
        );
        assert_api_error!(
            server
                .delete(&person_path)
                .authorization_bearer(&admin)
                .await,
            404,
            40407
        );

        for invalid in [
            "/api/customers?status=archived",
            "/api/customers?customer_type=other",
            "/api/customers?page_size=101",
            "/api/customers/not-a-uuid",
        ] {
            assert_api_error!(
                server.get(invalid).authorization_bearer(&reader).await,
                400,
                40002
            );
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn normalizes_validates_and_replaces_customer_contacts() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "customer-owner", "super_admin").await;
        let token = login!(server, "customer-owner", PASSWORD);
        let customer = create(&server, &token, &json!({
            "name": "　城南采购　",
            "customer_type": "organization",
            "contacts": [
                { "description": " 收货 " },
                { "name": "  ", "description": null, "contact_info": "" },
                { "contact_info": " 012345678901234 " },
                { "name": " 周敏 ", "contact_info": " 021-00000000 " }
            ]
        })).await;
        let id: Uuid = serde_json::from_value(customer["id"].clone()).unwrap();
        assert_eq!(id.get_version_num(), 7);
        assert_eq!(customer["code"], "CU0001");
        assert_eq!(customer["status"], "enabled");
        assert_eq!(customer["name"], "城南采购");
        for field in ["created_at", "updated_at"] {
            let value = customer[field].as_str().unwrap();
            assert_eq!(value.len(), 19);
            assert_eq!(&value[10..11], " ");
        }
        let expected = json!([
            {"name":null,"description":"收货","contact_info":null},
            {"name":null,"description":null,"contact_info":"012345678901234"},
            {"name":"周敏","description":null,"contact_info":"021-00000000"}
        ]);
        assert_eq!(customer["contacts"], expected);
        let customer_path = path(&customer);
        let renamed = server.patch(&customer_path).authorization_bearer(&token)
            .json(&json!({"name": "城南档案"})).await;
        renamed.assert_status_ok();
        assert_eq!(renamed.json::<Value>()["data"]["contacts"], expected);

        for (input, field) in [
            (json!({"contacts": null}), "contacts"),
            (json!({"contacts": [{"name": "周敏", "contact_info": "  "}]}), "contacts[].contact_info"),
            (json!({"contacts": [{"name": "周", "contact_info": "01"}]}), "contacts[].name"),
            (json!({"contacts": [{"description": "12345678901"}]}), "contacts[].description"),
            (json!({"contacts": [{"contact_info": "0123456789012345"}]}), "contacts[].contact_info"),
            (json!({"contacts": [{"contact_info": 12}]}), "contacts[].contact_info"),
            (json!({"contacts": [{"description":"一"}, {"description":"二"}, {"description":"三"}, {"description":"四"}]}), "contacts"),
            (json!({}), "请求体"),
        ] {
            let invalid = server.patch(&customer_path).authorization_bearer(&token).json(&input).await;
            assert_api_error!(invalid, 400, 40002);
            let error = invalid.json::<Value>();
            assert!(
                error["message"].as_str().unwrap().starts_with(&format!("{field} ")),
                "{error}"
            );
        }
        let detail = server.get(&customer_path).authorization_bearer(&token).await;
        detail.assert_status_ok();
        assert_eq!(detail.json::<Value>()["data"]["contacts"], expected);
        let cleared = server.patch(&customer_path).authorization_bearer(&token)
            .json(&json!({"contacts": []})).await;
        cleared.assert_status_ok();
        assert_eq!(cleared.json::<Value>()["data"]["contacts"], json!([]));
    })
    .await;
}

#[tokio::test]
#[serial]
async fn checks_unit_name_uniqueness_on_create_rename_and_type_change() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "customer-editor", "admin").await;
        let token = login!(server, "customer-editor", PASSWORD);
        let unit_input = json!({"name":"Acme 档案","customer_type":"organization"});
        let unit = create(&server, &token, &unit_input).await;
        let other_unit = create(
            &server,
            &token,
            &json!({
                "name":"另一单位", "customer_type":"organization"
            }),
        )
        .await;
        let first_person = create(
            &server,
            &token,
            &json!({
                "name":"ACME 档案","customer_type":"individual"
            }),
        )
        .await;
        let second_person = create(
            &server,
            &token,
            &json!({
                "name":"另一客户","customer_type":"individual"
            }),
        )
        .await;
        let second_path = path(&second_person);
        let renamed_person = server
            .patch(&second_path)
            .authorization_bearer(&token)
            .json(&json!({"name": " acme 档案 "}))
            .await;
        renamed_person.assert_status_ok();
        let renamed = renamed_person.json::<Value>()["data"].take();
        assert_eq!(renamed["name"], "acme 档案");
        assert_eq!(renamed["code"], second_person["code"]);
        assert_ne!(renamed["id"], first_person["id"]);
        assert_api_error!(
            server
                .patch(&path(&other_unit))
                .authorization_bearer(&token)
                .json(&json!({"name": "acme 档案"}))
                .await,
            409,
            40912
        );

        set_status(&server, &token, &unit, "disabled").await;
        assert_api_error!(
            server
                .post(CUSTOMERS)
                .authorization_bearer(&token)
                .json(&unit_input)
                .await,
            409,
            40912
        );
        let as_unit = json!({"customer_type": "organization"});
        assert_api_error!(
            server
                .patch(&second_path)
                .authorization_bearer(&token)
                .json(&as_unit)
                .await,
            409,
            40912
        );
        let released = server
            .patch(&path(&unit))
            .authorization_bearer(&token)
            .json(&json!({"customer_type":"individual"}))
            .await;
        released.assert_status_ok();
        assert_eq!(released.json::<Value>()["data"]["code"], unit["code"]);

        let converted = server
            .patch(&second_path)
            .authorization_bearer(&token)
            .json(&as_unit)
            .await;
        converted.assert_status_ok();
        let converted = converted.json::<Value>()["data"].take();
        assert_eq!(converted["customer_type"], "organization");
        assert_eq!(converted["code"], second_person["code"]);
        set_status(&server, &token, &converted, "disabled").await;
        server
            .delete(&second_path)
            .authorization_bearer(&token)
            .await
            .assert_status_ok();
        let rebuilt = create(&server, &token, &unit_input).await;
        assert_ne!(rebuilt["id"], converted["id"]);
        assert_ne!(rebuilt["code"], converted["code"]);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn keeps_customer_writes_consistent_under_concurrency() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "customer-writer", "admin").await;
        let token = login!(server, "customer-writer", PASSWORD);
        let first = json!({"name":"Acme 档案","customer_type":"organization"});
        let second = json!({"name":" acme 档案 ","customer_type":"organization"});
        let (first, second) = tokio::join!(
            server
                .post(CUSTOMERS)
                .authorization_bearer(&token)
                .json(&first),
            server
                .post(CUSTOMERS)
                .authorization_bearer(&token)
                .json(&second)
        );
        let (created, rejected) = if first.status_code() == 201 {
            (first, second)
        } else {
            (second, first)
        };
        assert_eq!(created.status_code(), 201, "{}", created.text());
        assert_api_error!(rejected, 409, 40912);
        let customer = created.json::<Value>()["data"].take();
        set_status(&server, &token, &customer, "disabled").await;
        let customer_path = path(&customer);
        let status_path = format!("{customer_path}/status");
        let (enabled, deleted) = tokio::join!(
            server
                .put(&status_path)
                .authorization_bearer(&token)
                .json(&json!({"status":"enabled"})),
            server.delete(&customer_path).authorization_bearer(&token)
        );
        let detail = server
            .get(&customer_path)
            .authorization_bearer(&token)
            .await;
        if enabled.status_code() == 200 {
            assert_api_error!(deleted, 409, 40913);
            detail.assert_status_ok();
            assert_eq!(detail.json::<Value>()["data"]["status"], "enabled");
        } else {
            assert_api_error!(enabled, 404, 40407);
            deleted.assert_status_ok();
            assert_api_error!(detail, 404, 40407);
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn grows_customer_codes_past_the_minimum_width() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "customer-coding", "admin").await;
        let token = login!(server, "customer-coding", PASSWORD);
        ctx.db
            .execute_unprepared("ALTER SEQUENCE customers_code_seq RESTART WITH 9999")
            .await
            .unwrap();
        let input = json!({"name":"编号测试","customer_type":"individual"});
        assert_eq!(create(&server, &token, &input).await["code"], "CU9999");
        assert_eq!(create(&server, &token, &input).await["code"], "CU10000");
    })
    .await;
}
