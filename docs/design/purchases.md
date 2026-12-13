# 采购管理后端设计

[采购 PRD](../prd/purchases.md) · [交互设计](../interaction/purchases.md) · [项目架构](../architecture.md) · [接口响应规范](../api-response.md)

**首期后端已实现。** 业务口径见 [PRD 3.9.9](../prd/purchases.md#399-规则确认记录)。接口字段与返回结构以 [OpenAPI](../openapi.json) 为准。

## 1. 业务边界

一次采购从一份可编辑草稿开始。采购明细先挂在采购上，确认时批量创建各供应商的采购单并将原行归单。保留一份明细和稳定的行 ID，方便未来按原行收货、退货和追溯。

| 位置 | 责任 |
| --- | --- |
| `src/controllers/purchases.rs`、`src/views/purchases.rs` | 会话提取、Serde 输入、validator 字段约束、视图转换、错误映射及 OpenAPI。采购单和供货范围接口共用此入口 |
| `src/modules/purchases/` | Service 持有事务，负责授权、引用校验、历史价口径、金额、分组和状态。私有 Repository 读写采购表。Model 负责实体局部行为 |
| `src/modules/purchases/queries.rs` | 批量匹配、比较与历史追溯的专用只读查询。只对获采购授权者返回价格与评分，按 [架构约定](../architecture.md#数据归属和源码检查) 登记查询范围 |
| 用户、供应商、规格、货物、客户模块 | 各自校验持有的数据。新增所需的事务内批量取锁和回读入口，采购不直接使用其他模块的私有 Repository |
| 库存模块 | 本次确认不调用。未来实际收货时由采购发起，共享事务写入库存余额与流水 |

复用规格查询（`src/modules/skus/queries.rs`）、供应商选项（`src/controllers/suppliers.rs`）和 [会话校验](../architecture.md#会话与特权操作)。现有 `skus::get_by_code` 可回读软删除数据，不能替代新引用的加锁复核。

超管、管理员和普通用户均可经办、查看成本和评分。采购写入由 Service 开启事务，通过 `users::validate_session_for_write` 取得真实操作者，不能套用限制普通用户的 `admin_write::run`。仅手工维护供货范围沿用供应商档案写权限。评价写入另校验负责人身份，不接受请求自报的经办人、评价人或角色。

## 2. 持久化与迁移

采购迁移（`migration/src/m20261212_154548_purchases.rs`）新增五张空表（采购四张、供应商一张）及两条归属编号列的序列，旧档案和既有接口无需回填或更名。部署时先执行迁移，再开放新接口。应用回退可保留新表，数据库向下迁移会删除采购记录、评价、供货关系和编号序列，已有业务数据时应先备份并核对恢复方案。

采用 PostgreSQL、SeaORM、UUIDv7 主键和[逻辑外键](../architecture.md#逻辑外键)。业务编号用独立序列生成，唯一、固定、允许跳号。建表迁移为全部字段添加业务注释，后续表注释迁移（`migration/src/m20261213_092514_document_purchase_tables.rs`）补齐五张表的用途说明。单独回退表注释迁移只移除这五条表注释。

| 表 | 关键列 | 约束及读取 |
| --- | --- | --- |
| `purchases` | `id, code, name, purchase_date, owner_id, customer_id, note, status, version, created_by, created_at, updated_at, confirmed_by, confirmed_at, confirmed_from_version, total_amount` | `code` 唯一，名称可重。状态为 `draft` 或 `confirmed`。版本从 1 递增。确认信息和最终金额仅确认后有值。按创建时间和 ID 倒序分页 |
| `purchase_lines` | `id, purchase_id, position, sku_code, supplier_id, supplier_name_snapshot, quantity, unit_price, line_amount, order_id` 及下述历史字段 | 采购内位置唯一。排序时保留行 ID。草稿允许供应商、数量和单价暂缺，`order_id` 为空。确认后每行只归入一张单 |
| `purchase_orders` | `id, code, purchase_id, supplier_id, supplier_name_snapshot, amount, created_at` | `code` 唯一，首期 `(purchase_id, supplier_id)` 唯一。按供应商和创建时间查询 |
| `supplier_skus`（供应商模块） | `supplier_id, sku_code, created_at` | 只记录手动添加的规格和首次添加时间。主键为 `(supplier_id, sku_code)`，另按 `(sku_code, supplier_id)` 索引 |
| `purchase_supplier_reviews` | `order_id, score, comment, reviewer_id, created_at, updated_at` | `order_id` 为主键，每张正式采购单至多一条评价。通过原单取得任务和供应商。评分为 1–5 整数星，评论可空，最多 500 字符 |

确认时在 `purchase_lines` 保存货物名称 `goods_name_snapshot`、类目 `goods_category_id`、规格名称 `sku_name_snapshot`、可空的型号 `model_snapshot` 和成交单位 `unit_snapshot`。这些字段保留原单内容。

明细索引覆盖 `(purchase_id, position)`、`order_id`、`(sku_code, supplier_id, order_id)`。为供应商详情查询增加已归单行的部分索引 `(supplier_id, sku_code, purchase_id)`。订单索引覆盖 `(supplier_id, created_at, id)`。按实际查询计划评估补充索引。确认时检查订单、行的采购 ID 与供应商 ID 同时相同，禁止跨采购挂行。若将来允许同次采购向同一家追加订单，需先调整唯一约束和确认批次语义。

### 金额、单位和时间

- 人民币金额使用十进制定点值。单价、参考价、小计和总额使用 `NUMERIC(20,3)`，接口输出固定三位小数的十进制字符串。输入超三位在入库前拒绝，避免数据库静默舍入。校验行乘积和累计值不溢出，不使用浮点数。
- 数量为正整数。按 SKU 的单个计价对象录入。由服务端从货物节点读取统计单位，确认时保存 `unit_snapshot`，请求不提交单位或换算系数。不同包装独立建档，不按包装数量展开。
- `line_amount = quantity × unit_price`，例如 `3 × 30.125 = 90.375`。按行金额求各单金额，再按单求总额。缺数量或价格时行金额为空。草稿返回 `priced_subtotal` 和 `incomplete_line_count`，分别表示已计价行金额之和与缺少必要信息的行数。预览与确认共用计算逻辑。
- 业务日期用 `YYYY-MM-DD`，由客户端按业务当天预填并提交，允许补录。确认顺序按服务端时间判断。日期时间以 UTC 输出到秒，版本校验不用格式化时间。

## 3. 接口与调用顺序

路径统一带 `/api`。下面列出采购路由（`src/controllers/purchases.rs`）与复用的档案接口。所有采购请求先验证会话及采购权限，读取范围不会因入口变化。分页、空白可选筛选和错误体沿用 [接口响应规范](../api-response.md)。

### 3.1 选货和供应商

| 方法与路径 | 输入 | 返回及用途 |
| --- | --- | --- |
| 现有 `GET /api/skus` | `available_for_new_reference=true`，可选 `keyword, goods_id` 与分页参数 | 选具体 SKU，读取 `code, name, model, goods, stat_unit`。不使用货物 ID 代替 SKU 编号 |
| 现有 `GET /api/suppliers/options`、`GET /api/customers/options` | 无 | 按原权限选择有效档案，不在公共选项中暴露采购价格。新建供应商用 `POST /api/suppliers`，同名客户用 `GET /api/customers/{id}` 核对编号 |
| `POST /api/purchase-supplier-matches/search` | `items`，每项有 `row_key, sku_code` 和可选的指定 `supplier_id` | 只读批量查询，原顺序逐行回传标识、候选家数、默认项、指定项及各自价格。一次查多行，避免逐行请求 |
| `GET /api/purchase-supplier-candidates` | `sku_code`，可选 `sort=price`、`rating` 或 `recent`（默认），支持分页 | 返回各候选 ID、名称、最近可比价、原成交单位、采购日期、确认时间、次数和评分。排序支持价格升序、评分降序或最近确认优先，缺值排末，供应商 ID 决定同值次序 |
| `GET /api/purchase-price-history` | `sku_code, supplier_id`，分页 | 返回授权可读的原单 ID、单号、业务日期、确认时间、数量、单位和单价，按原成交记录回显 |

同一行变更 SKU 或供应商时更新匹配用的 `row_key`，避免误用较早返回的匹配结果。手选供应商即使未在历史中出现，也能按 ID 校验并返回其资料。

**批量匹配请求示例**

```json
{
  "items": [
    {"row_key":"a","sku_code":"SKU000001"},
    {"row_key":"b","sku_code":"SKU000002"},
    {"row_key":"c","sku_code":"SKU000004"}
  ]
}
```

**对应响应示例**

```json
{
  "code": 0,
  "message": "查询成功",
  "data": {
    "items": [
      {
        "row_key":"a","sku_code":"SKU000001","supplier_count":1,
        "default_supplier":{
          "id":"0193f2ce-24bd-7b9a-88bb-3e50b2b783bf","name":"金盾厂家",
          "sku_code":"SKU000001","last_purchase_price":"35.000","last_purchase_unit":"具",
          "last_purchase_date":"2026-12-01","last_confirmed_at":"2026-12-01 08:30:00","purchase_count":3,
          "rating":4.9,"rating_count":12
        },
        "selected_supplier":null
      },
      {"row_key":"b","sku_code":"SKU000002","supplier_count":3,"default_supplier":null,"selected_supplier":null},
      {"row_key":"c","sku_code":"SKU000004","supplier_count":0,"default_supplier":null,"selected_supplier":null}
    ]
  }
}
```

每批 1–500 行。`row_key` 仅用于客户端关联响应，同批内唯一。家数按 SKU 去重统计，不受分页和可比价格数量影响。仅一家时给出 `default_supplier`，客户端优先保留明确选择。指定供应商的查询结果放在 `selected_supplier`，无指定时为空。无效的指定供应商必须提示失效，不能悄悄换用默认值。

### 3.2 草稿、预览和确认

| 方法与路径 | 输入与成功结果 |
| --- | --- |
| `POST /api/purchases` | 提交草稿内容，无需额外建单请求头。成功返回 `201`、`Location: /api/purchases/{id}` 和新草稿详情。首次保存超时后先查采购列表，避免重复提交 |
| `PUT /api/purchases/{id}` | 提交完整草稿、当前 `version` 与原行 ID，返回 `200`、保存后详情和新版本。仅对草稿开放 |
| `GET /api/purchases/{id}/preview` | 指定 `version`。返回 `200`、该版本的供应商分组、行、小计和总额。只读，不生成采购单 |
| `POST /api/purchases/{id}/confirmations` | 提交预览的 `version`，返回 `200`、采购 ID、确认状态、总额与原单列表。确认既有采购，不接受客户端订单分组和合计 |

**新建草稿示例**　四行示例中先保存前两行，第二行尚未选供应商。负责人从会话取得。

```json
{
  "name": "万达广场消防改造项目采购",
  "purchase_date": "2026-12-12",
  "customer_id": null,
  "note": null,
  "lines": [
    {
      "sku_code":"SKU000001","quantity":100,
      "supplier_id":"0193f2ce-24bd-7b9a-88bb-3e50b2b783bf","unit_price":"35.000"
    },
    {
      "sku_code":"SKU000002","quantity":20,
      "supplier_id":null,"unit_price":null
    }
  ]
}
```

- 名称去首尾空白后 1–100 字符，每次提交 1–500 行。每行必须有 SKU，缺少的成交信息用 `null`。填写的数值须满足格式和范围要求。完整替换时未传回的旧行视为删除，新增行不带 ID。拒绝重复、跨采购或已删除的行 ID，不得通过伪造 ID 绕过选货校验。
- 回传每行的 ID、位置、原编号、资料状态、供应商快照、数量、单位、单价、小计。以空值标明缺项，`position` 从 0 开始。已有手工价以草稿保存值为准。保存和确认时不得从历史价覆盖提交值。更换 SKU 或供应商须由调用方同时明确本次价格或清空。
- 预览与确认分别复核完整性。按提交的版本从库内重算，不信任客户端持有的预览结果。预览使用一致快照读取主记录和行，不跨请求持锁。原行的供应商状态作为提示，不因失效而拒绝预览或确认。

### 3.3 列表与回查

| 方法与路径 | 内容 |
| --- | --- |
| `GET /api/purchases` | `keyword` 搜名称和采购编号，支持 `status, date_from, date_to`，按业务日期含首尾筛选 |
| `GET /api/purchases/{id}` | 基本资料、版本、行、金额和子单摘要。草稿按原编号回读资料，确认后优先原单快照 |
| `GET /api/purchase-orders` | 以 `code, supplier_id, purchase_id, sku_code` 筛选。按 SKU 过滤时每单仅出现一次 |
| `GET /api/purchase-orders/{id}` | 该单供应商和明细、金额及所属采购 ID、编号和名称，不混入其他供应商的行 |

分页列表使用 `PageRequest`、`fetch_page` 和 `ApiResponse<Page<T>>`。未指定专属排序时按创建时间、ID 倒序。可选筛选省略、空串和纯空白时跳过。单据查询与历史价格均可按原关联回查，不要求对应档案仍可选。

### 3.4 评价供应商

按 [3.9.11](../prd/purchases.md#3911-供应商评价) 评价整张采购单。独立评价表只保存当前版本。任务、供应商和商品均通过原采购单查询。采购单和采购详情的订单项返回 `score`、`comment`、`can_review`。

| 方法与路径 | 输入与结果 |
| --- | --- |
| `PUT /api/purchase-orders/{id}/review` | 提交 `{"score":5,"comment":"按时交货"}`。返回 `order_id`、`score`、`comment`。首次创建返回 `201` 和 `Location`，修改或同值提交返回 `200` |
| `GET /api/suppliers/{id}/rating` | 返回 `supplier_id`、`rating`、`rating_count` 和从 `five_star_count` 到 `one_star_count` 的五项计数。没有评价时均分为空，各计数为零 |
| `GET /api/suppliers/{id}/reviews` | 分页参数 `page`、`page_size`。可组合筛选 `score`（1–5）、`only_commented`（默认 false）和 `sku_code`。按首次评价时间、采购单 ID 降序。分页总数仅统计匹配项 |

写入时校验会话，经采购单查出并锁定所属采购，核对 `actor.id == owner_id`。非负责人返回 `403/40301`，采购单不存在返回 `404/40411`。评分必填。评论去除首尾空白后最多 500 字符，不能含空字符。整体替换时省略评论、传 null 或纯空白均清空原评论。只在分数或评论变化时更新 `updated_at`，保留 `created_at`。不修改采购内容或供货关系。

三种角色均可查评分和明细。供应商停用或软删除后仍可按原 ID 查询、从原单评价。同名新 ID 独立统计。不存在的 ID 返回 `404/40404`。评分按全部已评价采购单统计，明细筛选不参与计算。

明细含 `order_id`、`order_code`、`purchase_id`、`purchase_code`、`purchase_name`、`supplier_id`、`supplier_name`（原单快照）、`reviewer_id`、`reviewer_name`（当前昵称）、`score`、`comment`、`created_at`、`updated_at` 和 `products`。按 SKU 筛选用存在性查询。先按评价分页，再批量取当页原单全部商品快照，按行序返回 `sku_code`、`goods_name`、`sku_name` 和 `model`，避免多行重复计数。

### 3.5 供应货物

| 方法与路径 | 输入与结果 |
| --- | --- |
| `GET /api/suppliers/{id}/skus` | 三种角色可查。分页返回所供 SKU、货物名称、规格、状态和来源。`manual` 表示已手动添加，`from_purchase` 表示有已确认采购，两者可同时为真。软删除供应商按原详情规则处理，历史采购另走原单查询 |
| `POST /api/suppliers/{id}/skus` | 超管、管理员提交 `sku_codes` 数组批量添加 1–500 项，重复编号去重。按供应商、货物及 SKU 有效性复核，任一无效则整体拒绝。返回 `200`，`added` 统计本次补齐手工来源的关系数，`existing` 统计已有手工来源的关系数，重试不重复绑定 |

供应商模块持有手动供货表。手工添加和草稿新增引用按货物、SKU、供应商的顺序锁定需核对的档案，同类按稳定键加锁。手工添加按 SKU 编号排序后批量插入，冲突时跳过，保留首次添加时间。只有采购历史的规格仍可由管理员手动添加，首次添加计入 `added`。

## 4. 供货记录与价格

1. 供应货物、批量匹配和候选比价共用供货来源查询（`src/modules/suppliers/queries.rs`）。用 `UNION ALL` 合并 `supplier_skus` 与已确认且已归单的 `purchase_lines`。按指定供应商或 SKU 集合筛选，再按供应商 ID 和 SKU 编号分组。手工记录的查询结果中 `order_id` 为空，采购记录保留原订单 ID，用于识别来源和去重计次。候选仅包含启用且未删除的供应商。供过 4kg 不会自动匹配 8kg。
2. 按 `supplier_id, sku_code` 从已确认明细取历史价格，按 `confirmed_at DESC, order_id DESC, position DESC` 取最近行。业务日期用于展示，补录不改变实际确认顺序。次数按不同采购单去重。已绑定但无成交价时保留候选，价格、日期为空，次数为 0。
3. 按原供应商 ID 汇总每张已评价采购单的当前评分，均分保留一位小数，先汇总再与候选关联，防止按订单明细重复加权。无评价时返回 `rating: null` 和 `rating_count: 0`。同名重建不继承评分。
4. 自动匹配与价格均为建议。校验手动选择依据供应商当前有效性，无需先有成交记录。比较结果不直接写入订单，保存后才成为行上明确的选择。

## 5. 写入顺序与一致性

### 保存草稿

新建时在事务内校验会话、草稿内容及引用，写入采购主记录和全部明细，任一步失败则整笔回滚。现阶段由前端控制重复提交，后端尚未对新建请求去重。待各业务模块开发完成后，由后端统一设计并实现防重复提交机制。编辑已有草稿使用 `PUT`，按采购 ID 和当前版本更新。

- 新增或更换 SKU 时，通过来源模块按货物 ID、SKU 编号的稳定顺序先锁货物再锁规格，复核归属和可用性。原行保留相同 SKU 时可回读停用或软删除记录。拆分新增行仍做新引用检查。
- 以数据库中同一采购、同一行 ID、同一 SKU 及供应商 ID 判断原引用，禁止用客户端状态标识代替校验。保留原引用时沿用名称快照，允许原供应商已停用或软删除。新行、复制、拆分、更换 SKU 或换选供应商时按 ID 排序锁定并复核新供应商有效性，记录新快照。清空供应商同时清空快照。客户新增或更换时校验可用，保留原关联不阻止编辑。
- 更新已有草稿先取得采购主记录行锁，校验通过才更新行和版本。版本不匹配不得覆盖。新建与更新均返回保存后的行 ID，客户端下一次保存必须沿用。

### 确认采购

1. 在同一写事务里校验操作者，锁定采购主记录。已确认且输入版本等于 `confirmed_from_version` 时返回原结果，不能因后续供应商失效重新拆单。其余旧版本或状态冲突拒绝。
2. 在采购主记录锁保护下，单次联查读取原行与当前商品资料，逐行检查数量、单位来源、供应商 ID 和价格等必要信息。原 SKU 和供应商允许按原编号或 ID 回读停用及软删除记录，不能依赖仅查有效档案的查询或过滤掉这些行。
3. 重算金额，按供应商 ID 稳定分组。若同一供应商因草稿期间改名存在不同快照，取同组 `position` 最小的行的名称快照。预览须显示采用的名称和当前名称差异，确认固定采购单表头名称，各行保留各自关联快照。
4. 批量插入采购单，在同一条更新中按采购 ID、供应商 ID 和明细 ID 匹配，写回订单 ID 和商品快照。核对更新行数、未归单行、逐单小计和采购总额后，记录确认人、确认时间、原版本及总额，版本加一，状态改为 `confirmed`。事务提交后供货范围可从原明细查出，确认过程不写 `supplier_skus`，也不改变档案的可选状态。
5. 一次提交。失败整笔回滚，序列跳号可接受。并发确认通过采购主记录行锁串行化，同版本重试返回相同订单 ID。客户端超时先读原采购，禁止重新创建。库存、通知、付款均不属于本事务。

## 6. 错误与验证

遵循 [HTTP 状态码与业务错误码](../api-response.md#http-状态码与业务错误码)。输入层按固定字段顺序定位首错，数组下标从 0 开始，例如 `lines[1].unit_price` 表示第二行单价，`items[1].row_key` 表示第二个匹配项的行标识。错误响应 `data` 固定为空，日志按 `validation_issues` 记录安全规则，不记录完整请求、凭证或采购价格。

| 情形 | HTTP 与业务码 |
| --- | --- |
| JSON 语法、必填字段、格式、范围或重复行 ID 错误 | `400/40001` 或 `400/40002` |
| 无有效会话、无采购权限 | `401/40102`、`403/40301` |
| 新选供应商、客户、SKU 不存在或已删除 | `404/40404`、`404/40407`、`404/40409` |
| 新引用的规格或其货物档案不可选，且 SKU 仍存在未删除 | `409/40925` |
| 采购或采购单不存在 | `404/40410`、`404/40411` |
| 草稿未完整、状态不允许、版本过期、新选供应商已停用、客户停用 | HTTP `409`，依次为 `40932`、`40930`、`40929`、`40927`、`40928`。原行保留失效供应商时不报此冲突 |
| 未预期的持久化错误 | `500/50001`，回滚并返回通用提示 |

业务码由 `ApiError` 集中分配，同步更新规范、OpenAPI 和请求测试。已保存草稿缺项属于状态冲突，请求字段本身非法属于参数错误。

### 建议验证顺序

| PRD 用例 | 后端检查 |
| --- | --- |
| P01–P03 | 批量查询与单项结果一致，比较去重、同价排序、无评分、不同包装、手动选新供应商和查询次数 |
| P04–P06 | 草稿往返、分行、新增与删除、缺项定位、三位单价和分组金额。四行生成三单共 7,600.000 元 |
| P07–P08 | 供应商或 SKU 与确认并发，覆盖两种提交顺序。改名、停用、软删除和同名重建后核对历史 |
| P09–P10 | 双连接并发编辑、重复确认、撤权，以及第二单写入失败后的数据库状态 |
| P11–P12 | 校验三位金额与超精度拒绝、不同包装独立取价、原成交单位与当前统计单位、跨入口回查和分页去重 |
| P13–P16 | 三种角色读写、手工维护权限、手动添加与采购确认并发、同单评价去重、越权代评、原供应商失效与新选并发 |
| P17–P18 | 联调时核对同一次操作只发送一次新建请求，超时后不自动重发。验证编辑和确认只影响指定采购。核对仅有采购历史时手工表为空，后补手动记录时供货家数和成交次数不变 |
| P19–P20 | 同一单多行、未评和改评的权重，候选与总体评分一致，分星计数、组合筛选、整单回显、评论替换和长度边界 |

上述清单包括人工验收和自动回归。采购请求测试（`tests/requests/purchases.rs`）覆盖拆单、回查、版本竞争、档案失效、供货来源去重、撤权和失败回滚。接口文档测试（`tests/requests/openapi.rs`）校验路由、鉴权、创建响应与分页。交付时运行项目检查（`AGENTS.md`）和 后端仓库 `README.md` 的「测试」步骤。
