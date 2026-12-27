use serde::{Deserialize, Serialize};
use toasty::{Db, Deferred};
use uuid::Uuid;

use crate::{auth::User, region::Region, taxonomy::Taxon};

pub mod dto;

/// The observed ripeness state of a plant's fruit or seed.
#[derive(
    Debug,
    Clone,
    Copy,
    toasty::Embed,
    Serialize,
    Deserialize,
    strum::Display,
    strum::EnumIter,
    clap::ValueEnum,
    PartialEq,
    Eq,
)]
#[clap(rename_all = "kebab-case")]
#[serde(rename_all = "snake_case")]
pub enum Ripeness {
    #[column(variant = 1)]
    Immature,
    #[column(variant = 2)]
    Ripe,
    #[column(variant = 3)]
    Past,
}

impl Ripeness {
    pub fn as_str(&self) -> &'static str {
        match self {
            Ripeness::Immature => "immature",
            Ripeness::Ripe => "ripe",
            Ripeness::Past => "past",
        }
    }
}

/// Where a ripeness observation originated.
#[derive(
    Debug,
    Clone,
    Copy,
    toasty::Embed,
    Serialize,
    Deserialize,
    strum::Display,
    clap::ValueEnum,
    PartialEq,
    Eq,
)]
#[clap(rename_all = "kebab-case")]
#[serde(rename_all = "snake_case")]
pub enum ObservationSource {
    #[column(variant = 1)]
    Local,
    #[column(variant = 2)]
    Inaturalist,
}

impl ObservationSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            ObservationSource::Local => "local",
            ObservationSource::Inaturalist => "inaturalist",
        }
    }
}

/// A report of fruit/seed ripeness for a taxon within a region.
///
/// Observations can be entered directly by registered users or imported from
/// an external source such as iNaturalist. Imported observations keep the
/// external identifier so they can be deduplicated and refreshed.
#[derive(Debug, Clone, toasty::Model)]
#[index(taxon_id, region_id)]
pub struct RipenessObservation {
    #[auto]
    #[key]
    pub id: u64,

    #[index]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,

    #[index]
    pub region_id: u64,
    #[belongs_to(key=region_id, references=id)]
    pub region: Deferred<Region>,

    /// The date the observation was made.
    pub observed_on: jiff::civil::Date,

    pub ripeness: Ripeness,

    pub notes: Option<String>,

    #[default(ObservationSource::Local)]
    pub source: ObservationSource,

    /// Identifier from the source system (e.g. an iNaturalist observation UUID).
    #[index]
    pub external_id: Option<String>,

    /// The user who reported the observation, for locally entered observations.
    #[index]
    pub observer_id: Option<Uuid>,
    #[belongs_to(key=observer_id, references=id)]
    pub observer: Deferred<Option<User>>,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,
}

impl RipenessObservation {
    /// Lists observations for a taxon in a region, newest first, with the
    /// reporting observer loaded.
    pub async fn list_for_taxon_in_region(
        db: &mut Db,
        taxon_id: u64,
        region_id: u64,
    ) -> Result<Vec<Self>, toasty::Error> {
        Self::filter_by_taxon_id_and_region_id(taxon_id, region_id)
            .include(Self::fields().observer())
            .order_by(Self::fields().observed_on().desc())
            .exec(db)
            .await
    }

    /// Lists all observations recorded within a region, newest first, with the
    /// reporting observer loaded.
    pub async fn list_for_region(db: &mut Db, region_id: u64) -> Result<Vec<Self>, toasty::Error> {
        Self::filter_by_region_id(region_id)
            .include(Self::fields().observer())
            .order_by(Self::fields().observed_on().desc())
            .exec(db)
            .await
    }

    /// Lists observations for a taxon and all of its descendants, across all
    /// regions, newest first, with the reporting observer loaded.
    pub async fn list_for_taxon_hierarchy(
        db: &mut Db,
        taxon_id: u64,
    ) -> Result<Vec<Self>, toasty::Error> {
        Self::filter(
            Self::fields()
                .taxon()
                .ancestors()
                .any(Taxon::fields().id().eq(taxon_id)),
        )
        .include(Self::fields().observer())
        .order_by(Self::fields().observed_on().desc())
        .exec(db)
        .await
    }
}
