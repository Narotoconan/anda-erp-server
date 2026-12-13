//! 只保存手工添加的供货范围，查询时合并已确认的采购明细。
use super::{
    error::{SupplierError, SupplierResult},
    repository,
};
use crate::{
    authentication::VerifiedSession,
    modules::{admin_write, skus, users},
    shared::{pagination::PageRequest, validation::FieldIssue},
};
use sea_orm::{DatabaseConnection, FromQueryResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SupplyInput {
    #[validate(length(min = 1, max = 500))]
    pub sku_codes: Vec<String>,
}
#[derive(Serialize, ToSchema)]
pub struct BindingResult {
    /// 手动来源首次写入的数量，含原先只有采购来源的记录。
    pub added: u64,
    pub existing: u64,
}
#[derive(Serialize, ToSchema, FromQueryResult)]
pub struct SuppliedSku {
    pub sku_code: String,
    pub goods_name: String,
    pub sku_name: String,
    pub model: Option<String>,
    pub goods_status: String,
    pub sku_status: String,
    /// 已手工添加到该供应商的供货范围。
    pub manual: bool,
    /// 该供应商在此规格下有已确认采购记录。
    pub from_purchase: bool,
}

pub(crate) async fn add(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    mut input: SupplyInput,
) -> SupplierResult<BindingResult> {
    admin_write::run(db, session, SupplierError::Forbidden, move |tx| {
        Box::pin(async move {
            if input.validate().is_err()
                || input
                    .sku_codes
                    .iter()
                    .any(|s| s.trim().is_empty() || s.contains('\0') || s.len() > 32)
            {
                return Err(SupplierError::InvalidParameters(vec![FieldIssue::new(
                    "sku_codes",
                    "须包含 1–500 个有效规格编号",
                )]));
            }
            for code in &mut input.sku_codes {
                crate::shared::validation::trim_in_place(code);
            }
            let available = skus::lock_availability(tx, &input.sku_codes).await?;
            for code in &input.sku_codes {
                if !*available.get(code).ok_or(SupplierError::SkuMissing)? {
                    return Err(SupplierError::SkuDisabled);
                }
            }
            let refs = repository::lock_references(tx, vec![id]).await?;
            if !refs.get(&id).ok_or(SupplierError::NotFound)?.1 {
                return Err(SupplierError::Disabled);
            }
            let codes: BTreeSet<_> = input.sku_codes.into_iter().collect();
            let added = repository::add_manual_skus(tx, id, &codes).await?;
            Ok(BindingResult {
                added,
                existing: codes.len() as u64 - added,
            })
        })
    })
    .await
}

pub(crate) async fn list(
    db: &DatabaseConnection,
    session: VerifiedSession,
    id: Uuid,
    page: PageRequest,
) -> SupplierResult<(Vec<SuppliedSku>, u64)> {
    users::validate_session(db, session).await?;
    repository::get(db, id).await?;
    super::queries::supplied_skus(db, id, page).await
}
