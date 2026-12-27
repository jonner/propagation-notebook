use serde::Serialize;
use serde_with::skip_serializing_none;

use crate::dto::ObjectReference;

#[skip_serializing_none]
#[derive(Debug, Clone, Serialize)]
pub struct RipenessObservationView {
    pub id: u64,
    pub taxon: ObjectReference,
    pub location: Option<ObjectReference>,
    pub latitude: f64,
    pub longitude: f64,
    pub observed_on: jiff::civil::Date,
    pub ripeness: super::Ripeness,
    pub notes: Option<String>,
    pub source: super::ObservationSource,
    pub external_id: Option<String>,
}

impl From<&super::RipenessObservation> for RipenessObservationView {
    fn from(value: &super::RipenessObservation) -> Self {
        let location = value.location.get();
        Self {
            id: value.id,
            taxon: ObjectReference::from_deferred(&value.taxon, value.taxon_id),
            location: location.name.as_ref().map(|name| ObjectReference {
                id: location.id,
                name: Some(name.clone()),
            }),
            latitude: location.latitude,
            longitude: location.longitude,
            observed_on: value.observed_on,
            ripeness: value.ripeness,
            notes: value.notes.clone(),
            source: value.source,
            external_id: value.external_id.clone(),
        }
    }
}
