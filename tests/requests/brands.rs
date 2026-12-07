use anda_erp_api::app::App;
use axum::http::header;
use loco_rs::testing::prelude::*;
use sea_orm::{
    entity::prelude::DateTimeWithTimeZone, ConnectionTrait, DbBackend, FromQueryResult, Statement,
};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

use super::{assert_api_error, insert_user, login, PASSWORD};

#[derive(FromQueryResult)]
struct BrandRow {
    code: String,
    status: String,
    deleted_at: Option<DateTimeWithTimeZone>,
    updated_at: DateTimeWithTimeZone,
}

impl BrandRow {
    async fn by_id(db: &impl ConnectionTrait, id: Uuid) -> Self {
        Self::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT code, status::text, deleted_at, updated_at FROM brands WHERE id = $1",
            [id.into()],
        ))
        .one(db)
        .await
        .unwrap()
        .expect("expected stored brand")
    }
}

#[tokio::test]
#[serial]
async fn manages_brands_and_reuses_only_deleted_names() {
    request::<App, _, _>(|server, ctx| async move {
        assert_api_error!(server.get("/api/brands").await, 401, 40102);
        insert_user(&ctx, "brand-admin", "admin").await;
        insert_user(&ctx, "brand-reader", "user").await;
        let admin = login!(server, "brand-admin", PASSWORD);
        let reader = login!(server, "brand-reader", PASSWORD);

        let first = server
            .post("/api/brands")
            .authorization_bearer(&admin)
            .json(&json!({"name": "　Acme洪湖  ", "remark": "  批次%_!  "}))
            .await;
        assert_eq!(first.status_code(), 201, "{}", first.text());
        let first_data = first.json::<Value>()["data"].clone();
        let id: Uuid = serde_json::from_value(first_data["id"].clone()).unwrap();
        let path = format!("/api/brands/{id}");
        let status_path = format!("{path}/status");
        first.assert_header(header::LOCATION, &path);
        assert_eq!(id.get_version_num(), 7);
        assert_eq!(first_data.as_object().unwrap().len(), 8);
        assert_eq!(first_data["name"], "Acme洪湖");
        assert_eq!(first_data["company_name"], Value::Null);
        assert_eq!(first_data["code"], "B00001");
        assert_eq!(first_data["status"], "enabled");
        assert_eq!(first_data["remark"], "批次%_!");

        let second = server
            .post("/api/brands")
            .authorization_bearer(&admin)
            .json(&json!({"name": "金盾", "remark": "洪湖配套"}))
            .await;
        assert_eq!(second.status_code(), 201);
        let second_data = second.json::<Value>()["data"].clone();
        let second_path = format!("/api/brands/{}", second_data["id"].as_str().unwrap());
        assert_eq!(second_data["code"], "B00002");

        assert_api_error!(
            server
                .post("/api/brands")
                .authorization_bearer(&reader)
                .json(&json!({"name": "淮海"}))
                .await,
            403,
            40301
        );
        assert_api_error!(
            server
                .patch(&path)
                .authorization_bearer(&reader)
                .json(&json!({"name": "淮海"}))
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
            40903
        );

        let disabled = server
            .put(&status_path)
            .authorization_bearer(&admin)
            .json(&json!({"status": "disabled"}))
            .await;
        disabled.assert_status_ok();
        let disabled_data = disabled.json::<Value>()["data"].clone();
        let before = BrandRow::by_id(&ctx.db, id).await;
        assert_eq!(
            disabled_data["updated_at"],
            before
                .updated_at
                .to_utc()
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        );
        let again = server
            .put(&status_path)
            .authorization_bearer(&admin)
            .json(&json!({"status": "disabled"}))
            .await;
        again.assert_json(&disabled.json::<Value>());
        assert_eq!(
            BrandRow::by_id(&ctx.db, id).await.updated_at,
            before.updated_at
        );
        let detail = server.get(&path).authorization_bearer(&reader).await;
        detail.assert_status_ok();
        assert_eq!(detail.json::<Value>()["data"], disabled_data);

        let all_blank = server
            .get("/api/brands?keyword=&status=&page=&page_size=")
            .authorization_bearer(&reader)
            .await;
        all_blank.assert_status_ok();
        let all_blank = all_blank.json::<Value>();
        assert_eq!(all_blank["data"]["page"], 1);
        assert_eq!(all_blank["data"]["page_size"], 20);
        assert_eq!(
            all_blank["data"]["items"],
            json!([second_data, disabled_data])
        );

        let keyword: String = url::form_urlencoded::byte_serialize("洪湖".as_bytes()).collect();
        for (query, expected, total) in [
            (
                format!("keyword={keyword}"),
                json!([second_data, disabled_data]),
                2,
            ),
            (
                format!("keyword={keyword}&status=enabled"),
                json!([second_data]),
                1,
            ),
            ("keyword=b00001".to_owned(), json!([disabled_data]), 1),
            ("keyword=%25%5F%21".to_owned(), json!([disabled_data]), 1),
            (
                "keyword=%20&status=%E3%80%80&page_size=1".to_owned(),
                json!([second_data]),
                2,
            ),
            ("page=3&page_size=1".to_owned(), json!([]), 2),
        ] {
            let list = server
                .get(&format!("/api/brands?{query}"))
                .authorization_bearer(&reader)
                .await;
            list.assert_status_ok();
            let data = list.json::<Value>()["data"].clone();
            assert_eq!(data["items"], expected, "{query}");
            assert_eq!(data["total"], total, "{query}");
        }

        let duplicate = server
            .post("/api/brands")
            .authorization_bearer(&admin)
            .json(&json!({"name": "acme洪湖"}))
            .await;
        assert_api_error!(duplicate, 409, 40902);
        let rename = server
            .patch(&second_path)
            .authorization_bearer(&admin)
            .json(&json!({"name": " ACME洪湖 ", "remark": null}))
            .await;
        assert_api_error!(rename, 409, 40902);
        let unchanged = server.get(&second_path).authorization_bearer(&reader).await;
        assert_eq!(unchanged.json::<Value>()["data"], second_data);

        let edit = server
            .patch(&path)
            .authorization_bearer(&admin)
            .json(&json!({"name": "ACME洪湖", "remark": null}))
            .await;
        edit.assert_status_ok();
        let edited = edit.json::<Value>()["data"].clone();
        assert_eq!(edited["name"], "ACME洪湖");
        assert_eq!(edited["remark"], Value::Null);
        assert_eq!(edited["code"], "B00001");
        let before_delete = BrandRow::by_id(&ctx.db, id).await;
        assert!(before_delete.updated_at > before.updated_at);

        let deleted = server.delete(&path).authorization_bearer(&admin).await;
        deleted.assert_status_ok();
        deleted.assert_json(&json!({"code": 0, "message": "删除成功", "data": null}));
        let stored = BrandRow::by_id(&ctx.db, id).await;
        assert!(stored.deleted_at.is_some());
        assert_eq!(stored.status, "disabled");
        assert_eq!(stored.code, "B00001");
        assert!(stored.updated_at > before_delete.updated_at);
        assert_api_error!(
            server.get(&path).authorization_bearer(&reader).await,
            404,
            40403
        );
        assert_api_error!(
            server.delete(&path).authorization_bearer(&admin).await,
            404,
            40403
        );
        assert_api_error!(
            server
                .patch(&path)
                .authorization_bearer(&admin)
                .json(&json!({"name": "改名"}))
                .await,
            404,
            40403
        );
        assert_api_error!(
            server
                .put(&status_path)
                .authorization_bearer(&admin)
                .json(&json!({"status": "enabled"}))
                .await,
            404,
            40403
        );
        let list = server
            .get("/api/brands?keyword=b00001&status=disabled")
            .authorization_bearer(&reader)
            .await;
        list.assert_status_ok();
        assert_eq!(list.json::<Value>()["data"]["items"], json!([]));

        let reused = server
            .post("/api/brands")
            .authorization_bearer(&admin)
            .json(&json!({"name": "ACME洪湖"}))
            .await;
        assert_eq!(reused.status_code(), 201);
        let reused = reused.json::<Value>()["data"].clone();
        assert_ne!(reused["id"], edited["id"]);
        assert_ne!(reused["code"], edited["code"]);
        assert_eq!(reused["status"], "enabled");
    })
    .await;
}

#[tokio::test]
#[serial]
async fn validates_brand_fields_and_preserves_omitted_patch_fields() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "brand-root", "super_admin").await;
        let token = login!(server, "brand-root", PASSWORD);
        for (body, message) in [
            (json!({}), "name 为必填项"),
            (
                json!({"name": "　甲  ", "remark": "字".repeat(256)}),
                "name 长度须为 2–50 个字符",
            ),
            (
                json!({"name": "字".repeat(51)}),
                "name 长度须为 2–50 个字符",
            ),
            (
                json!({"name": "淮海", "remark": "字".repeat(256)}),
                "remark 长度最多为 255 个字符",
            ),
            (
                json!({"name": "淮海", "company_name": "字".repeat(101)}),
                "company_name 长度最多为 100 个字符",
            ),
            (json!({"name": "淮海\0"}), "name 不能包含空字符"),
            (
                json!({"name": "淮海", "code": "B12345"}),
                "请求体 包含未知字段",
            ),
        ] {
            let response = server
                .post("/api/brands")
                .authorization_bearer(&token)
                .json(&body)
                .await;
            assert_api_error!(response, 400, 40002);
            assert_eq!(response.json::<Value>()["message"], message);
        }
        for query in ["status=deleted", "keyword=%00", "page=0", "page_size=101"] {
            let response = server
                .get(&format!("/api/brands?{query}"))
                .authorization_bearer(&token)
                .await;
            assert_api_error!(response, 400, 40002);
        }
        let original_name = "名".repeat(50);
        let company_name = "企".repeat(100);
        let original_remark = "字".repeat(255);
        let response = server
            .post("/api/brands")
            .authorization_bearer(&token)
            .json(&json!({"name": original_name, "company_name": format!("　{company_name} "), "remark": original_remark}))
            .await;
        assert_eq!(response.status_code(), 201);
        let first = response.json::<Value>()["data"].clone();
        assert_eq!(first["company_name"], company_name);
        let path = format!("/api/brands/{}", first["id"].as_str().unwrap());

        for (body, message) in [
            (json!({}), "请求体 须至少提供 name、company_name 或 remark 中的一项"),
            (json!({"name": null}), "name 不能为 null"),
            (json!({"status": "disabled"}), "请求体 包含未知字段"),
            (json!({"company_name": 10}), "company_name 值或格式有误"),
        ] {
            let response = server
                .patch(&path)
                .authorization_bearer(&token)
                .json(&body)
                .await;
            assert_api_error!(response, 400, 40002);
            assert_eq!(response.json::<Value>()["message"], message);
        }
        let renamed = server
            .patch(&path)
            .authorization_bearer(&token)
            .json(&json!({"name": "淮海"}))
            .await;
        renamed.assert_status_ok();
        assert_eq!(renamed.json::<Value>()["data"]["remark"], original_remark);
        assert_eq!(renamed.json::<Value>()["data"]["company_name"], company_name);

        let company = "测试消防器材有限公司";
        let changed = server.patch(&path).authorization_bearer(&token)
            .json(&json!({"company_name": format!("　{company} ")})).await;
        changed.assert_status_ok();
        let changed = changed.json::<Value>()["data"].clone();
        assert_eq!(changed["company_name"], company);
        let detail = server.get(&path).authorization_bearer(&token).await;
        detail.assert_status_ok();
        assert_eq!(detail.json::<Value>()["data"], changed);
        let keyword: String = url::form_urlencoded::byte_serialize("消防器材".as_bytes()).collect();
        let list = server.get(&format!("/api/brands?keyword={keyword}")).authorization_bearer(&token).await;
        list.assert_status_ok();
        assert_eq!(list.json::<Value>()["data"]["items"], json!([changed]));

        let cleared = server
            .patch(&path)
            .authorization_bearer(&token)
            .json(&json!({"remark": "　 ", "company_name": null}))
            .await;
        cleared.assert_status_ok();
        assert_eq!(cleared.json::<Value>()["data"]["name"], "淮海");
        assert_eq!(cleared.json::<Value>()["data"]["remark"], Value::Null);
        assert_eq!(cleared.json::<Value>()["data"]["company_name"], Value::Null);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn keeps_company_names_unique_among_undeleted_brands() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "brand-admin", "admin").await;
        let token = login!(server, "brand-admin", PASSWORD);
        let (a, b) = tokio::join!(
            server
                .post("/api/brands")
                .authorization_bearer(&token)
                .json(&json!({"name": "甲牌", "company_name": "Acme 消防"})),
            server
                .post("/api/brands")
                .authorization_bearer(&token)
                .json(&json!({"name": "乙牌", "company_name": "　ACME 消防 "})),
        );
        let (created, duplicate) = if a.status_code().is_success() {
            (a, b)
        } else {
            (b, a)
        };
        assert_eq!(created.status_code(), 201, "{}", created.text());
        assert_api_error!(duplicate, 409, 40920);
        assert_eq!(duplicate.json::<Value>()["message"], "品牌企业名称已存在");
        let created = created.json::<Value>();
        let owner_path = format!("/api/brands/{}", created["data"]["id"].as_str().unwrap());
        server
            .put(&format!("{owner_path}/status"))
            .authorization_bearer(&token)
            .json(&json!({"status": "disabled"}))
            .await
            .assert_status_ok();

        let target = server
            .post("/api/brands")
            .authorization_bearer(&token)
            .json(&json!({"name": "丙牌", "company_name": "　"}))
            .await;
        assert_eq!(target.status_code(), 201);
        let target = target.json::<Value>();
        assert_eq!(target["data"]["company_name"], Value::Null);
        let target_path = format!("/api/brands/{}", target["data"]["id"].as_str().unwrap());
        let company_name = json!({"company_name": "Acme 消防"});
        let duplicate = server
            .patch(&target_path)
            .authorization_bearer(&token)
            .json(&company_name)
            .await;
        assert_api_error!(duplicate, 409, 40920);

        server
            .delete(&owner_path)
            .authorization_bearer(&token)
            .await
            .assert_status_ok();
        let reused = server
            .patch(&target_path)
            .authorization_bearer(&token)
            .json(&company_name)
            .await;
        reused.assert_status_ok();
        assert_eq!(reused.json::<Value>()["data"]["company_name"], "Acme 消防");

        server
            .patch(&target_path)
            .authorization_bearer(&token)
            .json(&json!({"company_name": null}))
            .await
            .assert_status_ok();
        let recreated = server
            .post("/api/brands")
            .authorization_bearer(&token)
            .json(&json!({"name": "丁牌", "company_name": "Acme 消防"}))
            .await;
        assert_eq!(recreated.status_code(), 201);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn enforces_brand_invariants_during_concurrent_requests() {
    request::<App, _, _>(|server, ctx| async move {
        insert_user(&ctx, "brand-root", "super_admin").await;
        let token = login!(server, "brand-root", PASSWORD);
        let (a, b) = tokio::join!(
            server
                .post("/api/brands")
                .authorization_bearer(&token)
                .json(&json!({"name": "Acme"})),
            server
                .post("/api/brands")
                .authorization_bearer(&token)
                .json(&json!({"name": "aCME"})),
        );
        let (created, duplicate) = if a.status_code().is_success() {
            (a, b)
        } else {
            (b, a)
        };
        assert_eq!(created.status_code(), 201, "{}", created.text());
        assert_api_error!(duplicate, 409, 40902);
        let id: Uuid =
            serde_json::from_value(created.json::<Value>()["data"]["id"].clone()).unwrap();
        let path = format!("/api/brands/{id}");
        let status_path = format!("{path}/status");
        server
            .put(&status_path)
            .authorization_bearer(&token)
            .json(&json!({"status": "disabled"}))
            .await
            .assert_status_ok();
        let (enable, delete) = tokio::join!(
            server
                .put(&status_path)
                .authorization_bearer(&token)
                .json(&json!({"status": "enabled"})),
            server.delete(&path).authorization_bearer(&token),
        );
        let stored = BrandRow::by_id(&ctx.db, id).await;
        if enable.status_code().is_success() {
            enable.assert_status_ok();
            assert_api_error!(delete, 409, 40903);
            assert_eq!(stored.status, "enabled");
            assert!(stored.deleted_at.is_none());
        } else {
            assert_api_error!(enable, 404, 40403);
            delete.assert_status_ok();
            assert_eq!(stored.status, "disabled");
            assert!(stored.deleted_at.is_some());
        }
    })
    .await;
}
