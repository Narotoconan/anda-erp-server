//! 类目实体的 UUID 和更新时间由保存钩子维护。

use sea_orm::entity::prelude::*;

use super::{_entities::goods_categories::ActiveModel, prepare_save};

#[async_trait::async_trait]
impl ActiveModelBehavior for ActiveModel {
    async fn before_save<C>(mut self, _db: &C, insert: bool) -> Result<Self, DbErr>
    where
        C: ConnectionTrait,
    {
        prepare_save(&mut self.id, &mut self.updated_at, insert)?;
        Ok(self)
    }
}
