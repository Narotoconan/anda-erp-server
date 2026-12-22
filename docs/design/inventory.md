# 库存管理后端设计

[库存 PRD](../prd/inventory.md) · [交互设计](../interaction/inventory.md) · [项目架构](../architecture.md) · [接口响应规范](../api-response.md)

**第一阶段后端已实现。** 进货单、出货单在后续模块接入时直接复用本文的 `inventory::post_movements` 事务内记账入口。接口字段与示例以 [OpenAPI](../openapi.json) 为准。

## 1. 模块职责与数据归属

| 位置 | 责任 |
| --- | --- |
| `src/controllers/inventory.rs`、`src/views/inventory.rs` | 会话提取、Serde 输入、错误字段定位、视图转换、错误映射及 OpenAPI 注册 |
| `src/modules/inventory/types.rs` | `StockStatus` 四档整数判定、`ProductionMonth` 与东八区自然月差计算、业务 DTO |
| `src/modules/inventory/repository.rs` | 唯一持有 `inventory_balances` 与 `inventory_movements` 写入与行锁的持久化层 |
| `src/modules/inventory/queries.rs` | 原生 SQL 只读联查（登记在 [项目架构](../architecture.md#数据归属和源码检查)），负责批量 SKU 汇总、货物库存面板、单 SKU 年月明细与流水分页 |
| `src/modules/inventory/service.rs` | 查询用例、手工过账入口及可供上游模块复用的 `post_movements(&DatabaseTransaction, ...)` |
| `goods_categories`、`goods`、`skus` | 分别持有 `default_track_production_month`、`track_production_month` 与 `stock_baseline` 静态配置；变更开关与软删除 SKU 时调用 `inventory::has_positive_stock` |

## 2. 持久化与迁移

迁移（`migration/src/m20261222_150000_inventory.rs` 与 `migration/src/m20261222_160000_add_sku_prices.rs`）采用向后兼容方式升级既有主表，并新建两张核心库存表和一条流水编号序列：

### 2.1 主数据表扩展

| 表 | 新增列 | 约束与默认值 |
| --- | --- | --- |
| `goods_categories` | `default_track_production_month boolean` | `NOT NULL DEFAULT false`，`CHECK (node_type = 'goods' OR default_track_production_month = false)` |
| `goods` | `track_production_month boolean` | `NOT NULL DEFAULT false`，建档省略时继承所属货物节点默认值 |
| `skus` | `stock_baseline bigint`、`retail_price numeric(20,3)`、`sale_price numeric(20,3)` | `stock_baseline NOT NULL DEFAULT 100 CHECK (> 0)`；`retail_price` 与 `sale_price` 可空、`CHECK (IS NULL OR > 0)` |

### 2.2 库存核心表

全部采用 UUIDv7 主键、逻辑外键与 PostgreSQL 表/字段注释。

| 表 | 关键列 | 约束与索引 |
| --- | --- | --- |
| `inventory_balances` | `id, sku_code, production_month, quantity, created_at, updated_at` | `production_month` 可空，非空须满足 `YYYY-MM`；`quantity >= 0`；`UNIQUE NULLS NOT DISTINCT (sku_code, production_month)`；索引 `(sku_code)` 及部分索引 `(production_month ASC NULLS LAST, sku_code) WHERE quantity > 0` |
| `inventory_movements` | `id, code, movement_type, sku_code, production_month, delta_quantity, balance_before, balance_after, goods_name_snapshot, goods_category_id, sku_name_snapshot, model_snapshot, unit_snapshot, source_type, source_id, source_code, source_line_id, operator_id, business_date, occurred_at, note` | `code` 由序列 `inventory_movement_code_seq` 生成（`IM` + 至少 8 位补零）；`delta_quantity <> 0`；`balance_before >= 0`；`balance_after >= 0 AND balance_after = balance_before + delta_quantity`；覆盖 `(sku_code, occurred_at DESC, id DESC)`、`(sku_code, production_month, occurred_at DESC, id DESC)`、`(occurred_at DESC, id DESC)` 与 `(business_date DESC, id DESC)` 索引 |

- **对账不变量**：任何时刻，对任意 `(sku_code, production_month)`，余额表 `quantity` 严格等于流水表对应键 `SUM(delta_quantity)`；余额扣减归零时保留余额行，避免并发删插竞争。
- **预留来源字段**：`source_type`、`source_id`、`source_code`、`source_line_id` 在手工期初/盘点时为空，后续进货、出货单据过账时写入上游单据信息。

## 3. 核心规则实现细节

### 3.1 库存状态整数判定

`StockStatus::evaluate(quantity, baseline)` 使用 `i128` 放大 100 倍比较，避免浮点误差与 `i64` 溢出：
- `quantity <= 0` → `out_of_stock`
- `quantity * 100 < baseline * 20` → `shortage`
- `quantity * 100 <= baseline * 40` → `low`
- 其余 → `sufficient`

`POST /api/goods/search` 的 `stock_status` 筛选通过 `StockStatus::postgres_predicate` 生成与上述逻辑完全等价的 PostgreSQL `NUMERIC` 谓词，以 `EXISTS` 过滤名下存在匹配未删除 SKU 的货物。

### 3.2 东八区自然月边界

`year_month_utc8` 将当前 UTC 时间加 8 小时确定基准自然年月 `reference`，计算 `age_months = reference.ordinal() - prod.ordinal()`：
- 过账时校验 `prod <= reference`，拒绝录入未来生产年月。
- `recent_3m_stock` 统计 `age_months <= 2`；`over_1y_stock` 统计 `age_months > 12`。

## 4. 事务边界与统一加锁顺序

涉及库存余额竞争的所有写用例严格遵循同一全局加锁顺序，彻底消除死锁：

`users（账号共享锁） -> goods（按 id 升序） -> skus（按 code 升序） -> inventory_balances（按 sku_code ASC, production_month ASC NULLS FIRST）`

1. **手工过账（`post_manual_movements`）与事务内记账（`post_movements`）**：
   - `users::validate_session_for_write` 保护操作者账号；
   - `skus::lock_live_for_inventory` 按 `goods -> skus` 顺序加共享锁，核验所有 SKU 存在且未删除，读取商品快照并校验每行 `production_month` 与 `goods.track_production_month` 一致；
   - 对增加类变动按排序后的 `(sku_code, production_month)` 先幂等 `INSERT ... ON CONFLICT DO NOTHING` 再 `FOR UPDATE` 锁行；对减少类变动直接按排序顺序 `FOR UPDATE` 锁行；
   - 逐行校验余量非负且不溢出，更新余额并写入流水；任一行失败整批回滚。
2. **变更货物 `track_production_month`（`goods::update`）**：
   - 持有货物排他锁后，若开关实际变化，经 `skus::lock_live_codes_for_goods` 共享锁全部在册 SKU，再调用 `inventory::has_positive_stock` 锁余额行校验无正库存，否则返回 `409/40907`。
3. **软删除规格型号（`skus::delete`）**：
   - 持有货物与规格型号排他锁后，校验已停用并调用 `inventory::has_positive_stock` 校验库存为 `0`，否则返回 `409/40904`。

## 5. 接口契约

### 5.1 新增接口（`/api`）

| 方法与路径 | 说明 |
| --- | --- |
| `GET /api/goods/{id}/inventory` | 查询货物库存面板，支持可选 `?year=2026`。返回 `goods_id`、`goods_code`、`goods_name`、`stat_unit`、`track_production_month`、`total_stock` 和 `skus`（含 `retail_price`、`sale_price`、`total_stock`、`stock_baseline`、`stock_status`、`recent_3m_stock`、`over_1y_stock`、`available_years` 与按年降序、年内按月升序的 `years`） |
| `GET /api/inventory/skus/{sku_code}` | 查询单 SKU 实时总库存、状态、`retail_price`、`sale_price` 及按 `production_month ASC` 排序的正库存年月列表 `months`（供出货下拉使用） |
| `GET /api/inventory/movements` | 分页查询流水，支持 `sku_code`、`production_month`、`movement_type`、`code`、`date_from`、`date_to`，按 `occurred_at DESC, id DESC` 排序 |
| `POST /api/inventory/movements` | 批量过账手工变动（`opening`、`adjustment_gain`、`adjustment_loss`），提交 1–500 行，成功返回 `201` 及生成的 `items` |

### 5.2 既有接口增强

| 接口 | 新增请求/响应字段 |
| --- | --- |
| `POST/PATCH/GET /api/goods-categories` | 新增 `default_track_production_month`（默认 `false`，分类节点固定 `false`） |
| `POST/PATCH/GET /api/goods` | 新增 `track_production_month`（建档省略时继承节点默认值） |
| `POST /api/goods/search` | 请求体新增可选 `stock_status` 筛选；列表项新增 `track_production_month`、`total_stock` 和 `skus` 摘要数组（仅含 `retail_price`，不含 `sale_price`；1 次分页查询 + 1 次批量聚合查询，无 N+1） |
| `POST/PATCH/GET /api/skus`、`GET /api/goods/{id}/skus` | 创建/编辑新增可选 `stock_baseline`（默认 `100`）、`retail_price`、`sale_price`；响应新增 `stock_baseline`、`retail_price`、`total_stock`、`stock_status` 及 `goods.track_production_month`；仅详情类接口（`GET /api/goods/{id}/skus`、`GET/POST/PATCH /api/skus/{id}`）返回 `sale_price`，公开列表 `GET /api/skus` 不返回 `sale_price` |

### 5.3 手工过账请求示例

`POST /api/inventory/movements`

```json
{
  "movement_type": "opening",
  "business_date": "2026-12-22",
  "note": "上线期初建账",
  "lines": [
    {
      "sku_code": "SKU000001",
      "production_month": "2026-10",
      "quantity": 60
    },
    {
      "sku_code": "SKU000001",
      "production_month": "2025-11",
      "quantity": 20,
      "note": "去年库存"
    }
  ]
}
```

## 6. 错误码与验证

遵循 [接口响应规范](../api-response.md#http-状态码与业务错误码)：

| 场景 | HTTP / 业务码 |
| --- | --- |
| JSON 语法错误 | `400/40001` |
| 年份越界、生产年月格式错误或晚于当前月、与开关冲突、非正数量、同批重复、基准库存非正整数、分类节点启用默认开关 | `400/40002` |
| 会话失效或账号已停用/删除 | `401/40102` |
| 目标货物或 SKU 不存在或已软删除 | `404/40402` |
| 删除仍有库存的 SKU | `409/40904` |
| 货物仍有库存时尝试变更 `track_production_month` | `409/40907` |
| 扣减库存时余额不足 | `409/40933` |

验证覆盖：
- 纯函数单测（`src/modules/inventory/types.rs`）：四档状态边界（含大基准与小基准）、东八区跨年/跨月自然月边界与年月格式解析。
- 架构测试（`tests/architecture.rs`）：限制 `inventory_balances` 与 `inventory_movements` 仅在 `modules/inventory/repository.rs` 与 `App::truncate` 访问。
- 契约与注释测试（`tests/requests/openapi.rs`、`tests/models/schema_comments.rs`）：校验全部新路由、分页参数、离线 OpenAPI 一致性及全部表/字段数据库注释。
- 请求集成测试（`tests/requests/inventory.rs`）：覆盖 PRD [3.10.8 验收场景](../prd/inventory.md#3108-验收场景) I01–I12 与并发过账/撤权/删 SKU 竞争。
