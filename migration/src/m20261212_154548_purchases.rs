use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const CREATE_PURCHASES: &str = r"
CREATE SEQUENCE purchase_code_seq;
CREATE SEQUENCE purchase_order_code_seq;

CREATE TABLE purchases (
    id uuid PRIMARY KEY,
    code varchar(32) NOT NULL UNIQUE DEFAULT replace(format('PC%8s',nextval('purchase_code_seq')),' ','0'),
    name varchar(100) NOT NULL CHECK (btrim(name) <> ''),
    purchase_date date NOT NULL,
    owner_id uuid NOT NULL,
    customer_id uuid,
    note text,
    status text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','confirmed')),
    version bigint NOT NULL DEFAULT 1 CHECK (version > 0),
    created_by uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    confirmed_by uuid,
    confirmed_at timestamptz,
    confirmed_from_version bigint,
    total_amount numeric(20,3) CHECK (total_amount > 0),
    CHECK ((status='draft' AND num_nonnulls(confirmed_by,confirmed_at,confirmed_from_version,total_amount)=0) OR (status='confirmed' AND num_nonnulls(confirmed_by,confirmed_at,confirmed_from_version,total_amount)=4 AND confirmed_from_version=version-1))
);
COMMENT ON COLUMN purchases.id IS '采购 ID';
COMMENT ON COLUMN purchases.code IS '采购编号';
COMMENT ON COLUMN purchases.name IS '采购用途名称';
COMMENT ON COLUMN purchases.purchase_date IS '实际采购日期';
COMMENT ON COLUMN purchases.owner_id IS '采购负责人';
COMMENT ON COLUMN purchases.customer_id IS '选填的关联客户';
COMMENT ON COLUMN purchases.note IS '采购备注';
COMMENT ON COLUMN purchases.status IS '草稿 draft 或已确认 confirmed';
COMMENT ON COLUMN purchases.version IS '乐观锁版本';
COMMENT ON COLUMN purchases.created_by IS '创建人';
COMMENT ON COLUMN purchases.created_at IS '创建时间';
COMMENT ON COLUMN purchases.updated_at IS '最后保存或确认时间';
COMMENT ON COLUMN purchases.confirmed_by IS '确认人，草稿为空';
COMMENT ON COLUMN purchases.confirmed_at IS '确认时间，草稿为空';
COMMENT ON COLUMN purchases.confirmed_from_version IS '确认前的草稿版本，用于重试';
COMMENT ON COLUMN purchases.total_amount IS '确认后人民币合计，草稿为空';

CREATE TABLE purchase_orders (
    id uuid PRIMARY KEY,
    code varchar(32) NOT NULL UNIQUE DEFAULT replace(format('PO%8s',nextval('purchase_order_code_seq')),' ','0'),
    purchase_id uuid NOT NULL,
    supplier_id uuid NOT NULL,
    supplier_name_snapshot text NOT NULL,
    amount numeric(20,3) NOT NULL CHECK (amount>0),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE(purchase_id,supplier_id)
);
COMMENT ON COLUMN purchase_orders.id IS '采购单 ID';
COMMENT ON COLUMN purchase_orders.code IS '采购单编号';
COMMENT ON COLUMN purchase_orders.purchase_id IS '所属采购';
COMMENT ON COLUMN purchase_orders.supplier_id IS '原供应商';
COMMENT ON COLUMN purchase_orders.supplier_name_snapshot IS '分组首行供应商名称快照';
COMMENT ON COLUMN purchase_orders.amount IS '采购单人民币金额';
COMMENT ON COLUMN purchase_orders.created_at IS '生成时间';

CREATE TABLE purchase_lines (
    id uuid PRIMARY KEY,
    purchase_id uuid NOT NULL,
    position integer NOT NULL CHECK (position>=0),
    sku_code varchar(32) NOT NULL,
    supplier_id uuid,
    supplier_name_snapshot text,
    quantity bigint CHECK (quantity>0),
    unit_price numeric(20,3) CHECK (unit_price>0),
    line_amount numeric(20,3),
    order_id uuid,
    goods_name_snapshot text,
    goods_category_id uuid,
    sku_name_snapshot text,
    model_snapshot text,
    unit_snapshot text,
    UNIQUE(purchase_id,position),
    CHECK ((supplier_id IS NULL)=(supplier_name_snapshot IS NULL)),
    CHECK (line_amount IS NOT DISTINCT FROM quantity*unit_price),
    CHECK (order_id IS NULL OR num_nonnulls(supplier_id,quantity,unit_price,goods_name_snapshot,goods_category_id,sku_name_snapshot,unit_snapshot)=7)
);
COMMENT ON COLUMN purchase_lines.id IS '明细行 ID';
COMMENT ON COLUMN purchase_lines.purchase_id IS '所属采购';
COMMENT ON COLUMN purchase_lines.position IS '采购内行序，从零开始';
COMMENT ON COLUMN purchase_lines.sku_code IS '固定规格型号编号';
COMMENT ON COLUMN purchase_lines.supplier_id IS '供应商，草稿可空';
COMMENT ON COLUMN purchase_lines.supplier_name_snapshot IS '建立关联时供应商名称';
COMMENT ON COLUMN purchase_lines.quantity IS '采购件数，草稿可空';
COMMENT ON COLUMN purchase_lines.unit_price IS '人民币单价，草稿可空';
COMMENT ON COLUMN purchase_lines.line_amount IS '人民币行金额，未定价时为空';
COMMENT ON COLUMN purchase_lines.order_id IS '确认后归属的采购单';
COMMENT ON COLUMN purchase_lines.goods_name_snapshot IS '确认时货物名称';
COMMENT ON COLUMN purchase_lines.goods_category_id IS '确认时货物节点';
COMMENT ON COLUMN purchase_lines.sku_name_snapshot IS '确认时规格名称';
COMMENT ON COLUMN purchase_lines.model_snapshot IS '确认时型号，未填为空';
COMMENT ON COLUMN purchase_lines.unit_snapshot IS '确认时计价单位';

CREATE TABLE purchase_supplier_reviews (
    order_id uuid PRIMARY KEY,
    score smallint NOT NULL CHECK (score BETWEEN 1 AND 5),
    comment varchar(500),
    reviewer_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN purchase_supplier_reviews.order_id IS '被评价的采购单，每张单最多一条评价';
COMMENT ON COLUMN purchase_supplier_reviews.score IS '供应商评分，一到五星';
COMMENT ON COLUMN purchase_supplier_reviews.comment IS '对整张采购单的评价内容，未填写时为空';
COMMENT ON COLUMN purchase_supplier_reviews.reviewer_id IS '实际评价的采购负责人';
COMMENT ON COLUMN purchase_supplier_reviews.created_at IS '首次评价时间';
COMMENT ON COLUMN purchase_supplier_reviews.updated_at IS '最近评价时间';

CREATE TABLE supplier_skus (
    supplier_id uuid NOT NULL,
    sku_code varchar(32) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY(supplier_id,sku_code)
);
COMMENT ON COLUMN supplier_skus.supplier_id IS '供应商 ID';
COMMENT ON COLUMN supplier_skus.sku_code IS '供应的规格型号编号';
COMMENT ON COLUMN supplier_skus.created_at IS '供应商首次手动添加该规格的时间';

ALTER SEQUENCE purchase_code_seq OWNED BY purchases.code;
ALTER SEQUENCE purchase_order_code_seq OWNED BY purchase_orders.code;
CREATE INDEX purchases_created ON purchases(created_at,id);
CREATE INDEX purchase_orders_supplier ON purchase_orders(supplier_id,created_at,id);
CREATE INDEX purchase_lines_order ON purchase_lines(order_id);
CREATE INDEX purchase_lines_prices ON purchase_lines(sku_code,supplier_id,order_id);
CREATE INDEX purchase_lines_supply ON purchase_lines(supplier_id,sku_code,purchase_id) WHERE order_id IS NOT NULL;
CREATE INDEX supplier_skus_code ON supplier_skus(sku_code,supplier_id);
";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(CREATE_PURCHASES)
            .await?;
        Ok(())
    }
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(
            "DROP TABLE purchases, purchase_orders, purchase_lines, purchase_supplier_reviews, supplier_skus;"
        ).await?;
        Ok(())
    }
}
