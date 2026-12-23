use std::convert::Infallible;

use serde::{Deserialize, Serialize};
use toasty::Deferred;
use tracing::trace;

pub mod dto;

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum TaxonomicAuthority {
    Itis,
    Inaturalist,
}

use crate::{
    ImportProgressReporter,
    citation::{Citation, TaxonNoteCitation, TaxonPropagationProcedureCitation},
    cleaning::CleaningProcedure,
    dto::ObjectReference,
    error::ImportExportError,
    propagation::PropagationProcedure,
    region::RegionalTaxonStatus,
};

#[derive(
    Debug, Clone, Copy, toasty::Embed, strum::Display, PartialEq, Serialize, clap::ValueEnum,
)]
pub enum Rank {
    #[column(variant = 0)]
    Unknown,
    #[column(variant = 10)]
    Kingdom,
    #[column(variant = 20)]
    Subkingdom,
    #[column(variant = 25)]
    Infrakingdom,
    #[column(variant = 27)]
    Superdivision,
    #[column(variant = 30)]
    Division,
    #[column(variant = 40)]
    Subdivision,
    #[column(variant = 45)]
    Infradivision,
    #[column(variant = 50)]
    Superclass,
    #[column(variant = 60)]
    Class,
    #[column(variant = 70)]
    Subclass,
    #[column(variant = 80)]
    Infraclass,
    #[column(variant = 90)]
    Superorder,
    #[column(variant = 100)]
    Order,
    #[column(variant = 110)]
    Suborder,
    #[column(variant = 140)]
    Family,
    #[column(variant = 150)]
    Subfamily,
    #[column(variant = 160)]
    Tribe,
    #[column(variant = 170)]
    Subtribe,
    #[column(variant = 180)]
    Genus,
    #[column(variant = 190)]
    Subgenus,
    #[column(variant = 200)]
    Section,
    #[column(variant = 210)]
    Subsection,
    #[column(variant = 220)]
    Species,
    #[column(variant = 230)]
    Subspecies,
    #[column(variant = 240)]
    Variety,
    #[column(variant = 250)]
    Subvariety,
    #[column(variant = 260)]
    Form,
    #[column(variant = 270)]
    Subform,
}

impl Rank {
    pub fn from_inaturalist(s: &str) -> Self {
        match s.to_ascii_lowercase().trim() {
            "kingdom" => Rank::Kingdom,
            "subkingdom" => Rank::Subkingdom,
            "phylum" => Rank::Division,
            "subphylum" => Rank::Subdivision,
            "superclass" => Rank::Superclass,
            "class" => Rank::Class,
            "subclass" => Rank::Subclass,
            "infraclass" => Rank::Infraclass,
            "superorder" => Rank::Superorder,
            "order" => Rank::Order,
            "suborder" => Rank::Suborder,
            "section" => Rank::Section,
            "subsection" => Rank::Subsection,
            "family" => Rank::Family,
            "subfamily" => Rank::Subfamily,
            "tribe" => Rank::Tribe,
            "subtribe" => Rank::Subtribe,
            "genus" => Rank::Genus,
            "genushybrid" => Rank::Genus,
            "subgenus" => Rank::Subgenus,
            "species" => Rank::Species,
            "hybrid" => Rank::Species,
            "subspecies" => Rank::Subspecies,
            "variety" => Rank::Variety,
            "form" => Rank::Form,
            _ => Rank::Unknown,
        }
    }
}

impl From<itis::Rank> for Rank {
    fn from(value: itis::Rank) -> Self {
        match value {
            itis::Rank::Unknown => Rank::Unknown,
            itis::Rank::Kingdom => Rank::Kingdom,
            itis::Rank::Subkingdom => Rank::Subkingdom,
            itis::Rank::Infrakingdom => Rank::Infrakingdom,
            itis::Rank::Superdivision => Rank::Superdivision,
            itis::Rank::Division => Rank::Division,
            itis::Rank::Subdivision => Rank::Subdivision,
            itis::Rank::Infradivision => Rank::Infradivision,
            itis::Rank::Superclass => Rank::Superclass,
            itis::Rank::Class => Rank::Class,
            itis::Rank::Subclass => Rank::Subclass,
            itis::Rank::Infraclass => Rank::Infraclass,
            itis::Rank::Superorder => Rank::Superorder,
            itis::Rank::Order => Rank::Order,
            itis::Rank::Suborder => Rank::Suborder,
            itis::Rank::Family => Rank::Family,
            itis::Rank::Subfamily => Rank::Subfamily,
            itis::Rank::Tribe => Rank::Tribe,
            itis::Rank::Subtribe => Rank::Subtribe,
            itis::Rank::Genus => Rank::Genus,
            itis::Rank::Subgenus => Rank::Subgenus,
            itis::Rank::Section => Rank::Section,
            itis::Rank::Subsection => Rank::Subsection,
            itis::Rank::Species => Rank::Species,
            itis::Rank::Subspecies => Rank::Subspecies,
            itis::Rank::Variety => Rank::Variety,
            itis::Rank::Subvariety => Rank::Subvariety,
            itis::Rank::Form => Rank::Form,
            itis::Rank::Subform => Rank::Subform,
        }
    }
}

#[derive(Debug, Clone, Copy, toasty::Embed, Serialize)]
pub enum LifeForm {
    #[column(variant = 1)]
    Tree,
    #[column(variant = 2)]
    Shrub,
    #[column(variant = 3)]
    Forb,
    #[column(variant = 4)]
    Graminoid,
    #[column(variant = 5)]
    Fern,
    #[column(variant = 99)]
    Other,
}

#[derive(Debug, Clone, Copy, toasty::Embed, Serialize)]
pub enum LifeCycle {
    #[column(variant = 1)]
    Annual,
    #[column(variant = 2)]
    Biennial,
    #[column(variant = 3)]
    Perennial,
    #[column(variant = 99)]
    Other,
}

impl From<&Taxon> for crate::dto::ObjectReference {
    fn from(taxon: &Taxon) -> Self {
        Self {
            id: taxon.id,
            name: Some(taxon.complete_name.clone()),
        }
    }
}

impl From<Taxon> for crate::dto::ObjectReference {
    fn from(taxon: Taxon) -> Self {
        Self {
            id: taxon.id,
            name: Some(taxon.complete_name),
        }
    }
}

#[derive(Debug, Clone, toasty::Model)]
pub struct TaxonPhoto {
    #[key]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,

    pub square_url: Option<String>,
    pub medium_url: Option<String>,
    pub large_url: Option<String>,

    pub is_default: bool,
    pub attribution: Option<String>,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    pub original_url: Option<String>,
}

#[derive(Debug, Clone, Copy, toasty::Embed)]
pub enum HybridType {
    #[column(variant = 1)]
    Species,
    #[column(variant = 2)]
    Genus,
}
#[derive(Debug, Clone, toasty::Model)]
#[table = "taxa"]
pub struct Taxon {
    #[auto]
    #[key]
    pub id: u64,
    #[index]
    pub itis_id: u64,
    #[index]
    pub inaturalist_id: Option<u64>,
    #[index]
    pub name1: String,
    #[index]
    pub name2: Option<String>,
    #[index]
    pub name3: Option<String>,
    #[index]
    pub complete_name: String,

    #[index]
    pub parent_id: Option<u64>,
    #[belongs_to(key=parent_id, references=id)]
    pub parent: Deferred<Option<Taxon>>,

    #[unique]
    pub sequence: u64,

    // #[index]
    pub rank: Rank,
    pub hybrid: bool,

    pub life_form: Option<LifeForm>,
    pub life_cycle: Option<LifeCycle>,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    #[has_many(pair=parent)]
    pub children: Deferred<Vec<Taxon>>,
    #[has_many]
    pub vernaculars: Deferred<Vec<VernacularName>>,
    #[has_many]
    pub synonyms: Deferred<Vec<Synonym>>,
    #[has_many]
    pub regional_statuses: Deferred<Vec<RegionalTaxonStatus>>,
    #[has_many]
    pub cleaning_procedures: Deferred<Vec<CleaningProcedure>>,
    #[has_many]
    pub propagation_procedures: Deferred<Vec<TaxonPropagationProcedure>>,
    #[has_many]
    pub notes: Deferred<Vec<TaxonNote>>,
    #[has_one]
    pub photo: Deferred<Option<TaxonPhoto>>,

    #[has_many(pair=descendant)]
    pub ancestor_links: Deferred<Vec<TaxonHierarchy>>,
    #[has_many(via=ancestor_links.ancestor)]
    pub ancestors: Deferred<Vec<Taxon>>,
    #[has_many(pair=ancestor)]
    pub descendant_links: Deferred<Vec<TaxonHierarchy>>,
    #[has_many(via=descendant_links.descendant)]
    pub descendants: Deferred<Vec<Taxon>>,

    #[has_many]
    pub resources: Deferred<Vec<TaxonResource>>,
    #[has_one]
    pub sync_task: Deferred<Option<TaxonSyncTask>>,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct TaxonHierarchy {
    #[index]
    #[key]
    pub ancestor_id: u64,
    #[index]
    #[key]
    pub descendant_id: u64,
    pub depth: u64,

    #[belongs_to(key=ancestor_id, references=id)]
    pub ancestor: Deferred<Taxon>,
    #[belongs_to(key=descendant_id, references=id)]
    pub descendant: Deferred<Taxon>,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct TaxonSyncTask {
    #[key]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,
    pub last_attempt: jiff::Timestamp,
}

#[derive(Debug, Clone)]
pub enum TaxonIdentifier {
    Id(u64),
    Name(String),
}

impl std::str::FromStr for TaxonIdentifier {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.parse::<u64>() {
            Ok(id) => Ok(Self::Id(id)),
            Err(_) => Ok(Self::Name(s.to_string())),
        }
    }
}

impl Taxon {
    pub fn reference(&self) -> ObjectReference {
        self.into()
    }

    pub fn names(&self) -> String {
        [Some(&self.name1), self.name2.as_ref(), self.name3.as_ref()]
            .into_iter()
            .filter_map(|val| val.cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub async fn get_by_name_or_synonym(
        db: &mut dyn toasty::Executor,
        name: &str,
    ) -> Result<Taxon, toasty::Error> {
        match Taxon::filter_by_complete_name(name).one().exec(db).await {
            Ok(taxon) => Ok(taxon),
            Err(_e) => {
                Taxon::filter(
                    Taxon::fields()
                        .synonyms()
                        .any(Synonym::fields().complete_name().like(name)),
                )
                .one()
                .exec(db)
                .await
            }
        }
    }
    pub async fn get_by_complete_name_ignore_case(
        db: &mut dyn toasty::Executor,
        name: &str,
    ) -> Result<Taxon, toasty::Error> {
        Self::filter(Self::fields().complete_name().like(name))
            .one()
            .exec(db)
            .await
    }

    #[tracing::instrument(ret)]
    pub fn matches(&self, inat_taxon: &inaturalist::Taxon) -> bool {
        let rank = Rank::from_inaturalist(&inat_taxon.rank);
        rank == self.rank
            && (self
                .complete_name
                // iNaturalist uses the '×' character for a hybrid indicator.
                // Normalize the names before comparing
                .eq_ignore_ascii_case(&inat_taxon.name.replace("×", "X"))
                || self.names().eq_ignore_ascii_case(&inat_taxon.name))
    }

    pub fn search_filter(search_string: &str) -> toasty::stmt::Expr<bool> {
        let wildcard = format!("%{search_string}%");
        Self::fields()
            .complete_name()
            .like(&wildcard)
            .or(Self::fields()
                .vernaculars()
                .any(VernacularName::fields().name().like(&wildcard)))
            .or(Self::fields()
                .synonyms()
                .any(Synonym::fields().complete_name().like(&wildcard)))
            .or(Self::fields().ancestor_links().any(
                TaxonHierarchy::fields()
                    .ancestor()
                    .complete_name()
                    .like(search_string),
            ))
    }

    pub async fn find_inaturalist_taxon(
        &self,
        inat: &inaturalist::Client,
    ) -> Result<Option<inaturalist::Taxon>, inaturalist::Error> {
        let possible_matches = inat
            .taxon_search(&self.names())
            .await?
            .into_iter()
            .filter(|t| t.is_active)
            .collect::<Vec<_>>();
        tracing::trace!(?self, ?possible_matches);
        if !possible_matches.is_empty() {
            for possibility in possible_matches {
                if self.matches(&possibility) {
                    tracing::debug!("Using {} for {}", possibility.name, self.reference());
                    return Ok(Some(possibility));
                }
            }
        }
        Ok(None)
    }

    pub async fn update_photo(&self, db: &mut toasty::Db) -> Result<(), UpdatePhotoError> {
        let inat = inaturalist::Client::new()?;
        let inat_id = match self.inaturalist_id {
            Some(id) => Ok(id),
            None => match self.find_inaturalist_taxon(&inat).await? {
                Some(itaxon) => {
                    trace!(?self.complete_name, ?itaxon, "Updating inaturalist ID");
                    Taxon::update_by_id(self.id)
                        .inaturalist_id(Some(itaxon.id))
                        .exec(db)
                        .await?;
                    Ok(itaxon.id)
                }
                None => Err(UpdatePhotoError::NoInaturalistTaxon),
            },
        }?;
        let default_photo = inat.taxon_default_photo(inat_id).await?;
        if let Some(default_photo) = default_photo {
            trace!(?default_photo);
            TaxonPhoto::upsert_by_taxon_id(self.id)
                .square_url(default_photo.url(inaturalist::PhotoSize::Square))
                .medium_url(default_photo.url(inaturalist::PhotoSize::Medium))
                .large_url(default_photo.url(inaturalist::PhotoSize::Large))
                .original_url(default_photo.url(inaturalist::PhotoSize::Original))
                .attribution(default_photo.attribution)
                .is_default(true)
                .exec(db)
                .await?;
        }
        _ = TaxonSyncTask::upsert_by_taxon_id(self.id)
            .last_attempt(jiff::Timestamp::now())
            .exec(db)
            .await;
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum UpdatePhotoError {
    #[error(transparent)]
    Inaturalist(#[from] inaturalist::Error),
    #[error(transparent)]
    Db(#[from] toasty::Error),
    #[error("Unable to find an iNaturalist taxon")]
    NoInaturalistTaxon,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct VernacularName {
    #[auto]
    #[key]
    pub id: u64,

    #[index]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,

    pub name: String,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct Synonym {
    #[auto]
    #[key]
    pub id: u64,

    #[index]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,

    #[index]
    pub name1: String,
    #[index]
    pub name2: Option<String>,
    #[index]
    pub name3: Option<String>,
    #[index]
    pub complete_name: String,
    // is_accepted: bool,
    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,
}

// TODO: if procedures become parametrized, we'd need to add the parameters to
// this model...
#[derive(Debug, Clone, toasty::Model)]
pub struct TaxonPropagationProcedure {
    #[key]
    #[index]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,

    #[key]
    #[index]
    pub propagation_id: u64,
    #[belongs_to(key=propagation_id, references=id)]
    pub propagation: Deferred<PropagationProcedure>,

    pub confidence: Option<u8>,
    pub notes: Option<String>,
    #[has_many(pair=taxon_propagation)]
    pub citation_links: Deferred<Vec<TaxonPropagationProcedureCitation>>,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,
}

#[derive(
    Debug,
    Clone,
    Copy,
    toasty::Embed,
    Deserialize,
    Serialize,
    clap::ValueEnum,
    Hash,
    PartialEq,
    Eq,
    strum::EnumIter,
    strum::IntoStaticStr,
    PartialOrd,
    Ord,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum TaxonNoteCategory {
    General,
    Ripening,
    Harvesting,
    Storage,
}

impl std::fmt::Display for TaxonNoteCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                TaxonNoteCategory::General => "General",
                TaxonNoteCategory::Ripening => "Ripening Indications",
                TaxonNoteCategory::Harvesting => "Harvesting",
                TaxonNoteCategory::Storage => "Seed Storage",
            }
        )
    }
}

#[derive(Debug, Clone, toasty::Model)]
pub struct TaxonNote {
    #[auto]
    #[key]
    pub id: u64,

    #[index]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,

    #[default(TaxonNoteCategory::General)]
    pub category: TaxonNoteCategory,
    pub title: String,
    pub text: String,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    #[has_many(pair=note)]
    pub citation_links: Deferred<Vec<TaxonNoteCitation>>,
    #[has_many(via=citation_links.citation)]
    pub citations: Deferred<Vec<Citation>>,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct TaxonResource {
    #[auto]
    #[key]
    pub id: u64,

    #[index]
    pub taxon_id: u64,
    #[belongs_to(key=taxon_id, references=id)]
    pub taxon: Deferred<Taxon>,

    pub name: String,
    pub url: String,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,
}

pub async fn import(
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
