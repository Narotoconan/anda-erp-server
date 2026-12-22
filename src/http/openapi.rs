//! 注册全应用的接口文档和统一的 Bearer 鉴权配置。

use utoipa::{
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
    Modify, OpenApi,
};

use crate::controllers::{
    auth, brands, customers, goods, goods_categories, inventory, purchases, skus, suppliers, users,
};

#[derive(OpenApi)]
#[openapi(
    info(title = "Anda ERP 接口文档"),
    components(schemas(crate::modules::purchases::CandidateSort)),
    paths(
        inventory::goods_inventory,
        inventory::sku_inventory,
        inventory::list_movements,
        inventory::create_movements,
        purchases::list,
        purchases::create,
        purchases::show,
        purchases::update,
        purchases::preview,
        purchases::confirm,
        purchases::orders,
        purchases::order,
        purchases::review,
        purchases::rating,
        purchases::reviews,
        purchases::matches,
        purchases::candidates,
        purchases::history,
        purchases::supplied,
        purchases::bind,
        auth::login, auth::current, users::list, users::show, users::create,
        users::update, users::set_status, users::remove, users::set_password,
        brands::list, brands::list_options, brands::show, brands::create, brands::update,
        brands::set_status, brands::remove,
        suppliers::list, suppliers::list_options, suppliers::show, suppliers::create, suppliers::update,
        suppliers::set_status, suppliers::remove,
        goods_categories::list, goods_categories::list_options, goods_categories::show,
        goods_categories::create, goods_categories::update, goods_categories::set_status,
        goods_categories::remove,
        customers::list, customers::list_options, customers::show, customers::create,
        customers::update, customers::set_status, customers::remove,
        goods::search, goods::list_options, goods::show, goods::list_skus, goods::create, goods::update,
        goods::set_status, goods::remove,
        skus::list, skus::show, skus::create, skus::update, skus::set_status, skus::remove
    ),
    modifiers(&BearerAuth),
    tags(
        (name = inventory::OPENAPI_TAG, description = "货物库存面板、规格型号实时库存与生产年月查询、期初及盘点变动流水。"),
        (name = purchases::OPENAPI_TAG, description = "供应货物、采购草稿、供应商比价、拆单与评价。"),
        (name = auth::OPENAPI_TAG, description = "账号登录及当前登录用户资料查询。"),
        (name = users::OPENAPI_TAG, description = "用户资料、角色、状态和密码管理。"),
        (name = brands::OPENAPI_TAG, description = "品牌查询、新增、编辑、启停和删除。"),
        (name = suppliers::OPENAPI_TAG, description = "供应商资料、联系人、启停和删除管理。"),
        (name = goods_categories::OPENAPI_TAG, description = "货物类目树、详情、启停和删除管理。"),
        (name = customers::OPENAPI_TAG, description = "客户资料、联系人、启停和删除管理。"),
        (name = goods::OPENAPI_TAG, description = "货物档案查询、编辑、启停和删除。"),
        (name = skus::OPENAPI_TAG, description = "货物档案下的规格型号查询、新增、编辑、启停和软删除。")
    )
)]
pub struct ApiDoc;

/// 仅在显式导出时写文件，使用与 Swagger UI 相同的声明，无须启动服务或连接数据库。
#[cfg(test)]
#[test]
#[ignore = "更新 docs/openapi.json 时手动运行"]
fn export_openapi_snapshot() {
    let json = serde_json::to_string_pretty(&ApiDoc::openapi()).unwrap();
    std::fs::write("docs/openapi.json", format!("{json}\n")).unwrap();
}

struct BearerAuth;

impl Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi
            .components
            .get_or_insert_default()
            .add_security_scheme(
                "bearer_auth",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("JWT")
                        .description(Some(
                            "粘贴登录响应中的 `data.token`。Swagger UI 会自动加上 `Bearer` 前缀。",
                        ))
                        .build(),
                ),
            );
    }
}
