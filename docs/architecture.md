# 项目架构

项目采用 Loco 管理应用启动、路由、中间件、配置、任务和迁移。应用 Crate 按业务模块组织，
数据库迁移由现有 `migration` Crate 管理。当前的参考实现是用户模块。业务意图、角色权限和
模块之间的业务规则见 [产品需求文档（PRD）](prd.md)。

## 目录与依赖

Loco 的应用入口和代码生成器使用框架约定的路径。新增控制器仍由生成器写入
`src/controllers/`，路由在 `src/app.rs` 注册。项目的目录模块沿用 `mod.rs` 声明子模块，
通过模块入口暴露调用方需要的项。 [Loco 控制器生成约定](https://loco.rs/docs/how-to/add-controller/) · [Rust 文件模块](https://doc.rust-lang.org/book/ch07-05-separating-modules-into-different-files.html)

| 位置 | 职责 |
|---|---|
| `src/lib.rs` | 声明应用模块，导出 `app` 入口 |
| `src/app.rs` | Loco 启动、路由、任务和 Seed/Truncate 注册 |
| `src/controllers/`、`src/views/` | 解析请求、转换用例输入与输出、声明 OpenAPI |
| `src/http/` | HTTP 会话提取、会话错误映射和全应用 OpenAPI 注册 |
| `src/authentication/` | JWT 签发、验签和已验证的会话类型 |
| `src/modules/<业务>/mod.rs` | 向 Crate 内导出用例和调用者需要的类型 |
| 模块内 `service.rs`、`types.rs`、`error.rs` | 用例、授权、事务边界、业务类型和错误 |
| 模块内 `repository.rs` | 查询、写入、锁、数据库约束映射 |
| `src/modules/admin_write.rs` | 品牌、供应商、客户、货物和规格型号（SKU）共用的管理员写事务与授权 |
| `src/models/` | SeaORM 生成实体、局部行为与保存钩子 |
| `src/database/` | 通用分页查询、PostgreSQL 搜索转义、数据库错误和测试库连接保护 |
| `src/shared/` | 与 HTTP、数据库和具体业务无关的共用分页参数及字段校验 |
| `src/tasks/` | Loco 任务参数解析与运维结果 |

用户代码对应以下路径。模型模块和业务模块都有 `users` 这个名字，分别由各自的 `mod.rs` 声明。

```text
src/
├── models/
│   ├── mod.rs
│   ├── users.rs                  # 为生成的用户实体实现密码验证和保存钩子
│   └── _entities/
│       └── users.rs              # SeaORM 生成的 users 表映射
└── modules/
    ├── mod.rs
    └── users/
        ├── mod.rs                # 用户模块的调用入口
        ├── service.rs            # 用例、授权和事务
        ├── repository.rs         # 用户持久化和查询
        ├── types.rs              # 用例参数和结果
        ├── validation.rs         # 建号、编辑、改密和登录共用的字段规则
        └── error.rs              # 业务错误
```

入口从 `AppContext` 取得数据库连接或框架配置，业务逻辑经 Service 到私有 Repository。
Service 可使用 SeaORM 连接、事务、已验证的会话和通用值类型。HTTP 请求、状态码、响应和
OpenAPI 路径由 HTTP 接入层处理，令牌的签发和验签由认证模块负责。外部取值固定的业务枚举可复用 Serde 和 `ToSchema` 声明。
外部程序和集成测试通过 `anda_erp_api::app::App` 使用应用。

用户列表展示了分工。Service 根据数据库验证后的角色选择可见范围，Repository 将权限范围
和筛选组合进同一查询，以 `shared` 提供的已校验分页参数调用 `database` 的分页查询。
查询先计数，再用相同条件按 `created_at DESC, id DESC` 查询当页。
并发写入可能使两条查询看到不同快照，分页元数据以计数为准。需要同一快照的报表或导出
应在对应设计中确定查询形态和隔离级别。
控制器（`src/controllers/users.rs`） · 用户 Service（`src/modules/users/service.rs`） ·
用户 Repository（`src/modules/users/repository.rs`） · 分页参数（`src/shared/pagination.rs`） ·
分页查询（`src/database/pagination.rs`） · [接口响应规范](api-response.md)

## 数据归属和源码检查

用户模块拥有 `users` 的业务读写。更新用户资料、角色、状态、密码和删除都经用户模块用例。
Entity 使用具体路径，仅在所属 Repository、Model 及登记的例外中访问。

| 数据 | 直接访问位置 | 用途 |
|---|---|---|
| `users` 和对应数据库枚举 | `src/modules/users/repository.rs` | 用户持久化、查询和枚举转换 |
| `users` 的 `Model`、`ActiveModel` | `src/models/users.rs` | 密码验证与保存钩子 |
| `users` 的 `Entity`、`ActiveModel` | `src/app.rs` 的 `App::truncate`、`App::seed` | Loco 清表和种子数据 |
| `brands` 和 `brand_status` | `src/modules/brands/repository.rs` | 品牌持久化、查询和枚举转换 |
| `brands` 的 `ActiveModel` | `src/models/brands.rs` | 生成 UUIDv7 并维护更新时间 |
| `brands` 的 `Entity` | `src/app.rs` 的 `App::truncate` | Loco 清表 |
| `suppliers`、`supplier_status` 和 `supplier_source` | `src/modules/suppliers/repository.rs` | 供应商持久化、查询和枚举转换 |
| `suppliers` 的 `ActiveModel` | `src/models/suppliers.rs` | 生成 UUIDv7 并维护更新时间 |
| `suppliers` 的 `Entity` | `src/app.rs` 的 `App::truncate` | Loco 清表 |
| `customers`、`customer_type` 和 `customer_status` | `src/modules/customers/repository.rs` | 客户持久化、查询、锁和枚举转换 |
| `customers` 的 `ActiveModel` | `src/models/customers.rs` | 生成 UUIDv7 并维护更新时间 |
| `customers` 的 `Entity` | `src/app.rs` 的 `App::truncate` | Loco 清表 |
| `goods_categories`、`goods_category_node_type` 和 `goods_category_status` | `src/modules/goods_categories/repository.rs` | 类目树查询、持久化、锁和枚举转换 |
| `goods_categories` 的 `ActiveModel` | `src/models/goods_categories.rs` | 生成 UUIDv7 并维护更新时间 |
| `goods_categories` 的 `Entity` | `src/app.rs` 的 `App::truncate` | Loco 清表 |
| `goods` 和 `goods_status` | `src/modules/goods/repository.rs` | 货物持久化、行锁和约束错误映射 |
| `goods`、`brands`、`goods_categories` 的查询列及状态枚举 | `src/modules/goods/queries.rs` | 货物管理只读联查。仅返回未删除货物，按原 ID 读取关联档案及其展示状态 |
| `goods` 的 `ActiveModel` | `src/models/goods.rs` | 生成 UUIDv7 并维护更新时间 |
| `goods` 的 `Entity` | `src/app.rs` 的 `App::truncate` | Loco 清表 |
| `skus` 和 `sku_status` | `src/modules/skus/repository.rs` | 规格型号持久化、行锁、关联检查和约束错误映射 |
| `skus`、`goods`、`brands`、`goods_categories` 的查询列及规格型号、货物状态枚举 | `src/modules/skus/queries.rs` | 规格型号只读联查。管理查询只读未删除规格型号，按原编号回读包含软删除的规格型号和原档案 |
| `skus` 的 `ActiveModel` | `src/models/skus.rs` | 生成 UUIDv7 并维护更新时间 |
| `skus` 的 `Entity` | `src/app.rs` 的 `App::truncate` | Loco 清表 |
| `purchases`、`purchase_lines`、`purchase_orders`、`purchase_supplier_reviews` | `src/modules/purchases/repository.rs` | 采购模块持有，负责草稿、批量归单与校验、评价 |
| `supplier_skus` | `src/modules/suppliers/repository.rs` | 供应商持有，仅写入手动添加的规格 |
| 采购主表、明细、订单、评价及 `supplier_skus`、`suppliers`、`skus`、`goods`、`brands`、`goods_categories`、`users`（仅评价人 ID 和昵称） | `src/modules/purchases/queries.rs` | 原生 SQL 只读联查，批量比价、按采购单汇总供应商评分及回读原单和评论。三种角色通过会话校验后可查成本，不能向公共选项返回价格 |
| `supplier_skus`、`purchases`、`purchase_lines`、`skus`、`goods`、`brands`、`goods_categories` | `src/modules/suppliers/queries.rs` | 原生 SQL 合并手动记录和已确认明细，供采购匹配复用。三种角色可查供应货物及来源，保留原档案状态 |
| 上述四张采购表与 `supplier_skus` 的 `Entity` | `src/app.rs` 的 `App::truncate` | Loco 清表 |
| `inventory_balances`、`inventory_movements` | `src/modules/inventory/repository.rs` | 库存模块持有，负责余额行锁、原子更新、零库存校验与不可变流水写入 |
| `inventory_balances`、`inventory_movements`、`skus`、`goods`、`brands`、`goods_categories`、`users`（仅操作人昵称） | `src/modules/inventory/queries.rs` | 原生 SQL 只读联查，提供批量 SKU 汇总、货物库存面板、单 SKU 年月明细与流水分页 |
| `inventory_balances`、`inventory_movements` 的 `Entity` | `src/app.rs` 的 `App::truncate` | Loco 清表 |

品牌与供应商模块分别拥有 `brands` 和 `suppliers` 的业务读写。各自的编号由 PostgreSQL 序列分配，
名称使用按小写值比较、仅涵盖未删除记录的唯一索引。品牌企业名称有独立的同类索引，只涵盖已填写的记录。
软删除通过 `deleted_at` 标记。
采购明细在关联供应商时保存名称快照。手动供货记录按供应商 ID 和 SKU 编号唯一，查询时与已确认采购历史合并去重。 [4 跨模块关联](prd/module-relations.md)

客户模块拥有 `customers` 的业务读写。数据库为客户分配独立序列编码，只对未删除的单位客户
按名称小写值检查重名。联系人存为 JSONB 数组。 [3.6 客户管理](prd/customers.md)

货物类目模块拥有 `goods_categories` 的业务读写。树结构由 `parent_id` 表示，编码独立生成并在创建后固定。
货物关联校验、默认规格清单与历史统计单位查询由类目模块提供。 [4.6 货物与类目](prd/module-relations.md#46-货物与类目)

货物模块拥有 `goods` 的业务读写。未删除货物按品牌 ID 与货物节点 ID 组合唯一。
新增或更换引用时通过品牌、类目模块锁定并校验目标。管理查询按原关联 ID 读取资料。
[3.7 货物管理](prd/goods.md)

规格型号模块拥有 `skus` 的业务读写。规格型号写入通过货物模块锁定所属档案，货物模块通过规格型号模块查询名下记录。规格型号列表按货物档案原关联读取展示信息。 [4.7 货物与规格型号](prd/module-relations.md#47-货物与规格型号)

迁移和专用测试数据库夹具也可直接访问数据库。报表或复杂跨模块只读联查可集中在专用查询模块，
按具体文件登记所读表、数据可见范围和例外理由，并返回专用查询结果类型。涉及写入时调用源模块。
新增例外时同步更新本说明和源码检查名单。

CI 通过 `syn` 检查生产代码的路径和导入，覆盖分组、别名、重导出以及 CLI 特权用例的位置。
生成实体通过具体路径使用，生成的 prelude 和通配导入不能用于访问 Entity。Rust 可见性保护
Repository 和身份构造。宏生成代码、原生 SQL 的目标表、报表只读约束和实际调用行为经代码审查
与数据库测试验证。 架构测试（`tests/architecture.rs`）

### 逻辑外键

项目所有数据库表统一使用逻辑外键。关联字段通常保存目标记录的 ID。迁移不创建物理外键约束或数据库级联操作。
新增或更换关联时，Service 在保存的同一事务内通过目标所属模块校验记录存在，并检查该业务要求的状态与类型。
若目标状态变更与关联保存可能并发，按事务与并发约定保证两者的生效顺序。

规格型号以 `skus.goods_id` 关联货物档案。采购、销售和库存按设计使用 `sku_code` 保存全局唯一且固定的 `skus.code`。历史查询按原编号回读，包括已软删除的记录。 [规格型号管理设计](design/skus.md)

目标记录的停用、删除及既有引用按对应 PRD 处理。需要历史追溯的记录按约定保留，既有引用继续通过原关联键读取。
关联字段的非空、组合唯一等约束继续由数据库保证，查询索引按实际访问方式设计。

## 会话与特权操作

HTTP 提取器从请求取得 JWT，使用当前应用的配置调用认证模块。认证模块签发和验证 HS256 JWT，
通过验签和时效检查后构造 `VerifiedSession`，结构字段留在认证模块内部。
用户模块的 `validate_session` 接受数据库连接或事务，校验账号存在、未删除、启用且更新时间戳匹配，
返回带有账号 ID 和数据库当前角色的 `Actor`。`Actor` 表示校验当时的状态。
其他模块使用此入口后，根据自身资源和操作决定授权。要求授权与写入按确定顺序生效的用例，
须在写事务内按约定的加锁顺序重新校验。

HTTP 建号使用经过验签的会话，在写事务内复核操作者和可分配角色。CLI 的
`create_user_from_cli` 仅供注册任务 `UserCreate::run` 调用，特权由 CLI 运行环境控制。
两个入口共用字段校验、密码哈希、写锁、约束错误映射与保存钩子。
JWT 实现（`src/authentication/jwt.rs`） · HTTP 会话提取与错误映射（`src/http/session.rs`） · CLI 建号任务（`src/tasks/user_create.rs`）

品牌、供应商、客户、货物和规格型号的写事务复用 `admin_write`。它通过 `validate_session_for_write` 先对操作者账号
取得共享行锁并校验会话和角色，各档案用例随后锁定需要修改的记录。共享行锁允许同一操作者并发处理不同档案，
账号撤权与档案写入按取得账号行保护的顺序生效。 管理员写事务（`src/modules/admin_write.rs`）

货物类目写入通过 `admin_write::authorize` 复用上述账号和角色校验，保留独立的 READ COMMITTED 事务，随后在读取目标前取得 `goods_categories` 的 `SHARE ROW EXCLUSIVE` 表锁。
新增、编辑、启停和删除按取锁顺序串行执行，普通树查询读取已提交的数据。分类节点级联启停在单个事务内更新所有未删除后代。
货物保存关联时可在各自事务内锁定目标类目行并复核类型与状态，和类目的停用或软删除按行锁顺序生效。

规格型号写入在账号锁之后先锁货物行，再锁要修改的规格型号行。货物归属更改与删除持有同一货物行锁后查询规格型号。 [4.7 货物与规格型号](prd/module-relations.md#47-货物与规格型号)

新建货物档案时，货物用例按品牌、货物节点的顺序取共享行锁，从锁定的节点读取默认规格。货物档案写入后，由规格型号模块使用同一事务生成编号和记录。类目清单修改与建档读取竞争同一类目行。 [4.6.4 货物节点的默认规格](prd/module-relations.md#464-货物节点的默认规格)

采购三种角色均可经办。写入事务先用 `validate_session_for_write` 保护账号，新建时在同一事务保存采购主记录和全部明细。编辑、确认和评价锁定采购主记录。新增档案引用再按客户、货物、规格、供应商顺序加共享锁，同类按稳定键排序。确认时对已保存的原行取快照并归单，提交后供货查询即可读到该次采购。手动添加供货范围沿用 `admin_write`。详见 [采购写入顺序](design/purchases.md#5-写入顺序与一致性)。

库存三种角色均可查询和执行手工过账（期初与盘点调整）。库存过账、货物切换 `track_production_month` 与规格型号软删除统一遵循 `users -> goods -> skus -> inventory_balances` 的加锁顺序，余额行按 `(sku_code ASC, production_month ASC NULLS FIRST)` 排序锁定，避免并发死锁与负库存残留。详见 [库存后端设计](design/inventory.md#4-事务边界与统一加锁顺序)。

## 事务与并发

Service 开启、提交和回滚事务。Repository 使用传入的连接或事务。必须随用例一同提交的写入
和加锁函数显式接受 `&DatabaseTransaction`。账号写入先取得 `SHARE ROW EXCLUSIVE` 表锁，
再重新读取并校验授权，校验业务规则后写入。角色降级和停用共用最后一个启用超管的保护。删除时在同一写锁内检查目标已停用。
持久化使用 `ActiveModel::insert` 和 `update`，由钩子补齐 UUIDv7 并推进微秒精度时间戳，
使账号更新后的旧令牌失效。状态重复设置直接返回现状。
用户状态变更（`src/modules/users/service.rs`） · 保存钩子（`src/models/users.rs`）

并发登录验证使用 Windows、独立 PostgreSQL 16.4 和 Rust 调试构建。以两个 Tokio 异步工作线程
处理四路并发登录，每路五次请求，同时从运行时外每隔约 10 ms 调度一次 `/_health`，测量
请求在异步工作线程中的排队及处理延迟。两次运行使用相同账号、路由和探测方法。

| 请求 | 改造前 P95 | 改造后 P95 |
|---|---:|---:|
| 空载 `/_health` | 0.10 ms | 0.22 ms |
| 并发登录期间 `/_health` | 255.24 ms | 0.18 ms |
| 登录 | 817.62 ms | 626.73 ms |

根据压测结果，Loco 的 Argon2id 哈希和验密在 `spawn_blocking` 中运行，每个进程最多同时执行
两个密码任务。建号和改密仍在写锁内完成密码计算，并发登录占满计算名额时，持锁的写事务会
等待名额。PostgreSQL 回归验证了持锁顺序和约束。

另用独立 PostgreSQL 连接每约 9 ms 采样一次 `pg_locks`，测量当前实现从获得用户表写锁到释放
的近似时间。相同环境下，空载与四路持续登录期间各串行建号八次。空载持锁中位数为
268.63 ms，范围为 266.04 至 285.32 ms。并发登录时中位数为 716.23 ms，范围为
547.96 至 970.51 ms。持锁时间包含等待密码任务名额、执行密码计算和数据库写入的时间。

跨模块写入由发起用例持有事务并决定提交或回滚。参与者显式接收同一个 `&DatabaseTransaction`，
按各自数据归属读写并返回业务结果。以未来的采购收货入库为例，采购确认单据状态后调用库存的事务内
入库用例，并将单据状态、库存余额和流水一起提交。库存错误按业务上下文传给采购并保留原因，
最终由外层适配器映射。依赖方向为采购到库存。独立入库可开启事务后复用同一事务内能力，
对外接口随实际业务交付。

按业务场景选择行级锁、原子条件更新、乐观版本或唯一约束。相互竞争的用例采用相同的加锁顺序，
同类多行按稳定键加锁。若授权数据与业务数据必须同一顺序变更，锁定并重读相关授权行，
验证撤权先提交和业务先取得保护两种顺序。死锁和序列化失败由事务所有者处理。
具备幂等保障时可限次重试整个事务，其余失败回滚并向上返回。外部网络请求和无关耗时操作
安排在事务之外。幂等键、唯一约束、重复请求语义及回滚测试随真实业务一起交付。

## 开发与验证

先检查调用方和受影响的正常入口，界定数据归属、共用规则和写入所需事务。
新增 Loco Controller、Task 或 Migration 时使用对应生成器并保留注册标记。
生成后的入口调用业务用例，局部规则在相应模块测试。Repository 的筛选、约束、锁和回滚经
真实 PostgreSQL 验证。HTTP 契约与鉴权测试位于 `tests/requests/`，历史迁移位于 `tests/models/`，
运维任务位于 `tests/tasks/`。测试通过应用入口、任务、夹具或明确的 SQL 断言验证。

测试启动在 Loco 建立应用前检查覆盖后的有效连接配置，与独立声明的 `TEST_DB_TARGET` 匹配。
直接建立迁移或清理连接的测试也须先复用这项校验，现有数据库用例使用受保护的 Loco 连接。
启动回归通过隔离的 CLI 进程验证缺少声明和本地配置覆盖后的目标冲突。
验收运行格式检查、两组 Clippy、独立源码边界检查与 Workspace 测试。
测试库连接保护（`src/database/test_guard.rs`） · 后端仓库 `README.md` 的「测试」步骤 · CI（`.github/workflows/ci.yaml`）
