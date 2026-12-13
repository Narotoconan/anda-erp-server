# 客户后端设计

[3.6 客户管理](../prd/customers.md) · [同名选择与联系人维护](../interaction/customers.md) · 控制器（`src/controllers/customers.rs`）

## 现有查询与写入

`GET /api/customers` 分页查询未删除客户，支持 keyword、customer_type、status。三种角色都可查询管理列表和详情。选项 `GET /api/customers/options` 返回有效客户的 ID、名称和类型，保留同名条目，不包含联系方式。

只有管理员和超管可在集合 POST 新建，单条资源 PATCH 编辑，PUT /{id}/status 启停或 DELETE /{id} 软删除。编号由数据库独立序列分配，不能用名称代替档案 ID。

## 变更类型时的写入边界

1. 客户用例（`src/modules/customers/service.rs`）复核管理权限，编辑时锁定目标。PATCH 省略项保留，至少提供一项。
2. 客户校验（`src/modules/customers/validation.rs`）去除联系人字段首尾空白，剔除全空行后校验最多三人和姓名与联系方式的联动。传入清单整体替换。contacts 传 null 无效，传空数组清空。
3. 按最终客户类型和名称写入。只有未删除的单位参与名称唯一约束，包含停用单位。并发创建或由个人转单位遇到重名返回 `40912`。冲突时类型、名称与联系人均不改变。删除启用客户返回 `40913`。
4. 采购新选客户在保存事务内核对有效性，停用时返回 `40928`。同名重建使用新 ID，不能转移旧关联。[采购草稿](../prd/purchases.md#393-基本资料与草稿)

对应 [3.6.6](../prd/customers.md#366-验收场景)。请求回归（`tests/requests/customers.rs`）覆盖类型切换、同名并发、联系人替换、选项与编码扩展。
