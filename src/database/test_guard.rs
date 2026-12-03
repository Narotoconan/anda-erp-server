//! 在 Loco 测试环境建立连接前校验数据库目标，保护重建、迁移和清表入口。

use url::Url;

const UNSAFE_URI: &str =
    "connection URL must specify an unambiguous PostgreSQL host, port and database without options";

/// 比较实际生效的连接配置和独立声明的测试数据库目标。
pub fn check(uri: &str) -> loco_rs::Result<()> {
    let declared = std::env::var("TEST_DB_TARGET").ok();
    validate(uri, declared.as_deref())
        .and_then(|()| {
            // SQLx 还会从环境读取主机地址和启动选项，目标声明需排除这些覆盖途径。
            if std::env::var_os("PGHOSTADDR").is_some() || std::env::var_os("PGOPTIONS").is_some() {
                Err("PGHOSTADDR and PGOPTIONS must be unset")
            } else {
                Ok(())
            }
        })
        .map_err(|reason| loco_rs::Error::string(&format!("Test database refused: {reason}")))
}

fn validate(uri: &str, declared: Option<&str>) -> Result<(), &'static str> {
    let declared = declared.ok_or("TEST_DB_TARGET is required")?;
    let expected = Url::parse(&format!("postgres://{declared}"))
        .ok()
        .filter(|url| {
            url.username().is_empty()
                && url.password().is_none()
                && url.as_str().strip_prefix("postgres://") == Some(declared)
        })
        .and_then(|url| target(&url))
        .ok_or("TEST_DB_TARGET must have format host:port/database")?;
    if uri.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(UNSAFE_URI);
    }
    let actual = target(&Url::parse(uri).map_err(|_| UNSAFE_URI)?).ok_or(UNSAFE_URI)?;
    if expected != actual {
        return Err("effective database does not match TEST_DB_TARGET");
    }
    Ok(())
}

fn target(url: &Url) -> Option<(String, u16, String)> {
    // 仅接受一个明确的 TCP 目标。连接参数可覆盖 URI 中的主机、端口或数据库。
    if !matches!(url.scheme(), "postgres" | "postgresql")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let port = url.port().filter(|port| *port != 0)?;
    let database = url.path().strip_prefix('/')?;
    // 避免多个主机、编码后的套接字路径和可能被 PostgreSQL 截断的库名。
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c))
        || database.is_empty()
        || database.len() > 63
        || !database
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
    {
        return None;
    }
    Some((host.to_ascii_lowercase(), port, database.to_owned()))
}

#[cfg(test)]
mod tests {
    use loco_rs::{app::Hooks, boot::StartMode, environment::Environment};

    use crate::app::App;

    use super::{validate, UNSAFE_URI};

    #[test]
    fn checks_effective_target_without_disclosing_credentials() {
        let allowed = Some("localhost:5432/postgres_test");
        let uri = "postgres://test:secret@localhost:5432/postgres_test";
        assert_eq!(validate(uri, allowed), Ok(()));
        assert_eq!(validate(uri, None), Err("TEST_DB_TARGET is required"));
        assert_eq!(
            validate("postgres://test:secret@localhost:5432/overridden", allowed),
            Err("effective database does not match TEST_DB_TARGET")
        );
        for invalid in [
            "not-a-url",
            "postgres://localhost/postgres_test",
            "postgres://localhost:5432",
            "postgres://%2Ftmp:5432/postgres_test",
            "postgres://localhost,other:5432/postgres_test",
            "postgres://localhost:5432/postgres_test?dbname=other",
            "postgres://localhost:5432/postgres_test?hostaddr=192.0.2.1",
        ] {
            assert_eq!(validate(invalid, allowed), Err(UNSAFE_URI));
        }
    }

    #[tokio::test]
    async fn app_boot_refuses_ambiguous_effective_config_before_connecting() {
        let mut config = Environment::Test.load().unwrap();
        config.database.uri =
            "postgres://test:private@127.0.0.1:1/test?dbname=overridden".to_owned();
        let error = match App::boot(StartMode::ServerOnly, &Environment::Test, config).await {
            Ok(_) => panic!("ambiguous database configuration was accepted"),
            Err(error) => error.to_string(),
        };
        assert!(error.starts_with("Test database refused:"), "{error}");
        assert!(!error.contains("private"));
    }
}
