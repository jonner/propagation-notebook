//! Importing ripeness observations from iNaturalist.
//!
//! iNaturalist observations can carry an observation field named
//! [`inaturalist::RIPENESS_FIELD_NAME`] whose value reports the ripeness of
//! the observed plant's fruit or seed. [`sync_inaturalist_observations`]
//! fetches the observations that have the field set and were updated since
//! the last sync, maps the field values to [`Ripeness`] states, and upserts
//! them keyed by the observation's iNaturalist UUID.
//!
//! New observations are only imported when they are located inside a region
//! that tracks their taxon, so every imported observation appears in a
//! regional harvest timeline; observations of taxa unknown to the notebook
//! or untracked in the containing regions are skipped, as are observations
//! outside all regions. Updates to already-imported observations are not
//! gated: they stay in sync wherever the observation moves, and their
//! region associations are re-resolved when it does.
//!
//! Observations whose ripeness field was removed on iNaturalist (or which
//! were deleted there) are left as-is locally; only additions and updates
//! are synchronized.

use jiff::Timestamp;
use toasty::Db;

use crate::{
    location::Location,
    region::{Region, RegionalTaxonStatus},
    taxonomy::{Rank, Taxon},
};

use super::{ObservationImportState, ObservationSource, Ripeness, RipenessObservation};

/// The outcome of one iNaturalist import run.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ImportStats {
    /// Newly imported observations.
    pub created: usize,
    /// Previously imported observations whose details changed.
    pub updated: usize,
    /// Fetched observations that were not imported: unrecognized field
    /// values, unmatched taxa, or missing date/coordinates.
    pub skipped: usize,
    /// The newest iNaturalist update timestamp seen, to be used as the
    /// watermark for the next sync.
    pub watermark: Option<Timestamp>,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error(transparent)]
    Db(#[from] toasty::Error),
    #[error(transparent)]
    Inaturalist(#[from] inaturalist::Error),
}

/// Maps a value of the "Fruit ripeness" observation field to a ripeness
/// state. Values are matched case-insensitively; unrecognized values map
/// to `None`.
#[must_use]
pub fn ripeness_from_field_value(value: &str) -> Option<Ripeness> {
    match value.trim().to_ascii_lowercase().as_str() {
        "immature fruit/seeds" => Some(Ripeness::Immature),
        "some fruit/seeds are ripe" | "most fruit/seeds are ripe" => Some(Ripeness::Ripe),
        "most fruit/seeds have dropped or dispersed" => Some(Ripeness::Past),
        _ => None,
    }
}

/// Runs one iNaturalist import cycle: fetches the observations carrying the
/// ripeness field that were updated since the last sync, upserts them, and
/// advances the watermark.
///
/// The watermark only moves forward on success; when a run fails partway,
/// the next cycle re-fetches the whole batch and the upserts make that
/// harmless.
pub async fn sync_inaturalist_observations(db: &mut Db) -> Result<ImportStats, ImportError> {
    let client = inaturalist::Client::new()?;
    let watermark = ObservationImportState::get_by_id(db, 1)
        .await
        .ok()
        .map(|state| state.last_synced_at);
    let observations = client
        .observations_with_field(inaturalist::RIPENESS_FIELD_NAME, watermark)
        .await?;
    let stats = import_observations(db, &observations).await?;
    if let Some(watermark) = stats.watermark {
        ObservationImportState::upsert_by_id(1)
            .last_synced_at(watermark)
            .exec(db)
            .await?;
    }
    Ok(stats)
}

/// Imports a batch of iNaturalist observations, creating new ripeness
/// observations and refreshing previously imported ones that changed.
///
/// Separated from the fetching in [`sync_inaturalist_observations`] so the
/// import logic can be exercised without network access.
pub async fn import_observations(
    db: &mut Db,
    observations: &[inaturalist::FieldObservation],
) -> Result<ImportStats, ImportError> {
    let mut stats = ImportStats::default();
    for observation in observations {
        // track the newest update timestamp even for skipped observations
        // so the watermark advances past them
        if let Some(updated_at) = observation.updated_at {
            stats.watermark = Some(match stats.watermark {
                Some(watermark) => watermark.max(updated_at),
                None => updated_at,
            });
        }

        let Some(ripeness) = observation
            .field_value(inaturalist::RIPENESS_FIELD_NAME)
            .and_then(ripeness_from_field_value)
        else {
            tracing::debug!(
                ?observation.id,
                "Skipping iNaturalist observation without a usable ripeness value"
            );
            stats.skipped += 1;
            continue;
        };
        let Some(observed_on) = observation.observed_on else {
            tracing::debug!(
                ?observation.id,
                "Skipping iNaturalist observation without an observation date"
            );
            stats.skipped += 1;
            continue;
        };
        let Some((latitude, longitude)) = observation.coordinates() else {
            tracing::debug!(
                ?observation.id,
                "Skipping iNaturalist observation without coordinates"
            );
            stats.skipped += 1;
            continue;
        };
        let Some(taxon) = find_matching_taxon(db, observation.taxon.as_ref()).await? else {
            tracing::debug!(
                ?observation.taxon,
                "Skipping iNaturalist observation of a taxon unknown to the notebook"
            );
            stats.skipped += 1;
            continue;
        };

        let existing = RipenessObservation::filter_by_external_id(Some(observation.uuid.clone()))
            .first()
            .exec(db)
            .await?;

        // new observations are only imported when they land inside a region
        // that tracks their taxon; updates to already-imported observations
        // are not gated so they stay in sync wherever they move
        let containing_regions = if existing.is_none() {
            let regions = Region::regions_containing_point(db, latitude, longitude).await?;
            if !any_region_tracks_taxon(db, &regions, taxon.id).await? {
                tracing::debug!(
                    ?observation.id,
                    ?taxon.complete_name,
                    "Skipping iNaturalist observation outside any region tracking its taxon"
                );
                stats.skipped += 1;
                continue;
            }
            regions
        } else {
            Vec::new()
        };

        // imported locations are not tied to any user so they never show up
        // in a user's saved places
        let location = Location::find_or_create(db, latitude, longitude, None, None).await?;

        if let Some(existing) = existing {
            if existing.ripeness == ripeness
                && existing.observed_on == observed_on
                && existing.taxon_id == taxon.id
                && existing.location_id == location.id
            {
                // nothing changed since the last import
                continue;
            }
            RipenessObservation::update_by_id(existing.id)
                .ripeness(ripeness)
                .observed_on(observed_on)
                .taxon_id(taxon.id)
                .location_id(location.id)
                .exec(db)
                .await?;
            if existing.location_id != location.id {
                // the observation moved, so the cached region associations
                // no longer apply
                RipenessObservation::get_by_id(db, existing.id)
                    .await?
                    .resolve_regions(db, &location)
                    .await?;
            }
            stats.updated += 1;
        } else {
            let new_observation = RipenessObservation::create()
                .taxon_id(taxon.id)
                .location_id(location.id)
                .observed_on(observed_on)
                .ripeness(ripeness)
                .source(ObservationSource::Inaturalist)
                .external_id(Some(observation.uuid.clone()))
                .resolved_at(Timestamp::now())
                .exec(db)
                .await?;
            // reuse the regions computed for the gate
            new_observation
                .associate_regions(db, &containing_regions)
                .await?;
            stats.created += 1;
        }
    }
    Ok(stats)
}

/// Finds the taxon matching an iNaturalist observation's taxon, first by
/// its known iNaturalist id and then by name and rank. When a taxon is
/// matched by name, the iNaturalist id is remembered on it so future
/// imports take the fast path.
async fn find_matching_taxon(
    db: &mut Db,
    inat_taxon: Option<&inaturalist::ObservationTaxon>,
) -> Result<Option<Taxon>, toasty::Error> {
    let Some(inat_taxon) = inat_taxon else {
        return Ok(None);
    };
    if let Some(taxon) = Taxon::filter_by_inaturalist_id(Some(inat_taxon.id))
        .first()
        .exec(db)
        .await?
    {
        return Ok(Some(taxon));
    }

    // fall back to matching by name: try the name as-is and with the hybrid
    // marker normalized (iNaturalist uses '×' where ITIS uses 'X')
    let normalized = inat_taxon.name.replace('×', "X");
    for name in [inat_taxon.name.as_str(), normalized.as_str()] {
        let candidates = Taxon::filter(
            Taxon::fields()
                .complete_name()
                .like(name)
                .or(Taxon::fields().name1().like(name)),
        )
        .limit(10)
        .exec(db)
        .await?;
        for taxon in candidates {
            if names_match(&taxon, inat_taxon) {
                if taxon.inaturalist_id.is_none() {
                    Taxon::update_by_id(taxon.id)
                        .inaturalist_id(Some(inat_taxon.id))
                        .exec(db)
                        .await?;
                }
                return Ok(Some(taxon));
            }
        }
    }
    Ok(None)
}

/// Whether any of the regions containing an observation track the given
/// taxon; only such observations are imported.
async fn any_region_tracks_taxon(
    db: &mut Db,
    regions: &[Region],
    taxon_id: u64,
) -> Result<bool, toasty::Error> {
    for region in regions {
        if RegionalTaxonStatus::filter_by_taxon_id_and_region_id(taxon_id, region.id)
            .first()
            .exec(db)
            .await?
            .is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the taxon's name matches the iNaturalist taxon, modulo case and
/// hybrid-marker differences.
fn names_match(taxon: &Taxon, inat_taxon: &inaturalist::ObservationTaxon) -> bool {
    Rank::from_inaturalist(&inat_taxon.rank) == taxon.rank
        && (taxon
            .complete_name
            .eq_ignore_ascii_case(&inat_taxon.name.replace('×', "X"))
            || taxon.names().eq_ignore_ascii_case(&inat_taxon.name))
}

#[cfg(test)]
mod test {
    use super::ripeness_from_field_value;
    use crate::observation::Ripeness;

    #[test]
    fn recognized_field_values_map_to_ripeness() {
        assert_eq!(ripeness_from_field_value("ripe"), Some(Ripeness::Ripe));
        assert_eq!(
            ripeness_from_field_value("Immature"),
            Some(Ripeness::Immature)
        );
        assert_eq!(ripeness_from_field_value(" PAST "), Some(Ripeness::Past));
    }

    #[test]
    fn unrecognized_field_values_map_to_nothing() {
        assert_eq!(ripeness_from_field_value("rotting"), None);
        assert_eq!(ripeness_from_field_value(""), None);
        assert_eq!(ripeness_from_field_value("unknown"), None);
    }
}
