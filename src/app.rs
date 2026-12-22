//! Loco 应用入口，负责启动、注册路由和任务，以及数据库生命周期钩子。

use async_trait::async_trait;
use axum::{middleware, Router};
use loco_rs::{
    app::{AppContext, Hooks},
    bgworker::Queue,
    boot::{create_app, BootResult, StartMode},
    config::Config,
    controller::AppRoutes,
    db::{self, truncate_table},
    environment::Environment,
    task::Tasks,
    Result,
};
use migration::Migrator;
use std::path::Path;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::{
    controllers, database::test_guard, http::ApiDoc, tasks, views::response::normalize_api_errors,
};

pub struct App;
#[async_trait]
impl Hooks for App {
    fn app_name() -> &'static str {
        env!("CARGO_CRATE_NAME")
    }

    fn app_version() -> String {
        format!(
            "{} ({})",
            env!("CARGO_PKG_VERSION"),
            option_env!("BUILD_SHA")
                .or(option_env!("GITHUB_SHA"))
                .unwrap_or("dev")
        )
    }

    fn init_logger(ctx: &AppContext) -> Result<bool> {
        if let Some(appender) = ctx
            .config
            .logger
            .file_appender
            .as_ref()
            .filter(|appender| appender.enable)
        {
            // Loco 的滚动写入器会先扫描日志目录，再创建当天的日志文件。
            std::fs::create_dir_all(appender.dir.as_deref().unwrap_or("./logs"))?;
        }
        Ok(false)
    }

    async fn load_config(environment: &Environment) -> Result<Config> {
        let config = environment.load()?;
        // Loco CLI 加载配置后直接建立应用上下文，因此此处也需要校验测试库目标。
        if *environment == Environment::Test {
            test_guard::check(&config.database.uri)?;
        }
        Ok(config)
    }

    async fn boot(
        mode: StartMode,
        environment: &Environment,
        config: Config,
    ) -> Result<BootResult> {
        // create_app 可能在启动过程中重建、迁移或清空数据库。
        if *environment == Environment::Test {
            test_guard::check(&config.database.uri)?;
        }
        create_app::<Self, Migrator>(mode, environment, config).await
    }

    async fn before_routes(_ctx: &AppContext) -> Result<Router<AppContext>> {
        Ok(Router::new()
            .merge(SwaggerUi::new("/docs").url("/api-docs/openapi.json", ApiDoc::openapi())))
    }

    fn routes(_ctx: &AppContext) -> AppRoutes {
        AppRoutes::with_default_routes() // 在下方注册控制器路由
            .add_route(controllers::inventory::routes())
            .add_route(controllers::purchases::routes())
            .add_route(controllers::skus::routes())
            .add_route(controllers::goods::routes())
            .add_route(controllers::customers::routes())
            .add_route(controllers::goods_categories::routes())
            .add_route(controllers::suppliers::routes())
            .add_route(controllers::brands::routes())
            .add_route(controllers::users::routes())
            .add_route(controllers::auth::routes())
    }

    async fn after_routes(router: Router, _ctx: &AppContext) -> Result<Router> {
        Ok(router.layer(middleware::from_fn(normalize_api_errors)))
    }

    async fn connect_workers(_ctx: &AppContext, _queue: &Queue) -> Result<()> {
        Ok(())
    }

    fn register_tasks(tasks: &mut Tasks) {
        // tasks-inject（Loco 生成器会在此行上方注册任务，请保留此标记。）
        tasks.register(tasks::user_create::UserCreate);
    }
    async fn truncate(ctx: &AppContext) -> Result<()> {
        use crate::models::_entities::{
            brands::Entity as Brand, customers::Entity as Customer, goods::Entity as Goods,
            goods_categories::Entity as GoodsCategory,
            inventory_balances::Entity as InventoryBalances,
            inventory_movements::Entity as InventoryMovements,
            purchase_lines::Entity as PurchaseLines, purchase_orders::Entity as PurchaseOrders,
            purchase_supplier_reviews::Entity as PurchaseSupplierReviews,
            purchases::Entity as Purchases, skus::Entity as Sku,
            supplier_skus::Entity as SupplierSkus, suppliers::Entity as Supplier,
            users::Entity as User,
        };

        truncate_table(&ctx.db, InventoryMovements).await?;
        truncate_table(&ctx.db, InventoryBalances).await?;
        truncate_table(&ctx.db, Purchases).await?;
        truncate_table(&ctx.db, PurchaseOrders).await?;
        truncate_table(&ctx.db, PurchaseLines).await?;
        truncate_table(&ctx.db, PurchaseSupplierReviews).await?;
        truncate_table(&ctx.db, SupplierSkus).await?;
        truncate_table(&ctx.db, Sku).await?;
        truncate_table(&ctx.db, Goods).await?;
        truncate_table(&ctx.db, GoodsCategory).await?;
        truncate_table(&ctx.db, Customer).await?;
        truncate_table(&ctx.db, Supplier).await?;
        truncate_table(&ctx.db, Brand).await?;
        truncate_table(&ctx.db, User).await?;
        Ok(())
    }
    async fn seed(ctx: &AppContext, base: &Path) -> Result<()> {
        use crate::models::_entities::users::ActiveModel;

        db::seed::<ActiveModel>(&ctx.db, &base.join("users.yaml").display().to_string()).await?;
        Ok(())
    }
}
