use toasty::Deferred;

#[derive(Debug, Clone, Copy, toasty::Embed, strum::Display)]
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

#[derive(Debug, toasty::Model)]
#[table = "taxonomic_units"]
pub struct TaxonomicUnit {
    #[key]
    pub tsn: u64,
    pub unit_ind1: Option<String>,
    pub unit_name1: String,
    pub unit_ind2: Option<String>,
    pub unit_name2: Option<String>,
    pub unit_ind3: Option<String>,
    pub unit_name3: Option<String>,
    pub unit_ind4: Option<String>,
    pub unit_name4: Option<String>,
    // unnamed_taxon_ind: char(1) DEFAULT NULL,
    #[index]
    pub name_usage: String,
    pub unaccept_reason: Option<String>,
    // credibility_rtng: varchar(40) NOT NULL,
    // completeness_rtng: char(10) DEFAULT NULL,
    // currency_rating: char(7) DEFAULT NULL,
    pub phylo_sort_seq: u64,
    // initial_time_stamp: datetime NOT NULL,
    #[index]
    pub parent_tsn: Option<u64>,
    #[belongs_to(key=parent_tsn, references=tsn)]
    pub parent: Deferred<TaxonomicUnit>,
    // taxon_author_id: int(11) DEFAULT NULL,
    // hybrid_author_id: int(11) DEFAULT NULL,
    pub kingdom_id: u64,
    pub rank_id: Rank,
    // update_date: date NOT NULL,
    // uncertain_prnt_ind: char(3) DEFAULT NULL,
    // n_usage: text,
    pub complete_name: String,

    #[has_many(pair=parent)]
    pub children: Deferred<Vec<TaxonomicUnit>>,
    #[has_many(pair=taxon)]
    pub vernaculars: Deferred<Vec<Vernacular>>,
}

#[derive(Debug, toasty::Model)]
#[table = "hierarchy"]
pub struct Hierarchy {
    #[key]
    pub hierarchy_string: String,
    #[index]
    pub tsn: u64,
    pub level: u64,
}

#[derive(Debug, toasty::Model)]
#[table = "synonym_links"]
pub struct SynonymLink {
    #[key]
    pub tsn: u64,
    #[key]
    pub tsn_accepted: u64,
}

#[derive(Debug, toasty::Model)]
#[table = "kingdoms"]
pub struct Kingdom {
    #[key]
    pub kingdom_id: u64,
    #[index]
    pub kingdom_name: String,
}

#[derive(Debug, toasty::Model)]
#[table = "vernaculars"]
pub struct Vernacular {
    #[key]
    pub vern_id: u64,
    #[index]
    pub tsn: u64,
    #[belongs_to(key=tsn, references= tsn)]
    pub taxon: Deferred<TaxonomicUnit>,
    pub language: String,
    pub vernacular_name: String,
}

impl From<Rank> for libpropagation::taxonomy::Rank {
    fn from(value: Rank) -> libpropagation::taxonomy::Rank {
        match value {
            Rank::Unknown => libpropagation::taxonomy::Rank::Unknown,
            Rank::Kingdom => libpropagation::taxonomy::Rank::Kingdom,
            Rank::Subkingdom => libpropagation::taxonomy::Rank::Subkingdom,
            Rank::Infrakingdom => libpropagation::taxonomy::Rank::Infrakingdom,
            Rank::Superdivision => libpropagation::taxonomy::Rank::Superdivision,
            Rank::Division => libpropagation::taxonomy::Rank::Division,
            Rank::Subdivision => libpropagation::taxonomy::Rank::Subdivision,
            Rank::Infradivision => libpropagation::taxonomy::Rank::Infradivision,
            Rank::Superclass => libpropagation::taxonomy::Rank::Superclass,
            Rank::Class => libpropagation::taxonomy::Rank::Class,
            Rank::Subclass => libpropagation::taxonomy::Rank::Subclass,
            Rank::Infraclass => libpropagation::taxonomy::Rank::Infraclass,
            Rank::Superorder => libpropagation::taxonomy::Rank::Superorder,
            Rank::Order => libpropagation::taxonomy::Rank::Order,
            Rank::Suborder => libpropagation::taxonomy::Rank::Suborder,
            Rank::Family => libpropagation::taxonomy::Rank::Family,
            Rank::Subfamily => libpropagation::taxonomy::Rank::Subfamily,
            Rank::Tribe => libpropagation::taxonomy::Rank::Tribe,
            Rank::Subtribe => libpropagation::taxonomy::Rank::Subtribe,
            Rank::Genus => libpropagation::taxonomy::Rank::Genus,
            Rank::Subgenus => libpropagation::taxonomy::Rank::Subgenus,
            Rank::Section => libpropagation::taxonomy::Rank::Section,
            Rank::Subsection => libpropagation::taxonomy::Rank::Subsection,
            Rank::Species => libpropagation::taxonomy::Rank::Species,
            Rank::Subspecies => libpropagation::taxonomy::Rank::Subspecies,
            Rank::Variety => libpropagation::taxonomy::Rank::Variety,
            Rank::Subvariety => libpropagation::taxonomy::Rank::Subvariety,
            Rank::Form => libpropagation::taxonomy::Rank::Form,
            Rank::Subform => libpropagation::taxonomy::Rank::Subform,
        }
    }
}
