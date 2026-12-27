use std::collections::HashMap;

use topcoat::{
    context::Cx,
    router::href,
    view::{Attributes, Child, View, class, component, view},
};

use libpropagation::{
    observation::{ObservationSource, Ripeness, RipenessObservation},
    region::{Region, RegionalHarvestWindow},
    taxonomy::Taxon,
};

use crate::{
    components::pn::{conservation_status_badge, origin_badge},
    context::db,
    regions,
    taxa::{self, RegionHarvestWindowSummary},
    util::missing_content,
};

/// Maximum number of ripeness-observation dots stacked within a single week
/// of the timeline. Additional observations in the same week share the top
/// stack position.
const MAX_DOT_STACK: usize = 3;

/// A ripeness observation prepared for rendering on the timeline.
struct ObservationDot {
    /// The day of the year the observation was made.
    doy: i16,
    /// CSS class controlling the dot color, based on ripeness.
    class: &'static str,
    /// Vertical stack index within the observation's week, so that nearby
    /// observations don't render directly on top of each other.
    stack: usize,
    /// Text shown when hovering the dot.
    label: String,
}

fn ripeness_class(ripeness: Ripeness) -> &'static str {
    match ripeness {
        Ripeness::Ripe => "obs-ripe",
        Ripeness::Immature => "obs-immature",
        Ripeness::Past => "obs-past",
    }
}

/// Converts observations into renderable dots, oldest first so that newer
/// observations paint on top of older ones.
fn observation_dots(observations: &[RipenessObservation]) -> Vec<ObservationDot> {
    let mut sorted: Vec<&RipenessObservation> = observations.iter().collect();
    sorted.sort_by_key(|observation| observation.observed_on);

    let mut week_counts: HashMap<i16, usize> = HashMap::new();
    sorted
        .iter()
        .map(|observation| {
            let doy = observation.observed_on.day_of_year();
            let week = doy.div_euclid(7);
            let stack = *week_counts
                .entry(week)
                .and_modify(|count| *count += 1)
                .or_insert(0);
            let mut label = format!(
                "{} · {}",
                observation.ripeness,
                observation.observed_on.strftime("%b %d, %Y"),
            );
            label.push_str(&format!(" · {}", observation.location.get().label()));
            match observation.source {
                ObservationSource::Local => {
                    if let Some(observer) = observation.observer.get().as_ref() {
                        label.push_str(&format!(" · reported by {}", observer.username));
                    }
                }
                ObservationSource::Inaturalist => label.push_str(" · via iNaturalist"),
            }
            ObservationDot {
                doy,
                class: ripeness_class(observation.ripeness),
                stack: stack.min(MAX_DOT_STACK),
                label,
            }
        })
        .collect()
}

/// Renders a 52-week harvest window timeline component with week blocks, active
/// harvest window highlight and a vertical line showing the current day/week.
/// Ripeness observations recorded for the taxon/region are shown as colored
/// dots positioned by the day they were observed.
#[component]
pub async fn harvest_timeline(
    cx: &Cx,
    timeline: &RegionalHarvestWindow,
    #[default] current_doy: Option<i16>,
    #[default] observations: &[RipenessObservation],
    #[default] mut attrs: Attributes,
) -> topcoat::Result<impl View> {
    let cdoy = current_doy.unwrap_or_else(|| jiff::ZonedDateTime::now().date().day_of_year());
    let dots = observation_dots(observations);
    // only dim the timeline when it shows no data at all
    let inactive_class = (timeline.is_empty() && dots.is_empty()).then_some("inactive");
    let has_observations = (!dots.is_empty()).then_some("has-observations");

    // Compute left offset percentage for current date marker ignoring leap days
    let marker_left_pct = (f32::from(cdoy - 1) / 365.0) * 100.0;

    Ok(view! {
        <div
            class=(class!("harvest-timeline", inactive_class, has_observations, attrs.remove("class")))
            (attrs)
        >
            for w in 1..=52 {
                {
                    let in_window = if let (Some(start_week), Some(end_week)) = (
                        timeline.start_week(),
                        timeline.end_week(),
                    ) {
                        if start_week <= end_week {
                            w >= start_week && w <= end_week
                        } else {
                            w >= start_week || w <= end_week
                        }
                    } else {
                        false
                    };

                    <div class=(class!("block", "x" if in_window))></div>
                }
            }
            // Ripeness observations, positioned by the day they were observed
            for dot in dots {
                <span
                    class=(class!("obs-dot", dot.class))
                    style=(format!(
                        "left: {:.2}%; --stack: {};",
                        (f32::from(dot.doy - 1) / 365.0) * 100.0,
                        dot.stack,
                    ))
                    title=(dot.label)
                ></span>
            }
            // Current date vertical indicator
            <div
                class="absolute top-0 bottom-0 w-[2px] bg-mallard z-20"
                style=(format!("left: {:.2}%;", marker_left_pct))
            ></div>
        </div>
    })
}

/// A small legend for the ripeness observation dots shown on a
/// [`harvest_timeline`]. Hidden on small screens.
#[component]
pub async fn observation_legend(
    cx: &Cx,
    #[default] mut attrs: Attributes,
) -> topcoat::Result<impl View> {
    Ok(view! {
        <span
            class=(class!(
                "hidden md:flex items-center gap-3 text-xs text-muted-foreground",
                attrs.remove("class"),
            ))
            (attrs)
        >
            <span class="flex items-center gap-1">
                <span class="legend-dot obs-ripe"></span>
                "Ripe"
            </span>
            <span class="flex items-center gap-1">
                <span class="legend-dot obs-immature"></span>
                "Immature"
            </span>
            <span class="flex items-center gap-1">
                <span class="legend-dot obs-past"></span>
                "Past"
            </span>
        </span>
    })
}

/// Loads all ripeness observations recorded within a region, grouped by taxon
/// id so a table of taxa can render each row's dots without querying per row.
pub async fn region_observations_by_taxon(
    db: &mut toasty::Db,
    region_id: u64,
) -> Result<HashMap<u64, Vec<RipenessObservation>>, toasty::Error> {
    let mut by_taxon: HashMap<u64, Vec<RipenessObservation>> = HashMap::new();
    for observation in RipenessObservation::list_for_region(db, region_id).await? {
        by_taxon
            .entry(observation.taxon_id)
            .or_default()
            .push(observation);
    }
    Ok(by_taxon)
}

/// Loads all ripeness observations recorded for a taxon and its descendants,
/// grouped by region id so a table of regions can render each row's dots
/// without querying per row.
///
/// An observation is grouped under every region that contains its location,
/// so nested regions (e.g. a county and its state) both include it.
pub async fn taxon_observations_by_region(
    db: &mut toasty::Db,
    taxon_id: u64,
) -> Result<HashMap<u64, Vec<RipenessObservation>>, toasty::Error> {
    let mut by_region: HashMap<u64, Vec<RipenessObservation>> = HashMap::new();
    for observation in RipenessObservation::list_for_taxon_hierarchy(db, taxon_id).await? {
        for association in observation.regions.get() {
            by_region
                .entry(association.region_id)
                .or_default()
                .push(observation.clone());
        }
    }
    Ok(by_region)
}

// NOTE: This function assumes that taxa is a list of taxa that have only a
//  single regional_status: the region we're displaying the table for
#[component]
pub async fn regional_taxa_table(
    cx: &Cx,
    taxa: &[Taxon],
    region_id: u64,
    #[default] current_doy: Option<i16>,
    #[default] mut attrs: Attributes,
    #[default] child: Child<'_>,
) -> topcoat::Result<impl View> {
    let by_taxon = region_observations_by_taxon(&mut db(cx), region_id).await?;
    let show_legend = taxa.iter().any(|taxon| by_taxon.contains_key(&taxon.id));

    Ok(view! {
        <div
            class=(class!(
                "harvest-timeline-group flex flex-col gap-3",
                "has-observations" if show_legend,
                attrs.remove("class"),
            ))
            (attrs)
        >
            harvest_table(
                for taxon in taxa {
                    if let Some(timeline) = taxon.regional_statuses.get().first() {
                        harvest_table_row(
                            harvest_table_row_header(
                                <span class="latin">
                                    <a href=(href!(taxa::details, taxa::taxon_id: taxon.id))>
                                        (&taxon.complete_name)
                                    </a>
                                </span>
                                <div class="flex items-center gap-4">
                                    if let Some(origin) = timeline.origin {
                                        origin_badge(origin: origin)
                                    }
                                    if let Some(status) = timeline.conservation_status {
                                        conservation_status_badge(status: status)
                                    }
                                </div>
                            )
                            harvest_table_row_timeline(
                                timeline: &timeline.harvest_window,
                                current_doy: current_doy,
                                observations: by_taxon
                                    .get(&taxon.id)
                                    .map(|observations| observations.as_slice())
                                    .unwrap_or_default()
                            )
                        )
                    }
                }
                (child)
            )
            if show_legend {
                <div class="flex justify-end">
                    observation_legend()
                </div>
            }
        </div>
    })
}

#[component]
pub async fn taxon_regional_table(
    cx: &Cx,
    taxon_id: u64,
    regions: &[(Region, RegionHarvestWindowSummary)],
    #[default] current_doy: Option<i16>,
    #[default] mut attrs: Attributes,
    #[default] child: Child<'_>,
) -> topcoat::Result<impl View> {
    let by_region = taxon_observations_by_region(&mut db(cx), taxon_id).await?;
    let show_legend = regions
        .iter()
        .any(|(region, _)| by_region.contains_key(&region.id));

    Ok(view! {
        if regions.is_empty() {
            missing_content()
        } else {
            <div
                class=(class!(
                    "harvest-timeline-group flex flex-col gap-3",
                    "has-observations" if show_legend,
                    attrs.remove("class"),
                ))
                (attrs)
            >
                harvest_table(
                    for (region, timeline) in regions {
                        harvest_table_row(
                            harvest_table_row_header(
                                <a
                                    href=(href!(regions::overview, regions::region_id: region.id))
                                >
                                    (&region.name)
                                </a>
                                <div class="flex items-center gap-4">
                                    if let Some(origin) = timeline.origin {
                                        origin_badge(origin: origin)
                                    }
                                    if let Some(status) = timeline.conservation_status {
                                        conservation_status_badge(status: status)
                                    }
                                </div>
                            )
                            harvest_table_row_timeline(
                                timeline: &timeline.harvest_window,
                                current_doy: current_doy,
                                observations: by_region
                                    .get(&region.id)
                                    .map(|observations| observations.as_slice())
                                    .unwrap_or_default()
                            )
                        )
                    }
                    (child)
                )
                if show_legend {
                    <div class="flex justify-end">
                        observation_legend()
                    </div>
                }
            </div>
        }
    })
}

#[component]
pub async fn harvest_table_row(
    cx: &Cx,
    #[default] mut attrs: Attributes,
    #[default] child: Child<'_>,
) -> topcoat::Result<impl View> {
    Ok(view! {
        <div
            class=(class!("flex flex-col gap-1 md:contents", attrs.remove("class")))
            (attrs)
        >
            (child)
        </div>
    })
}

#[component]
pub async fn harvest_table_row_header(
    cx: &Cx,
    #[default] mut attrs: Attributes,
    #[default] child: Child<'_>,
) -> topcoat::Result<impl View> {
    Ok(view! {
        <div
            class=(class!("flex gap-3 items-center w-full", attrs.remove("class")))
            (attrs)
        >
            (child)
        </div>
    })
}

#[component]
pub async fn harvest_table_row_timeline(
    cx: &Cx,
    timeline: &RegionalHarvestWindow,
    #[default] current_doy: Option<i16>,
    #[default] observations: &[RipenessObservation],
    #[default] mut attrs: Attributes,
) -> topcoat::Result<impl View> {
    Ok(view! {
        <div
            class=(class!("flex h-full items-center gap-x-6", attrs.remove("class")))
            (attrs)
        >
            <div class="h-full w-120">
                harvest_timeline(
                    timeline: timeline,
                    current_doy: current_doy,
                    observations: observations
                )
            </div>
            <div class="text-nowrap hidden md:block">
                if timeline.start_doy.is_some() && timeline.end_doy.is_some() {
                    (timeline.to_string())
                }
            </div>
        </div>
    })
}

#[component]
pub async fn harvest_table(
    cx: &Cx,
    #[default] mut attrs: Attributes,
    #[default] child: Child<'_>,
) -> topcoat::Result<impl View> {
    Ok(view! {
        <div
            class=(class!(
                "flex flex-col gap-3 md:grid md:grid-cols-[max-content_auto] md:gap-x-6 md:gap-y-2 md:items-center",
                attrs.remove("class"),
            ))
            (attrs)
        >
            (child)
        </div>
    })
}
