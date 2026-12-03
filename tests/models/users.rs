use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use migration::{Migrator, MigratorTrait};
use sea_orm::ConnectionTrait;
use serial_test::serial;

use crate::support::AccountRow;

#[tokio::test]
#[serial]
async fn migrates_existing_accounts_without_losing_credentials_or_timestamps() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let redesign_offset = Migrator::migrations()
        .iter()
        .rev()
        .position(|migration| migration.name() == "m20261124_152156_redesign_users")
        .expect("registered users redesign migration");
    let steps = u32::try_from(redesign_offset + 1).unwrap();
    // 回退到用户表改造之前，以旧表结构写入代表性的历史账号。
    Migrator::down(db, Some(steps)).await.unwrap();
    db.execute_unprepared(
        r"INSERT INTO users (pid, email, name, password, created_at, updated_at)
         VALUES
            ('018bc387-2895-75d0-9d7f-d0af1d793010', 'one@example.test', U&'\3000Alice\00A0', 'test-hash-one',
             '2024-01-01T00:00:00Z', '2024-01-02T00:00:00Z'),
            ('018bc387-2895-75d0-9d7f-d0af1d793011', 'two@example.test', 'alice', 'test-hash-two',
             '2024-01-01T00:00:00Z', '2024-01-02T00:00:00Z'),
            ('77c6a24c-9df1-46db-82d4-1179b4b5d281', 'three@example.test', 'Legacy', 'test-hash-three',
             '2024-01-01T00:00:00Z', '2024-01-02T00:00:00Z'),
            ('018bc387-2895-75d0-9d7f-d0af1d793012', 'four@example.test', U&'Old\0009Name', 'test-hash-four',
             '2024-01-01T00:00:00Z', '2024-01-02T00:00:00Z')",
    )
    .await
    .unwrap();
    Migrator::up(db, None).await.unwrap();

    let alice = AccountRow::by_username(db, "Alice").await;
    assert_eq!(alice.id.to_string(), "018bc387-2895-75d0-9d7f-d0af1d793010");
    assert_eq!(alice.nickname, "Alice");
    assert_eq!(alice.role, "user");
    assert_eq!(alice.password_hash, "test-hash-one");
    assert_eq!(alice.created_at.to_rfc3339(), "2024-01-01T00:00:00+00:00");
    assert_eq!(alice.updated_at.to_rfc3339(), "2024-01-02T00:00:00+00:00");
    let duplicate =
        AccountRow::by_username(db, "legacy-018bc387-2895-75d0-9d7f-d0af1d793011").await;
    assert_eq!(duplicate.password_hash, "test-hash-two");
    let legacy = AccountRow::by_username(db, "Legacy").await;
    assert_eq!(legacy.id.get_version_num(), 7);
    let invalid_name =
        AccountRow::by_username(db, "legacy-018bc387-2895-75d0-9d7f-d0af1d793012").await;
    assert_eq!(invalid_name.nickname, "Old\tName");
}
