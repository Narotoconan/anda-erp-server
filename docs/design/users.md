# 用户管理后端设计

[权限矩阵](../prd/users.md#322-操作权限) · [操作设计](../interaction/users.md) · 控制器（`src/controllers/users.rs`） · [登录与会话](authentication.md)

## 现有接口

下表路径相对于 `/api/users`。用户模块负责账号、角色、密码和会话对应的账号校验。

| 操作 | 已发布契约 | 对应验收 |
| --- | --- | --- |
| 集合 GET、GET /{id} | 列表在角色可见范围内按 ID、用户名、昵称、角色、状态筛选并分页。按 ID 查看本人单独授权 | 3.2.2、3.2.4 |
| 集合 POST | HTTP 按操作者和目标角色授权。成功返回 201 和 Location。CLI 的 user:create 共用名称校验、密码处理与持久化规则 | 3.2.3 |
| PATCH /{id} | 至少一个非 null 的可编辑项。省略或 null 保持原值 | 3.2.5 |
| PUT /{id}/status、DELETE /{id} | 重复状态保留更新时间。仅允许软删除已停用账号 | 3.2.6、3.2.7 |
| PUT /{id}/password | 本人验证 old_password。重置他人仅限超管。new_password 长度按原值计算，成功返回 200 且 data 为空 | 3.2.8 |

## 写入顺序与兼容

HTTP 和 CLI 建号的 `password`、本人改密和超管重置的 `new_password` 共用用户模块的 `validate_new_password`。哈希前按原值检查 6–64 个 Unicode 字符，再检查至少一个英文字母和一个 0–9 数字。HTTP 校验失败返回 `400/40002`，提示对应字段和原因。登录密码和 `old_password` 直接验证已有哈希。 [3.2.8 设置密码](../prd/users.md#328-设置密码)

写用例（`src/modules/users/service.rs`）在事务内取得账号表写锁（`src/modules/users/repository.rs`），再读取当前操作者和目标，复核角色、目标状态及最后一名启用超管限制。停用和降级时须保留至少一个启用超管。删除时在锁内确认目标已停用。若并发启用先提交，删除返回 `409/40903`。若删除先提交，启用返回 `404/40402`。旧账号软删除后释放用户名，按原 ID 校验的会话不会转移。

按[业务冲突约定](../api-response.md#业务冲突)，创建或编辑时用户名重复返回 `409/40902`，删除启用账号返回 `409/40903`，停用或降级最后一个启用超管返回 `409/40907`。已删除操作者的有效期内令牌访问用户列表或建号接口，账号校验返回 `404/40402`。有效会话无权限返回 `403/40301`。其他模块在自己的写事务内复核账号，详见[跨模块授权](../prd/module-relations.md#412-写入与撤权顺序)。

对应 [3.2.9](../prd/users.md#329-验收场景)。验证HTTP 权限与并发（`tests/requests/users.rs`）、CLI 建号（`tests/tasks/user_create.rs`）、字段边界（`tests/requests/validation.rs`）和接口错误声明（`tests/requests/openapi.rs`）。
