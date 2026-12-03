use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use migration::{Migrator, MigratorTrait};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serial_test::serial;
use uuid::Uuid;

#[tokio::test]
#[serial]
async fn supplier_migration_rolls_back_and_numbers_expand_past_five_digits() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let offset = Migrator::migrations()
        .iter()
        .rev()
        .position(|migration| migration.name() == "m20261128_155507_suppliers")
        .unwrap();
    Migrator::down(db, Some(u32::try_from(offset + 1).unwrap()))
        .await
        .unwrap();
    let removed = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT to_regclass('suppliers') IS NULL
                 AND to_regclass('suppliers_code_seq') IS NULL
                 AND to_regtype('supplier_status') IS NULL
                 AND to_regtype('supplier_source') IS NULL AS removed",
        ))
        .await
        .unwrap()
        .unwrap();
    assert!(removed.try_get::<bool>("", "removed").unwrap());
    Migrator::up(db, None).await.unwrap();

    db.execute_unprepared("SELECT setval('suppliers_code_seq', 99999, false)")
        .await
        .unwrap();
    for (name, expected) in [("区域货源", "S99999"), ("直供货源", "S100000")] {
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "INSERT INTO suppliers (id, name, source) VALUES ($1, $2, 'other')
                 RETURNING code, status::text, contacts",
                [Uuid::now_v7().into(), name.into()],
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.try_get::<String>("", "code").unwrap(), expected);
        assert_eq!(row.try_get::<String>("", "status").unwrap(), "enabled");
        assert_eq!(
            row.try_get::<serde_json::Value>("", "contacts").unwrap(),
            serde_json::json!([])
        );
    }
}
