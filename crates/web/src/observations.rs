use libpropagation::{
    auth::PermissionCode,
    observation::{ObservationSource, Ripeness, RipenessObservation},
    region::RegionalTaxonStatus,
};
use serde::Deserialize;
use strum::IntoEnumIterator;
use topcoat::{
    context::{Cx, memoize},
    router::{
        content::Form,
        error::{RouterErrorExt, SeeOther, see_other},
        href, path_param, route,
    },
    view::{View, attributes, component, view},
};

use crate::{
    auth,
    components::{
        badge::{BadgeVariant, badge},
        button::button,
        card::*,
        field::*,
        input::input,
        select::select,
        textarea::textarea,
    },
    context::{current_user, db, require_user},
    flash::{self, FlashMessage},
    regions,
    util::missing_content,
};

path_param!(region_id: u64 else bad_request);
path_param!(taxon_id: u64 else bad_request);

#[derive(Debug, Deserialize)]
pub struct CreateObservationParams {
    pub observed_on: jiff::civil::Date,
    pub ripeness: Ripeness,
    pub notes: Option<String>,
}

#[route(POST "/regions/{region_id}/taxa/{taxon_id}/observations")]
pub async fn create(
    cx: &Cx,
    Form(params): Form<CreateObservationParams>,
) -> topcoat::Result<SeeOther> {
    let user = require_user(cx).await?;
    let region_id = *region_id(cx)?;
    let taxon_id = *taxon_id(cx)?;
    let mut db = db(cx);

    RegionalTaxonStatus::filter_by_taxon_id_and_region_id(taxon_id, region_id)
        .first()
        .exec(&mut db)
        .await?
        .ok_or_not_found()?;

    let notes = params
        .notes
        .map(|notes| notes.trim().to_string())
        .filter(|notes| !notes.is_empty());

    RipenessObservation::create()
        .taxon_id(taxon_id)
        .region_id(region_id)
        .observed_on(params.observed_on)
        .ripeness(params.ripeness)
        .notes(notes)
        .source(ObservationSource::Local)
        .observer_id(Some(user.id))
        .exec(&mut db)
        .await?;

    flash::push_message(
        cx,
        FlashMessage::Success("Ripeness observation recorded".to_string()),
    )?;

    Ok(see_other(
        href!(regions::taxon_status, region_id: region_id, taxon_id: taxon_id).resolve(cx),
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

#[component]
pub async fn observation_section(cx: &Cx) -> topcoat::Result<impl View> {
    let region_id = *region_id(cx)?;
    let taxon_id = *taxon_id(cx)?;
    let observations = list_observations(cx).await?;
    let user = current_user(cx).await;
    let today = jiff::ZonedDateTime::now().date();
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
        taxonomy::{Rank, Taxon},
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
            let region = Region::create()
                .name("Test Region".to_string())
                .category(RegionCategory::Other)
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
        assert_eq!(newest.region_id, region_id);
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
