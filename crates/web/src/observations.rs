use libpropagation::{
    auth::PermissionCode,
    location::Location,
    observation::{ObservationSource, Ripeness, RipenessObservation},
    region::RegionalTaxonStatus,
    taxonomy::Taxon,
};
use serde::Deserialize;
use strum::IntoEnumIterator;
use topcoat::{
    context::{Cx, memoize},
    router::{
        content::Form,
        error::{RouterErrorExt, SeeOther, bad_request, see_other},
        href, path_param, route,
    },
    runtime::{Event, Signal},
    view::{View, attributes, component, element_id, view},
};

use crate::{
    actions::{Action, ActionItemType},
    auth,
    components::{
        action_menu::action_menu,
        badge::{BadgeVariant, badge},
        button::{ButtonVariant, button},
        card::*,
        dialog::*,
        field::*,
        input::input,
        map::location_picker_map,
        select::select,
        textarea::textarea,
    },
    context::{current_user, db, require_user},
    flash::{self, FlashMessage},
    regions, taxa,
    util::missing_content,
};

path_param!(region_id: u64 else bad_request);
path_param!(taxon_id: u64 else bad_request);

/// How the observation form identifies the location where the observation
/// was made, parsed from the flat [`CreateObservationParams`] wire format.
///
/// The form always submits both the saved-place dropdown and the coordinate
/// inputs, but only one path is filled in: choosing a saved place clears the
/// coordinates, and entering coordinates (by hand, map click, or geolocation)
/// resets the dropdown to "new location". This enum makes the valid
/// combinations explicit; anything else is rejected.
#[derive(Debug)]
enum LocationChoice {
    /// A previously-saved location, chosen from the dropdown.
    Saved(u64),
    /// A new location, entered as coordinates with an optional label. The
    /// location record is created (or an existing one at the same point is
    /// reused) automatically, so the user never has to manage locations.
    New {
        latitude: f64,
        longitude: f64,
        name: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
pub struct CreateObservationParams {
    /// The id of a saved location, if one was chosen from the dropdown.
    pub location_id: Option<u64>,
    /// Coordinates for a new location, if one was entered.
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// An optional label for a new location.
    pub location_name: Option<String>,
    pub observed_on: jiff::civil::Date,
    pub ripeness: Ripeness,
    pub notes: Option<String>,
}

impl CreateObservationParams {
    /// Interprets the form's location fields as a single choice.
    fn location_choice(&self) -> Result<LocationChoice, topcoat::Error> {
        match (self.location_id, self.latitude, self.longitude) {
            (Some(location_id), None, None) => Ok(LocationChoice::Saved(location_id)),
            (None, Some(latitude), Some(longitude)) => {
                if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
                    return Err(
                        bad_request("Coordinates must be a valid latitude/longitude pair").into(),
                    );
                }
                Ok(LocationChoice::New {
                    latitude,
                    longitude,
                    name: self.location_name.clone(),
                })
            }
            _ => Err(
                bad_request("Choose a saved location or enter coordinates for a new one").into(),
            ),
        }
    }
}

/// Validates and records a locally-reported ripeness observation for a taxon
/// at a location, then flashes a success message.
///
/// The observation is immediately associated with every region whose
/// geometry contains the location.
async fn record_observation(
    cx: &Cx,
    taxon_id: u64,
    params: CreateObservationParams,
) -> topcoat::Result<()> {
    let user = require_user(cx).await?;
    let mut db = db(cx);

    Taxon::get_by_id(&mut db, taxon_id)
        .await
        .ok_or_not_found()?;

    let location = match params.location_choice()? {
        LocationChoice::Saved(location_id) => {
            let location = Location::get_by_id(&mut db, location_id)
                .await
                .ok_or_not_found()?;
            // refresh the last-used timestamp so recent places are offered
            // first
            location.mark_used(&mut db).await?;
            location
        }
        LocationChoice::New {
            latitude,
            longitude,
            name,
        } => Location::find_or_create(&mut db, latitude, longitude, name, Some(user.id)).await?,
    };

    let notes = params
        .notes
        .map(|notes| notes.trim().to_string())
        .filter(|notes| !notes.is_empty());

    let observation = RipenessObservation::create()
        .taxon_id(taxon_id)
        .location_id(location.id)
        .observed_on(params.observed_on)
        .ripeness(params.ripeness)
        .notes(notes)
        .source(ObservationSource::Local)
        .observer_id(Some(user.id))
        .resolved_at(jiff::Timestamp::now())
        .exec(&mut db)
        .await?;

    // associate the observation with every region containing its location so
    // it shows up right away; a background task re-resolves when regions
    // change
    observation.resolve_regions(&mut db, &location).await?;

    flash::push_message(
        cx,
        FlashMessage::Success("Ripeness observation recorded".to_string()),
    )?;

    Ok(())
}

#[route(POST "/regions/{region_id}/taxa/{taxon_id}/observations")]
pub async fn create(
    cx: &Cx,
    Form(params): Form<CreateObservationParams>,
) -> topcoat::Result<SeeOther> {
    let region_id = *region_id(cx)?;
    let taxon_id = *taxon_id(cx)?;

    // the form lives on the taxon's page for this region; the region must
    // actually list the taxon
    RegionalTaxonStatus::filter_by_taxon_id_and_region_id(taxon_id, region_id)
        .first()
        .exec(&mut db(cx))
        .await?
        .ok_or_not_found()?;

    record_observation(cx, taxon_id, params).await?;

    Ok(see_other(
        href!(regions::taxon_status, region_id: region_id, taxon_id: taxon_id).resolve(cx),
    ))
}

/// Handles observations submitted from the taxon details page dialog.
#[route(POST "/taxa/{taxon_id}/observations")]
pub async fn create_for_taxon(
    cx: &Cx,
    Form(params): Form<CreateObservationParams>,
) -> topcoat::Result<SeeOther> {
    let taxon_id = *taxon_id(cx)?;
    record_observation(cx, taxon_id, params).await?;

    Ok(see_other(
        href!(taxa::details, taxon_id: taxon_id).resolve(cx),
    ))
}

/// Lists the ripeness observations recorded for the taxon/region in the
/// current route, newest first, with the reporting observer loaded.
///
/// Memoized so the harvest timeline and the observation list can share a
/// single database query per request.
#[memoize(as_ref)]
pub async fn list_observations(cx: &Cx) -> topcoat::Result<Vec<RipenessObservation>> {
    let region_id = *region_id(cx)?;
    let taxon_id = *taxon_id(cx)?;
    Ok(RipenessObservation::list_for_taxon_in_region(&mut db(cx), taxon_id, region_id).await?)
}

/// Location entry for the observation forms: a dropdown of the user's saved
/// places plus coordinate entry with a map picker and a geolocation button.
///
/// Choosing a saved place reuses it; entering coordinates creates (or
/// reuses) a location automatically when the form is submitted. The dropdown
/// defaults to the most recently used place so repeat entries are a single
/// click.
#[component]
async fn location_fields(cx: &Cx) -> topcoat::Result<impl View> {
    let user = current_user(cx).await;
    let places = match user {
        Some(user) => Location::list_for_creator(&mut db(cx), user.id).await?,
        None => Vec::new(),
    };
    let default_location = places.first().map(|place| place.id);

    Ok(view! {
        field(
            field_label(
                attrs: attributes! { for="obs-location-select" },
                "Location"
            )
            select(
                attrs: attributes! { id="obs-location-select" name="location_id" },
                <option
                    value=""
                    selected=(default_location.is_none())
                >
                    "New location…"
                </option>
                for place in places.iter() {
                    <option
                        value=(place.id.to_string())
                        selected=(default_location == Some(place.id))
                        // coordinates for the location picker to show on
                        // the map when this place is selected
                        data-lat=(place.latitude.to_string())
                        data-lon=(place.longitude.to_string())
                    >
                        (place.label())
                    </option>
                }
            )
        )
        <div class="grid grid-cols-2 gap-4">
            field(
                field_label(
                    attrs: attributes! { for="obs-latitude-input" },
                    "Latitude"
                )
                input(
                    attrs: attributes! {
                        id="obs-latitude-input"
                        type="text"
                        inputmode="decimal"
                        name="latitude"
                        placeholder="e.g. 44.9778"
                    }
                )
            )
            field(
                field_label(
                    attrs: attributes! { for="obs-longitude-input" },
                    "Longitude"
                )
                input(
                    attrs: attributes! {
                        id="obs-longitude-input"
                        type="text"
                        inputmode="decimal"
                        name="longitude"
                        placeholder="e.g. -93.2650"
                    }
                )
            )
        </div>
        field(
            field_label(
                attrs: attributes! { for="obs-location-name-input" },
                "Location name"
            )
            input(
                attrs: attributes! {
                    id="obs-location-name-input"
                    type="text"
                    name="location_name"
                    placeholder="Optional label, e.g. \"Backyard prairie\""
                }
            )
        )
        location_picker_map()
        <div>
            button(
                variant: ButtonVariant::Secondary,
                attrs: attributes! { id="obs-geolocate-btn" type="button" },
                "Use my current location"
            )
        </div>
    })
}

/// The observation date, ripeness, and notes fields shared by the
/// region-page form and the taxon-page dialog.
#[component]
async fn observation_form_fields(cx: &Cx) -> topcoat::Result<impl View> {
    let today = jiff::ZonedDateTime::now().date();

    Ok(view! {
        field(
            field_label(
                attrs: attributes! { for="observed-on-input" },
                "Observation date"
            )
            input(
                attrs: attributes! {
                    id="observed-on-input"
                    type="date"
                    name="observed_on"
                    value=(today.to_string())
                    required=""
                }
            )
        )
        field(
            field_label(
                attrs: attributes! { for="ripeness-select" },
                "Ripeness"
            )
            select(
                attrs: attributes! { id="ripeness-select" name="ripeness" },
                for ripeness in Ripeness::iter() {
                    <option
                        value=(ripeness.as_str())
                        selected=(ripeness == Ripeness::Ripe)
                    >
                        (ripeness.to_string())
                    </option>
                }
            )
        )
        field(
            field_label(
                attrs: attributes! { for="observation-notes-textarea" },
                "Notes"
            )
            textarea(
                attrs: attributes! {
                    id="observation-notes-textarea"
                    name="notes"
                    placeholder="Optional notes about the observation"
                }
            )
        )
    })
}

/// Action menu for recording a ripeness observation from the taxon details
/// page.
#[component]
pub async fn observation_actions(cx: &Cx, open_signal: Signal<bool>) -> topcoat::Result<impl View> {
    let actions = [Action {
        name: "Add Ripeness Observation".to_string(),
        permission: Some(PermissionCode::ObservationCreate),
        item_type: ActionItemType::Button,
        attrs: attributes! { @click=$(|_e: Event| open_signal.set(true)) },
    }];

    Ok(view! { action_menu(actions: &actions) })
}

/// Dialog for recording a ripeness observation from the taxon details page.
#[component]
pub async fn add_observation_dialog(cx: &Cx, open_sig: Signal<bool>) -> topcoat::Result<impl View> {
    let taxon_id = *taxon_id(cx)?;
    let form_id = element_id(cx);

    Ok(view! {
        dialog(
            attrs: attributes! {
                @keydown=$(|e: Event| {
                    if e.key == "Escape" {
                        open_sig.set(false)
                    }
                })
            },
            open: $(open_sig.get()),
            dialog_content(
                dialog_header(
                    dialog_title("Record a ripeness observation for this taxon")
                )
                <form
                    id=(&form_id)
                    method="POST"
                    action=(href!(create_for_taxon, taxon_id: taxon_id))
                >
                    field_set(
                        observation_form_fields()
                        location_fields()
                    )
                </form>
                dialog_footer(
                    button(
                        variant: ButtonVariant::Secondary,
                        attrs: attributes! {
                            @click=$(|e: Event| {
                                e.prevent_default();
                                open_sig.set(false)
                            })
                            type="button"
                        },
                        "Cancel"
                    )
                    button(
                        attrs: attributes! { form=(&form_id) type="submit" },
                        "Record observation"
                    )
                )
            )
        )
    })
}

#[component]
pub async fn observation_section(cx: &Cx) -> topcoat::Result<impl View> {
    let region_id = *region_id(cx)?;
    let taxon_id = *taxon_id(cx)?;
    let observations = list_observations(cx).await?;
    let user = current_user(cx).await;
    let current_page =
        href!(regions::taxon_status, region_id: region_id, taxon_id: taxon_id).resolve(cx);
    let create_href = href!(create, region_id: region_id, taxon_id: taxon_id);

    Ok(view! {
        <section class="flex flex-col gap-4">
            <h2>"Ripeness observations"</h2>
            if observations.is_empty() {
                missing_content(message: Some("No ripeness observations recorded yet"))
            } else {
                <ul class="flex flex-col gap-2">
                    for observation in observations.iter() {
                        <li class="rounded-lg border border-border px-4 py-3">
                            <div class="flex flex-wrap items-center gap-3">
                                <span class="font-medium">
                                    (observation.observed_on.to_string())
                                </span>
                                badge(
                                    variant: BadgeVariant::Secondary,
                                    (observation.ripeness.to_string())
                                )
                                badge(
                                    variant: BadgeVariant::Outline,
                                    (observation.source.to_string())
                                )
                                <span class="text-muted-foreground text-sm">
                                    <span class="font-medium">"Location: "</span>
                                    (observation.location.get().label())
                                </span>
                                if let Some(observer) = observation.observer.get().as_ref() {
                                    <span class="text-muted-foreground text-sm">
                                        "Reported by "
                                        (&observer.username)
                                    </span>
                                }
                            </div>
                            if let Some(notes) = observation.notes.as_ref() {
                                <p class="mt-2 text-sm whitespace-pre-wrap">(notes)</p>
                            }
                        </li>
                    }
                </ul>
            }
            if let Some(user) = user
                && user.has_permission(PermissionCode::ObservationCreate) {
                card(
                    card_header(
                        card_title("Add an observation")
                        card_description(
                            "Record when this taxon's seeds were observed at each ripeness stage."
                        )
                    )
                    card_content(
                        <form
                            method="POST"
                            action=(create_href)
                            class="flex flex-col gap-4"
                        >
                            field_set(
                                observation_form_fields()
                                location_fields()
                            )
                            <div>
                                button(
                                    attrs: attributes! { type="submit" },
                                    "Record observation"
                                )
                            </div>
                        </form>
                    )
                )
            }
        </section>
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::Date;
    use libpropagation::{
        auth::{User, hash_password},
        region::{Region, RegionCategory, RegionalHarvestWindow, RegionalTaxonStatus},
        taxonomy::{Rank, Taxon, TaxonHierarchy},
    };
    use topcoat::{
        context::BaseUrl,
        cookie::{CookieLayer, Key},
        router::{
            Body, Method, Router, RouterBuilderDiscoverExt, StatusCode, header,
            request::Request as HttpRequest, response::Response as HttpResponse,
        },
        runtime::RuntimeLayer,
    };

    use super::*;

    const PASSWORD: &str = "correct horse battery staple";

    /// The coordinates used by observation tests; the seeded region's
    /// geometry contains this point.
    const TEST_LAT: f64 = 44.9778;
    const TEST_LON: f64 = -93.265;

    struct TestApp {
        router: Router,
        db: toasty::Db,
    }

    impl TestApp {
        async fn start() -> Self {
            let db = libpropagation::connect("sqlite::memory:", true)
                .await
                .expect("test database should connect");
            let router = Router::builder()
                .discover()
                .with(db.clone())
                .with(Key::generate())
                .with(BaseUrl::new("http://localhost"))
                .layer(RuntimeLayer::new())
                .layer(CookieLayer::new())
                .build();
            Self { router, db }
        }

        async fn create_user(&self, username: &str) -> User {
            User::create()
                .username(username.to_string())
                .pwhash(hash_password(PASSWORD).expect("password should hash"))
                .exec(&mut self.db.clone())
                .await
                .expect("user should be created")
        }

        async fn seed_taxon_and_region(&self) -> (u64, u64) {
            let mut db = self.db.clone();
            let taxon = Taxon::create()
                .itis_id(1)
                .name1("Iris")
                .complete_name("Iris versicolor")
                .sequence(1)
                .rank(Rank::Species)
                .hybrid(false)
                .exec(&mut db)
                .await
                .expect("taxon should be created");
            // the import tool normally maintains these rows; seed the
            // self-referencing entry so hierarchy queries work
            TaxonHierarchy::create()
                .ancestor_id(taxon.id)
                .descendant_id(taxon.id)
                .depth(0)
                .exec(&mut db)
                .await
                .expect("taxon hierarchy should be created");
            // a square polygon containing TEST_LAT/TEST_LON
            let geometry: geojson::Geometry = serde_json::from_str(
                r#"{"type":"Polygon","coordinates":[[[-94,44],[-92,44],[-92,46],[-94,46],[-94,44]]]}"#,
            )
            .expect("geometry should parse");
            let region = Region::create()
                .name("Test Region".to_string())
                .category(RegionCategory::Other)
                .geometry(toasty::Json(geometry))
                .exec(&mut db)
                .await
                .expect("region should be created");
            RegionalTaxonStatus::create()
                .taxon_id(taxon.id)
                .region_id(region.id)
                .harvest_window(RegionalHarvestWindow::default())
                .exec(&mut db)
                .await
                .expect("regional taxon status should be created");
            (taxon.id, region.id)
        }

        async fn post_form(
            &self,
            uri: &str,
            cookie: Option<&str>,
            form: &[(&str, &str)],
        ) -> HttpResponse {
            let body = serde_urlencoded::to_string(form).expect("form should encode");
            let mut request = HttpRequest::builder()
                .method(Method::POST)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
            if let Some(cookie) = cookie {
                request = request.header(header::COOKIE, cookie);
            }
            self.router
                .handle(
                    request
                        .body(Body::from(body))
                        .expect("request should build"),
                )
                .await
        }

        async fn login(&self, username: &str) -> String {
            let response = self
                .post_form(
                    "/auth/login",
                    None,
                    &[("username", username), ("password", PASSWORD)],
                )
                .await;
            assert_eq!(
                response.status(),
                StatusCode::SEE_OTHER,
                "login as {username} should succeed"
            );
            response
                .headers()
                .get_all(header::SET_COOKIE)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .find_map(|value| {
                    let pair = value.split(';').next()?.trim();
                    let (name, token) = pair.split_once('=')?;
                    (name.ends_with("session") && !token.is_empty()).then(|| pair.to_string())
                })
                .expect("login should issue a session cookie")
        }
    }

    #[tokio::test]
    async fn recording_an_observation_requires_login() {
        let app = TestApp::start().await;
        let (taxon_id, region_id) = app.seed_taxon_and_region().await;

        let response = app
            .post_form(
                &format!("/regions/{region_id}/taxa/{taxon_id}/observations"),
                None,
                &[
                    ("latitude", "44.9778"),
                    ("longitude", "-93.265"),
                    ("observed_on", "2026-06-15"),
                    ("ripeness", "ripe"),
                    ("notes", "seeds falling"),
                ],
            )
            .await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let rows = RipenessObservation::all()
            .exec(&mut app.db.clone())
            .await
            .expect("observations should load");
        assert!(rows.is_empty(), "anonymous POST must not create a row");
    }

    #[tokio::test]
    async fn recording_an_observation_from_the_taxon_page() {
        let app = TestApp::start().await;
        let user = app.create_user("alice").await;
        let cookie = app.login("alice").await;
        let (taxon_id, region_id) = app.seed_taxon_and_region().await;

        let response = app
            .post_form(
                &format!("/taxa/{taxon_id}/observations"),
                Some(&cookie),
                &[
                    ("location_id", ""),
                    ("latitude", "44.9778"),
                    ("longitude", "-93.265"),
                    ("location_name", "Backyard prairie"),
                    ("observed_on", "2026-06-15"),
                    ("ripeness", "past"),
                    ("notes", "seeds mostly dispersed"),
                ],
            )
            .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let location = response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert!(
            location.contains(&format!("/taxa/{taxon_id}")),
            "should redirect back to the taxon details page, got {location}"
        );

        // the region's geometry contains the point, so the observation is
        // automatically associated with the region
        let observations =
            RipenessObservation::list_for_taxon_in_region(&mut app.db.clone(), taxon_id, region_id)
                .await
                .expect("observations should load");
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0].observed_on, Date::new(2026, 6, 15).unwrap());
        assert_eq!(observations[0].ripeness, Ripeness::Past);
        assert_eq!(observations[0].source, ObservationSource::Local);
        assert_eq!(observations[0].observer_id, Some(user.id));

        let location = observations[0].location.get();
        assert_eq!(location.latitude, TEST_LAT);
        assert_eq!(location.longitude, TEST_LON);
        assert_eq!(location.name.as_deref(), Some("Backyard prairie"));
        assert_eq!(location.creator_id, Some(user.id));
    }

    #[tokio::test]
    async fn recording_an_observation_outside_the_region_is_not_listed_for_the_region() {
        let app = TestApp::start().await;
        app.create_user("alice").await;
        let cookie = app.login("alice").await;
        let (taxon_id, region_id) = app.seed_taxon_and_region().await;

        let response = app
            .post_form(
                &format!("/taxa/{taxon_id}/observations"),
                Some(&cookie),
                &[
                    ("latitude", "35.0"),
                    ("longitude", "-90.0"),
                    ("observed_on", "2026-06-15"),
                    ("ripeness", "ripe"),
                    ("notes", ""),
                ],
            )
            .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);

        // the observation exists for the taxon, but the point lies outside
        // the region's geometry
        let in_region =
            RipenessObservation::list_for_taxon_in_region(&mut app.db.clone(), taxon_id, region_id)
                .await
                .expect("observations should load");
        assert!(
            in_region.is_empty(),
            "an observation outside the region must not be listed for it"
        );

        let all = RipenessObservation::list_for_taxon_hierarchy(&mut app.db.clone(), taxon_id)
            .await
            .expect("observations should load");
        assert_eq!(all.len(), 1);
    }

    #[tokio::test]
    async fn recording_an_observation_for_unknown_taxon_is_not_found() {
        let app = TestApp::start().await;
        app.create_user("alice").await;
        let cookie = app.login("alice").await;
        app.seed_taxon_and_region().await;

        let response = app
            .post_form(
                "/taxa/999/observations",
                Some(&cookie),
                &[
                    ("latitude", "44.9778"),
                    ("longitude", "-93.265"),
                    ("observed_on", "2026-06-15"),
                    ("ripeness", "ripe"),
                    ("notes", ""),
                ],
            )
            .await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let rows = RipenessObservation::all()
            .exec(&mut app.db.clone())
            .await
            .expect("observations should load");
        assert!(rows.is_empty(), "an unknown taxon must not create a row");
    }

    #[tokio::test]
    async fn recording_and_listing_local_observations() {
        let app = TestApp::start().await;
        let user = app.create_user("alice").await;
        let cookie = app.login("alice").await;
        let (taxon_id, region_id) = app.seed_taxon_and_region().await;
        let uri = format!("/regions/{region_id}/taxa/{taxon_id}/observations");

        let response = app
            .post_form(
                &uri,
                Some(&cookie),
                &[
                    ("latitude", "44.9778"),
                    ("longitude", "-93.265"),
                    ("observed_on", "2026-06-15"),
                    ("ripeness", "ripe"),
                    ("notes", "  seeds falling  "),
                ],
            )
            .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);

        let response = app
            .post_form(
                &uri,
                Some(&cookie),
                &[
                    ("latitude", "44.98"),
                    ("longitude", "-93.25"),
                    ("observed_on", "2026-06-01"),
                    ("ripeness", "immature"),
                    ("notes", "   "),
                ],
            )
            .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);

        let observations =
            RipenessObservation::list_for_taxon_in_region(&mut app.db.clone(), taxon_id, region_id)
                .await
                .expect("observations should load");
        assert_eq!(observations.len(), 2);

        let newest = &observations[0];
        assert_eq!(newest.taxon_id, taxon_id);
        assert_eq!(newest.observed_on, Date::new(2026, 6, 15).unwrap());
        assert_eq!(newest.ripeness, Ripeness::Ripe);
        assert_eq!(newest.notes.as_deref(), Some("seeds falling"));
        assert_eq!(newest.source, ObservationSource::Local);
        assert_eq!(newest.observer_id, Some(user.id));
        assert_eq!(
            newest
                .observer
                .get()
                .as_ref()
                .map(|observer| observer.username.as_str()),
            Some("alice")
        );

        let oldest = &observations[1];
        assert_eq!(oldest.observed_on, Date::new(2026, 6, 1).unwrap());
        assert_eq!(oldest.ripeness, Ripeness::Immature);
        assert_eq!(oldest.notes, None, "blank notes should be stored as None");

        // two different points: two distinct locations
        assert_ne!(newest.location_id, oldest.location_id);
    }

    #[tokio::test]
    async fn repeated_coordinates_reuse_the_same_location() {
        let app = TestApp::start().await;
        app.create_user("alice").await;
        let cookie = app.login("alice").await;
        let (taxon_id, _) = app.seed_taxon_and_region().await;
        let uri = format!("/taxa/{taxon_id}/observations");

        for ripeness in ["ripe", "past"] {
            let response = app
                .post_form(
                    &uri,
                    Some(&cookie),
                    &[
                        ("latitude", "44.9778"),
                        ("longitude", "-93.265"),
                        ("observed_on", "2026-06-15"),
                        ("ripeness", ripeness),
                        ("notes", ""),
                    ],
                )
                .await;
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
        }

        let observations = RipenessObservation::all()
            .exec(&mut app.db.clone())
            .await
            .expect("observations should load");
        assert_eq!(observations.len(), 2);
        let location_ids: Vec<u64> = observations.iter().map(|o| o.location_id).collect();
        assert_eq!(
            location_ids[0], location_ids[1],
            "observations at the same point should share a location"
        );
        let locations = Location::all()
            .exec(&mut app.db.clone())
            .await
            .expect("locations should load");
        assert_eq!(locations.len(), 1);
    }

    #[tokio::test]
    async fn recording_an_observation_for_unknown_taxon_region_is_not_found() {
        let app = TestApp::start().await;
        app.create_user("alice").await;
        let cookie = app.login("alice").await;

        let response = app
            .post_form(
                "/regions/999/taxa/999/observations",
                Some(&cookie),
                &[
                    ("latitude", "44.9778"),
                    ("longitude", "-93.265"),
                    ("observed_on", "2026-06-15"),
                    ("ripeness", "ripe"),
                    ("notes", "seeds falling"),
                ],
            )
            .await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let rows = RipenessObservation::all()
            .exec(&mut app.db.clone())
            .await
            .expect("observations should load");
        assert!(
            rows.is_empty(),
            "unknown taxon/region must not create a row"
        );
    }
}
