use std::time::Duration;

use libpropagation::{
    observation::{
        RipenessObservation,
        import::{ImportError, sync_inaturalist_observations},
    },
    region::{QueryHarvestError, Region, RegionalTaxonStatus, RegionalTaxonSyncTask},
    taxonomy::{Rank, Taxon, TaxonSyncTask},
};
use tracing::{debug, warn};
const MIN_SAMPLES_HARVEST_WINDOW: usize = 20;

/// How often to check iNaturalist for new ripeness observations.
const IMPORT_POLL_INTERVAL: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, thiserror::Error)]
pub enum BackgroundError {
    #[error(transparent)]
    Db(#[from] toasty::Error),
    #[error(transparent)]
    QueryHarvest(#[from] QueryHarvestError),
}

async fn update_regional_status(
    db: &mut toasty::Db,
    rts: &RegionalTaxonStatus,
) -> Result<(), BackgroundError> {
    let taxon = rts.taxon.get();
    let region = rts.region.get();
    debug!(
        "Looking up harvest window for {} in region {}",
        taxon.complete_name, region.name
    );
    let window = rts.query_harvest_info(db).await?;
    if window.n_samples.unwrap_or_default() > MIN_SAMPLES_HARVEST_WINDOW.try_into().unwrap()
        && window != rts.harvest_window
    {
        debug!("Updating harvest window: {}", window);
        RegionalTaxonStatus::update_by_id(rts.id)
            .harvest_window(window)
            .exec(db)
            .await?;
    } else {
        debug!("Not enough samples found to calculate a harvest window");
        // if this is a subspecies or variety and there are no
        // sibling subspecies and no parent species, we can just use
        // the parent taxa for harvest window
        if taxon.rank == Rank::Subspecies || taxon.rank == Rank::Variety {
            debug!("This taxon is a ssp. or var... Checking for siblings");
            let n_siblings = RegionalTaxonStatus::filter(
                RegionalTaxonStatus::fields().region_id().eq(region.id).and(
                    RegionalTaxonStatus::fields()
                        .taxon()
                        .parent_id()
                        .eq(taxon.parent_id),
                ),
            )
            .count()
            .exec(db)
            .await?;
            if let Some(parent_id) = taxon.parent_id {
                debug!("Checking for parent within the region...");
                let has_parent = RegionalTaxonStatus::filter(
                    RegionalTaxonStatus::fields()
                        .region_id()
                        .eq(region.id)
                        .and(RegionalTaxonStatus::fields().taxon_id().eq(parent_id)),
                )
                .count()
                .exec(db)
                .await?
                    > 0;
                if !has_parent && n_siblings == 1 {
                    debug!(
                        "No parent or siblings listed in this region. let's use the parent taxon to calculate a harvest window..."
                    );
                    if let Ok(parent) = Taxon::get_by_id(db, parent_id).await
                        && let Ok(window) = region.query_harvest_info(&parent, db).await
                        && window.n_samples.unwrap_or_default()
                            > MIN_SAMPLES_HARVEST_WINDOW.try_into().unwrap()
                    {
                        debug!(
                            "Updating harvest window of {} using parent taxon {} : {}",
                            taxon.complete_name, parent.complete_name, window,
                        );
                        RegionalTaxonStatus::update_by_id(rts.id)
                            .harvest_window(window)
                            .exec(db)
                            .await?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[tracing::instrument(skip_all)]
async fn update_regions(mut db: toasty::Db) -> Result<(), BackgroundError> {
    debug!("Updating regional taxon status");
    loop {
        // populate any task entries that are missing
        let statement = r#"
            INSERT INTO "regional_taxon_sync_tasks" ("regional_taxon_status_id", "last_attempt")
            SELECT r."id", '1970-01-01T00:00:00.000000000Z'
            FROM "regional_taxon_statuses" AS r
            WHERE NOT EXISTS (
                SELECT 1
                FROM "regional_taxon_sync_tasks" AS s
                WHERE s."regional_taxon_status_id" = r."id"
            );
        "#;

        let _ = toasty::sql::statement(statement)
            .exec(&mut db)
            .await
            .unwrap();

        let page = RegionalTaxonSyncTask::all()
            .include(
                RegionalTaxonSyncTask::fields()
                    .regional_taxon_status()
                    .taxon(),
            )
            .include(
                RegionalTaxonSyncTask::fields()
                    .regional_taxon_status()
                    .region(),
            )
            .order_by((
                RegionalTaxonSyncTask::fields().last_attempt().asc(),
                RegionalTaxonSyncTask::fields()
                    .regional_taxon_status_id()
                    .asc(),
            ))
            .limit(100)
            .exec(&mut db)
            .await?;
        for task in page.iter() {
            let rts = task.regional_taxon_status.get();
            if let Err(e) = update_regional_status(&mut db, rts).await {
                warn!("Failed to query harvest info: {e}")
            }
            if let Err(e) = RegionalTaxonSyncTask::upsert_by_regional_taxon_status_id(rts.id)
                .last_attempt(jiff::Timestamp::now())
                .exec(&mut db)
                .await
            {
                warn!("Failed to update last sync timestamp: {e}");
            }
            // for a constantly-running update thread, run slowly
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    }
}

#[tracing::instrument(skip_all)]
async fn update_taxa(mut db: toasty::Db) -> Result<(), BackgroundError> {
    // populate all task entries that are missing
    let statement = r#"
        INSERT INTO "taxon_sync_tasks" ("taxon_id", "last_attempt")
        SELECT t."id", '1970-01-01T00:00:00.000000000Z'
        FROM "taxa" AS t
        WHERE NOT EXISTS (
            SELECT 1
            FROM "taxon_sync_tasks" AS s
            WHERE s."taxon_id" = t."id"
        );
    "#;

    let _ = toasty::sql::statement(statement)
        .exec(&mut db)
        .await
        .unwrap();
    loop {
        let tasks = TaxonSyncTask::all()
            .include(TaxonSyncTask::fields().taxon())
            .order_by(TaxonSyncTask::fields().last_attempt().asc())
            .order_by(TaxonSyncTask::fields().taxon_id().asc())
            .limit(10)
            .exec(&mut db)
            .await?;
        for task in tasks {
            let taxon = task.taxon.get();
            debug!(?taxon.complete_name, "Updating photo for {}", taxon.complete_name);
            // ignore errors and continue
            if let Err(e) = taxon.update_photo(&mut db).await {
                warn!(?taxon.id, ?taxon.complete_name, "Failed to update taxon photo: {e}");
            }
            if let Err(e) = TaxonSyncTask::update_by_taxon_id(task.taxon_id)
                .last_attempt(jiff::Timestamp::now())
                .exec(&mut db)
                .await
            {
                warn!(?taxon.id, ?taxon.complete_name, "Failed to update task sync status: {e}");
            }
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    }
}

#[tracing::instrument(skip_all)]
async fn update_observation_regions(mut db: toasty::Db) -> Result<(), BackgroundError> {
    loop {
        // Any region change invalidates all previously-resolved associations:
        // an observation is stale when it was resolved before the newest
        // region update.
        let cutoff = Region::all()
            .order_by(Region::fields().updated_at().desc())
            .limit(1)
            .exec(&mut db)
            .await?
            .first()
            .map(|region| region.updated_at);

        let Some(cutoff) = cutoff else {
            // no regions exist yet; nothing to resolve
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        };

        let stale = RipenessObservation::list_stale(&mut db, cutoff, 100).await?;
        if stale.is_empty() {
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        }
        debug!("Re-resolving {} stale observation regions", stale.len());
        for observation in &stale {
            let location = observation.location.get();
            if let Err(e) = observation.resolve_regions(&mut db, location).await {
                warn!("Failed to resolve observation regions: {e}");
            }
        }
    }
}

#[tracing::instrument(skip_all)]
async fn import_inaturalist_observations(mut db: toasty::Db) -> Result<(), ImportError> {
    loop {
        match sync_inaturalist_observations(&mut db).await {
            Ok(stats) => {
                debug!(?stats, "Imported iNaturalist observations");
            }
            // the watermark is not advanced on failure, so the next cycle
            // retries the whole batch
            Err(e) => warn!("Failed to import iNaturalist observations: {e}"),
        }
        tokio::time::sleep(IMPORT_POLL_INTERVAL).await;
    }
}

#[tracing::instrument(skip_all)]
pub async fn background_tasks(db: toasty::Db) -> () {
    let db1 = db.clone();
    tokio::spawn(async move {
        if let Err(e) = update_regions(db1.clone()).await {
            warn!("{e}");
        }
    });

    let db2 = db.clone();
    tokio::spawn(async move {
        if let Err(e) = update_taxa(db2.clone()).await {
            warn!("{e}");
        }
    });

    let db3 = db.clone();
    tokio::spawn(async move {
        if let Err(e) = update_observation_regions(db3.clone()).await {
            warn!("{e}");
        }
    });

    let db4 = db.clone();
    tokio::spawn(async move {
        if let Err(e) = import_inaturalist_observations(db4.clone()).await {
            warn!("{e}");
        }
    });
}
