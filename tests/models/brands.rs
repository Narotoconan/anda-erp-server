use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use migration::{Migrator, MigratorTrait};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serial_test::serial;
use uuid::Uuid;

#[tokio::test]
#[serial]
async fn brand_migrations_roll_back_expand_codes_and_document_existing_rows() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;

    let offset = Migrator::migrations()
        .iter()
        .rev()
        .position(|migration| migration.name() == "m20261126_135840_brands")
        .expect("registered brands creation migration");
    Migrator::down(db, Some(u32::try_from(offset + 1).unwrap()))
        .await
        .unwrap();
    let objects_removed: bool = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT to_regclass('brands') IS NULL AND to_regclass('brands_code_seq') IS NULL
                    AND to_regtype('brand_status') IS NULL AS removed",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "removed")
        .unwrap();
    assert!(objects_removed);
    Migrator::up(db, Some(1)).await.unwrap();

    db.execute_unprepared("SELECT setval('brands_code_seq', 99999, false)")
        .await
        .unwrap();
    for (name, expected_code) in [("金盾", "B99999"), ("洪湖", "B100000")] {
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "INSERT INTO brands (id, name) VALUES ($1, $2) RETURNING code, status::text",
                [Uuid::now_v7().into(), name.into()],
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.try_get::<String>("", "code").unwrap(), expected_code);
        assert_eq!(row.try_get::<String>("", "status").unwrap(), "enabled");
    }

    // 注释迁移和新增可选字段要能应用到已建表且已有品牌的数据库。
    Migrator::up(db, None).await.unwrap();
    let metadata = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT obj_description('brands'::regclass, 'pg_class') AS table_comment,
                    count(col_description(attrelid, attnum)) AS documented_columns,
                    (SELECT count(*) FROM brands WHERE company_name IS NULL) AS preserved_brands
             FROM pg_attribute
             WHERE attrelid = 'brands'::regclass AND attnum > 0 AND NOT attisdropped",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        metadata.try_get::<String>("", "table_comment").unwrap(),
        "货物品牌资料"
    );
    assert_eq!(
        metadata.try_get::<i64>("", "documented_columns").unwrap(),
        9
    );
    assert_eq!(metadata.try_get::<i64>("", "preserved_brands").unwrap(), 2);
}
