use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use serde_json::{json, Value};
use serial_test::serial;

fn resolve_schema<'a>(document: &'a Value, schema: &'a Value) -> &'a Value {
    schema["$ref"].as_str().map_or(schema, |reference| {
        document
            .pointer(reference.strip_prefix('#').unwrap())
            .unwrap()
    })
}

#[tokio::test]
#[serial]
async fn published_contract_matches_offline_snapshot_and_has_unique_operation_ids() {
    request::<App, _, _>(|server, _| async move {
        let response = server.get("/api-docs/openapi.json").await;
        response.assert_status_ok();
        let document = response.json::<Value>();
        let mut ids = std::collections::HashSet::new();
        for (path, item) in document["paths"].as_object().unwrap() {
            for (method, op) in item.as_object().unwrap() {
                if !matches!(
                    method.as_str(),
                    "get" | "post" | "put" | "patch" | "delete" | "head" | "options" | "trace"
                ) {
                    continue;
                }
                let id = op["operationId"].as_str().expect("operationId");
                assert!(!id.is_empty() && ids.insert(id), "{method} {path}: {id}");
            }
        }
        let params = document["paths"]["/api/purchase-supplier-candidates"]["get"]["parameters"]
            .as_array()
            .unwrap();
        let sort = params.iter().find(|param| param["name"] == "sort").unwrap();
        assert_eq!(
            resolve_schema(&document, &sort["schema"])["enum"],
            json!(["price", "rating", "recent"])
        );
        let snapshot: Value =
            serde_json::from_str(&std::fs::read_to_string("docs/openapi.json").unwrap()).unwrap();
        assert!(
            snapshot == document,
            "请运行 cargo test --lib export_openapi_snapshot -- --ignored 更新离线契约"
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_deleted_account_errors_for_user_collection() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        for method in ["get", "post"] {
            let response = &document["paths"]["/api/users"][method]["responses"]["404"];
            assert_eq!(
                response["content"]["application/json"]["example"]["code"],
                40402
            );
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_the_same_pagination_contract_for_all_paginated_routes() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        for (method, path) in [
            ("get", "/api/users"),
            ("get", "/api/brands"),
            ("get", "/api/suppliers"),
            ("get", "/api/customers"),
            ("post", "/api/goods/search"),
            ("get", "/api/skus"),
            ("get", "/api/purchases"),
            ("get", "/api/purchase-orders"),
            ("get", "/api/purchase-supplier-candidates"),
            ("get", "/api/purchase-price-history"),
            ("get", "/api/suppliers/{id}/reviews"),
            ("get", "/api/suppliers/{id}/skus"),
            ("get", "/api/inventory/movements"),
        ] {
            let parameters = document["paths"][path][method]["parameters"]
                .as_array()
                .unwrap();
            for (name, default, maximum) in [("page", 1, None), ("page_size", 20, Some(100))] {
                let mut matches = parameters.iter().filter(|param| param["name"] == name);
                let param = matches
                    .next()
                    .unwrap_or_else(|| panic!("{path} 缺少 {name}"));
                assert!(matches.next().is_none(), "{path} 重复声明 {name}");
                assert_eq!(param["in"], "query", "{path} {name}");
                assert_eq!(param["required"], false, "{path} {name}");
                let schema = &param["schema"];
                assert_eq!(schema["type"], "integer", "{path} {name}");
                assert_eq!(schema["default"], default, "{path} {name}");
                assert_eq!(schema["minimum"], 1, "{path} {name}");
                assert_eq!(
                    schema.get("maximum"),
                    maximum.map(Value::from).as_ref(),
                    "{path} {name}"
                );
            }
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_sku_routes_filters_and_creation_contract() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        let paths = &document["paths"];
        for (method, path, success) in [
            ("get", "/api/goods/{id}/skus", "200"),
            ("get", "/api/skus", "200"),
            ("post", "/api/skus", "201"),
            ("get", "/api/skus/{id}", "200"),
            ("patch", "/api/skus/{id}", "200"),
            ("put", "/api/skus/{id}/status", "200"),
            ("delete", "/api/skus/{id}", "200"),
        ] {
            let operation = &paths[path][method];
            assert_eq!(operation["security"], json!([{ "bearer_auth": [] }]));
            assert!(operation["responses"][success].is_object());
        }
        let parameters = paths["/api/skus"]["get"]["parameters"].as_array().unwrap();
        assert_eq!(parameters.len(), 6);
        for field in [
            "goods_id",
            "status",
            "keyword",
            "available_for_new_reference",
            "page",
            "page_size",
        ] {
            assert!(parameters
                .iter()
                .any(|parameter| parameter["name"] == field && parameter["in"] == "query"));
        }
        let create = &paths["/api/skus"]["post"];
        let body = resolve_schema(
            &document,
            &create["requestBody"]["content"]["application/json"]["schema"],
        );
        assert_eq!(
            body["required"],
            json!([
                "goods_id",
                "expected_brand_id",
                "expected_goods_category_id",
                "name"
            ])
        );
        for field in [
            "goods_id",
            "expected_brand_id",
            "expected_goods_category_id",
        ] {
            assert_eq!(body["properties"][field]["format"], "uuid");
        }
        assert!(create["responses"]["201"]["headers"]["Location"].is_object());
        let properties = &document["components"]["schemas"]["SkuListItem"]["properties"];
        assert_eq!(properties["available_for_new_reference"]["type"], "boolean");
        assert!(properties.get("stat_unit").is_some());
        assert!(properties.get("unit").is_none());

        let archive_list = &paths["/api/goods/{id}/skus"]["get"];
        let parameters = archive_list["parameters"].as_array().unwrap();
        assert_eq!(parameters.len(), 1);
        assert_eq!(parameters[0]["name"], "id");
        assert_eq!(parameters[0]["in"], "path");
        let response = resolve_schema(
            &document,
            &archive_list["responses"]["200"]["content"]["application/json"]["schema"],
        );
        let data = resolve_schema(&document, &response["properties"]["data"]);
        assert_eq!(data["type"], "array");
        let archive_item = resolve_schema(&document, &data["items"]);
        assert!(archive_item["properties"].get("sale_price").is_some());
        assert!(properties.get("retail_price").is_some());
        assert!(properties.get("sale_price").is_none());
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_goods_routes_and_search_body() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        let paths = &document["paths"];
        for (method, path, success) in [
            ("post", "/api/goods/search", "200"),
            ("get", "/api/goods/options", "200"),
            ("get", "/api/goods/{id}", "200"),
            ("post", "/api/goods", "201"),
            ("patch", "/api/goods/{id}", "200"),
            ("put", "/api/goods/{id}/status", "200"),
            ("delete", "/api/goods/{id}", "200"),
        ] {
            let operation = &paths[path][method];
            assert_eq!(operation["security"], json!([{ "bearer_auth": [] }]));
            assert!(operation["responses"][success].is_object());
        }
        let search = &paths["/api/goods/search"]["post"];
        let query = search["parameters"].as_array().unwrap();
        assert_eq!(query.len(), 2);
        for field in ["page", "page_size"] {
            assert!(query
                .iter()
                .any(|parameter| parameter["name"] == field && parameter["in"] == "query"));
        }
        let body = resolve_schema(
            &document,
            &search["requestBody"]["content"]["application/json"]["schema"],
        );
        let properties = body["properties"].as_object().unwrap();
        assert_eq!(properties.len(), 5);
        for field in ["brand_ids", "goods_category_ids"] {
            assert_eq!(properties[field]["items"]["type"], "string");
            assert_eq!(properties[field]["items"]["format"], "uuid");
        }
        for field in ["keyword", "status", "stock_status"] {
            assert!(properties.contains_key(field));
        }
        let status = &paths["/api/goods/{id}/status"]["put"];
        let schema = resolve_schema(
            &document,
            &status["responses"]["200"]["content"]["application/json"]["schema"],
        );
        assert_eq!(
            resolve_schema(&document, &schema["properties"]["data"])["type"],
            "null"
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_customer_routes_filters_and_option_contract() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        let paths = &document["paths"];
        for (method, path, success) in [
            ("get", "/api/customers", "200"),
            ("get", "/api/customers/options", "200"),
            ("get", "/api/customers/{id}", "200"),
            ("post", "/api/customers", "201"),
            ("patch", "/api/customers/{id}", "200"),
            ("put", "/api/customers/{id}/status", "200"),
            ("delete", "/api/customers/{id}", "200"),
        ] {
            let operation = &paths[path][method];
            assert_eq!(operation["security"], json!([{ "bearer_auth": [] }]));
            assert!(operation["responses"][success].is_object());
        }
        let list = &paths["/api/customers"]["get"];
        let parameters = list["parameters"].as_array().unwrap();
        for field in ["keyword", "customer_type", "status", "page", "page_size"] {
            assert!(parameters
                .iter()
                .any(|parameter| parameter["name"] == field));
        }
        let options = &paths["/api/customers/options"]["get"];
        assert!(options["parameters"].is_null());
        let response = resolve_schema(
            &document,
            &options["responses"]["200"]["content"]["application/json"]["schema"],
        );
        let data = resolve_schema(&document, &response["properties"]["data"]);
        assert_eq!(data["type"], "array");
        let item = resolve_schema(&document, &data["items"]);
        let fields = item["properties"].as_object().unwrap();
        assert_eq!(fields.len(), 3);
        assert_eq!(fields["id"]["format"], "uuid");
        assert_eq!(fields["name"]["type"], "string");
        assert_eq!(
            resolve_schema(&document, &fields["customer_type"])["enum"],
            json!(["organization", "individual"])
        );
        let schemas = &document["components"]["schemas"];
        let contacts = &schemas["CustomerListItem"]["properties"]["contacts"];
        assert_eq!(contacts["maxItems"], 3);
        let contact = resolve_schema(&document, &contacts["items"]);
        assert!(contact["required"].is_null());
        assert_eq!(contact["properties"].as_object().unwrap().len(), 3);
        assert_eq!(
            paths["/api/customers"]["post"]["responses"]["409"]["content"]["application/json"]
                ["example"]["code"],
            40902
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_all_goods_category_routes_and_tree_schemas() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        let paths = &document["paths"];
        for (method, path, status) in [
            ("get", "/api/goods-categories", "200"),
            ("get", "/api/goods-categories/options", "200"),
            ("get", "/api/goods-categories/{id}", "200"),
            ("post", "/api/goods-categories", "201"),
            ("patch", "/api/goods-categories/{id}", "200"),
            ("put", "/api/goods-categories/{id}/status", "200"),
            ("delete", "/api/goods-categories/{id}", "200"),
        ] {
            let operation = &paths[path][method];
            assert_eq!(operation["security"], json!([{ "bearer_auth": [] }]));
            assert!(operation["responses"][status].is_object());
        }
        let schemas = &document["components"]["schemas"];
        let parent = &schemas["CreateGoodsCategoryParams"];
        assert!(parent["required"]
            .as_array()
            .unwrap()
            .contains(&json!("parent_id")));
        assert_eq!(parent["properties"]["parent_id"]["format"], "uuid");
        assert!(parent["properties"]["parent_id"]["type"]
            .as_array()
            .unwrap()
            .contains(&json!("null")));

        for name in [
            "CreateGoodsCategoryParams",
            "UpdateGoodsCategoryParams",
            "GoodsCategoryResponse",
        ] {
            let defaults = &schemas[name]["properties"]["default_skus"];
            assert_eq!(defaults["type"], "array");
            let item = resolve_schema(&document, &defaults["items"]);
            assert_eq!(item["required"], json!(["name"]));
            assert_eq!(item["properties"]["name"]["maxLength"], 50);
            assert_eq!(item["properties"]["model"]["maxLength"], 50);
        }
        assert!(!parent["required"]
            .as_array()
            .unwrap()
            .contains(&json!("default_skus")));
        assert!(schemas["UpdateGoodsCategoryParams"]["required"].is_null());

        for (path, schema, fields) in [
            ("/api/goods-categories", "GoodsCategoryTreeResponse", 6),
            (
                "/api/goods-categories/options",
                "GoodsCategoryOptionResponse",
                5,
            ),
        ] {
            let response = resolve_schema(
                &document,
                &paths[path]["get"]["responses"]["200"]["content"]["application/json"]["schema"],
            );
            let data = resolve_schema(&document, &response["properties"]["data"]);
            assert_eq!(data["type"], "array");
            let node = resolve_schema(&document, &data["items"]);
            assert_eq!(node["properties"].as_object().unwrap().len(), fields);
            assert_eq!(
                node["properties"]["children"]["items"]["$ref"],
                format!("#/components/schemas/{schema}")
            );
        }
        let create = &paths["/api/goods-categories"]["post"]["responses"];
        assert!(create["201"]["headers"]["Location"].is_object());
        let conflicts = &create["409"]["content"]["application/json"]["examples"];
        assert_eq!(conflicts["duplicate_name"]["value"]["code"], 40902);
        assert_eq!(conflicts["depth_limit"]["value"]["code"], 40907);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_association_options_as_arrays_of_ids_and_names() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        for path in ["/api/brands/options", "/api/suppliers/options"] {
            let operation = &document["paths"][path]["get"];
            assert_eq!(operation["security"], json!([{ "bearer_auth": [] }]));
            assert!(operation["parameters"].is_null());
            let response = resolve_schema(
                &document,
                &operation["responses"]["200"]["content"]["application/json"]["schema"],
            );
            let data = resolve_schema(&document, &response["properties"]["data"]);
            assert_eq!(data["type"], "array");
            let item = resolve_schema(&document, &data["items"]);
            let fields = item["properties"].as_object().unwrap();
            assert_eq!(fields.len(), 2);
            assert_eq!(fields["id"]["format"], "uuid");
            assert_eq!(fields["name"]["type"], "string");
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_supplier_filters_contact_limits_and_conflicts() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        let paths = &document["paths"];
        let list = &paths["/api/suppliers"]["get"];
        let parameters = list["parameters"].as_array().unwrap();
        for field in ["keyword", "status", "source", "page", "page_size"] {
            assert!(parameters
                .iter()
                .any(|parameter| parameter["name"] == field));
        }
        for (path, method, code) in [
            ("/api/suppliers", "post", 40902),
            ("/api/suppliers/{id}", "patch", 40902),
            ("/api/suppliers/{id}", "delete", 40903),
        ] {
            let operation = &paths[path][method];
            assert_eq!(operation["security"], json!([{ "bearer_auth": [] }]));
            assert_eq!(
                operation["responses"]["409"]["content"]["application/json"]["example"]["code"],
                code
            );
        }
        let schemas = &document["components"]["schemas"];
        let create = &schemas["CreateSupplierParams"]["properties"];
        assert_eq!(create["purchase_platform"]["maxLength"], 10);
        assert_eq!(create["shop_url"]["format"], "uri");
        assert_eq!(create["contacts"]["maxItems"], 5);
        let contact = resolve_schema(&document, &create["contacts"]["items"]);
        assert_eq!(contact["properties"].as_object().unwrap().len(), 2);
        assert_eq!(contact["properties"]["name"]["maxLength"], 10);
        assert_eq!(contact["properties"]["contact_info"]["maxLength"], 100);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_brand_routes_and_business_conflicts() {
    request::<App, _, _>(|server, _| async move {
        let document = server.get("/api-docs/openapi.json").await.json::<Value>();
        let paths = &document["paths"];
        for (path, method) in [
            ("/api/brands", "get"),
            ("/api/brands", "post"),
            ("/api/brands/{id}", "get"),
            ("/api/brands/{id}", "patch"),
            ("/api/brands/{id}", "delete"),
            ("/api/brands/{id}/status", "put"),
        ] {
            assert_eq!(
                paths[path][method]["security"],
                json!([{ "bearer_auth": [] }])
            );
        }

        for (path, method) in [("/api/brands", "post"), ("/api/brands/{id}", "patch")] {
            let conflict = &paths[path][method]["responses"]["409"];
            let examples = &conflict["content"]["application/json"]["examples"];
            assert_eq!(examples["duplicate_name"]["value"]["code"], 40902);
            assert_eq!(examples["duplicate_company_name"]["value"]["code"], 40902);
        }
        let deletion = &paths["/api/brands/{id}"]["delete"]["responses"]["409"];
        assert_eq!(
            deletion["content"]["application/json"]["example"]["code"],
            40903
        );
        assert!(
            paths["/api/brands"]["post"]["responses"]["201"]["headers"]["Location"].is_object()
        );
        let schemas = &document["components"]["schemas"];
        assert_eq!(
            schemas["BrandStatus"]["enum"],
            json!(["enabled", "disabled"])
        );
        let patch = &schemas["UpdateBrandParams"];
        assert!(patch["required"].is_null());
        assert_eq!(patch["properties"]["name"]["type"], "string");
        assert_eq!(
            patch["properties"]["company_name"]["type"],
            json!(["string", "null"])
        );
        assert_eq!(patch["properties"]["company_name"]["maxLength"], 100);
        assert_eq!(
            patch["properties"]["remark"]["type"],
            json!(["string", "null"])
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn serves_swagger_ui_and_the_auth_contract() {
    request::<App, _, _>(|server, _| async move {
        let swagger = server.get("/docs/").await;
        swagger.assert_status_ok();
        swagger.assert_text_contains("Swagger UI");
        let initializer = server.get("/docs/swagger-initializer.js").await;
        initializer.assert_status_ok();
        initializer.assert_text_contains("/api-docs/openapi.json");

        let response = server.get("/api-docs/openapi.json").await;
        response.assert_status_ok();
        let document = response.json::<Value>();
        assert_eq!(document["info"]["title"], "Anda ERP 接口文档");
        let tags = document["tags"].as_array().expect("OpenAPI tags");
        assert!(tags.iter().any(|tag| {
            tag["name"] == "用户认证" && tag["description"] == "账号登录及当前登录用户资料查询。"
        }));

        let login = &document["paths"]["/api/auth/login"]["post"];
        assert_eq!(login["tags"], json!(["用户认证"]));
        assert_eq!(login["summary"], "账号登录");
        assert_eq!(login["requestBody"]["description"], "登录账号的用户名和密码");
        assert_eq!(
            login["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/LoginParams"
        );
        assert!(login["security"].is_null());
        assert!(document["security"].is_null());

        let current = &document["paths"]["/api/auth/current"]["get"];
        assert_eq!(current["tags"], json!(["用户认证"]));
        assert_eq!(current["summary"], "查询当前用户");
        assert_eq!(current["responses"]["404"]["description"], "当前用户不存在");
        assert_eq!(current["security"], json!([{ "bearer_auth": [] }]));
        assert_eq!(
            document["components"]["securitySchemes"]["bearer_auth"],
            json!({
                "type": "http", "scheme": "bearer", "bearerFormat": "JWT",
                "description": "粘贴登录响应中的 `data.token`。Swagger UI 会自动加上 `Bearer` 前缀。"
            })
        );

        for (operation, specific_field) in [(login, "token"), (current, "nickname")] {
            let responses = &operation["responses"];
            let success = resolve_schema(
                &document,
                &responses["200"]["content"]["application/json"]["schema"],
            );
            assert_eq!(success["properties"]["code"]["type"], "integer");
            assert_eq!(success["properties"]["message"]["type"], "string");
            let required = success["required"].as_array().unwrap();
            for field in ["code", "message", "data"] {
                assert!(required.contains(&json!(field)));
            }
            let data = resolve_schema(&document, &success["properties"]["data"]);
            assert_eq!(data["properties"]["id"]["format"], "uuid");
            assert_eq!(data["properties"]["username"]["type"], "string");
            assert_eq!(data["properties"][specific_field]["type"], "string");
        }

        let login_responses = &login["responses"];
        let current_responses = &current["responses"];
        let validation = &login_responses["400"]["content"]["application/json"];
        assert_eq!(validation["examples"]["invalid_json"]["summary"], "JSON 语法错误");
        assert_eq!(validation["examples"]["invalid_parameters"]["summary"], "请求参数无效");
        assert_eq!(
            validation["examples"]["invalid_json"]["value"]["code"],
            40001
        );
        assert_eq!(
            validation["examples"]["invalid_parameters"]["value"]["code"],
            40002
        );
        let error = resolve_schema(&document, &validation["schema"]);
        assert_eq!(error["properties"]["code"]["type"], "integer");
        assert_eq!(
            resolve_schema(&document, &error["properties"]["data"])["type"],
            "null"
        );
        let required = error["required"].as_array().unwrap();
        for field in ["code", "message", "data"] {
            assert!(required.contains(&json!(field)));
        }
        assert!(login_responses["422"].is_null());
        for (responses, status, code) in [
            (login_responses, "401", 40101),
            (login_responses, "413", 41301),
            (login_responses, "415", 41501),
            (login_responses, "500", 50001),
            (current_responses, "401", 40102),
            (current_responses, "404", 40402),
            (current_responses, "500", 50001),
        ] {
            let content = &responses[status]["content"]["application/json"];
            assert_eq!(content["schema"], validation["schema"]);
            assert_eq!(content["example"]["code"], code);
            assert_eq!(
                content["example"].as_object().unwrap().get("data"),
                Some(&Value::Null)
            );
        }

        let paths = &document["paths"];
        for (method, path, summary, success) in [
            ("get", "/api/users", "分页查询用户", "200"),
            ("post", "/api/users", "新增用户", "201"),
            ("get", "/api/users/{id}", "查询用户资料", "200"),
            ("patch", "/api/users/{id}", "编辑用户", "200"),
            ("delete", "/api/users/{id}", "删除用户", "200"),
            ("put", "/api/users/{id}/status", "设置用户状态", "200"),
            ("put", "/api/users/{id}/password", "设置用户密码", "200"),
        ] {
            let operation = &paths[path][method];
            assert_eq!(operation["tags"], json!(["用户管理"]));
            assert_eq!(operation["summary"], summary);
            assert!(operation["responses"][success].is_object());
            assert_eq!(operation["security"], json!([{ "bearer_auth": [] }]));
        }
        for (method, path, schema) in [
            ("post", "/api/users", "CreateUserParams"),
            ("patch", "/api/users/{id}", "UpdateUserParams"),
            ("put", "/api/users/{id}/status", "SetStatusParams"),
            ("put", "/api/users/{id}/password", "SetPasswordParams"),
        ] {
            let body = &paths[path][method]["requestBody"]["content"]["application/json"]["schema"];
            assert_eq!(body["$ref"], format!("#/components/schemas/{schema}"));
        }
        let schemas = &document["components"]["schemas"];
        for (schema, field) in [
            ("LoginParams", "password"),
            ("CreateUserParams", "password"),
            ("SetPasswordParams", "old_password"),
            ("SetPasswordParams", "new_password"),
        ] {
            let password = &schemas[schema]["properties"][field];
            assert_eq!(password["format"], "password");
            assert_eq!(password["writeOnly"], true);
        }
        let user_response = schemas["UserResponse"]["properties"].as_object().unwrap();
        for field in ["id", "username", "nickname", "role", "status", "created_at", "updated_at"] {
            assert!(user_response.contains_key(field));
        }
        assert_eq!(user_response.len(), 7);
        for field in ["created_at", "updated_at"] {
            assert_eq!(user_response[field]["type"], "string");
            assert_eq!(user_response[field]["example"], "2026-11-25 14:31:44");
            assert!(user_response[field].get("format").is_none());
        }
        assert_eq!(schemas["UserRole"]["enum"], json!(["super_admin", "admin", "user"]));
        assert_eq!(schemas["UserStatus"]["enum"], json!(["enabled", "disabled"]));
        let create = &paths["/api/users"]["post"]["responses"];
        assert!(create["201"]["headers"]["Location"].is_object());
        assert_eq!(create["400"]["content"]["application/json"]["example"]["code"], 40002);
        assert_eq!(create["409"]["content"]["application/json"]["example"]["code"], 40902);
        let delete = &paths["/api/users/{id}"]["delete"]["responses"];
        assert_eq!(delete["409"]["content"]["application/json"]["example"]["code"], 40903);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_purchase_operations_and_draft_creation() {
    request::<App, _, _>(|server, _| async move {
        let doc = server.get("/api-docs/openapi.json").await.json::<Value>();
        let paths = &doc["paths"];
        for (method, path) in [
            ("get", "/api/purchases"),
            ("post", "/api/purchases"),
            ("get", "/api/purchases/{id}"),
            ("put", "/api/purchases/{id}"),
            ("get", "/api/purchases/{id}/preview"),
            ("post", "/api/purchases/{id}/confirmations"),
            ("get", "/api/purchase-orders"),
            ("get", "/api/purchase-orders/{id}"),
            ("put", "/api/purchase-orders/{id}/review"),
            ("get", "/api/suppliers/{id}/rating"),
            ("post", "/api/purchase-supplier-matches/search"),
            ("get", "/api/purchase-supplier-candidates"),
            ("get", "/api/purchase-price-history"),
            ("get", "/api/suppliers/{id}/reviews"),
            ("get", "/api/suppliers/{id}/skus"),
            ("post", "/api/suppliers/{id}/skus"),
        ] {
            let op = &paths[path][method];
            assert_eq!(
                op["security"],
                json!([{"bearer_auth":[]}]),
                "{method} {path}"
            );
            let success = if (method, path) == ("post", "/api/purchases") {
                "201"
            } else {
                "200"
            };
            for status in [success, "400", "401"] {
                assert!(
                    op["responses"][status].is_object(),
                    "{method} {path} {status}"
                );
            }
        }
        let create = &paths["/api/purchases"]["post"];
        assert!(create["parameters"].as_array().is_none_or(Vec::is_empty));
        assert!(create["responses"].get("200").is_none());
        assert!(create["requestBody"]["content"]["application/json"].is_object());
        assert!(paths["/api/purchase-orders/{id}/review"]["put"]["responses"]["403"].is_object());
        assert_eq!(
            doc["components"]["schemas"]["ReviewInput"]["properties"]["comment"]["maxLength"],
            500
        );
        let filters = paths["/api/suppliers/{id}/reviews"]["get"]["parameters"]
            .as_array()
            .unwrap();
        for name in ["score", "only_commented", "sku_code"] {
            assert!(filters.iter().any(|param| param["name"] == name));
        }
    })
    .await;
}

#[tokio::test]
#[serial]
async fn documents_inventory_routes_and_stock_status_contract() {
    request::<App, _, _>(|server, _| async move {
        let doc = server.get("/api-docs/openapi.json").await.json::<Value>();
        let paths = &doc["paths"];
        for (method, path, success) in [
            ("get", "/api/goods/{id}/inventory", "200"),
            ("get", "/api/inventory/skus/{sku_code}", "200"),
            ("get", "/api/inventory/movements", "200"),
            ("post", "/api/inventory/movements", "201"),
        ] {
            let op = &paths[path][method];
            assert_eq!(
                op["security"],
                json!([{"bearer_auth": []}]),
                "{method} {path}"
            );
            for status in [success, "400", "401"] {
                assert!(
                    op["responses"][status].is_object(),
                    "{method} {path} {status}"
                );
            }
        }
        assert_eq!(
            paths["/api/inventory/movements"]["post"]["responses"]["409"]["content"]
                ["application/json"]["example"]["code"],
            40933
        );
        assert_eq!(
            doc["components"]["schemas"]["StockStatus"]["enum"],
            json!(["out_of_stock", "shortage", "low", "sufficient"])
        );
        let sku_props = &doc["components"]["schemas"]["SkuListItem"]["properties"];
        for field in [
            "stock_baseline",
            "retail_price",
            "total_stock",
            "stock_status",
        ] {
            assert!(sku_props.get(field).is_some(), "SkuListItem 缺少 {field}");
        }
        assert!(
            sku_props.get("sale_price").is_none(),
            "SkuListItem 不得暴露内部 sale_price"
        );
        let goods_sku_props = &doc["components"]["schemas"]["GoodsListSkuItem"]["properties"];
        assert!(goods_sku_props.get("retail_price").is_some());
        assert!(
            goods_sku_props.get("sale_price").is_none(),
            "GoodsListSkuItem 不得暴露内部 sale_price"
        );
        for detail_schema in [
            "GoodsSkuItem",
            "SkuResponse",
            "GoodsInventorySkuResponse",
            "SkuInventoryResponse",
        ] {
            let schema = &doc["components"]["schemas"][detail_schema];
            let has_prop = |name: &str| {
                schema["properties"].get(name).is_some()
                    || schema["allOf"].as_array().is_some_and(|parts| {
                        parts.iter().any(|part| {
                            resolve_schema(&doc, part)["properties"].get(name).is_some()
                        })
                    })
            };
            assert!(
                has_prop("retail_price"),
                "{detail_schema} 缺少 retail_price"
            );
            assert!(has_prop("sale_price"), "{detail_schema} 缺少 sale_price");
        }
        let goods_props = &doc["components"]["schemas"]["GoodsListItem"]["properties"];
        for field in ["track_production_month", "total_stock", "skus"] {
            assert!(
                goods_props.get(field).is_some(),
                "GoodsListItem 缺少 {field}"
            );
        }
    })
    .await;
}
