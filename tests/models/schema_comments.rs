use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serial_test::serial;

#[tokio::test]
#[serial]
async fn application_tables_and_columns_have_database_comments() {
    let boot = boot_test::<App>().await.unwrap();
    let objects = boot
        .app_context
        .db
        .query_all_raw(Statement::from_string(
            DbBackend::Postgres,
            "WITH app_tables AS (
                 SELECT c.oid, format('%I.%I', n.nspname, c.relname) AS table_name
                 FROM pg_class AS c
                 JOIN pg_namespace AS n ON n.oid = c.relnamespace
                 WHERE c.relkind IN ('r', 'p')
                     AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
                     AND (n.nspname, c.relname) <> ('public', 'seaql_migrations')
                     AND NOT EXISTS (
                         SELECT 1 FROM pg_depend AS d
                         WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e'
                     )
             )
             SELECT table_name AS object_name, obj_description(oid, 'pg_class') AS object_comment
             FROM app_tables
             UNION ALL
             SELECT format('%s.%I', t.table_name, a.attname), col_description(t.oid, a.attnum)
             FROM app_tables AS t
             JOIN pg_attribute AS a ON a.attrelid = t.oid
             WHERE a.attnum > 0 AND NOT a.attisdropped
             ORDER BY object_name",
        ))
        .await
        .unwrap();

    let mut missing = Vec::new();
    for object in objects {
        let comment: Option<String> = object.try_get("", "object_comment").unwrap();
        if comment
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        {
            missing.push(object.try_get::<String>("", "object_name").unwrap());
        }
    }
    assert!(
        missing.is_empty(),
        "以下表或字段缺少数据库注释\n{}",
        missing.join("\n")
    );
}
