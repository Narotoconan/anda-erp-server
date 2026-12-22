# 货物类目后端设计

[业务规则](../prd/goods-categories.md) · [操作设计](../interaction/goods-categories.md) · 控制器（`src/controllers/goods_categories.rs`） · 类目用例（`src/modules/goods_categories/service.rs`）

## 现有接口与数据归属

下表路径相对于 `/api/goods-categories`。类目模块维护目录结构、单位和默认清单。货物模块拥有建档事务，规格型号模块负责实际规格的编号和写入。

| 接口 | 关键契约 | 对应验收 |
| --- | --- | --- |
| 集合 GET、GET /options | 管理树支持 keyword 和 node_type，返回命中路径。选项树只返回有效节点。均不分页 | 3.5.5 |
| GET /{id}、集合 POST | 详情回填默认清单与 `default_track_production_month`。顶层显式传 parent_id 为 null，下级指定上级 ID | 3.5.2、3.5.3 |
| PATCH /{id} | 只接收可编辑项。`default_skus` 省略保留，数组整体替换，空数组清空，null 无效；`default_track_production_month` 仅货物节点可设为 true | 3.5.7 |
| PUT /{id}/status、DELETE /{id} | 实际变化时级联设置状态。删除每次只处理一个已停用且没有在册子节点的节点 | 3.5.4 |

## 两类并发

**类目写入与撤权**　复用管理员授权（`src/modules/admin_write.rs`），先锁账号并检查会话与角色。类目写事务使用 READ COMMITTED，读取目标前取得 SHARE ROW EXCLUSIVE 表锁（`src/modules/goods_categories/repository.rs`）。子节点先创建，随后停用父级会覆盖该节点。父级先停用，随后新增下级返回 `40905`。状态未变化直接返回，不重复触发级联。删除仍启用节点返回 `40903`，还有在册子节点返回 `40904`。

**修改清单与货物建档**　新建档案读取共享行锁保护的货物节点，取得一版完整清单。建档与复制一起提交，任一规格写入失败，档案和该次复制全部回滚。历史档案不补录、不覆盖。[存储与接口](skus.md#4-数据表与约束) · [关联规则](../prd/module-relations.md#464-货物节点的默认规格)

## 验证

类目请求测试（`tests/requests/goods_categories.rs`）覆盖树筛选、同名约束、六层限制、重复启用、级联、逐级删除和写入顺序。默认规格测试（`tests/requests/sku_defaults.rs`）覆盖两种并发顺序、独立编号和复制失败回滚。账号回归（`tests/requests/users.rs`）覆盖管理员降级后类目与品牌的读写权限。
