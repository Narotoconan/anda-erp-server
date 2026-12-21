# Anda ERP API

基于 Rust 和 Loco 的 ERP 后端，使用 SeaORM 访问 PostgreSQL。

## 接口文档

[前端文档首页](docs/README.md) · [接入与联调](docs/frontend.md) · [离线 OpenAPI](docs/openapi.json) · [更新离线契约](docs/development.md#更新离线契约)

服务启动后，可通过以下地址查看文档。开发环境默认端口为 `5150`，自定义端口时请替换地址中的端口号。

| 用途 | 地址 |
|---|---|
| 在浏览器中查看和调试接口 | [Swagger UI · http://localhost:5150/docs/](http://localhost:5150/docs/) |
| 导入 Apifox 或生成客户端代码 | [OpenAPI JSON · http://localhost:5150/api-docs/openapi.json](http://localhost:5150/api-docs/openapi.json) |

调试需要登录的接口时，先在 Swagger UI 的「用户认证」模块中调用「账号登录」。将响应中的
`data.token` 填入 **Authorize** 对话框，再调用目标接口。

统一响应结构、错误码和分页规则见 [接口响应规范](docs/api-response.md)。

## 本地运行

启动 PostgreSQL，创建一个由应用连接账号拥有的开发数据库。在项目根目录创建 `config/development.local.yaml`，填写数据库连接地址。该文件已加入 Git 忽略规则。

```yaml
database:
  uri: 'postgres://anda_app:REPLACE_ME@127.0.0.1:5432/anda_erp_dev'
```

将示例中的用户名、密码、主机、端口和库名换成实际值。如果密码包含 `@`、`:`、`/` 等 URI 保留字符，请先进行百分号编码。Loco 会用本地配置覆盖 `config/development.yaml` 中的对应项。继续使用默认配置文件时，也可通过环境变量 `DATABASE_URL` 指定连接地址。

首次运行时，先执行迁移建表，再创建登录账号并启动服务。请将示例密码换成自己的密码，长度为 6–64 个字符，须同时包含英文字母和数字。

```powershell
cargo loco db migrate
cargo loco task user:create username:erp_admin "nickname:ERP Admin" "password:REPLACE_ME_123" role:super_admin
cargo loco start
```

之后可直接运行 `cargo loco start`。开发环境默认会在启动时执行待应用的迁移。

开发日志同时输出到控制台和启动目录下的 `logs/anda-erp-api.YYYY-MM-DD.log`。日志每天轮转，最多保留 7 个文件。

升级已有数据库前请备份。迁移保留密码哈希、时间戳及可复用的 UUIDv7，移除旧整数主键和邮箱列。旧账号沿用原名称作为用户名，重复或不符合要求的名称使用 `legacy-<uuid>`，旧账号统一设为普通用户。选择可用的用户名，通过 `user:create` 创建首个超管。客户端随后使用用户名重新登录。已有账号的数据库如需回滚，请使用迁移前备份。

## 生产部署

在部署环境中设置以下变量。

| 环境变量 | 用途 |
|---|---|
| `DATABASE_URL` | 生产 PostgreSQL 连接地址 |
| `JWT_SECRET` | 用于签发和验证 JWT 的固定密钥 |
| `HOST` | 服务对外访问的完整地址 |

```powershell
cargo loco start -e production
```

如果部署流程单独执行迁移，将 `DB_AUTO_MIGRATE` 设为 `false`，并在启动服务前运行 `cargo loco db -e production migrate`。

## 测试

创建由测试账号拥有的专用 PostgreSQL 数据库。测试启动会重建库内结构并清空数据。
通过 `DATABASE_URL` 或 `config/test.local.yaml` 设置连接地址，再独立声明
`TEST_DB_TARGET`。后者填 `host:port/database`，与覆盖后的连接配置对应。

```powershell
$env:DATABASE_URL = 'postgres://erp_test:REPLACE_ME@127.0.0.1:5432/anda_erp_test'
$env:TEST_DB_TARGET = '127.0.0.1:5432/anda_erp_test'
cargo test --all-features --all
```

测试 URI 必须明确指定一个 TCP 主机、端口和数据库，且省略查询参数和片段。
运行前确认环境中未设置 `PGHOSTADDR` 或 `PGOPTIONS`。源码边界检查可单独运行
`cargo test --test architecture`，无需连接数据库。

## 开发者入口

新增或调整业务功能时，先查阅 [开发与文档规范](docs/development.md)，按需选择 [文档模板](docs/development.md#文档归属与命名) 和 [检查方法](docs/development.md#文档检查)。

- `src/controllers/` 和 `src/views/` 提供 HTTP 处理函数、DTO、响应和接口声明。`src/http/` 注册 OpenAPI 并处理会话提取。
- `src/modules/` 按业务组织用例、授权、事务和模块私有的 Repository。
- `src/models/` 放置 SeaORM 生成实体、实体局部行为与保存钩子，`migration/` 管理数据库迁移。
- `src/authentication/` 签发和验证 JWT，`src/database/` 放置通用数据库操作，`src/shared/` 放置独立于接入方式的共用类型和校验。
- `src/app.rs` 管理 Loco 接入，`src/tasks/` 放置 CLI 运维任务，`tests/` 包含源码边界和运行入口回归。

新增或修改功能前，查阅业务规则、模块关联、项目分层与开发流程。
[产品需求文档（PRD）](docs/prd.md) · [项目架构](docs/architecture.md) · [ERP 开发 Skill](.agents/skills/erp-development/SKILL.md) · [智能体指南](AGENTS.md)

新增接口时，在处理函数上添加 `#[utoipa::path]`，用中文填写模块名称、接口标题和响应说明。
为请求和响应类型派生 `ToSchema`，并将接口登记到 `ApiDoc`。 [OpenAPI 定义](src/http/openapi.rs)

## 许可证

本项目基于 [Apache License 2.0](LICENSE) 开源，版权及归属声明见 [NOTICE](NOTICE)。

除非另有明确说明，向本项目提交的任何贡献均默认按 Apache-2.0 协议授权，不附加额外条款。
