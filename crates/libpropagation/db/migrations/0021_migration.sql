-- Observations are now recorded at a location rather than within a region,
-- so the existing region-based rows are dropped intentionally: their region
-- carries no coordinates to migrate from.
DROP TABLE "ripeness_observations";
-- #[toasty::breakpoint]
CREATE TABLE "ripeness_observations" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "taxon_id" INTEGER NOT NULL,
    "location_id" INTEGER NOT NULL,
    "observed_on" TEXT NOT NULL,
    "ripeness" INTEGER NOT NULL,
    "notes" TEXT,
    "source" INTEGER NOT NULL,
    "external_id" TEXT,
    "observer_id" BLOB,
    "resolved_at" TEXT NOT NULL,
    "created_at" TEXT NOT NULL,
    "updated_at" TEXT NOT NULL
);
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_taxon_id_and_location_id" ON "ripeness_observations" ("taxon_id", "location_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_taxon_id" ON "ripeness_observations" ("taxon_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_location_id" ON "ripeness_observations" ("location_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_external_id" ON "ripeness_observations" ("external_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_observer_id" ON "ripeness_observations" ("observer_id");
-- #[toasty::breakpoint]
CREATE TABLE "ripeness_observation_regions" (
    "observation_id" INTEGER NOT NULL,
    "region_id" INTEGER NOT NULL,
    PRIMARY KEY ("observation_id", "region_id")
);
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observation_regions_by_observation_id" ON "ripeness_observation_regions" ("observation_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observation_regions_by_region_id" ON "ripeness_observation_regions" ("region_id");
-- #[toasty::breakpoint]
CREATE TABLE "locations" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "name" TEXT,
    "latitude" REAL NOT NULL,
    "longitude" REAL NOT NULL,
    "creator_id" BLOB,
    "created_at" TEXT NOT NULL,
    "updated_at" TEXT NOT NULL
);
-- #[toasty::breakpoint]
CREATE INDEX "index_locations_by_creator_id" ON "locations" ("creator_id");
