use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::modules::AssociationOption;

#[derive(Serialize, ToSchema)]
pub struct AssociationOptionResponse {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
}

impl From<AssociationOption> for AssociationOptionResponse {
    fn from(option: AssociationOption) -> Self {
        Self {
            id: option.id,
            name: option.name,
        }
    }
}
