//! 执行已构建的 `SeaORM` 分页查询。

use sea_orm::{ConnectionTrait, DbErr, Paginator, SelectorTrait};

use crate::shared::pagination::PageRequest;

/// 分页元数据以计数为准。超出末页时跳过数据查询，避免为极大页码计算偏移。
pub async fn fetch_page<C, S>(
    paginator: &Paginator<'_, C, S>,
    page: PageRequest,
) -> Result<(Vec<S::Item>, u64), DbErr>
where
    C: ConnectionTrait,
    S: SelectorTrait + Sync,
{
    let totals = paginator.num_items_and_pages().await?;
    let items = if page.page() > totals.number_of_pages {
        Vec::new()
    } else {
        paginator.fetch_page(page.page() - 1).await?
    };
    Ok((items, totals.number_of_items))
}
