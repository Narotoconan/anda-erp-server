use anda_erp_api::app::App;
use axum::http::header;
use loco_rs::testing::prelude::*;
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{assert_api_error, insert_user, login, PASSWORD};

const SUPPLIERS: &str = "/api/suppliers";

#[tokio::test]
#[serial]
async fn manages_suppliers_and_searches_live_rows_and_contact_values() {
    request::<App, _, _>(|server, ctx| async move {
        assert_api_error!(server.get(SUPPLIERS).await, 401, 40102);
        insert_user(&ctx, "supplier-admin", "admin").await;
        insert_user(&ctx, "supplier-reader", "user").await;
        let admin = login!(server, "supplier-admin", PASSWORD);
        let reader = login!(server, "supplier-reader", PASSWORD);

        let created = server
            .post(SUPPLIERS)
            .authorization_bearer(&admin)
            .json(&json!({
                "name": "　ACME 直供　",
                "source": "manufacturer_direct",
                "contacts": [
                    { "name": " 王五 ", "contact_info": " Sales%_!Acme " },
                    { "name": " 李梅 ", "contact_info": " WeChat:lm " }
                ]
            }))
            .await;
        assert_eq!(created.status_code(), 201, "{}", created.text());
        let supplier = created.json::<Value>()["data"].clone();
        let id: Uuid = serde_json::from_value(supplier["id"].clone()).unwrap();
        assert_eq!(id.get_version_num(), 7);
        let path = format!("{SUPPLIERS}/{id}");
        let status_path = format!("{path}/status");
        created.assert_header(header::LOCATION, &path);
        assert_eq!(supplier["code"], "S00001");
        assert_eq!(supplier["status"], "enabled");
        assert_eq!(supplier["name"], "ACME 直供");
        assert_eq!(
            supplier["contacts"],
            json!([
                { "name": "王五", "contact_info": "Sales%_!Acme" },
                { "name": "李梅", "contact_info": "WeChat:lm" }
            ])
        );
        assert_eq!(supplier.as_object().unwrap().len(), 10);
        assert!(supplier["purchase_platform"].is_null());
        assert!(supplier["shop_url"].is_null());

        let second = server
            .post(SUPPLIERS)
            .authorization_bearer(&admin)
            .json(&json!({"name": "区域货源", "source": "regional_agent"}))
            .await;
        assert_eq!(second.status_code(), 201);
        let agent = second.json::<Value>()["data"].clone();
        assert_eq!(agent["code"], "S00002");
        assert_eq!(agent["contacts"], json!([]));
        let agent_path = format!("{SUPPLIERS}/{}", agent["id"].as_str().unwrap());

        assert_api_error!(
            server
                .post(SUPPLIERS)
                .authorization_bearer(&reader)
                .json(&json!({"name": "普通货源", "source": "other"}))
                .await,
            403,
            40301
        );
        assert_api_error!(
            server
                .patch(&path)
                .authorization_bearer(&reader)
                .json(&json!({"name": "普通货源"}))
                .await,
            403,
            40301
        );
        assert_api_error!(
            server
                .put(&status_path)
                .authorization_bearer(&reader)
                .json(&json!({"status": "disabled"}))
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
            server.delete(&path).authorization_bearer(&admin).await,
            409,
            40905
        );

        let disabled = server
            .put(&status_path)
            .authorization_bearer(&admin)
            .json(&json!({"status": "disabled"}))
            .await;
        disabled.assert_status_ok();
        let disabled_data = disabled.json::<Value>()["data"].clone();
        assert_eq!(disabled_data["status"], "disabled");
        server
            .put(&status_path)
            .authorization_bearer(&admin)
            .json(&json!({"status": "disabled"}))
            .await
            .assert_json(&disabled.json::<Value>());
        let detail = server.get(&path).authorization_bearer(&reader).await;
        detail.assert_status_ok();
        assert_eq!(detail.json::<Value>()["data"], disabled_data);

        let contact: String = url::form_urlencoded::byte_serialize("李梅".as_bytes()).collect();
        for (query, expected, total) in [
            (
                "keyword=%20&status=&source=%E3%80%80".to_owned(),
                json!([agent, disabled_data]),
                2,
            ),
            ("page_size=1&page=2".to_owned(), json!([disabled_data]), 2),
            ("keyword=s00001".to_owned(), json!([disabled_data]), 1),
            ("keyword=aCmE".to_owned(), json!([disabled_data]), 1),
            (format!("keyword={contact}"), json!([disabled_data]), 1),
            (
                "keyword=%25%5F%21&source=manufacturer_direct&status=disabled".to_owned(),
                json!([disabled_data]),
                1,
            ),
            ("keyword=contact_info".to_owned(), json!([]), 0),
            (
                "keyword=acme&source=regional_agent".to_owned(),
                json!([]),
                0,
            ),
            ("keyword=acme&status=enabled".to_owned(), json!([]), 0),
        ] {
            let response = server
                .get(&format!("{SUPPLIERS}?{query}"))
                .authorization_bearer(&reader)
                .await;
            assert_eq!(response.status_code(), 200, "{}", response.text());
            let data = response.json::<Value>()["data"].clone();
            assert_eq!(data["total"], total, "{query}");
            assert_eq!(data["items"], expected, "{query}");
        }

        let same_name = json!({"name": "acme 直供", "source": "other"});
        assert_api_error!(
            server
                .post(SUPPLIERS)
                .authorization_bearer(&admin)
                .json(&same_name)
                .await,
            409,
            40904
        );
        assert_api_error!(
            server
                .patch(&agent_path)
                .authorization_bearer(&admin)
                .json(&json!({"name": "acme 直供"}))
                .await,
            409,
            40904
        );
        server
            .delete(&path)
            .authorization_bearer(&admin)
            .await
            .assert_status_ok();
        let retained = ctx
            .db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "SELECT code, deleted_at IS NOT NULL AS deleted FROM suppliers WHERE id = $1",
                [id.into()],
            ))
            .await
            .unwrap()
            .expect("soft deletion retains the supplier row");
        assert!(retained.try_get::<bool>("", "deleted").unwrap());
        assert_eq!(retained.try_get::<String>("", "code").unwrap(), "S00001");
        assert_api_error!(
            server.get(&path).authorization_bearer(&reader).await,
            404,
            40404
        );
        assert_api_error!(
            server.delete(&path).authorization_bearer(&admin).await,
            404,
            40404
        );
        assert_api_error!(
            server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"name": "更名"}))
                .await,
            404,
            40404
        );
        assert_api_error!(
            server
                .put(&status_path)
                .authorization_bearer(&admin)
                .json(&json!({"status": "enabled"}))
                .await,
            404,
            40404
        );
        let filtered = server
            .get(&format!("{SUPPLIERS}?keyword=s00001"))
            .authorization_bearer(&reader)
            .await;
        assert_eq!(filtered.json::<Value>()["data"]["total"], 0);

        let recreated = server
            .post(SUPPLIERS)
            .authorization_bearer(&admin)
            .json(&same_name)
            .await;
        assert_eq!(recreated.status_code(), 201);
        let recreated = recreated.json::<Value>()["data"].clone();
        assert_ne!(recreated["id"], supplier["id"]);
        assert_ne!(recreated["code"], supplier["code"]);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn validates_contacts_and_shop_details_and_applies_source_patches() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "supplier-super", "super_admin").await;
        let admin = login!(server, "supplier-super", PASSWORD);
        let contacts =
            vec![json!({"name": "张".repeat(10), "contact_info": "微".repeat(100)}); 5];
        let valid = json!({
            "name": "网店供应",
            "source": "online_shop",
            "purchase_platform": "商".repeat(10),
            "shop_url": " https://example.com/shops/1688 ",
            "contacts": contacts
        });
        for (field, value, message_field) in [
            ("name", json!("货"), "name"),
            ("name", json!("货".repeat(51)), "name"),
            ("source", json!("shop"), "source"),
            (
                "purchase_platform",
                json!("商".repeat(11)),
                "purchase_platform",
            ),
            ("shop_url", json!("https:/example.com/shop"), "shop_url"),
            ("shop_url", json!("ftp://example.com/shop"), "shop_url"),
            ("contacts", json!(vec![contacts[0].clone(); 6]), "contacts"),
            (
                "contacts",
                json!([{"name": "张".repeat(11), "contact_info": "a"}]),
                "contacts[].name",
            ),
            (
                "contacts",
                json!([{"name": "张", "contact_info": "微".repeat(101)}]),
                "contacts[].contact_info",
            ),
            (
                "contacts",
                json!([{"name": "张"}]),
                "contacts[].contact_info",
            ),
            (
                "contacts",
                json!([{"name": "张", "contact_info":"a", "description":"旧字段"}]),
                "请求体",
            ),
        ] {
            let mut invalid = valid.clone();
            invalid[field] = value;
            let response = server
                .post(SUPPLIERS)
                .authorization_bearer(&admin)
                .json(&invalid)
                .await;
            assert_api_error!(response, 400, 40002);
            assert!(
                response.json::<Value>()["message"]
                    .as_str()
                    .unwrap()
                    .starts_with(message_field),
                "{}",
                response.text()
            );
        }
        let created = server
            .post(SUPPLIERS)
            .authorization_bearer(&admin)
            .json(&valid)
            .await;
        assert_eq!(created.status_code(), 201, "{}", created.text());
        let supplier = created.json::<Value>()["data"].clone();
        let path = format!("{SUPPLIERS}/{}", supplier["id"].as_str().unwrap());
        assert_eq!(supplier["contacts"], json!(contacts));
        assert_eq!(supplier["shop_url"], "https://example.com/shops/1688");

        let partial = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"purchase_platform": " A ", "contacts": []}))
            .await;
        partial.assert_status_ok();
        assert_eq!(partial.json::<Value>()["data"]["purchase_platform"], "A");
        assert_eq!(
            partial.json::<Value>()["data"]["shop_url"],
            supplier["shop_url"]
        );
        assert_eq!(partial.json::<Value>()["data"]["contacts"], json!([]));

        let switched = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"source": "other"}))
            .await;
        switched.assert_status_ok();
        let data = switched.json::<Value>()["data"].clone();
        assert!(data["purchase_platform"].is_null());
        assert!(data["shop_url"].is_null());
        for invalid in [
            json!({}),
            json!({"contacts": null}),
            json!({"purchase_platform": "1688"}),
            json!({"source": "online_shop", "purchase_platform": "1688"}),
            json!({"status": "disabled"}),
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
        let detail = server.get(&path).authorization_bearer(&admin).await;
        assert_eq!(detail.json::<Value>()["data"], data);
        let back_online = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({
                "source": "online_shop",
                "purchase_platform": "1688",
                "shop_url": "https://example.com/supplier"
            }))
            .await;
        back_online.assert_status_ok();
        assert_eq!(back_online.json::<Value>()["data"]["source"], "online_shop");
        assert_api_error!(
            server
                .get(&format!("{SUPPLIERS}?source=unknown"))
                .authorization_bearer(&admin)
                .await,
            400,
            40002
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn checks_supplier_name_and_delete_rules_under_concurrent_writes() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "supplier-writer", "admin").await;
        let admin = login!(server, "supplier-writer", PASSWORD);
        let first = json!({"name": "Acme 货源", "source": "other"});
        let second = json!({"name": " acme 货源 ", "source": "regional_agent"});
        let (first, second) = tokio::join!(
            server
                .post(SUPPLIERS)
                .authorization_bearer(&admin)
                .json(&first),
            server
                .post(SUPPLIERS)
                .authorization_bearer(&admin)
                .json(&second)
        );
        let (created, rejected) = if first.status_code() == 201 {
            (first, second)
        } else {
            (second, first)
        };
        assert_eq!(created.status_code(), 201, "{}", created.text());
        assert_api_error!(rejected, 409, 40904);
        let path = format!(
            "{SUPPLIERS}/{}",
            created.json::<Value>()["data"]["id"].as_str().unwrap()
        );
        let status_path = format!("{path}/status");
        server
            .put(&status_path)
            .authorization_bearer(&admin)
            .json(&json!({"status": "disabled"}))
            .await
            .assert_status_ok();
        let enable = json!({"status": "enabled"});
        let (enabled, deleted) = tokio::join!(
            server
                .put(&status_path)
                .authorization_bearer(&admin)
                .json(&enable),
            server.delete(&path).authorization_bearer(&admin)
        );
        let detail = server.get(&path).authorization_bearer(&admin).await;
        if enabled.status_code() == 200 {
            assert_api_error!(deleted, 409, 40905);
            detail.assert_status_ok();
            assert_eq!(detail.json::<Value>()["data"]["status"], "enabled");
        } else {
            assert_api_error!(enabled, 404, 40404);
            deleted.assert_status_ok();
            assert_api_error!(detail, 404, 40404);
        }
    })
    .await;
}
