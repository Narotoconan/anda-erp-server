# 认证后端设计

[业务规则](../prd/authentication.md) · [会话恢复](../interaction/authentication.md) · [用户管理](users.md) · 认证控制器（`src/controllers/auth.rs`）

## 现有接口

- `POST /api/auth/login` 接收 username 和 password。用户模块去除用户名首尾空白，忽略大小写查找有效账号，按已有哈希验证原密码。登录成功返回 token、id、username、nickname。凭据错误或账号不可用统一返回 `401/40101`。
- `GET /api/auth/current` 使用 Bearer 令牌返回当前账号资料。登录响应不包含角色，角色以当前账号记录为准。

## 会话校验与兼容

会话提取（`src/http/session.rs`）负责令牌解析和签名、有效期校验。用户用例（`src/modules/users/service.rs`）通过账号 ID、状态和更新时间戳校验会话。接口输出时间按 UTC 到秒，不能用展示时间代替会话使用的微秒时间戳。

无效或过期令牌返回 `401/40102`。账号软删除后，原令牌通过签名与有效期检查，查不到账号时，当前账号和用户管理接口返回 `404/40402`，档案和采购接口返回 `401/40102`。保持[4.1.3 既有约定](../prd/module-relations.md#413-已删除账号的错误返回)。用户名重建不会使原令牌重新有效。

对应 [3.1.5](../prd/authentication.md#315-验收场景)。核对登录与历史密码（`tests/requests/auth.rs`）、改密、撤权及软删除（`tests/requests/users.rs`）与接口声明（`tests/requests/openapi.rs`）。
