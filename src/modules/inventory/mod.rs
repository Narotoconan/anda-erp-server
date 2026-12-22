//! 库存模块对外入口：状态计算、事务内记账引擎、手工期初/调整与多维库存查询。

mod error;
mod queries;
mod repository;
mod service;
mod types;
mod validation;

pub use error::InventoryError;
pub use queries::{summarize_goods_skus, summarize_skus};
pub use repository::has_positive_stock;
pub use service::{get_goods_inventory, get_sku_inventory, list_movements, post_manual_movements};
// 供后续进货、出货模块在各自事务内直接复用统一记账引擎。
#[allow(unused_imports)]
pub(super) use service::post_movements;
#[allow(unused_imports)]
pub(super) use types::InventoryMovementSource;
pub use types::{
    GoodsInventory, GoodsInventorySku, GoodsInventoryYear, InventoryMovementLineInput,
    InventoryMovementRecord, InventoryMovementSearch, ManualMovementType, MovementType,
    PostMovements, SkuInventory, SkuInventoryMonth, SkuStockSummary, StockStatus,
    DEFAULT_STOCK_BASELINE,
};
