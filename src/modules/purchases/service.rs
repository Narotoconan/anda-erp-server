use super::{
    error::Result,
    queries, repository as repo,
    validation::{invalid, normalize, parse_money},
    Draft, Group, Line, Preview, PricedLine, PurchaseDetail, PurchaseError as Error, ReviewInput,
    ReviewResult,
};
use crate::{
    authentication::VerifiedSession,
    modules::{customers, skus, suppliers, users},
    shared::validation::{normalize_optional_text, FieldIssue},
};
use sea_orm::{
    prelude::Decimal, DatabaseConnection as Db, DatabaseTransaction as Tx, TransactionTrait,
};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;
use validator::Validate;

const fn check_version(p: &repo::Locked, version: i64) -> Result<()> {
    if p.confirmed_from.is_some() {
        return Err(Error::Confirmed);
    }
    if version != p.version {
        return Err(Error::Stale);
    }
    Ok(())
}

async fn check_customer(tx: &Tx, previous: Option<Uuid>, next: Option<Uuid>) -> Result<()> {
    if let Some(id) = next.filter(|_| next != previous) {
        match customers::lock_reference(tx, id).await? {
            None => return Err(Error::CustomerMissing),
            Some(false) => return Err(Error::CustomerDisabled),
            Some(true) => {}
        }
    }
    Ok(())
}

/// 行身份来自数据库。更换 SKU 即重新建立供货引用，即使供应商 ID 未变也要重新校验。
async fn check_lines(
    tx: &Tx,
    d: &Draft,
    prices: &mut [PricedLine],
    existing: Vec<Line>,
) -> Result<()> {
    let old: HashMap<_, _> = existing.into_iter().map(|l| (l.id, l)).collect();
    let mut codes = Vec::new();
    let mut suppliers_to_lock = Vec::new();
    for (i, (l, price)) in d.lines.iter().zip(prices.iter_mut()).enumerate() {
        let prev =
            l.id.map(|id| {
                old.get(&id)
                    .ok_or_else(|| Error::Line(i, FieldIssue::new("id", "不属于此草稿")))
            })
            .transpose()?;
        let retained = prev.filter(|line| line.sku_code == l.sku_code);
        if retained.is_none() {
            codes.push(l.sku_code.clone());
        }
        if let Some(supplier) = l.supplier_id {
            if let Some(original) = retained.filter(|p| p.supplier_id == Some(supplier)) {
                price.supplier_name.clone_from(&original.supplier_name);
            } else {
                suppliers_to_lock.push(supplier);
            }
        }
    }
    if !codes.is_empty() {
        let available = skus::lock_availability(tx, &codes).await?;
        for code in codes {
            if !*available.get(&code).ok_or(Error::SkuMissing)? {
                return Err(Error::Unavailable);
            }
        }
    }
    if !suppliers_to_lock.is_empty() {
        let vendors = suppliers::lock_references(tx, suppliers_to_lock).await?;
        for (l, price) in d.lines.iter().zip(prices) {
            if let Some(id) = l.supplier_id.filter(|_| price.supplier_name.is_none()) {
                let (name, enabled) = vendors.get(&id).ok_or(Error::SupplierMissing)?;
                if !enabled {
                    return Err(Error::SupplierDisabled);
                }
                price.supplier_name = Some(name.clone());
            }
        }
    }
    Ok(())
}

pub async fn create(db: &Db, session: VerifiedSession, mut draft: Draft) -> Result<PurchaseDetail> {
    let tx = db.begin().await?;
    let actor = users::validate_session_for_write(&tx, session).await?.id();
    let mut prices = normalize(&mut draft, true)?;
    check_customer(&tx, None, draft.customer_id).await?;
    check_lines(&tx, &draft, &mut prices, vec![]).await?;
    let id = repo::create(&tx, actor, &draft).await?;
    repo::save_lines(&tx, id, &draft, prices).await?;
    let data = queries::read(&tx, id, actor).await?;
    tx.commit().await?;
    Ok(data)
}

pub async fn update(
    db: &Db,
    session: VerifiedSession,
    id: Uuid,
    mut draft: Draft,
) -> Result<PurchaseDetail> {
    let tx = db.begin().await?;
    let actor = users::validate_session_for_write(&tx, session).await?.id();
    let purchase = repo::lock(&tx, id).await?;
    let mut prices = normalize(&mut draft, false)?;
    check_version(&purchase, draft.version.unwrap_or_default())?;
    check_customer(&tx, purchase.customer_id, draft.customer_id).await?;
    check_lines(
        &tx,
        &draft,
        &mut prices,
        queries::lines(&tx, id, None).await?,
    )
    .await?;
    repo::update(&tx, &purchase, &draft).await?;
    repo::save_lines(&tx, id, &draft, prices).await?;
    let data = queries::read(&tx, id, actor).await?;
    tx.commit().await?;
    Ok(data)
}

/// 预览与确认共享分组及定点金额计算，按供应商 ID 排序，不依赖名称唯一。
fn group(d: PurchaseDetail) -> Result<Preview> {
    let mut groups = BTreeMap::<Uuid, (Group, Decimal)>::new();
    let mut total = Decimal::ZERO;
    for line in d.lines {
        let missing = |key| Error::Incomplete(line.position, key);
        let supplier = line.supplier_id.ok_or_else(|| missing("supplier_id"))?;
        let name = line
            .supplier_name
            .as_ref()
            .ok_or_else(|| missing("supplier_id"))?;
        let qty = line.quantity.ok_or_else(|| missing("quantity"))?;
        let price = parse_money(
            line.unit_price
                .as_deref()
                .ok_or_else(|| missing("unit_price"))?,
        )?;
        let amount = price * Decimal::from(qty);
        let (group, subtotal) = groups.entry(supplier).or_insert_with(|| {
            (
                Group {
                    supplier_id: supplier,
                    supplier_name: name.clone(),
                    amount: String::new(),
                    line_count: 0,
                    lines: vec![],
                },
                Decimal::ZERO,
            )
        });
        group.lines.push(line);
        group.line_count += 1;
        *subtotal += amount;
        total += amount;
    }
    let total_amount = format!("{total:.3}");
    if groups.is_empty() || total_amount != d.priced_subtotal {
        return Err(sea_orm::DbErr::Custom("purchase line amounts disagree".into()).into());
    }
    let groups = groups
        .into_values()
        .map(|(mut g, subtotal)| {
            g.amount = format!("{subtotal:.3}");
            g
        })
        .collect();
    Ok(Preview {
        purchase_id: d.purchase.id,
        version: d.purchase.version,
        groups,
        total_amount,
    })
}

pub async fn preview(db: &Db, session: VerifiedSession, id: Uuid, version: i64) -> Result<Preview> {
    let d = queries::detail(db, session, id).await?;
    if d.purchase.status != "draft" {
        return Err(Error::Confirmed);
    }
    if d.purchase.version != version {
        return Err(Error::Stale);
    }
    group(d)
}

pub async fn confirm(
    db: &Db,
    session: VerifiedSession,
    id: Uuid,
    version: i64,
) -> Result<PurchaseDetail> {
    let tx = db.begin().await?;
    let actor = users::validate_session_for_write(&tx, session).await?.id();
    let purchase = repo::lock(&tx, id).await?;
    if purchase.confirmed_from != Some(version) {
        check_version(&purchase, version)?;
        let snapshot = group(queries::read(&tx, id, actor).await?)?;
        repo::assign_orders(&tx, &snapshot).await?;
        repo::finish(&tx, &purchase, actor, &snapshot.total_amount).await?;
    }
    let data = queries::read(&tx, id, actor).await?;
    tx.commit().await?;
    Ok(data)
}

pub async fn review(
    db: &Db,
    session: VerifiedSession,
    id: Uuid,
    mut input: ReviewInput,
) -> Result<(bool, ReviewResult)> {
    let tx = db.begin().await?;
    let actor = users::validate_session_for_write(&tx, session).await?.id();
    let purchase = repo::order_purchase_id(&tx, id).await?;
    let original = repo::lock(&tx, purchase).await?;
    if original.owner_id != actor {
        return Err(Error::Forbidden);
    }
    input.comment = normalize_optional_text(input.comment);
    if let Err(errors) = input.validate() {
        return Err(if errors.errors().contains_key("score") {
            invalid("score", "须为 1–5 星")
        } else {
            invalid("comment", "最多 500 个字符且不能包含空字符")
        });
    }
    let created = repo::save_review(&tx, id, actor, &input).await?;
    tx.commit().await?;
    Ok((
        created,
        ReviewResult {
            order_id: id,
            score: input.score,
            comment: input.comment,
        },
    ))
}
