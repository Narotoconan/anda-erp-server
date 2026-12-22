//! 规格型号的管理及历史只读联查，按原档案读取名称和统计单位。

use sea_orm::{
    entity::prelude::*,
    sea_query::{ExprTrait, JoinType},
    FromQueryResult, PaginatorTrait, QueryOrder, QuerySelect, Select,
};

use crate::{
    database::{pagination::fetch_page, search::postgres_substring_pattern},
    models::_entities::{
        brands::{Column as BrandColumn, Entity as Brand},
        goods::{Column as GoodsColumn, Entity as Goods},
        goods_categories::{Column as CategoryColumn, Entity as Category},
        sea_orm_active_enums::{GoodsStatus as DbGoodsStatus, SkuStatus as DbStatus},
        skus::{Column, Entity},
    },
    modules::{
        goods::DISPLAY_NAME_SQL,
        inventory::{self, StockStatus},
    },
    shared::pagination::PageRequest,
};

use super::{
    error::{SkuError, SkuResult},
    types::{SkuGoods, SkuInventorySnapshot, SkuProfile, SkuSearch},
};

const AVAILABLE_SQL: &str = "(skus.deleted_at IS NULL AND skus.status = 'enabled'
    AND goods.deleted_at IS NULL AND goods.status = 'enabled')";

#[derive(FromQueryResult)]
struct SkuRow {
    id: Uuid,
    code: String,
    name: String,
    model: Option<String>,
    status: DbStatus,
    stock_baseline: i64,
    retail_price: Option<Decimal>,
    sale_price: Option<Decimal>,
    created_at: DateTimeWithTimeZone,
    updated_at: DateTimeWithTimeZone,
    goods_id: Uuid,
    goods_code: String,
    goods_name: String,
    brand_id: Uuid,
    goods_category_id: Uuid,
    goods_status: DbGoodsStatus,
    goods_track_production_month: bool,
    stat_unit: Option<String>,
    available_for_new_reference: bool,
}

impl From<SkuRow> for SkuProfile {
    fn from(row: SkuRow) -> Self {
        let stock_status = StockStatus::evaluate(0, row.stock_baseline);
        Self {
            id: row.id,
            code: row.code,
            name: row.name,
            model: row.model,
            goods: SkuGoods {
                id: row.goods_id,
                code: row.goods_code,
                name: row.goods_name,
                brand_id: row.brand_id,
                goods_category_id: row.goods_category_id,
                status: row.goods_status.into(),
                track_production_month: row.goods_track_production_month,
            },
            status: row.status.into(),
            stat_unit: row.stat_unit,
            stock_baseline: row.stock_baseline,
            retail_price: row.retail_price,
            sale_price: row.sale_price,
            total_stock: 0,
            stock_status,
            available_for_new_reference: row.available_for_new_reference,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

fn profiles() -> Select<Entity> {
    Entity::find()
        .select_only()
        .columns([
            Column::Id,
            Column::Code,
            Column::Name,
            Column::Model,
            Column::Status,
            Column::StockBaseline,
            Column::RetailPrice,
            Column::SalePrice,
            Column::CreatedAt,
            Column::UpdatedAt,
            Column::GoodsId,
        ])
        .column_as(GoodsColumn::Code, "goods_code")
        .column_as(GoodsColumn::Status, "goods_status")
        .column_as(
            GoodsColumn::TrackProductionMonth,
            "goods_track_production_month",
        )
        .column(GoodsColumn::BrandId)
        .column(GoodsColumn::GoodsCategoryId)
        .column(CategoryColumn::StatUnit)
        .expr_as(Expr::cust(DISPLAY_NAME_SQL), "goods_name")
        .expr_as(Expr::cust(AVAILABLE_SQL), "available_for_new_reference")
        .join(
            JoinType::InnerJoin,
            Entity::belongs_to(Goods)
                .from(Column::GoodsId)
                .to(GoodsColumn::Id)
                .into(),
        )
        .join(
            JoinType::InnerJoin,
            Goods::belongs_to(Brand)
                .from(GoodsColumn::BrandId)
                .to(BrandColumn::Id)
                .into(),
        )
        .join(
            JoinType::InnerJoin,
            Goods::belongs_to(Category)
                .from(GoodsColumn::GoodsCategoryId)
                .to(CategoryColumn::Id)
                .into(),
        )
}

fn live_profiles() -> Select<Entity> {
    profiles().filter(Column::DeletedAt.is_null())
}

fn ordered_live_profiles() -> Select<Entity> {
    live_profiles()
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
}

pub(super) async fn list_for_goods(
    db: &impl ConnectionTrait,
    goods_id: Uuid,
) -> SkuResult<Vec<SkuProfile>> {
    let rows = ordered_live_profiles()
        .filter(Column::GoodsId.eq(goods_id))
        .filter(GoodsColumn::DeletedAt.is_null())
        .into_model::<SkuRow>()
        .all(db)
        .await?;
    // 没有条目时区分空档案和不存在的档案。
    if rows.is_empty()
        && !Goods::find_by_id(goods_id)
            .filter(GoodsColumn::DeletedAt.is_null())
            .exists(db)
            .await?
    {
        return Err(SkuError::GoodsNotFound);
    }
    attach_stock(db, rows.into_iter().map(SkuProfile::from).collect()).await
}

pub(super) async fn list(
    db: &impl ConnectionTrait,
    filters: SkuSearch,
    page: PageRequest,
) -> SkuResult<(Vec<SkuProfile>, u64)> {
    let mut query = ordered_live_profiles();
    if let Some(id) = filters.goods_id {
        query = query.filter(Column::GoodsId.eq(id));
    }
    if let Some(status) = filters.status {
        query = query.filter(Column::Status.eq(DbStatus::from(status)));
    }
    if let Some(available) = filters.available_for_new_reference {
        query = query.filter(Expr::cust(AVAILABLE_SQL).eq(available));
    }
    if let Some(keyword) = filters.keyword {
        let pattern = postgres_substring_pattern(keyword.trim(), "keyword")
            .map_err(|issue| SkuError::InvalidParameters(vec![issue]))?;
        query = query.filter(Expr::cust_with_values(
            format!(
                "(({DISPLAY_NAME_SQL}) ILIKE $1 ESCAPE '!' OR skus.name ILIKE $1 ESCAPE '!' \
                 OR skus.model ILIKE $1 ESCAPE '!' OR skus.code ILIKE $1 ESCAPE '!')"
            ),
            [pattern],
        ));
    }
    let paginator = query.into_model::<SkuRow>().paginate(db, page.page_size());
    let (rows, total) = fetch_page(&paginator, page).await?;
    let items = attach_stock(db, rows.into_iter().map(SkuProfile::from).collect()).await?;
    Ok((items, total))
}

pub(super) async fn get(db: &impl ConnectionTrait, id: Uuid) -> SkuResult<SkuProfile> {
    let profile = live_profiles()
        .filter(Column::Id.eq(id))
        .into_model::<SkuRow>()
        .one(db)
        .await?
        .map(SkuProfile::from)
        .ok_or(SkuError::NotFound)?;
    attach_single_stock(db, profile).await
}

/// 按原编号回读规格型号及其档案，包含已软删除的记录。
pub async fn get_by_code(db: &impl ConnectionTrait, code: &str) -> SkuResult<SkuProfile> {
    let profile = profiles()
        .filter(Column::Code.eq(code))
        .into_model::<SkuRow>()
        .one(db)
        .await?
        .map(SkuProfile::from)
        .ok_or(SkuError::NotFound)?;
    attach_single_stock(db, profile).await
}

async fn attach_single_stock(
    db: &impl ConnectionTrait,
    mut profile: SkuProfile,
) -> SkuResult<SkuProfile> {
    let stocks = inventory::summarize_skus(db, std::slice::from_ref(&profile.code)).await?;
    let total_stock = stocks.get(&profile.code).copied().unwrap_or_default();
    profile.total_stock = total_stock;
    profile.stock_status = StockStatus::evaluate(total_stock, profile.stock_baseline);
    Ok(profile)
}

async fn attach_stock(
    db: &impl ConnectionTrait,
    mut profiles: Vec<SkuProfile>,
) -> SkuResult<Vec<SkuProfile>> {
    if profiles.is_empty() {
        return Ok(profiles);
    }
    let codes: Vec<String> = profiles.iter().map(|sku| sku.code.clone()).collect();
    let stocks = inventory::summarize_skus(db, &codes).await?;
    for profile in &mut profiles {
        let total_stock = stocks.get(&profile.code).copied().unwrap_or_default();
        profile.total_stock = total_stock;
        profile.stock_status = StockStatus::evaluate(total_stock, profile.stock_baseline);
    }
    Ok(profiles)
}

pub(super) async fn inventory_snapshots(
    tx: &sea_orm::DatabaseTransaction,
    codes: Vec<String>,
) -> Result<std::collections::HashMap<String, SkuInventorySnapshot>, DbErr> {
    if codes.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let rows = profiles()
        .filter(Column::Code.is_in(codes))
        .filter(Column::DeletedAt.is_null())
        .into_model::<SkuRow>()
        .all(tx)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.code,
                SkuInventorySnapshot {
                    sku_name: row.name,
                    model: row.model,
                    goods_name: row.goods_name,
                    goods_category_id: row.goods_category_id,
                    stat_unit: row.stat_unit,
                    track_production_month: row.goods_track_production_month,
                },
            )
        })
        .collect())
}

pub(super) async fn availability(
    tx: &sea_orm::DatabaseTransaction,
    codes: Vec<String>,
) -> Result<std::collections::HashMap<String, bool>, DbErr> {
    let rows = profiles()
        .filter(Column::Code.is_in(codes))
        .filter(Column::DeletedAt.is_null())
        .into_model::<SkuRow>()
        .all(tx)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.code, row.available_for_new_reference))
        .collect())
}

#[cfg(test)]
mod tests {
    use loco_rs::testing::prelude::boot_test;
    use sea_orm::{ConnectionTrait, DbBackend, Statement};
    use serial_test::serial;
    use uuid::Uuid;

    use crate::app::App;

    use super::{get, get_by_code, SkuError};

    #[tokio::test]
    #[serial]
    async fn original_code_resolves_even_when_all_linked_records_were_soft_deleted() {
        let boot = boot_test::<App>().await.unwrap();
        let db = &boot.app_context.db;
        let [root, node, brand, goods, sku] = std::array::from_fn(|_| Uuid::now_v7());
        let code: String = db.query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "WITH root AS (
                 INSERT INTO goods_categories (id, name, node_type, code)
                 VALUES ($1, '消防器材', 'category', 'C1') RETURNING id
             ), node AS (
                 INSERT INTO goods_categories (id, parent_id, name, node_type, code, stat_unit, status, deleted_at)
                 SELECT $2, root.id, '消防水带', 'goods', 'C1G1', '条', 'disabled', now() FROM root RETURNING id
             ), brand AS (
                 INSERT INTO brands (id, name, status, deleted_at)
                 VALUES ($3, '安达', 'disabled', now()) RETURNING id
             ), archive AS (
                 INSERT INTO goods (id, brand_id, goods_category_id, status, deleted_at)
                 SELECT $4, brand.id, node.id, 'disabled', now() FROM brand CROSS JOIN node RETURNING id
             )
             INSERT INTO skus (id, goods_id, name, model, status, deleted_at)
             SELECT $5, archive.id, 'DN65', 'SD65', 'disabled', now() FROM archive RETURNING code",
            [root, node, brand, goods, sku].map(Into::into),
        )).await.unwrap().unwrap().try_get("", "code").unwrap();

        assert!(matches!(get(db, sku).await, Err(SkuError::NotFound)));
        let historical = get_by_code(db, &code).await.unwrap();
        assert_eq!(historical.id, sku);
        assert_eq!(historical.code, code);
        assert_eq!(historical.name, "DN65");
        assert_eq!(historical.model.as_deref(), Some("SD65"));
        assert_eq!(historical.goods.id, goods);
        assert_eq!(historical.goods.name, "安达 · 消防水带");
        assert_eq!(historical.goods.goods_category_id, node);
        assert_eq!(historical.stat_unit.as_deref(), Some("条"));
        assert!(!historical.available_for_new_reference);
    }
}
