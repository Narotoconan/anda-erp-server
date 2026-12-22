# Anda ERP 文档与前端接入

本目录可独立复制到前端项目。当前覆盖账号、基础档案、采购和第一阶段库存共 10 个模块。后端已有对应接口，交互稿供前端实现与验收使用。进货收货、销售出货与结算仍是后续议题。

**第一次接入**　先看[前端开发指南](frontend.md)，再将 [OpenAPI 3.1 JSON](openapi.json) 导入接口工具。按下表打开当前模块的业务规则与操作稿，联调时查[响应、分页与错误码](api-response.md)。升级旧客户端时按[业务码迁移对照](api-response.md#业务码迁移对照)更新错误处理。

## 按任务查文档

| 开发任务 | 规则与验收 | 页面与交互 | 接口与数据 | 先核对什么 |
| --- | --- | --- | --- | --- |
| 登录、恢复会话 | [3.1](prd/authentication.md) | [登录](interaction/authentication.md) | [认证](design/authentication.md) | 登录返回令牌，角色从当前账号取得 |
| 用户列表、本人改密 | [3.2](prd/users.md) | [账号管理](interaction/users.md) | [用户](design/users.md) | 本人资料与管理权限分开 |
| 品牌、企业名称 | [3.3](prd/brands.md) | [品牌档案](interaction/brands.md) | [品牌](design/brands.md) | 两个名称分别查重 |
| 供应商、供货范围、评价 | [3.4](prd/suppliers.md) | [供应商档案](interaction/suppliers.md) | [供应商](design/suppliers.md) | 来源切换、供货规格和评价入口 |
| 类目树、默认规格 | [3.5](prd/goods-categories.md) | [维护目录](interaction/goods-categories.md) | [类目](design/goods-categories.md) | 分类和货物节点的差异、启停级联 |
| 单位及个人客户 | [3.6](prd/customers.md) | [客户档案](interaction/customers.md) | [客户](design/customers.md) | 同名客户按 ID 区分 |
| 货物档案 | [3.7](prd/goods.md) | [建档](interaction/goods.md) | [货物](design/goods.md) | 品牌与节点的组合、默认规格复制 |
| 规格型号 | [3.8](prd/skus.md) | [规格维护](interaction/skus.md) | [规格](design/skus.md) | 管理用 ID，选货用规格编号 |
| 采购任务、拆单、评价 | [3.9](prd/purchases.md) | [采购工作流](interaction/purchases.md) | [采购](design/purchases.md) | 按 SKU 比价、草稿版本、按单评价 |
| 库存汇总、生产年月、流水 | [3.10](prd/inventory.md) | [库存面板与过账](interaction/inventory.md) | [库存](design/inventory.md) | 生产年月开关、基准库存状态、近三月/超一年、出货年月下拉 |

[PRD 总目录](prd.md)列出模块范围与交付状态。[跨模块关联](prd/module-relations.md)说明权限变化、原关联保留、历史快照与新增选择的差别。跨模块变更要从两个入口分别验收。

## 接口文档

- **离线开发**　[openapi.json](openapi.json) 包含本次交付的 47 个路径、71 个操作。按 HTTP 方法和路径定位，查看 parameters、requestBody、responses 以及对应的 components.schemas。工具需支持 OpenAPI 3.1。示例中的 ID、编码、令牌和价格都要换成测试环境实际值。
- **在线联调**　后端开发环境默认地址为 `http://localhost:5150`。服务启动后可访问 [Swagger UI](http://localhost:5150/docs/) 和[在线 OpenAPI](http://localhost:5150/api-docs/openapi.json)。前端在另一台机器时替换为联调环境地址。在线链接需要运行中的后端，离线阅读无需启动服务。
- **发现差异**　业务判断查 PRD，参数类型和枚举查同版本契约，控件布局看交互稿。若运行结果与文档不一致，先核对服务版本、请求方法和路径，再记录脱敏请求与响应。不要靠猜测字段、自动补零或忽略错误继续提交。

## 第一次联调建议

1. 用测试账号完成登录、获取角色、查询分页列表、处理会话失效。确认普通用户能查档、不能维护档案。
2. 管理员建品牌、货物节点和默认规格，创建货物后核对规格编号。新增两家有效供应商，只手动绑定其中一家。
3. 在采购中验证零家、独家和多家候选，检查手填价能否保留。经过保存、预览、确认后，用原采购负责人评价，再从供应商详情查回原采购单。
4. 对照模块验收场景复查停用、删除、同名重建、修改冲突与失败恢复。完整示例见[前端联调走查](frontend.md#联调走查)。

## 后端维护资料

[更新离线契约](development.md#更新离线契约)说明如何从当前后端导出并比对接口文档。本次补齐了供应商比价的排序枚举，并为此前重名的操作标识增加了模块名，例如 `brands_list` 和 `suppliers_list`。已生成客户端的项目需核对方法名变更，HTTP 路径和业务参数不变。

[项目架构](architecture.md)、[开发与文档规范](development.md)和 [PRD 模板](templates/prd.md)供维护者使用。文中以代码样式标出的 `src/…`、`tests/…`、`migration/…` 等路径相对于后端仓库根目录。它们用于定位实现和回归用例，前端接入所需的页面规则和接口契约均在本目录内。
