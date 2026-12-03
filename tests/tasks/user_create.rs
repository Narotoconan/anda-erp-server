use anda_erp_api::app::App;
use loco_rs::{hash, testing::prelude::*};
use serde_json::{json, Value};
use serial_test::serial;

use crate::support::{create_account, AccountRow, PASSWORD};

#[tokio::test]
#[serial]
async fn can_bootstrap_a_super_admin() {
    request::<App, _, _>(|server, ctx| async move {
        create_account(&ctx, "root_admin", "Test Admin", PASSWORD, "super_admin")
            .await
            .unwrap();

        let user = AccountRow::by_username(&ctx.db, "root_admin").await;
        assert_eq!(user.nickname, "Test Admin");
        assert_eq!(user.role, "super_admin");
        assert_eq!(user.status, "enabled");
        assert_eq!(user.id.get_version_num(), 7);
        assert_ne!(user.password_hash, PASSWORD);
        assert!(hash::verify_password(PASSWORD, &user.password_hash));

        let login = server
            .post("/api/auth/login")
            .json(&json!({"username": " ROOT_ADMIN ", "password": PASSWORD}))
            .await;
        login.assert_status_ok();
        assert_eq!(login.json::<Value>()["data"]["id"], user.id.to_string());
    })
    .await;
}

#[tokio::test]
#[serial]
async fn task_rejects_an_existing_username() {
    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();

    let error = create_account(&boot.app_context, " USER1 ", "Test", PASSWORD, "user")
        .await
        .expect_err("reject duplicate username");
    assert_eq!(error.to_string(), "Username already exists");
}
