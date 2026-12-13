# 供应商后端设计

[3.4 供应商管理](../prd/suppliers.md) · [档案操作](../interaction/suppliers.md) · 档案控制器（`src/controllers/suppliers.rs`）

## 现有入口与数据归属

| 入口 | 角色与查询范围 |
| --- | --- |
| GET /api/suppliers、GET /api/suppliers/{id} | 三种角色可查在册档案和联系人。列表按 keyword、status、source 筛选并分页 |
| GET /api/suppliers/options | 三种角色可查全部有效供应商，只含 ID 和名称，可用于首次采购 |
| POST /api/suppliers、PATCH /api/suppliers/{id}、PUT /api/suppliers/{id}/status、DELETE /api/suppliers/{id} | 管理员和超管维护档案，禁止删除启用档案 |
| GET、POST /api/suppliers/{id}/skus | 供应商模块维护手动供货清单，三种角色可查，仅管理员和超管可手动添加 |
| GET /api/suppliers/{id}/rating、GET /api/suppliers/{id}/reviews | 采购模块按原供应商 ID 查询，三种角色可查，包含停用和软删除供应商的历史 |

## 维护档案

写用例（`src/modules/suppliers/service.rs`）进入管理员事务，编辑时锁定原档案。来源与联系人校验（`src/modules/suppliers/validation.rs`）先确定最终来源。保持原来源才沿用省略的平台或链接。切换来源只取本次提交的渠道字段，转线上必须同时有平台和有效链接，非线上不得填写两项。联系人省略保留，传数组整体替换，至多五人，每人两项均必填。任一无效则不保存本次修改。

未删除供应商按名称查重，停用继续占名。重名返回 `40904`，删除启用供应商返回 `40905`。同名重建不继承原 ID 的供货范围、历史价格或评价。

## 采购关联与验收

- 对应 3.4.3–3.4.9，通过档案请求（`tests/requests/suppliers.rs`）核对来源切换、联系人、重名及启停并发，通过选项测试（`tests/requests/association_options.rs`）限制返回字段。
- 对应 3.4.10、3.4.11。手动记录与已确认采购按具体规格合并去重。采购模块按采购单保存评价，写入路径与权限见[评价供应商](purchases.md#34-评价供应商)，供货范围见[供应货物](purchases.md#35-供应货物)。联动回归（`tests/requests/purchases.rs`）
