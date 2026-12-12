# 采购管理后端设计

[采购 PRD](../prd/purchases.md) · [交互设计](../interaction/purchases.md) · [项目架构](../architecture.md) · [接口响应规范](../api-response.md)

**拟议方案，尚未实现。** 业务口径见 [PRD 3.9.9](../prd/purchases.md#399-规则确认记录)。表名和接口用于评审，已发布接口以 [OpenAPI](../../README.md#接口文档) 为准。

## 1. 业务边界

一次采购从一份可编辑草稿开始。采购明细先挂在采购上，确认时批量创建各供应商的采购单并将原行归单。保留一份明细和稳定的行 ID，方便未来按原行收货、退货和追溯。

| 位置 | 责任 |
| --- | --- |
| 规划的 `src/controllers/purchases.rs`、`src/views/purchases.rs` | 会话提取、Serde 输入、validator 字段约束、视图转换、错误映射及 OpenAPI。采购单查询可按资源单独组织 |
| 规划的 `src/modules/purchases/` | Service 持有事务，负责授权、引用校验、历史价口径、金额、分组和状态。私有 Repository 读写采购表。Model 负责实体局部行为 |
| 规划的 `src/modules/purchases/queries.rs` | 批量匹配、比较与历史追溯的专用只读查询。只对获采购授权者返回价格与评分，按 [架构约定](../architecture.md#数据归属和源码检查) 登记所读表和源码检查例外后使用 |
| 用户、供应商、规格、货物、客户模块 | 各自校验持有的数据。新增所需的事务内批量取锁和回读入口，采购不直接使用其他模块的私有 Repository |
| 库存模块 | 本次确认不调用。未来实际收货时由采购发起，共享事务写入库存余额与流水 |

复用 [规格查询](../../src/modules/skus/queries.rs)、[供应商选项](../../src/controllers/suppliers.rs) 和 [会话校验](../architecture.md#会话与特权操作)。现有 `skus::get_by_code` 可回读软删除数据，不能替代新引用的加锁复核。

超管、管理员和普通用户均可经办、查看成本和评分。采购写入由 Service 开启事务，通过 `users::validate_session_for_write` 取得真实操作者，不能套用限制普通用户的 `admin_write::run`。仅手工维护供货范围沿用供应商档案写权限。评价写入另校验负责人身份，不接受请求自报的经办人、评价人或角色。

## 2. 持久化建议

采用 PostgreSQL、SeaORM、UUIDv7 主键和[逻辑外键](../architecture.md#逻辑外键)。业务编号用独立序列生成，唯一、固定、允许跳号。迁移为所有新列添加业务注释，按实体、注册、迁移和 OpenAPI 流程接入。

| 表 | 关键列 | 约束及读取 |
| --- | --- | --- |
| `purchases` | `id, code, name, purchase_date, owner_id, customer_id, note, status, version, created_by, created_at, updated_at, confirmed_by, confirmed_at, confirmed_from_version, total_amount` | `code` 唯一，名称可重。状态为 `draft` 或 `confirmed`。版本从 1 递增。确认信息和最终金额仅确认后有值。按创建时间和 ID 倒序分页 |
| `purchase_lines` | `id, purchase_id, position, sku_code, supplier_id, supplier_name_snapshot, quantity, unit_snapshot, unit_price, line_amount, order_id` | 采购内位置唯一。行 ID 不随排序变化。草稿允许供应商和成交要素缺失，`order_id` 为空。确认后每行必须有且仅有一个归属单 |
| `purchase_lines` 历史字段 | `goods_name_snapshot, goods_category_id, sku_name_snapshot, model_snapshot` | 确认时按原 SKU 编号冻结。型号允许为空。成交字段随确认锁定，独立于类目当前统计单位 |
| `purchase_orders` | `id, code, purchase_id, supplier_id, supplier_name_snapshot, amount, created_at` | `code` 唯一，首期 `(purchase_id, supplier_id)` 唯一。按供应商和创建时间查询 |
| `purchase_requests` | `actor_id, request_key, request_hash, purchase_id` | 创建草稿重试建议使用 `(actor_id, request_key)` 唯一键，和草稿同事务保存。确认重试复用采购版本，不另建一份订单 |
| `supplier_skus`（供应商模块） | `supplier_id, sku_code, manual_added_at, first_order_at` | `(supplier_id, sku_code)` 唯一，另按 `(sku_code, supplier_id)` 索引。两个时间至少一个非空，标明手动或采购来源 |
| `purchase_supplier_reviews` | `purchase_id, supplier_id, score, reviewer_id, updated_at` | `(purchase_id, supplier_id)` 唯一，同次采购每家一份评价。建议整数 1–5 星，按 `supplier_id` 汇总，历史关联无需匹配有效档案 |

明细索引覆盖 `(purchase_id, position)`、`order_id`、`(sku_code, supplier_id, order_id)`。订单索引覆盖 `(supplier_id, created_at, id)`。按实际查询计划评估补充索引。确认时检查订单、行的采购 ID 与供应商 ID 同时相同，禁止跨采购挂行。若将来允许同次采购向同一家追加订单，需先调整唯一约束和确认批次语义。

### 金额、单位和时间

- 人民币金额使用十进制定点值。单价、参考价、小计和总额建议使用 `NUMERIC(20,3)`，接口输出固定三位小数的十进制字符串。输入超三位在入库前拒绝，避免数据库静默舍入。校验行乘积和累计值不溢出，不使用浮点数。
- 数量建议为正整数。按 SKU 的单个计价对象录入。由服务端从货物节点读取统计单位，确认时保存 `unit_snapshot`，请求不提交单位或换算系数。不同包装独立建档，不按包装数量展开。
- `line_amount = quantity × unit_price`，例如 `3 × 30.125 = 90.375`。按行金额求各单金额，再按单求总额。缺数量或价格时行金额为空。草稿返回 `priced_subtotal` 和 `incomplete_line_count`，分别表示已计价行金额之和与缺少必要信息的行数。预览与确认共用计算逻辑。
- 业务日期用 `YYYY-MM-DD`，由客户端按业务当天预填并提交，允许补录。确认顺序按服务端时间判断。日期时间以 UTC 输出到秒，版本校验不用格式化时间。

## 3. 接口规划

路径统一带 `/api`。除明确标注为现有的资源外均为提案。所有采购请求先验证会话及采购权限，读取范围不会因入口变化。分页、空白可选筛选和错误体沿用 [接口响应规范](../api-response.md)。

### 3.1 选货和供应商

| 方法与路径 | 输入 | 返回及用途 |
| --- | --- | --- |
| 现有 `GET /api/skus` | `available_for_new_reference=true`，可选 `keyword, goods_id` 与分页参数 | 选具体 SKU，读取 `code, name, model, goods, stat_unit`。不使用货物 ID 代替 SKU 编号 |
| 现有 `GET /api/suppliers/options`、`GET /api/customers/options` | 无 | 按原权限选择有效档案，不在公共选项中暴露采购价格。新建供应商用 `POST /api/suppliers`，同名客户用 `GET /api/customers/{id}` 核对编号 |
| `POST /api/purchase-supplier-matches/search` | `items`，每项有 `row_key, sku_code` 和可选的指定 `supplier_id` | 只读批量查询，原顺序逐行回传标识、候选家数、默认项、指定项及各自价格。一次查多行，避免逐行请求 |
| `GET /api/purchase-supplier-candidates` | `sku_code`，可选排序、分页 | 返回各候选 ID、名称、最近可比价、采购日期、确认时间、次数和评分。排序支持价格升序、评分降序或最近确认优先，缺值排末，供应商 ID 决定同值次序 |
| `GET /api/purchase-price-history` | `sku_code, supplier_id`，分页 | 返回授权可读的原单 ID、单号、业务日期、确认时间、数量、单位和单价，按原成交记录回显 |

同一行变更 SKU 或供应商时生成新的请求标识。手选供应商即使未在历史中出现，也能按 ID 校验并返回其资料。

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
          "last_purchase_price":"35.000","last_purchase_date":"2026-12-01",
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

`row_key` 仅用于客户端关联响应，同批内唯一。家数按 SKU 去重统计，不受分页和可比价格数量影响。仅一家时给出 `default_supplier`，客户端优先保留明确选择。指定供应商的查询结果放在 `selected_supplier`，无指定时为空。无效的指定供应商必须提示失效，不能悄悄换用默认值。

### 3.2 草稿、预览和确认

| 方法与路径 | 输入与成功结果 |
| --- | --- |
| `POST /api/purchases` | 草稿内容和请求头 `Idempotency-Key`。首次返回 `201`、`Location: /api/purchases/{id}` 及详情。相同操作者同键同内容返回原资源，重用键但内容不同报冲突 |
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

- 建议名称去空白后 1–100 字符，至少一行。每行必须有 SKU，缺少的成交信息用 `null`。填写的数值须满足格式和范围要求。完整替换时未传回的旧行视为删除，新增行不带 ID。拒绝重复、跨采购或已删除的行 ID，不得通过伪造 ID 绕过选货校验。
- 回传每行的 ID、位置、原编号、资料状态、供应商快照、数量、单位、单价、小计和缺项提示。已有手工价以草稿保存值为准。保存和确认时不得从历史价覆盖提交值。更换 SKU 或供应商须由调用方同时明确本次价格或清空。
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

建议通过 `PUT /api/purchase-orders/{id}/review` 提交 `score`。采购和采购单详情返回本次评分与 `can_review`。写入事务校验会话并通过原采购单读取采购 ID、供应商 ID，锁定所属采购核对 `actor.id == owner_id`。不得以创建人、确认人或管理员身份绕过。非负责人返回 `403/40301`。

按 [3.9.11](../prd/purchases.md#3911-供应商评价) 的建议，从正式单生成起允许评价，采购完成后仍可操作。无需供应商仍处于启用状态。首次写入返回 `201` 和评价资源的 `Location`，更新或同值重试返回 `200`。同一采购同一家重复提交不增加评价数。评价不改变采购内容或供货关系。

### 3.5 供应货物

| 方法与路径 | 输入与结果 |
| --- | --- |
| `GET /api/suppliers/{id}/skus` | 三种角色可查。分页返回所供 SKU、货物名称、规格、状态和绑定来源。软删除供应商按原详情规则处理，历史采购另走原单查询 |
| `POST /api/suppliers/{id}/skus` | 超管、管理员提交 `sku_codes` 数组批量添加。按供应商、货物及 SKU 有效性复核，任一无效则整体拒绝。返回 `200` 及新增和已有的数量，重试不重复绑定 |

供货表由供应商模块持有。手工添加与采购确认都按货物、SKU、供应商的顺序锁定需核对的档案，同类按稳定键加锁。关系按供应商 ID 和 SKU 编号排序后写入，冲突时只补齐本次来源时间，不能覆盖另一来源。采购自动绑定仅允许在采购确认事务内调用，禁止普通用户通过手动接口提交采购来源。

## 4. 供货记录与价格

1. 从供应商模块的 `supplier_skus` 按 SKU 集合批量获取关系，与启用且未删除的供应商取交集，去重计算家数。仅绑定 4kg 时不为 8kg 推荐该供应商。同名重建的供应商或规格使用独立键。手动与自动两种来源均可单独形成候选，不依赖成交历史。
2. 按 `supplier_id, sku_code` 从已确认明细取历史价格，按 `confirmed_at DESC, order_id DESC, position DESC` 取最近行。业务日期用于展示，补录不改变实际确认顺序。次数按不同采购单去重。已绑定但无成交价时保留候选，价格、日期为空，次数为 0。
3. 按原供应商 ID 汇总不同采购的评分，建议均分保留一位小数，先汇总再与候选关联，防止按订单明细重复加权。无评价时返回 `rating: null` 和 `rating_count: 0`。同名重建不继承评分。
4. 自动匹配与价格均为建议。校验手动选择依据供应商当前有效性，无需先有成交记录。比较结果不直接写入订单，保存后才成为行上明确的选择。

## 5. 写入顺序与一致性

### 保存草稿

事务中先校验账号与角色，再锁定原采购并检查状态及版本。按稳定顺序处理旧行，校验行归属。新建请求先校验授权和幂等键。请求摘要包含规范化后的全部业务字段和行顺序。同键并发依赖唯一约束，失败事务回滚后重读已提交记录并比较内容。

- 新增或更换 SKU 时，通过来源模块按货物 ID、SKU 编号的稳定顺序先锁货物再锁规格，复核归属和可用性。原行保留相同 SKU 时可回读停用或软删除记录。拆分新增行仍做新引用检查。
- 以数据库中同一采购、同一行 ID、同一 SKU 及供应商 ID 判断原引用，禁止用客户端状态标识代替校验。保留原引用时沿用名称快照，允许原供应商已停用或软删除。新行、复制、拆分、更换 SKU 或换选供应商时按 ID 排序锁定并复核新供应商有效性，记录新快照。清空供应商同时清空快照。客户新增或更换时校验可用，保留原关联不阻止编辑。
- 更新已有草稿先取得采购主记录行锁，校验通过才更新行和版本。版本不匹配不得覆盖。新建与更新均返回保存后的行 ID，客户端下一次保存必须沿用。

### 确认采购

1. 在同一写事务里校验操作者，锁定采购主记录。已确认且输入版本等于 `confirmed_from_version` 时返回原结果，不能因后续供应商失效重新拆单。其余旧版本或状态冲突拒绝。
2. 按保存相同顺序保护原行，逐行检查数量、单位来源、供应商 ID 和价格等必要信息。原 SKU 和供应商允许按原编号或 ID 回读停用及软删除记录，不能依赖仅查有效档案的查询或过滤掉这些行。
3. 重算金额，按供应商 ID 稳定分组。若同一供应商因草稿期间改名存在不同快照，建议取同组 `position` 最小的行的名称快照。预览须显示采用的名称和当前名称差异，确认固定采购单表头名称，各行保留各自关联快照。
4. 插入采购单，写回每行订单 ID 和商品快照。校验已归单行数及金额后，在同一事务调用供应商模块按去重的 `(supplier_id, sku_code)` 写入采购来源。这里使用已保存的原引用，允许供应商或 SKU 后来失效，不能重新启用档案或将其加入可用候选。记录确认人、确认时间、原版本及总额，版本加一，状态改为 `confirmed`。
5. 一次提交。失败整笔回滚，序列跳号可接受。并发确认通过采购主记录行锁串行化，同版本重试返回相同订单 ID。客户端超时先读原采购，禁止重新创建。库存、通知、付款均不属于本事务。

## 6. 错误与验证

遵循 [HTTP 状态码与业务错误码](../api-response.md#http-状态码与业务错误码)。输入层按固定字段顺序定位首错，行字段例如 `lines[1].unit_price`。错误响应 `data` 固定为空，日志按 `validation_issues` 记录安全规则，不记录完整请求、凭证或采购价格。

| 情形 | HTTP 与业务码 |
| --- | --- |
| JSON 语法、必填字段、格式、范围或重复行 ID 错误 | `400/40001` 或 `400/40002` |
| 无有效会话、无采购权限 | `401/40102`、`403/40301` |
| 新选供应商、客户、SKU 不存在或已删除 | `404/40404`、`404/40407`、`404/40409` |
| 新引用的规格或其货物档案不可选，且 SKU 仍存在未删除 | `409/40925`，沿用预留码 |
| 采购或采购单不存在 | `404`，分别分配专用码 |
| 草稿未完整、状态不允许、版本过期、幂等键内容冲突、新选供应商已停用、客户停用 | `409`，各自使用独立业务码。原行保留失效供应商时不报此冲突 |
| 未预期的持久化错误 | `500/50001`，回滚并返回通用提示 |

新增业务码实施时由 `ApiError` 集中分配，同步更新规范、OpenAPI 和请求测试。已保存草稿缺项属于状态冲突，请求字段本身非法属于参数错误。

### 建议验证顺序

| PRD 用例 | 后端检查 |
| --- | --- |
| P01–P03 | 批量查询与单项结果一致，比较去重、同价排序、无评分、不同包装、手动选新供应商和查询次数 |
| P04–P06 | 草稿往返、分行、新增与删除、缺项定位、三位单价和分组金额。四行生成三单共 7,600.000 元 |
| P07–P08 | 供应商或 SKU 与确认并发，覆盖两种提交顺序。改名、停用、软删除和同名重建后核对历史 |
| P09–P10 | 双连接并发编辑、创建重试、重复确认、撤权，以及第二单写入失败后的数据库状态 |
| P11–P12 | 校验三位金额与超精度拒绝、不同包装独立取价、原成交单位与当前统计单位、跨入口回查和分页去重 |
| P13–P16 | 三种角色读写、手工维护权限、双来源并发绑定、同单评价去重、越权代评、原供应商失效与新选并发 |

以上均为开发后的验证计划。实际交付还需运行 [项目检查](../../AGENTS.md#完成前的检查) 和 [专用数据库回归](../../README.md#测试)。
