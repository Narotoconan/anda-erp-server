use anda_erp_api::app::App;
use loco_rs::testing::prelude::*;
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serial_test::serial;

#[tokio::test]
#[serial]
async fn application_columns_have_database_comments() {
    let boot = boot_test::<App>().await.unwrap();
    let columns = boot
        .app_context
        .db
        .query_all_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT format('%I.%I.%I', n.nspname, c.relname, a.attname) AS column_name,
                    col_description(c.oid, a.attnum) AS column_comment
             FROM pg_class AS c
             JOIN pg_namespace AS n ON n.oid = c.relnamespace
             JOIN pg_attribute AS a ON a.attrelid = c.oid
             WHERE c.relkind IN ('r', 'p') AND a.attnum > 0 AND NOT a.attisdropped
                   AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
                   AND (n.nspname, c.relname) <> ('public', 'seaql_migrations')
                   AND NOT EXISTS (
                       SELECT 1 FROM pg_depend AS d
                       WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e'
                   )
             ORDER BY n.nspname, c.relname, a.attnum",
        ))
        .await
        .unwrap();

    let mut missing = Vec::new();
    for column in columns {
        let comment: Option<String> = column.try_get("", "column_comment").unwrap();
        if comment
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        {
            missing.push(column.try_get::<String>("", "column_name").unwrap());
        }
    }
    assert!(
        missing.is_empty(),
        "以下字段缺少数据库注释\n{}",
        missing.join("\n")
    );
}
