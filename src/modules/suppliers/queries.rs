//! 供货关系按原规格编号联查，保留停用和软删除的商品档案。
use super::{error::SupplierResult, supply::SuppliedSku};
use crate::{
    database::pagination::fetch_page, modules::goods::DISPLAY_NAME_SQL,
    shared::pagination::PageRequest,
};
use sea_orm::{DatabaseConnection, DbBackend, FromQueryResult, PaginatorTrait, Statement};
use uuid::Uuid;

/// 供应货物与采购匹配共用来源。手工记录没有订单，成交行保留订单 ID 以便去重计次。
/// 由调用方按供应商或 SKU 限定范围后再汇总，避免预先汇总全部历史。
pub(in crate::modules) const SUPPLY_SOURCES_SQL: &str = "
    SELECT supplier_id, sku_code, NULL::uuid AS order_id FROM supplier_skus
    UNION ALL
    SELECT l.supplier_id, l.sku_code, l.order_id
    FROM purchase_lines l JOIN purchases p ON p.id = l.purchase_id
    WHERE p.status = 'confirmed' AND l.order_id IS NOT NULL";

pub(super) async fn supplied_skus(
    db: &DatabaseConnection,
    id: Uuid,
    page: PageRequest,
) -> SupplierResult<(Vec<SuppliedSku>, u64)> {
    let sql = format!(
        "
        SELECT skus.code AS sku_code, {DISPLAY_NAME_SQL} AS goods_name,
               skus.name AS sku_name, skus.model,
               CASE WHEN goods.deleted_at IS NOT NULL THEN 'deleted' ELSE goods.status::text END goods_status,
               CASE WHEN skus.deleted_at IS NOT NULL THEN 'deleted' ELSE skus.status::text END sku_status,
               s.manual, s.from_purchase
        FROM (
            SELECT sku_code, bool_or(order_id IS NULL) AS manual,
                   bool_or(order_id IS NOT NULL) AS from_purchase
            FROM ({SUPPLY_SOURCES_SQL}) sources
            WHERE supplier_id = $1 GROUP BY sku_code
        ) s JOIN skus ON skus.code = s.sku_code
        JOIN goods ON goods.id = skus.goods_id JOIN brands ON brands.id = goods.brand_id
        JOIN goods_categories ON goods_categories.id = goods.goods_category_id
        ORDER BY s.sku_code"
    );
    let paginator = SuppliedSku::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        [id.into()],
    ))
    .paginate(db, page.page_size());
    Ok(fetch_page(&paginator, page).await?)
}
