mod association_options;
mod auth;
mod brands;
mod customers;
mod goods;
mod goods_categories;
mod inventory;
mod openapi;
mod purchases;
mod sku_defaults;
mod skus;
mod suppliers;
mod support;
mod users;
mod validation;

use crate::support::{insert_user, PASSWORD};

macro_rules! login {
    ($server:expr, $username:expr, $password:expr) => {{
        let response = $server
            .post("/api/auth/login")
            .json(&serde_json::json!({ "username": $username, "password": $password }))
            .await;
        response.assert_status_ok();
        response.json::<serde_json::Value>()["data"]["token"]
            .as_str()
            .unwrap()
            .to_owned()
    }};
}

macro_rules! assert_api_error {
    ($response:expr, $status:literal, $code:literal) => {{
        let response = &$response;
        assert_eq!(response.status_code(), $status, "{}", response.text());
        response.assert_header(axum::http::header::CONTENT_TYPE, "application/json");
        let body: serde_json::Value = response.json();
        let fields = body.as_object().expect("JSON response object");
        assert_eq!(body["code"], $code);
        assert!(body["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty()));
        assert_eq!(fields.get("data"), Some(&serde_json::Value::Null));
        assert_eq!(fields.len(), 3);
    }};
}

use {assert_api_error, login};
