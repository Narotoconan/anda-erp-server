# 本应用的智能体指南

本项目是一个 [Loco](https://loco.rs) 应用。Loco 是 **Rust 生态中的 Rails**。当你
不确定某项功能该怎样实现时，通常可以遵循 Rails 的做法。Loco 与 Rails 的实现差异
源于 Rust 语言本身的约束。

## 开始前请先阅读

- 新增或修改业务模块前，阅读 [产品需求文档（PRD）](docs/prd.md)、[项目架构](docs/architecture.md)
  和 [ERP 开发 Skill](.agents/skills/erp-development/SKILL.md)。
- 新增或移动源文件时，按 [目录与依赖](docs/architecture.md#目录与依赖) 确定文件归属和调用方向，
  并同步更新文档中的路径引用。
- 使用 [Loco Skill](.agents/skills/loco/SKILL.md) 查阅框架 API、脚手架、迁移和测试。
  不确定 API 名称时，先查 [Loco 公共 API 索引](.agents/skills/loco/api-index.md)。
  应用分层和数据归属以项目架构约定为准。

## 需求、设计与实施

按 [开发与文档规范](docs/development.md) 判断交付范围。只讨论或只设计时遵守用户指定的边界。
根据复杂度选用 PRD、交互设计和后端设计，区分已确认规则、建议、待确认项和实际实现状态。

需求明确后，先阅读相关实现及其调用方，确认要改变的行为、会受影响的入口和各模块的
职责边界。判断哪些已有能力可直接使用，以及本次改动是否需要提取共性逻辑，再确定
改动范围和实现方案。

新增或调整业务行为时，先从 PRD 总目录定位相关模块和条款编号，再按
[5 需求变更与验收](docs/prd.md#5-需求变更与验收) 核对既有权限、状态、跨模块关联和历史数据。
发现规则冲突时先确认预期行为和兼容方式，再实现，并在同一次变更中更新受影响的 PRD 条款和验收用例。

确定方案和审查改动时，遵循[开发原则](docs/development.md#开发原则)。

- **避免过度设计。** 优先复用现有能力，选择满足当前需求的简单方案，不为假设中的扩展预建机制。
- **避免不必要的防御性编程。** 依赖已验证且仍然成立的调用契约，避免重复校验和无依据的兜底逻辑。
  保留必要的输入校验、授权、数据一致性保障和错误处理。

## 避免大多数错误的三条规则

1. **先生成，再编辑。** `cargo loco generate <thing>` 会生成文件，并完成相关的
   接入和注册。Rust 没有自动加载机制。手动接入时容易漏掉注册，导致访问已实现的
   接口时返回 404。
2. **优先使用框架内置功能。** 当前项目使用 SeaORM 访问 PostgreSQL 并管理数据库迁移，
   使用 Loco 的命令行任务和测试支持。需要新增队列、调度、邮件、存储或缓存等能力时，
   先查看 `Cargo.toml`、`config/` 和 `src/app.rs`，确认项目的启用、配置和注册情况，
   再优先评估 Loco 的内置方案。

   **在开发中提取共性逻辑。** 当多个模块陆续需要同一条规则或同一种行为时，判断
   这些逻辑是否需要同步维护，并权衡提取的收益与新增的复杂度。确认适合共享后，
   从原模块的专属流程中提取共性逻辑，将其归入承担相应职责的模型或模块，再让已有
   和新增的调用方共同使用这份实现。各模块的专属规则和流程由各自维护。
3. **控制器负责接入，Service 编排业务。** 控制器和任务负责解析输入、调用用例和转换结果。
   Service 负责业务规则、授权和事务。模块私有的 Repository 负责数据库查询和写入，
   Model 负责实体局部行为和保存钩子。

## 接口设计

本项目的业务接口采用 **RESTful API** 风格，统一使用 `/api` 路由前缀。

- 资源类接口的路径用名词表示资源，集合使用复数名词，单个资源用路径参数标识。
- 按操作语义选择 HTTP 方法。查询使用 `GET`，创建使用 `POST`，整体替换使用 `PUT`，
  局部更新使用 `PATCH`，删除使用 `DELETE`。
- 新增或修改接口参数校验时统一采用 **Serde + validator**。Serde 负责解析输入和检查类型，
  validator 负责字段约束，共用规则集中在所属业务模块。 [实施方法](.agents/skills/erp-development/SKILL.md#接口参数校验)
- 可选查询筛选条件省略、传空字符串或纯空白时，统一跳过该筛选。 [可选查询筛选](docs/api-response.md#可选查询筛选)
- 参数错误的响应只提示首个可定位的字段及原因，日志记录已识别的字段和可公开的校验规则。 [参数错误提示与日志](docs/api-response.md#参数错误提示与日志)
- 接口响应的日期时间统一按 UTC 输出为 `YYYY-MM-DD HH:mm:ss`，纯日期输出为 `YYYY-MM-DD`。 [日期与时间格式](docs/api-response.md#日期与时间格式)
- 使用符合场景的 HTTP 状态码。新增或修改接口时，凡涉及响应结构、HTTP 状态码、
  业务错误码或分页，先阅读并遵循 [接口响应规范](docs/api-response.md)。
- 新增或修改分页列表时，Repository 优先复用 `database::pagination::fetch_page`。
  [分页约定](docs/api-response.md#分页)

## 设计模式与注释

- **按具体问题选用设计模式。** 判断它能否让职责更清楚、降低耦合，再权衡新增的复杂度。
  收益足以抵消代价时再引入。
- **按维护需要写注释。** 根据代码的复杂程度把握注释的详略，说明维护者需要知道的
  设计意图、关键约束、实现取舍和容易忽略的边界情况。
- **为数据库字段写简短的业务注释。** 新建业务表时为全部字段添加注释，给已有业务表新增字段时
  为新字段添加注释。在迁移中使用 PostgreSQL 的 `COMMENT ON COLUMN`，用一句话说明字段用途，
  必要时交代状态取值或空值的含义。字段业务含义变更时同步更新注释。
  [字段注释检查](tests/models/schema_comments.rs)

## 完成前的检查

`docs/` 是前后端共享的文档目录。开发完成前主动逐项核对，在同一次变更中同步受影响的内容。

- [ ] 业务规则或操作流程变化时，同步 PRD、验收场景、交互稿和后端设计。涉及公共约定或模块入口时，
  更新[前端开发指南](docs/frontend.md)、[接口响应规范](docs/api-response.md)和[文档首页](docs/README.md)中相关内容。
- [ ] 新增、修改或删除接口时，同步 OpenAPI 声明、注册和请求测试。主动在仓库根目录运行
  `cargo test --lib export_openapi_snapshot -- --ignored`，核对 [docs/openapi.json](docs/openapi.json)
  的差异，随接口声明一并交付，禁止手改生成文件。详见[更新离线契约](docs/development.md#更新离线契约)。
- [ ] 按[文档检查](docs/development.md#文档检查)运行 `python -X utf8 scripts/check_docs.py`、
  `git diff --check` 和 `git status --short`，核对链接、示例和新增文件。
- [ ] 确认下方全量测试中的[契约一致性测试](tests/requests/openapi.rs)通过。全量测试只校验已有快照，
  不会重新导出。若有差异，先核对接口实际行为和声明，再重新导出并验证。

回看本次改动的结构、命名和注释，确认维护者能够理解职责和约束，并能快速定位后续
需要修改的位置。然后运行以下检查。

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo clippy --all-features -- -D warnings -W clippy::pedantic -W clippy::nursery -W rust-2018-idioms
cargo test --test architecture
cargo test --all-features --all
```

运行数据库测试前，按 [测试说明](README.md#测试) 配置专用 PostgreSQL 和 `TEST_DB_TARGET`。

## 更多资料

- [官方文档](https://loco.rs/docs/)
- [框架的智能体指南](https://loco.rs/AGENTS.md)
