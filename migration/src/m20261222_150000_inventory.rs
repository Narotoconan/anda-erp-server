use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP_SQL: &str = r"
ALTER TABLE goods_categories
    ADD COLUMN default_track_production_month boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT goods_categories_default_track_production_month_check CHECK (
        node_type = 'goods' OR default_track_production_month = false
    );
COMMENT ON COLUMN goods_categories.default_track_production_month IS '建货物档案时默认是否启用生产年月库存管理，分类节点固定为 false';

ALTER TABLE goods
    ADD COLUMN track_production_month boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN goods.track_production_month IS '是否按生产年月统计库存，新建时默认继承所属货物节点的默认设置';

ALTER TABLE skus
    ADD COLUMN stock_baseline bigint NOT NULL DEFAULT 100
        CONSTRAINT skus_stock_baseline_check CHECK (stock_baseline > 0);
COMMENT ON COLUMN skus.stock_baseline IS '计算库存状态的基准库存，默认 100，正整数';

CREATE SEQUENCE inventory_movement_code_seq;

CREATE TABLE inventory_balances (
    id uuid PRIMARY KEY,
    sku_code varchar(32) NOT NULL,
    production_month varchar(7)
        CHECK (production_month IS NULL OR production_month ~ '^[0-9]{4}-(0[1-9]|1[0-2])$'),
    quantity bigint NOT NULL DEFAULT 0 CHECK (quantity >= 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT inventory_balances_sku_month_key UNIQUE NULLS NOT DISTINCT (sku_code, production_month)
);
COMMENT ON TABLE inventory_balances IS '库存现存量余额表，按规格型号编号和生产年月记录当前实时库存';
COMMENT ON COLUMN inventory_balances.id IS '余额记录 ID';
COMMENT ON COLUMN inventory_balances.sku_code IS '规格型号固定编号，逻辑关联 skus.code';
COMMENT ON COLUMN inventory_balances.production_month IS '生产年月 YYYY-MM；未启用生产年月管理的货物为空';
COMMENT ON COLUMN inventory_balances.quantity IS '当前结存数量，非负整数';
COMMENT ON COLUMN inventory_balances.created_at IS '首次建账时间';
COMMENT ON COLUMN inventory_balances.updated_at IS '最近库存变动时间';

CREATE TABLE inventory_movements (
    id uuid PRIMARY KEY,
    code varchar(32) NOT NULL UNIQUE
        DEFAULT replace(format('IM%8s', nextval('inventory_movement_code_seq')), ' ', '0'),
    movement_type text NOT NULL
        CHECK (movement_type IN ('opening', 'inbound', 'outbound', 'adjustment_gain', 'adjustment_loss')),
    sku_code varchar(32) NOT NULL,
    production_month varchar(7)
        CHECK (production_month IS NULL OR production_month ~ '^[0-9]{4}-(0[1-9]|1[0-2])$'),
    delta_quantity bigint NOT NULL CHECK (delta_quantity <> 0),
    balance_before bigint NOT NULL CHECK (balance_before >= 0),
    balance_after bigint NOT NULL
        CHECK (balance_after >= 0 AND balance_after = balance_before + delta_quantity),
    goods_name_snapshot text NOT NULL,
    goods_category_id uuid NOT NULL,
    sku_name_snapshot text NOT NULL,
    model_snapshot text,
    unit_snapshot text,
    source_type text,
    source_id uuid,
    source_code varchar(32),
    source_line_id uuid,
    operator_id uuid NOT NULL,
    business_date date NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    note varchar(500)
);
COMMENT ON TABLE inventory_movements IS '不可变库存变动流水账本，记录每一笔入库、出库、期初与盘点调整明细';
COMMENT ON COLUMN inventory_movements.id IS '流水 ID';
COMMENT ON COLUMN inventory_movements.code IS '流水编号，自动生成且全局唯一';
COMMENT ON COLUMN inventory_movements.movement_type IS '变动类型：opening 期初、inbound 入库、outbound 出库、adjustment_gain 盘盈调增、adjustment_loss 盘亏调减';
COMMENT ON COLUMN inventory_movements.sku_code IS '规格型号固定编号';
COMMENT ON COLUMN inventory_movements.production_month IS '生产年月 YYYY-MM；未启用生产年月管理的货物为空';
COMMENT ON COLUMN inventory_movements.delta_quantity IS '本次变动数量，正数表示增加，负数表示减少';
COMMENT ON COLUMN inventory_movements.balance_before IS '变动前该规格及生产年月的库存余额';
COMMENT ON COLUMN inventory_movements.balance_after IS '变动后该规格及生产年月的库存余额';
COMMENT ON COLUMN inventory_movements.goods_name_snapshot IS '过账时的货物展示名称快照';
COMMENT ON COLUMN inventory_movements.goods_category_id IS '过账时的货物节点 ID，用于按原类目回读统计单位';
COMMENT ON COLUMN inventory_movements.sku_name_snapshot IS '过账时的规格名称快照';
COMMENT ON COLUMN inventory_movements.model_snapshot IS '过账时的型号快照，未填写时为空';
COMMENT ON COLUMN inventory_movements.unit_snapshot IS '过账时的统计单位快照，未配置时为空';
COMMENT ON COLUMN inventory_movements.source_type IS '上游业务来源类型，手工期初或盘点调整时为空';
COMMENT ON COLUMN inventory_movements.source_id IS '上游业务单据 ID，手工期初或盘点调整时为空';
COMMENT ON COLUMN inventory_movements.source_code IS '上游业务单号快照，手工期初或盘点调整时为空';
COMMENT ON COLUMN inventory_movements.source_line_id IS '上游业务单据明细行 ID，手工期初或盘点调整时为空';
COMMENT ON COLUMN inventory_movements.operator_id IS '过账操作人 ID';
COMMENT ON COLUMN inventory_movements.business_date IS '业务发生日期';
COMMENT ON COLUMN inventory_movements.occurred_at IS '服务端过账时间';
COMMENT ON COLUMN inventory_movements.note IS '流水备注，未填写时为空';

ALTER SEQUENCE inventory_movement_code_seq OWNED BY inventory_movements.code;

CREATE INDEX inventory_balances_sku_code_idx
    ON inventory_balances (sku_code);
CREATE INDEX inventory_balances_positive_month_idx
    ON inventory_balances (production_month ASC NULLS LAST, sku_code)
    WHERE quantity > 0;
CREATE INDEX inventory_movements_sku_occurred_idx
    ON inventory_movements (sku_code, occurred_at DESC, id DESC);
CREATE INDEX inventory_movements_sku_month_occurred_idx
    ON inventory_movements (sku_code, production_month, occurred_at DESC, id DESC);
CREATE INDEX inventory_movements_occurred_idx
    ON inventory_movements (occurred_at DESC, id DESC);
CREATE INDEX inventory_movements_business_date_idx
    ON inventory_movements (business_date DESC, id DESC);
";

const DOWN_SQL: &str = r"
DROP TABLE inventory_movements, inventory_balances;
ALTER TABLE skus DROP COLUMN stock_baseline;
ALTER TABLE goods DROP COLUMN track_production_month;
ALTER TABLE goods_categories DROP COLUMN default_track_production_month;
";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(UP_SQL).await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(DOWN_SQL)
            .await?;
        Ok(())
    }
}
