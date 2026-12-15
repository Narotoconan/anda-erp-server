# 品牌后端设计

[3.3 品牌管理](../prd/brands.md) · [企业全称与品牌改名](../interaction/brands.md) · 控制器（`src/controllers/brands.rs`）

## 现有接口与兼容

三种角色可查询。管理列表 `GET /api/brands` 支持 keyword、status 和分页。列表和详情返回 company_name，未填写为 null。关联选项 `GET /api/brands/options` 只返回有效品牌的 ID 和品牌名称。企业名称只参与管理检索，不拼入货物展示名称。

管理员和超管通过集合 POST 建档，单条资源 PATCH 编辑，PUT /{id}/status 启停，DELETE /{id} 软删除。单次 PATCH 可同时修改 name、company_name 和 remark。省略保留，后两项可用 null 或空白清空。

## 身份与并发

写用例（`src/modules/brands/service.rs`）先复核会话与管理权限。品牌名称和非空企业名称独立查重，冲突均返回 `40902`，提示区分冲突字段。两个字段应在同一次更新中提交，任一冲突时原档案保持不变。存量品牌无需补填企业名称。停用仍占名，启用时删除返回 `40903`。

原品牌改名不重写货物关联。货物查询用原品牌 ID 读取展示名，软删除后仍可回读。采购确认后以原单快照为准。参见[4.2 货物与品牌](../prd/module-relations.md#42-货物与品牌)。

## 核验

沿 [3.3.7](../prd/brands.md#337-验收场景) 复查名称并发、字段清空和启停（`tests/requests/brands.rs`）、选项投影（`tests/requests/association_options.rs`）和货物联动（`tests/requests/goods.rs`）。
