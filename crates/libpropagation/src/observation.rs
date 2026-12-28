use serde::{Deserialize, Serialize};
use toasty::{Db, Deferred};
use uuid::Uuid;

use crate::{auth::User, location::Location, region::Region, taxonomy::Taxon};

pub mod dto;
pub mod import;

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

/// A report of fruit/seed ripeness for a taxon at a particular location.
///
/// Observations can be entered directly by registered users or imported from
/// an external source such as iNaturalist. Imported observations keep the
/// external identifier so they can be deduplicated and refreshed.
///
/// Regions are not stored on the observation itself. Instead, the
/// [`RipenessObservationRegion`] table caches the regions whose geometry
/// contains the observation's location, maintained by
/// [`RipenessObservation::resolve_regions`] (at creation time, plus a
/// background refresh when region geometries change).
#[derive(Debug, Clone, toasty::Model)]
#[index(taxon_id, location_id)]
pub struct RipenessObservation {
    #[auto]
    #[key]
    pub id: u64,

    #[index]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,

    #[index]
    pub location_id: u64,
    #[belongs_to(key=location_id, references=id)]
    pub location: Deferred<Location>,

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

    /// When the cached region associations were last computed. An observation
    /// is stale (and due for re-resolution) when this predates the newest
    /// region update.
    pub resolved_at: jiff::Timestamp,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    /// The regions whose geometry contains this observation's location.
    #[has_many(pair=observation)]
    pub regions: Deferred<Vec<RipenessObservationRegion>>,
}

/// A cached association between a ripeness observation and a region whose
/// geometry contains the observation's location.
#[derive(Debug, Clone, toasty::Model)]
pub struct RipenessObservationRegion {
    #[index]
    #[key]
    pub observation_id: u64,
    #[belongs_to(key=observation_id, references=id)]
    pub observation: Deferred<RipenessObservation>,

    #[index]
    #[key]
    pub region_id: u64,
    #[belongs_to(key=region_id, references=id)]
    pub region: Deferred<Region>,
}

/// Bookkeeping for the iNaturalist observation import: row 1 records the
/// timestamp through which observations have been imported, so each sync
/// only fetches newly updated observations.
///
/// Maintained by [`import::sync_inaturalist_observations`].
#[derive(Debug, Clone, toasty::Model)]
pub struct ObservationImportState {
    #[key]
    pub id: u64,
    pub last_synced_at: jiff::Timestamp,
}

impl RipenessObservation {
    /// Lists observations for a taxon within a region, newest first, with the
    /// reporting observer and location loaded.
    pub async fn list_for_taxon_in_region(
        db: &mut Db,
        taxon_id: u64,
        region_id: u64,
    ) -> Result<Vec<Self>, toasty::Error> {
        Self::filter(
            Self::fields().taxon_id().eq(taxon_id).and(
                Self::fields().regions().any(
                    RipenessObservationRegion::fields()
                        .region_id()
                        .eq(region_id),
                ),
            ),
        )
        .include(Self::fields().observer())
        .include(Self::fields().location())
        .order_by(Self::fields().observed_on().desc())
        .exec(db)
        .await
    }

    /// Lists all observations recorded within a region, newest first, with the
    /// reporting observer and location loaded.
    pub async fn list_for_region(db: &mut Db, region_id: u64) -> Result<Vec<Self>, toasty::Error> {
        Self::filter(
            Self::fields().regions().any(
                RipenessObservationRegion::fields()
                    .region_id()
                    .eq(region_id),
            ),
        )
        .include(Self::fields().observer())
        .include(Self::fields().location())
        .order_by(Self::fields().observed_on().desc())
        .exec(db)
        .await
    }

    /// Lists observations for a taxon and all of its descendants, across all
    /// regions, newest first, with the reporting observer, location, and
    /// region associations loaded.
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
        .include(Self::fields().location())
        .include(Self::fields().regions())
        .order_by(Self::fields().observed_on().desc())
        .exec(db)
        .await
    }

    /// Lists observations whose cached region associations are stale, i.e.
    /// those resolved before the given timestamp, oldest resolution first.
    pub async fn list_stale(
        db: &mut Db,
        newer_than: jiff::Timestamp,
        limit: usize,
    ) -> Result<Vec<Self>, toasty::Error> {
        Self::filter(Self::fields().resolved_at().lt(newer_than))
            .include(Self::fields().location())
            .order_by(Self::fields().resolved_at().asc())
            .limit(limit)
            .exec(db)
            .await
    }

    /// (Re)computes the cached set of regions whose geometry contains the
    /// given location and replaces any previous associations, recording the
    /// resolution time.
    pub async fn resolve_regions(
        &self,
        db: &mut Db,
        location: &Location,
    ) -> Result<(), toasty::Error> {
        let regions =
            Region::regions_containing_point(db, location.latitude, location.longitude).await?;
        self.associate_regions(db, &regions).await
    }

    /// Replaces the cached region associations with the given regions and
    /// records the resolution time.
    pub async fn associate_regions(
        &self,
        db: &mut Db,
        regions: &[Region],
    ) -> Result<(), toasty::Error> {
        RipenessObservationRegion::filter_by_observation_id(self.id)
            .delete()
            .exec(db)
            .await?;
        for region in regions {
            RipenessObservationRegion::create()
                .observation_id(self.id)
                .region_id(region.id)
                .exec(db)
                .await?;
        }
        Self::update_by_id(self.id)
            .resolved_at(jiff::Timestamp::now())
            .exec(db)
            .await?;
        Ok(())
    }
}
