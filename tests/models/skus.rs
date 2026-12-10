use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use migration::{Migrator, MigratorTrait};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde_json::{json, Value};
use serial_test::serial;
use uuid::Uuid;

#[tokio::test]
#[serial]
async fn migration_preserves_existing_goods_and_expands_codes_past_six_digits() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let offset = Migrator::migrations()
        .iter()
        .rev()
        .position(|migration| migration.name() == "m20261210_152214_skus")
        .expect("registered SKU migration");
    Migrator::down(db, Some(u32::try_from(offset + 1).unwrap()))
        .await
        .unwrap();
    let objects_removed: bool = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT to_regclass('skus') IS NULL AND to_regclass('sku_code_seq') IS NULL
                AND to_regtype('sku_status') IS NULL AS removed",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "removed")
        .unwrap();
    assert!(objects_removed);

    let [root, node, brand, goods_id] = std::array::from_fn(|_| Uuid::now_v7());
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "WITH root AS (
             INSERT INTO goods_categories (id, name, node_type, code)
             VALUES ($1, '消防物资', 'category', 'C00001') RETURNING id
         ), node AS (
             INSERT INTO goods_categories (id, parent_id, name, node_type, code, stat_unit)
             SELECT $2, root.id, '消防水带', 'goods', 'C00001-00002', '条' FROM root RETURNING id
         ), brand AS (
             INSERT INTO brands (id, name) VALUES ($3, '安达') RETURNING id
         )
         INSERT INTO goods (id, brand_id, goods_category_id)
         SELECT $4, brand.id, node.id FROM brand CROSS JOIN node",
        [root, node, brand, goods_id].map(Into::into),
    ))
    .await
    .unwrap();
    Migrator::up(db, None).await.unwrap();
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT goods.code, node.default_skus,
                NOT EXISTS (SELECT 1 FROM skus WHERE goods_id = $1) AS has_no_skus
         FROM goods JOIN goods_categories AS node ON node.id = goods.goods_category_id
         WHERE goods.id = $1",
            [goods_id.into()],
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get::<String>("", "code").unwrap(), "G00001");
    assert!(row.try_get::<bool>("", "has_no_skus").unwrap());
    assert_eq!(row.try_get::<Value>("", "default_skus").unwrap(), json!([]));

    db.execute_unprepared("SELECT setval('sku_code_seq', 999999, false)")
        .await
        .unwrap();
    for (name, expected_code) in [("DN65", "SKU999999"), ("DN50", "SKU1000000")] {
        let sku = db.query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO skus (id, goods_id, name) VALUES ($1, $2, $3) RETURNING code, status::text",
            [Uuid::now_v7().into(), goods_id.into(), name.into()],
        )).await.unwrap().unwrap();
        assert_eq!(sku.try_get::<String>("", "code").unwrap(), expected_code);
        assert_eq!(sku.try_get::<String>("", "status").unwrap(), "enabled");
    }
}
