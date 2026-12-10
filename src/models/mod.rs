use std::time::SystemTime;

use sea_orm::{entity::prelude::*, ActiveValue};

// SeaORM 生成空的 Relation 枚举及应用无需使用的 prelude。
#[allow(clippy::empty_enums, unused_imports)]
#[allow(clippy::redundant_pub_crate)]
pub(crate) mod _entities;
mod brands;
mod customers;
mod goods;
mod goods_categories;
mod skus;
mod suppliers;
mod users;

fn prepare_save(
    id: &mut ActiveValue<Uuid>,
    updated_at: &mut ActiveValue<DateTimeWithTimeZone>,
    insert: bool,
) -> Result<(), DbErr> {
    if insert {
        if id.is_not_set() {
            *id = ActiveValue::Set(Uuid::now_v7());
        }
        Ok(())
    } else {
        advance_updated_at(updated_at)
    }
}

fn advance_updated_at(value: &mut ActiveValue<DateTimeWithTimeZone>) -> Result<(), DbErr> {
    if let ActiveValue::Unchanged(previous) = value {
        let now = DateTimeUtc::from(SystemTime::now()).timestamp_micros();
        // 同一微秒内多次写入或系统时钟回拨时，也让更新时间递增。
        let micros = now.max(previous.timestamp_micros().saturating_add(1));
        let updated_at = DateTimeUtc::from_timestamp_micros(micros)
            .ok_or_else(|| DbErr::Custom("Invalid update timestamp".to_owned()))?;
        *value = ActiveValue::Set(updated_at.fixed_offset());
    }
    Ok(())
}
