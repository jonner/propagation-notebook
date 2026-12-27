use jiff::ToSpan;
use libpropagation::{
    region::{HarvestFilter, OriginFilter, Region, RegionCategory, RegionalTaxonStatus},
    taxonomy::{Rank, Taxon, TaxonHierarchy},
};
use topcoat::{
    context::{Cx, memoize},
    metadata::Metadata,
    router::{Slot, error::RouterErrorExt, href, layout, page, path_param, query_params},
    view::{Attributes, View, attributes, component, view},
};
use tracing::trace;

use crate::{
    Subtitle,
    components::{
        button::button,
        card::*,
        harvest::{harvest_timeline, observation_legend, regional_taxa_table},
        input::input,
        map::leaflet_map,
        pagination::*,
        pn::{conservation_status_badge, origin_badge, pagination_control},
    },
    context::db,
    crumb::{Crumb, crumbs},
    observations::{list_observations, observation_section},
    taxa::{self, TaxaListParams},
    util::{PER_PAGE, PageState},
};

path_param!(pub region_id: u64 else bad_request);

const SEED_DISCLAIMER: &str = "Seed dates are based on data retrieved from iNaturalist.org. If a species does not have any information about its seed-bearing window shown here, it is likely that either iNaturalist doesn't have enough observations of the species within the given area, or too few observations are annotated to indicate the presence of seeds. We periodically import new data from iNaturalist, so any new or newly-annotated observations should improve these dates over time.";

#[component]
pub async fn week_navigator(
    cx: &Cx,
    date: jiff::civil::Date,
    #[default] attrs: Attributes,
) -> topcoat::Result<impl View> {
    let fmt = |dt: jiff::civil::Date| dt.strftime("%b %d").to_string();
    let prev_date = date - 7.days();
    let prev_link = format!("?date={}", prev_date);
    let next_date = date + 7.days();
    let next_link = format!("?date={}", next_date);
    Ok(view! {
        pagination(
            attrs: attrs,
            pagination_content(
                pagination_item(
                    pagination_previous(attrs: attributes! { href=(prev_link) })
                )
                pagination_item(pagination_link(active: true, (fmt(date))))
                pagination_item(
                    pagination_next(attrs: attributes! { href=(next_link) })
                )
            )
        )
    })
}

#[layout(
    "/regions",
    with(Crumb::new(async |cx| { Ok(("Regions".into(), Some(href!(list).resolve(cx)))) }))
)]
pub async fn region_list_shell(cx: &Cx, slot: Slot<'_>) -> topcoat::Result<impl View> {
    Ok(view! { (slot) })
}

#[page("/regions", with(Metadata::new().subtitle("Regions")))]
pub async fn list(cx: &Cx) -> topcoat::Result<impl View> {
    let mut db = db(cx);
    let mut region_types = Vec::default();
    Region::filter(Region::fields().category().eq(RegionCategory::Nation))
        .order_by(Region::fields().name().asc())
        .exec(&mut db)
        .await
        .map(|r| {
            if !r.is_empty() {
                region_types.push(("Countries", r))
            }
        })?;
    Region::filter(Region::fields().category().eq(RegionCategory::Province))
        .order_by(Region::fields().name().asc())
        .exec(&mut db)
        .await
        .map(|r| {
            if !r.is_empty() {
                region_types.push(("States and Provinces", r))
            }
        })?;
    Region::filter(Region::fields().category().eq(RegionCategory::County))
        .order_by(Region::fields().name().asc())
        .exec(&mut db)
        .await
        .map(|r| {
            if !r.is_empty() {
                region_types.push(("Counties or Districts", r))
            }
        })?;
    Region::filter(Region::fields().category().eq(RegionCategory::Municipality))
        .order_by(Region::fields().name().asc())
        .exec(&mut db)
        .await
        .map(|r| {
            if !r.is_empty() {
                region_types.push(("Cities or Municipalities", r))
            }
        })?;
    Region::filter(Region::fields().category().eq(RegionCategory::Other))
        .order_by(Region::fields().name().asc())
        .exec(&mut db)
        .await
        .map(|r| {
            if !r.is_empty() {
                region_types.push(("Other", r))
            }
        })?;
    trace!(?region_types);
    Ok(view! {
        <hgroup>
            crumbs()
            <h1>"Regions"</h1>
        </hgroup>
        <div class="flex flex-col gap-4">
            for t in region_types {
                let regions = t.1;
                <section>
                    <h2>(t.0)</h2>
                    <ul class="contents">
                        for region in regions {
                            <li>
                                <a href=(href!(overview, region_id: region.id))>
                                    (region.name)
                                </a>
                            </li>
                        }
                    </ul>
                </section>
            }
        </div>
    })
}

#[memoize(as_ref)]
async fn region(cx: &Cx) -> topcoat::Result<Region> {
    let id = region_id(cx)?;
    Ok(Region::filter_by_id(id)
        .include(Region::fields().taxon_statuses())
        .one()
        .exec(&mut db(cx))
        .await
        .ok_or_not_found()?)
}

#[layout(
    "/regions/{region_id}",
    with(Crumb::new(
        async |cx| {
            let region = region(cx).await?;
            Ok(
                (
                    region.name.clone(),
                    Some(href!(overview, region_id: region.id).resolve(cx)),
                ),
            )
        },
    ))
)]
pub async fn region_shell(cx: &Cx, slot: Slot<'_>) -> topcoat::Result<impl View> {
    Ok(view! { (slot) })
}

#[page(
    "/regions/{region_id}",
    with(Metadata::from_fn(
        async |cx| {
            let region = region(cx).await?;
            Ok(Metadata::new().subtitle(&region.name))
        },
    ))
)]
pub(crate) async fn overview(cx: &Cx) -> topcoat::Result<impl View> {
    const N: usize = 10;
    let region = region(cx).await?;
    let id = region.id;

    let nspecies = Taxon::filter(
        Taxon::fields().rank().eq(Rank::Species).and(
            Taxon::fields().descendant_links().any(
                TaxonHierarchy::fields()
                    .descendant()
                    .regional_statuses()
                    .any(RegionalTaxonStatus::fields().region_id().eq(id)),
            ),
        ),
    )
    .count()
    .exec(&mut db(cx))
    .await?;
    let (n_fruiting, _) = region
        .get_taxa(
            &mut db(cx),
            None,
            Some(OriginFilter::NativeOnly),
            Some(HarvestFilter::ReadyNow),
            None,
            Some(N),
        )
        .await?;
    let (n_ending, _) = region
        .get_taxa(
            &mut db(cx),
            None,
            Some(OriginFilter::NativeOnly),
            Some(HarvestFilter::EndingSoon {
                context: 10,
                doy: None,
            }),
            None,
            Some(N),
        )
        .await?;
    let (n_starting, _) = region
        .get_taxa(
            &mut db(cx),
            None,
            Some(OriginFilter::NativeOnly),
            Some(HarvestFilter::StartingSoon {
                context: 10,
                doy: None,
            }),
            None,
            Some(N),
        )
        .await?;

    Ok(view! {
        <div class="flex flex-col gap-6">
            <hgroup>
                crumbs()
                <h1>(&region.name)</h1>
                <p>(region.notes.as_deref().unwrap_or_default())</p>
            </hgroup>
            <section>
                <form
                    method="get"
                    action=(href!(fruiting_all, region_id: region.id))
                    class="flex w-full"
                >
                    input(
                        attrs: attributes! {
                            type="text"
                            name="q"
                            placeholder="Search for a taxon"
                            class="me-2 grow"
                        }
                    )
                    button(attrs: attributes! { type="submit" }, "Search")
                </form>
            </section>
            <div class="flex flex-col md:flex-row gap-6">
                if let Some(value) = region.geometry.as_ref() {
                    <section class="grow order-last md:min-w-2/3 md:order-first">
                        <div>
                            leaflet_map(
                                geometry: value,
                                attrs: attributes!(class="w-full aspect-square")
                            )
                        </div>
                    </section>
                }
                <section
                    class="flex flex-col shrink items-stretch gap-6 justify-between"
                >
                    card(
                        attrs: attributes! { class="grow" },
                        card_header(card_title("Region Stats"))
                        card_content(
                            attrs: attributes! { class="grow" },
                            <div class="flex flex-col gap-3">
                                <div>
                                    <h4>"Species"</h4>
                                    (nspecies)
                                </div>
                                <div>
                                    <h4>"Total Taxa"</h4>
                                    (region.taxon_statuses.get().len())
                                </div>
                            </div>
                        )
                        card_footer(
                            <a
                                href=(href!(taxa::explore).query(
                                    TaxaListParams {
                                        parent: None,
                                        fmt: None,
                                        offset: None,
                                        region: Some(region.id),
                                    },
                                ))
                            >
                                "Browse all taxa"
                            </a>
                        )
                    )
                    card(
                        attrs: attributes! { class="grow" },
                        card_header(
                            card_title("Seed-bearing status")
                            card_description(
                                attrs: attributes! { class="whitespace-normal" },
                                "Using data from iNaturalist, we can estimate when a taxon will be producing seed within this region."
                            )
                        )
                        card_content(
                            attrs: attributes! { class="grow" },
                            <div class="flex flex-col gap-3">
                                <div>
                                    <h4>"Currently Fruiting"</h4>
                                    <a href=(href!(fruiting_now, region_id: region.id))>
                                        (n_fruiting)
                                    </a>
                                </div>
                                <div>
                                    <h4>"Winding down..."</h4>
                                    <a href=(href!(fruiting_done, region_id: region.id))>
                                        (n_ending)
                                    </a>
                                </div>
                                <div>
                                    <h4>"Ramping up..."</h4>
                                    <a href=(href!(fruiting_soon, region_id: region.id))>
                                        (n_starting)
                                    </a>
                                </div>
                            </div>
                        )
                        card_footer(
                            <a href=(href!(fruiting_all, region_id: region.id))>
                                "All seed-bearing statuses"
                            </a>
                        )
                    )
                </section>
            </div>
        </div>
    })
}

#[derive(Debug, Clone)]
#[query_params(error = bad_request)]
struct HarvestParams {
    date: Option<jiff::civil::Date>,
    offset: Option<usize>,
}

#[layout(
    "/regions/{region_id}/fruiting",
    with(Crumb::new(
        async |cx| {
            let region_id = *region_id(cx)?;
            Ok(
                (
                    "Seed windows".to_string(),
                    Some(href!(fruiting_all, region_id: region_id).resolve(cx)),
                ),
            )
        },
    ))
)]
pub async fn fruiting_shell(cx: &Cx, slot: Slot<'_>) -> topcoat::Result<impl View> {
    Ok(view! { (slot) })
}

#[page(
    "/regions/{region_id}/fruiting/soon",
    with(Metadata::from_fn(
        async |cx| {
            let region = region(cx).await?;
            Ok(Metadata::new().subtitle(format!("{}: Fruiting soon", region.name)))
        },
    )),
    with(Crumb::new(async |_cx| Ok(("Soon".to_string(), None))))
)]
pub(crate) async fn fruiting_soon(cx: &Cx) -> topcoat::Result<impl View> {
    let params = query_params::<HarvestParams>(cx)?;
    let region = region(cx).await?;
    let date = params
        .date
        .unwrap_or_else(|| jiff::ZonedDateTime::now().date());
    let doy = date.day_of_year();
    let (total, starting_soon) = region
        .get_taxa(
            &mut db(cx),
            None,
            Some(OriginFilter::NativeOnly),
            Some(HarvestFilter::StartingSoon {
                context: 10,
                doy: Some(doy),
            }),
            params.offset,
            Some(PER_PAGE),
        )
        .await?;
    let page_state = PageState::new(params.offset, PER_PAGE, total.try_into().unwrap());

    Ok(view! {
        <div class="flex flex-col gap-6">
            <hgroup>
                crumbs()
                <h1>"Taxa beginning to bear fruit"</h1>
                <p>
                    "The following species should be starting to bear fruit on the given date."
                </p>
                week_navigator(date: date)
            </hgroup>
            if page_state.total_pages() > 1 {
                pagination_control(state: &page_state)
            }
            regional_taxa_table(
                taxa: &starting_soon,
                region_id: region.id,
                current_doy: Some(doy)
            )
            if page_state.total_pages() > 1 {
                pagination_control(state: &page_state)
            }
            <div class="disclaimer">(SEED_DISCLAIMER)</div>
        </div>
    })
}

#[page(
    "/regions/{region_id}/fruiting/done",
    with(Metadata::from_fn(
        async |cx| {
            let region = region(cx).await?;
            Ok(Metadata::new().subtitle(format!("{}: Fruiting ending", region.name)))
        },
    )),
    with(Crumb::new(async |_cx| Ok(("Ending".to_string(), None))))
)]
pub(crate) async fn fruiting_done(cx: &Cx) -> topcoat::Result<impl View> {
    let params = query_params::<HarvestParams>(cx)?;
    let region = region(cx).await?;
    let date = params
        .date
        .unwrap_or_else(|| jiff::ZonedDateTime::now().date());
    let doy = date.day_of_year();
    let (total, ending) = region
        .get_taxa(
            &mut db(cx),
            None,
            Some(OriginFilter::NativeOnly),
            Some(HarvestFilter::EndingSoon {
                context: 10,
                doy: Some(doy),
            }),
            params.offset,
            Some(PER_PAGE),
        )
        .await?;
    let page_state = PageState::new(params.offset, PER_PAGE, total.try_into().unwrap());

    Ok(view! {
        <div class="flex flex-col gap-6">
            <hgroup>
                crumbs()
                <h1>"Last chance to harvest"</h1>
                <p>
                    ("These species are nearly done bearing fruit soon on the given date.")
                </p>
                week_navigator(date: date)
            </hgroup>
            if page_state.total_pages() > 1 {
                pagination_control(state: &page_state)
            }
            regional_taxa_table(
                taxa: &ending,
                region_id: region.id,
                current_doy: Some(doy)
            )
            if page_state.total_pages() > 1 {
                pagination_control(state: &page_state)
            }
            <div class="disclaimer">(SEED_DISCLAIMER)</div>
        </div>
    })
}

#[page(
    "/regions/{region_id}/fruiting/now",
    with(Metadata::from_fn(
        async |cx| {
            let region = region(cx).await?;
            Ok(Metadata::new().subtitle(format!("{}: Fruiting now", region.name)))
        },
    )),
    with(Crumb::new(async |_cx| Ok(("Now".to_string(), None))))
)]
pub(crate) async fn fruiting_now(cx: &Cx) -> topcoat::Result<impl View> {
    let params = query_params::<HarvestParams>(cx)?;
    let region = region(cx).await?;
    let date = params
        .date
        .unwrap_or_else(|| jiff::ZonedDateTime::now().date());
    let doy = date.day_of_year();
    let (total, ending) = region
        .get_taxa(
            &mut db(cx),
            None,
            Some(OriginFilter::NativeOnly),
            Some(HarvestFilter::ReadyOnDoy(date.day_of_year())),
            params.offset,
            Some(PER_PAGE),
        )
        .await?;
    let page_state = PageState::new(params.offset, PER_PAGE, total.try_into().unwrap());

    Ok(view! {
        <div class="flex flex-col gap-6">
            <hgroup>
                crumbs()
                <h1>"Currently fruiting"</h1>
                <p>
                    ("These species are likely to be bearing seeds on the given date. Note that this does not necessarily mean that the seed is 'ripe' or viable yet.")
                </p>
                week_navigator(
                    date: date,
                    attrs: attributes! { class="justify-center md:justify-normal" }
                )
            </hgroup>
            if page_state.total_pages() > 1 {
                pagination_control(state: &page_state)
            }
            regional_taxa_table(
                taxa: &ending,
                region_id: region.id,
                current_doy: Some(doy)
            )
            if page_state.total_pages() > 1 {
                pagination_control(state: &page_state)
            }
            <div class="disclaimer">(SEED_DISCLAIMER)</div>
        </div>
    })
}

#[derive(Debug, Clone)]
#[query_params(error = bad_request)]
pub struct RegionalTaxaListParams {
    pub offset: Option<usize>,
    pub ready: Option<bool>,
    pub native: Option<bool>,
    pub q: Option<String>,
}

#[page(
    "/regions/{region_id}/fruiting",
    with(Metadata::from_fn(
        async |cx| {
            let region = region(cx).await?;
            Ok(Metadata::new().subtitle(format!("{}: Fruiting dates", region.name)))
        },
    ))
)]
pub async fn fruiting_all(cx: &Cx) -> topcoat::Result<impl View> {
    let params = query_params::<RegionalTaxaListParams>(cx)?;
    let region = region(cx).await?;
    let (total, taxa) = region
        .get_taxa(
            &mut db(cx),
            params.q.as_ref(),
            if Some(true) == params.native {
                Some(OriginFilter::NativeOnly)
            } else {
                None
            },
            if Some(true) == params.ready {
                Some(HarvestFilter::ReadyNow)
            } else {
                None
            },
            params.offset,
            Some(PER_PAGE),
        )
        .await?;
    let page_state = PageState::new(params.offset, PER_PAGE, total.try_into().unwrap());

    Ok(view! {
        <div class="flex flex-col gap-6">
            <hgroup>
                crumbs()
                <h1>(format!("Seed-bearing status for plants in {}", &region.name))</h1>
                <p>
                    "Seed-bearing timeline for all plants within the region. The bar graph represents a full year. A green background indicates that seeds may be present at that time of year. The vertical bar represents today."
                </p>
            </hgroup>
            <section>
                <form method="get" class="flex w-full">
                    input(
                        attrs: attributes! {
                            type="text"
                            name="q"
                            value=(params.q.as_ref())
                            placeholder="Search for a taxon"
                            class="me-2 grow"
                        }
                    )
                    button(attrs: attributes! { type="submit" }, "Search")
                </form>
            </section>
            if let Some(q) = params.q.as_ref() && !q.is_empty() {
                <h2>(format!("Results for '{q}'"))</h2>
            }
            if page_state.total_pages() > 1 {
                pagination_control(state: &page_state)
            }
            regional_taxa_table(taxa: &taxa, region_id: region.id)
            if page_state.total_pages() > 1 {
                pagination_control(state: &page_state)
            }
            <div class="disclaimer">(SEED_DISCLAIMER)</div>
        </div>
    })
}

path_param!(taxon_id: u64 else bad_request);

#[memoize(as_ref)]
async fn regional_taxon_status(cx: &Cx) -> topcoat::Result<RegionalTaxonStatus> {
    let region_id = region_id(cx).ok_or_not_found()?;
    let taxon_id = taxa::taxon_id(cx).ok_or_not_found()?;
    Ok(
        RegionalTaxonStatus::filter_by_taxon_id_and_region_id(taxon_id, region_id)
            .include(RegionalTaxonStatus::fields().region())
            .include(RegionalTaxonStatus::fields().taxon().vernaculars())
            .one()
            .exec(&mut db(cx))
            .await?,
    )
}

#[page(
    "/regions/{region_id}/taxa/{taxon_id}",
    with(Metadata::from_fn(
        async |cx| {
            let rts = regional_taxon_status(cx).await?;
            Ok(
                Metadata::new().subtitle(
                    format!(
                        "{} in {}",
                        rts.taxon.get().complete_name,
                        rts.region.get().name,
                    ),
                ),
            )
        },
    ))
)]
pub async fn taxon_status(cx: &Cx) -> topcoat::Result<impl View> {
    let rts = regional_taxon_status(cx).await?;
    let observations = list_observations(cx).await?;
    let has_observations = !observations.is_empty();

    Ok(view! {
        let region = rts.region.get();
        let taxon = rts.taxon.get();
        <h1>
            <span class="latin">(&taxon.complete_name)</span>
            " in "
            <span>(&region.name)</span>
        </h1>
        <dt>"Taxon"</dt>
        <dd>
            <span class="latin">
                <a href=(href!(taxa::details, taxa::taxon_id: taxon.id))>
                    (&taxon.complete_name)
                </a>
            </span>
        </dd>
        <dt>"Region"</dt>
        <dd><a href=(href!(overview, region_id: region.id))>(&region.name)</a></dd>
        <dt>"Origin"</dt>
        <dd>
            if let Some(origin) = rts.origin {
                origin_badge(origin: origin)
            }
        </dd>
        <dt>"C-value"</dt>
        <dd>(rts.c_value.map(|v| v.to_string()).unwrap_or_default())</dd>
        <dt>"Conservation Status"</dt>
        <dd>
            if let Some(status) = rts.conservation_status {
                conservation_status_badge(status: status)
            }
        </dd>
        <dt>"Wetland Indicator"</dt>
        <dd>(rts.wetland_indicator.map(|v| v.to_string()).unwrap_or_default())</dd>
        <dt>"Fruiting window"</dt>
        <dd>
            <div class="flex h-full items-center gap-x-6">
                harvest_timeline(
                    timeline: &rts.harvest_window,
                    observations: observations,
                    attrs: attributes! { class="w-md" }
                )
                (rts.harvest_window.to_string())
                if has_observations {
                    observation_legend()
                }
            </div>
        </dd>
        observation_section()
    })
}
