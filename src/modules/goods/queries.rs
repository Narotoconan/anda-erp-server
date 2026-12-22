//! 货物只读联查。按原 ID 读取品牌和节点，包含已软删除的关联档案。

use sea_orm::{
    entity::prelude::*, sea_query::JoinType, FromQueryResult, PaginatorTrait, QueryOrder,
    QuerySelect, Select,
};

use crate::{
    database::{pagination::fetch_page, search::postgres_substring_pattern},
    models::_entities::{
        brands::{Column as BrandColumn, Entity as Brand},
        goods::{Column, Entity},
        goods_categories::{Column as CategoryColumn, Entity as Category},
        sea_orm_active_enums::{BrandStatus, GoodsCategoryStatus, GoodsStatus as DbStatus},
    },
    shared::pagination::PageRequest,
};

use super::{
    error::{GoodsError, GoodsResult},
    types::{GoodsOption, GoodsProfile, GoodsReference, GoodsSearch, ReferenceStatus},
};

pub(in crate::modules) const DISPLAY_NAME_SQL: &str =
    "brands.name || ' · ' || goods_categories.name";

#[derive(FromQueryResult)]
struct GoodsRow {
    id: Uuid,
    code: String,
    name: String,
    status: DbStatus,
    track_production_month: bool,
    remark: Option<String>,
    created_at: DateTimeWithTimeZone,
    updated_at: DateTimeWithTimeZone,
    brand_id: Uuid,
    brand_code: String,
    brand_name: String,
    brand_status: BrandStatus,
    brand_deleted_at: Option<DateTimeWithTimeZone>,
    goods_category_id: Uuid,
    goods_category_code: String,
    goods_category_name: String,
    goods_category_status: GoodsCategoryStatus,
    goods_category_deleted_at: Option<DateTimeWithTimeZone>,
    stat_unit: Option<String>,
}

impl From<GoodsRow> for GoodsProfile {
    fn from(row: GoodsRow) -> Self {
        Self {
            id: row.id,
            code: row.code,
            name: row.name,
            status: row.status.into(),
            track_production_month: row.track_production_month,
            remark: row.remark,
            created_at: row.created_at,
            updated_at: row.updated_at,
            brand: GoodsReference {
                id: row.brand_id,
                code: row.brand_code,
                name: row.brand_name,
                status: reference_status(
                    row.brand_deleted_at.is_some(),
                    row.brand_status == BrandStatus::Enabled,
                ),
            },
            goods_category: GoodsReference {
                id: row.goods_category_id,
                code: row.goods_category_code,
                name: row.goods_category_name,
                status: reference_status(
                    row.goods_category_deleted_at.is_some(),
                    row.goods_category_status == GoodsCategoryStatus::Enabled,
                ),
            },
            stat_unit: row.stat_unit,
        }
    }
}

const fn reference_status(deleted: bool, enabled: bool) -> ReferenceStatus {
    match (deleted, enabled) {
        (true, _) => ReferenceStatus::Deleted,
        (false, true) => ReferenceStatus::Enabled,
        (false, false) => ReferenceStatus::Disabled,
    }
}

fn records() -> Select<Entity> {
    Entity::find()
        .select_only()
        .columns([Column::Id, Column::Code])
        .expr_as(Expr::cust(DISPLAY_NAME_SQL), "name")
        .filter(Column::DeletedAt.is_null())
        .join(
            JoinType::InnerJoin,
            Entity::belongs_to(Brand)
                .from(Column::BrandId)
                .to(BrandColumn::Id)
                .into(),
        )
        .join(
            JoinType::InnerJoin,
            Entity::belongs_to(Category)
                .from(Column::GoodsCategoryId)
                .to(CategoryColumn::Id)
                .into(),
        )
}

fn profiles() -> Select<Entity> {
    records()
        .columns([
            Column::Status,
            Column::TrackProductionMonth,
            Column::Remark,
            Column::CreatedAt,
            Column::UpdatedAt,
            Column::BrandId,
            Column::GoodsCategoryId,
        ])
        .column_as(BrandColumn::Code, "brand_code")
        .column_as(BrandColumn::Name, "brand_name")
        .column_as(BrandColumn::Status, "brand_status")
        .column_as(BrandColumn::DeletedAt, "brand_deleted_at")
        .column_as(CategoryColumn::Code, "goods_category_code")
        .column_as(CategoryColumn::Name, "goods_category_name")
        .column_as(CategoryColumn::Status, "goods_category_status")
        .column_as(CategoryColumn::DeletedAt, "goods_category_deleted_at")
        .column(CategoryColumn::StatUnit)
}

pub(super) async fn search(
    db: &impl ConnectionTrait,
    filters: GoodsSearch,
    page: PageRequest,
) -> GoodsResult<(Vec<GoodsProfile>, u64)> {
    let mut query = profiles();
    if !filters.brand_ids.is_empty() {
        query = query.filter(Column::BrandId.is_in(filters.brand_ids));
    }
    if !filters.goods_category_ids.is_empty() {
        query = query.filter(Column::GoodsCategoryId.is_in(filters.goods_category_ids));
    }
    if let Some(status) = filters.status {
        query = query.filter(Column::Status.eq(DbStatus::from(status)));
    }
    if let Some(keyword) = filters.keyword {
        let pattern = postgres_substring_pattern(keyword.trim(), "keyword")
            .map_err(|issue| GoodsError::InvalidParameters(vec![issue]))?;
        query = query.filter(Expr::cust_with_values(
            "(brands.name ILIKE $1 ESCAPE '!' OR goods_categories.name ILIKE $1 ESCAPE '!')",
            [pattern],
        ));
    }
    if let Some(stock_status) = filters.stock_status {
        let predicate = stock_status.postgres_predicate(
            "COALESCE((SELECT SUM(ib.quantity) FROM inventory_balances AS ib WHERE ib.sku_code = s.code), 0)",
            "s.stock_baseline",
        );
        query = query.filter(Expr::cust(format!(
            "EXISTS (SELECT 1 FROM skus AS s WHERE s.goods_id = goods.id AND s.deleted_at IS NULL AND {predicate})"
        )));
    }
    let paginator = query
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
        .into_model::<GoodsRow>()
        .paginate(db, page.page_size());
    let (rows, total) = fetch_page(&paginator, page).await?;
    Ok((rows.into_iter().map(GoodsProfile::from).collect(), total))
}

pub(super) async fn get(db: &impl ConnectionTrait, id: Uuid) -> GoodsResult<GoodsProfile> {
    profiles()
        .filter(Column::Id.eq(id))
        .into_model::<GoodsRow>()
        .one(db)
        .await?
        .map(GoodsProfile::from)
        .ok_or(GoodsError::NotFound)
}

pub(super) async fn list_options(db: &impl ConnectionTrait) -> GoodsResult<Vec<GoodsOption>> {
    Ok(records()
        .filter(Column::Status.eq(DbStatus::Enabled))
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
        .into_model::<GoodsOption>()
        .all(db)
        .await?)
}
