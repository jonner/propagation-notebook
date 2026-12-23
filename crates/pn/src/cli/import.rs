use std::path::PathBuf;

use libpropagation::{
    ImportProgressReporter,
    cleaning::CleaningProcedure,
    error::ImportExportError,
    region::{Region, dto::FullRegion},
    taxonomy::{Taxon, TaxonomicAuthority},
};
use toasty::Db;

use crate::{
    cli::OutputFormat,
    util::IndicatifImportProgress,
    views::{JsonView, YamlView, cleaning::CleaningProcedureListView, regions::RegionDetailsView},
};

#[derive(Debug, clap::Subcommand)]
pub enum ImportCommands {
    #[command(about = "Import a new region to the database")]
    Region {
        #[arg(help = "A path to a yaml file describing a region")]
        path: PathBuf,
    },
    #[command(about = "Import a new taxonomy for use with this tool")]
    Taxonomy {
        #[arg(help = "A URI to the external taxonomy database")]
        db_uri: String,
        #[arg(
            short,
            long,
            help = "The creator of the database",
            value_enum,
            default_value_t = TaxonomicAuthority::Itis
        )]
        authority: TaxonomicAuthority,
    },
    #[command(about = "Import cleaning procedures")]
    CleaningProcedures {
        #[arg(help = "A path to a yaml file of cleaning definitions")]
        path: PathBuf,
    },
}

impl ImportCommands {
    pub async fn run(&self, db: &mut Db, format: OutputFormat) -> anyhow::Result<()> {
        match self {
            ImportCommands::Region { path } => {
                let file_reader = std::fs::OpenOptions::new().read(true).open(path)?;
                let region: FullRegion =
                    Region::import(db, file_reader, &mut IndicatifImportProgress::default())
                        .await?
                        .into();
                let output = match format {
                    OutputFormat::Text => RegionDetailsView::new(&region).render()?,
                    OutputFormat::Json => JsonView::new(&region).render()?,
                    OutputFormat::Yaml => YamlView::new(&region).render()?,
                };
                println!("{output}");
            }
            ImportCommands::Taxonomy { db_uri, authority } => {
                import(
                    db,
                    db_uri,
                    *authority,
                    &mut IndicatifImportProgress::default(),
                )
                .await?
            }
            ImportCommands::CleaningProcedures { path } => {
                let file_reader = std::fs::OpenOptions::new().read(true).open(path)?;
                let procedures: Vec<libpropagation::cleaning::dto::CleaningProcedureCompact> =
                    CleaningProcedure::import(
                        db,
                        file_reader,
                        &mut IndicatifImportProgress::default(),
                    )
                    .await?
                    .into_iter()
                    .map(Into::into)
                    .collect();

                let output = match format {
                    OutputFormat::Text => CleaningProcedureListView::new(&procedures).render()?,
                    OutputFormat::Json => JsonView::new(&procedures).render()?,
                    OutputFormat::Yaml => YamlView::new(&procedures).render()?,
                };
                let n = procedures.len();
                println!("Imported {n} procedures:\n{output}");
            }
        }
        Ok(())
    }
}

async fn import(
    db: &mut toasty::Db,
    taxonomy_db_uri: &str,
    authority: TaxonomicAuthority,
    reporter: &mut dyn ImportProgressReporter,
) -> Result<(), ImportExportError> {
    let ntaxon = Taxon::all().count().exec(db).await?;
    if ntaxon > 0 {
        return Err(ImportExportError::TaxonomyPresent(ntaxon));
    }
    let itisdb = toasty::Db::builder()
        .models(toasty::models!(
            itis::TaxonomicUnit,
            itis::Hierarchy,
            itis::SynonymLink,
            itis::Kingdom,
            itis::Vernacular
        ))
        .connect(taxonomy_db_uri)
        .await?;

    let mut txn = db.transaction().await?;

    match authority {
        TaxonomicAuthority::Itis => itisdb::import(itisdb, &mut txn, reporter).await?,
        _ => return Err(ImportExportError::TaxonomyUnsupported),
    }

    txn.commit().await?;

    Ok(())
}

mod itisdb {
    use std::collections::HashMap;

    use itertools::Itertools;
    use libpropagation::taxonomy::{Rank, Synonym, VernacularName};
    use toasty::stmt;

    use super::*;

    const CHUNK_SIZE: usize = 500;

    pub async fn import(
        mut itisdb: toasty::Db,
        ourtxn: &mut toasty::Transaction<'_>,
        reporter: &mut dyn ImportProgressReporter,
    ) -> Result<(), ImportExportError> {
        // find plant kingdom
        let plant_kingdom = itis::Kingdom::filter_by_kingdom_name("Plantae")
            .one()
            .exec(&mut itisdb)
            .await?;
        let mut tsn_to_id: HashMap<u64, u64> = HashMap::default();
        let mut tsn_to_seq: HashMap<u64, _> = HashMap::default();
        let records = toasty::sql::query(
            "SELECT H.tsn FROM hierarchy H
    INNER JOIN taxonomic_units T ON H.tsn=T.tsn ORDER BY
    substr(
        H.hierarchy_string,
        1,
        length(hierarchy_string) - length('-' || H.tsn)
    ) ASC,
        T.unit_ind1 ASC,
        T.unit_name1 ASC,
        T.unit_ind2 ASC,
        T.unit_name2 ASC,
        T.unit_ind3 ASC,
        T.unit_name3 ASC,
        T.unit_ind4 ASC,
        T.unit_name4 ASC",
        )
        .column_types([stmt::Type::U64])
        .exec(&mut itisdb)
        .await?;

        reporter.begin_step("Building hierarchy sequence...", records.len());
        for (seq, record) in records.into_iter().enumerate() {
            let toasty::stmt::Value::Record(row) = record else {
                unreachable!("raw SQL queries should return record rows");
            };
            reporter.increment();
            let toasty::stmt::Value::U64(tsn) = row[0] else {
                unreachable!("tsn should be a u64");
            };
            tsn_to_seq.insert(tsn, seq);
        }
        reporter.finish_step();

        let taxa = itis::TaxonomicUnit::all()
            .filter(
                itis::TaxonomicUnit::fields()
                    .name_usage()
                    .eq("accepted")
                    .and(
                        itis::TaxonomicUnit::fields()
                            .kingdom_id()
                            .eq(plant_kingdom.kingdom_id),
                    ),
            )
            .order_by(itis::TaxonomicUnit::fields().tsn().asc())
            .exec(&mut itisdb)
            .await?;
        reporter.begin_step("Importing accepted taxa...", taxa.len());
        for chunk in &taxa
            .iter()
            .map(|theirs| {
                let hybrid = theirs.unit_ind1 == Some("X".to_string())
                    || theirs.unit_ind2 == Some("X".to_string());
                reporter.increment();
                let sequence = tsn_to_seq.get(&theirs.tsn).copied().unwrap();
                let rank: Rank = theirs.rank_id.into();
                Taxon::create()
                    .itis_id(theirs.tsn)
                    .name1(&theirs.unit_name1)
                    .name2(&theirs.unit_name2)
                    .name3(&theirs.unit_name3)
                    .complete_name(&theirs.complete_name)
                    .rank(rank)
                    .sequence(sequence as u64)
                    .hybrid(hybrid)
            })
            .chunks(CHUNK_SIZE)
        {
            let chunk: Vec<_> = chunk.into_iter().collect();
            let objs = toasty::batch(chunk).exec(ourtxn).await?;
            tsn_to_id.extend(objs.into_iter().map(|obj| (obj.itis_id, obj.id)));
        }
        reporter.finish_step();

        reporter.begin_step("Setting parent taxa...", taxa.len());
        for chunk in &taxa
            .into_iter()
            .map(|theirs| {
                reporter.increment();
                let errmsg = format!(
                    "Failed to find parent of {} (id={}, parent={:?})",
                    theirs.complete_name, theirs.tsn, theirs.parent_tsn
                );
                let our_parent_id = theirs
                    .parent_tsn
                    .filter(|id| id != &0)
                    .map(|id| *tsn_to_id.get(&id).expect(&errmsg));
                Taxon::filter_by_itis_id(theirs.tsn)
                    .update()
                    .parent_id(our_parent_id)
            })
            .chunks(CHUNK_SIZE)
        {
            let chunk: Vec<_> = chunk.into_iter().collect();
            toasty::batch(chunk).exec(ourtxn).await?;
        }
        reporter.finish_step();

        let records = itis::Vernacular::all()
            .order_by(itis::Vernacular::fields().tsn().asc())
            .exec(&mut itisdb)
            .await?;
        reporter.begin_step("Importing vernacular names...", records.len());
        for chunk in &records
            .into_iter()
            .filter_map(|record| {
                reporter.increment();
                tsn_to_id.get(&record.tsn).map(|ourid| {
                    VernacularName::create()
                        .name(&record.vernacular_name)
                        .taxon_id(ourid)
                })
            })
            .chunks(CHUNK_SIZE)
        {
            toasty::batch(chunk.into_iter().collect::<Vec<_>>())
                .exec(ourtxn)
                .await?;
        }
        reporter.finish_step();

        tracing::debug!("Loading synonym links...");
        let synonym_links: HashMap<u64, u64> = itis::SynonymLink::all()
            .exec(&mut itisdb)
            .await?
            .into_iter()
            .map(|link| (link.tsn, link.tsn_accepted))
            .collect();

        let records = itis::TaxonomicUnit::filter(
            itis::TaxonomicUnit::fields()
                .name_usage()
                .eq("not accepted")
                .and(
                    itis::TaxonomicUnit::fields()
                        .kingdom_id()
                        .eq(plant_kingdom.kingdom_id),
                ),
        )
        .order_by(itis::TaxonomicUnit::fields().tsn().asc())
        .exec(&mut itisdb)
        .await?;

        reporter.begin_step("Importing synonyms...", records.len());
        for chunk in &records.into_iter().chunks(CHUNK_SIZE) {
            let creates: Vec<_> = chunk
                .filter_map(|theirs| {
                    reporter.increment();
                    let tsn_accepted = match synonym_links.get(&theirs.tsn) {
                        Some(id) => id,
                        None => {
                            tracing::warn!(tsn = theirs.tsn, "No synonym link found");
                            return None;
                        }
                    };
                    tsn_to_id.get(tsn_accepted).map(|ourid| {
                        Synonym::create()
                            .name1(&theirs.unit_name1)
                            .name2(&theirs.unit_name2)
                            .name3(&theirs.unit_name3)
                            .complete_name(&theirs.complete_name)
                            .taxon_id(ourid)
                    })
                })
                .collect();
            if !creates.is_empty() {
                toasty::batch(creates).exec(ourtxn).await?;
            }
        }
        reporter.finish_step();

        reporter.begin_step("Populating hierarchy...", 1);
        let _ = toasty::sql::statement(
            "WITH RECURSIVE hierarchy(ancestor_id, descendant_id, depth) AS (
    SELECT
        id,
        id,
        0
    FROM taxa

    UNION ALL

    SELECT
        h.ancestor_id,
        t.parent_id,
        h.depth + 1
    FROM hierarchy h
    JOIN taxa t
      ON t.id = h.descendant_id
    WHERE t.parent_id IS NOT NULL
)
INSERT INTO taxon_hierarchies(ancestor_id, descendant_id, depth)
SELECT
    descendant_id,
    ancestor_id,
    depth
FROM hierarchy;",
        )
        .exec(ourtxn)
        .await?;
        reporter.finish_step();
        Ok(())
    }
}
