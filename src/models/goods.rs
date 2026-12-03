//! 货物档案保存钩子。

use sea_orm::entity::prelude::*;

use super::{_entities::goods::ActiveModel, prepare_save};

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
