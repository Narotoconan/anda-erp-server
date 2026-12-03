use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{assert_api_error, insert_user, login, PASSWORD};

async fn insert_option(
    db: &impl ConnectionTrait,
    table: &str,
    name: &str,
    created_at: &str,
    status: &str,
    deleted: bool,
) -> Value {
    let (status_type, extra_column, extra_value) = match table {
        "brands" => ("brand_status", "", ""),
        "suppliers" => ("supplier_status", ", source", ", 'other'"),
        _ => unreachable!("unknown option table"),
    };
    let id = Uuid::now_v7();
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        format!(
            "INSERT INTO {table} (id, name, created_at, status, deleted_at{extra_column})
             VALUES ($1, $2, $3::text::timestamptz, $4::text::{status_type},
                     CASE WHEN $5 THEN statement_timestamp() END{extra_value})"
        ),
        [
            id.into(),
            name.into(),
            created_at.into(),
            status.into(),
            deleted.into(),
        ],
    ))
    .await
    .unwrap();
    json!({ "id": id, "name": name })
}

#[tokio::test]
#[serial]
async fn lists_all_available_association_options_and_preserves_management_lists() {
    request::<App, _, _>(|server, ctx| async move {
        let mut tokens = Vec::new();
        for (username, role) in [
            ("options-user", "user"),
            ("options-admin", "admin"),
            ("options-super", "super_admin"),
        ] {
            insert_user(&ctx, username, role).await;
            tokens.push(login!(server, username, PASSWORD));
        }

        for table in ["brands", "suppliers"] {
            let options_path = format!("/api/{table}/options");
            assert_api_error!(server.get(&options_path).await, 401, 40102);
            let empty = server
                .get(&options_path)
                .authorization_bearer(&tokens[0])
                .await;
            empty.assert_status_ok();
            assert_eq!(empty.json::<Value>()["data"], json!([]));

            let db = &ctx.db;
            let tied_time = "2026-11-25 01:10:00+00";
            let alpha = insert_option(db, table, "Alpha", tied_time, "enabled", false).await;
            let zulu = insert_option(db, table, "Zulu", tied_time, "enabled", false).await;
            let newest = insert_option(
                db,
                table,
                "Newest",
                "2026-11-25 01:11:00+00",
                "enabled",
                false,
            )
            .await;
            let disabled = insert_option(
                db,
                table,
                "Disabled",
                "2026-11-25 01:12:00+00",
                "disabled",
                false,
            )
            .await;
            insert_option(
                db,
                table,
                "Deleted",
                "2026-11-25 01:13:00+00",
                "disabled",
                true,
            )
            .await;

            let mut expected = vec![newest, alpha, zulu];
            for index in 0..101 {
                expected.push(
                    insert_option(
                        db,
                        table,
                        &format!("Earlier {index:03}"),
                        "2026-11-25 01:09:00+00",
                        "enabled",
                        false,
                    )
                    .await,
                );
            }
            for token in &tokens {
                let response = server.get(&options_path).authorization_bearer(token).await;
                response.assert_status_ok();
                let body = response.json::<Value>();
                assert_eq!(body["code"], 0);
                assert_eq!(body["data"], json!(expected), "{options_path}");
            }

            let management = server
                .get(&format!("/api/{table}?page_size=1"))
                .authorization_bearer(&tokens[0])
                .await;
            management.assert_status_ok();
            let data = &management.json::<Value>()["data"];
            assert_eq!(data["total"], expected.len() + 1);
            assert_eq!(data["items"].as_array().unwrap().len(), 1);
            assert_eq!(data["items"][0]["id"], disabled["id"]);
            assert_eq!(data["items"][0]["status"], "disabled");
            assert!(data["items"][0]["code"].is_string());
        }
    })
    .await;
}
