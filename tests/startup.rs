//! 使用真实 Loco CLI 和隔离配置验证破坏性命令的前置拒绝行为。

use std::{fs, process::Command};

use uuid::Uuid;

#[test]
fn cli_rejects_missing_target_and_an_overridden_database_before_reset() {
    let folder = std::env::temp_dir().join(format!("anda-erp-startup-{}", Uuid::now_v7()));
    fs::create_dir(&folder).unwrap();
    let config = folder.join("test.yaml");
    let local = folder.join("test.local.yaml");
    fs::write(&config, include_str!("../config/test.yaml")).unwrap();

    // 使用模拟连接地址并隔离环境变量，覆盖合并配置后的实际判断。
    let mut command = Command::new(env!("CARGO_BIN_EXE_anda_erp_api-cli"));
    command
        .args(["db", "-e", "test", "reset"])
        .env("LOCO_CONFIG_FOLDER", &folder)
        .env(
            "DATABASE_URL",
            "postgres://test:synthetic-secret@127.0.0.1:1/approved_test",
        )
        .env("DB_CONNECT_TIMEOUT", "100")
        .env_remove("TEST_DB_TARGET");
    let missing = command.output();
    fs::write(
        &local,
        "database:\n  uri: postgres://test:synthetic-secret@127.0.0.1:1/other_database\n",
    )
    .unwrap();
    let overridden = command
        .env("TEST_DB_TARGET", "127.0.0.1:1/approved_test")
        .output();

    fs::remove_file(&local).unwrap();
    fs::remove_file(&config).unwrap();
    fs::remove_dir(&folder).unwrap();

    for (result, reason) in [
        (missing, "TEST_DB_TARGET is required"),
        (
            overridden,
            "effective database does not match TEST_DB_TARGET",
        ),
    ] {
        let output = result.unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains(&format!("Test database refused: {reason}")),
            "{error}"
        );
        assert!(!error.contains("synthetic-secret"));
    }
}
