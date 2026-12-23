use serde::Serialize;
use serde_with::skip_serializing_none;

use crate::dto::ObjectReference;

#[skip_serializing_none]
#[derive(Debug, Clone, Serialize)]
pub struct RipenessObservationView {
    pub id: u64,
    pub taxon: ObjectReference,
    pub region: ObjectReference,
    pub observed_on: jiff::civil::Date,
    pub ripeness: super::Ripeness,
    pub notes: Option<String>,
    pub source: super::ObservationSource,
    pub external_id: Option<String>,
}

impl From<&super::RipenessObservation> for RipenessObservationView {
    fn from(value: &super::RipenessObservation) -> Self {
        Self {
            id: value.id,
            taxon: ObjectReference::from_deferred(&value.taxon, value.taxon_id),
            region: ObjectReference::from_deferred(&value.region, value.region_id),
            observed_on: value.observed_on,
            ripeness: value.ripeness,
            notes: value.notes.clone(),
            source: value.source,
            external_id: value.external_id.clone(),
        }
    }
}
