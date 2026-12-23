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
    citation::{Citation, TaxonNoteCitation, TaxonPropagationProcedureCitation},
    cleaning::CleaningProcedure,
    dto::ObjectReference,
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
