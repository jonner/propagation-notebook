CREATE TABLE "ripeness_observations" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "taxon_id" INTEGER NOT NULL,
    "region_id" INTEGER NOT NULL,
    "observed_on" TEXT NOT NULL,
    "ripeness" INTEGER NOT NULL,
    "notes" TEXT,
    "source" INTEGER NOT NULL,
    "external_id" TEXT,
    "observer_id" BLOB,
    "created_at" TEXT NOT NULL,
    "updated_at" TEXT NOT NULL
);
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_taxon_id_and_region_id" ON "ripeness_observations" ("taxon_id", "region_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_taxon_id" ON "ripeness_observations" ("taxon_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_region_id" ON "ripeness_observations" ("region_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_external_id" ON "ripeness_observations" ("external_id");
-- #[toasty::breakpoint]
CREATE INDEX "index_ripeness_observations_by_observer_id" ON "ripeness_observations" ("observer_id");
