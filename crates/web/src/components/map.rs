use topcoat::{
    asset::{Asset, asset},
    context::Cx,
    view::{Attributes, View, class, component, view},
};
use uuid::Uuid;

const LEAFLET_INIT_SCRIPT: Asset = asset!("assets/leaflet-initialize.js");
const LOCATION_PICKER_SCRIPT: Asset = asset!("assets/location-picker.js");

#[component]
pub async fn leaflet_map(
    cx: &Cx,
    geometry: &geojson::Geometry,
    #[default] attrs: Attributes,
) -> topcoat::Result<impl View> {
    let id = Uuid::new_v4().to_string();
    Ok(view! {
        <div id=(&id) (attrs)></div>
        <script src=(LEAFLET_INIT_SCRIPT)></script>
        <script>
            (format!("var geojson = {};", geometry))
            (format!("var id = '{}';", id))
            "initializeLeaflet(id, geojson);"
        </script>
    })
}

/// A map for picking a location by clicking, paired with the observation
/// form's coordinate inputs.
///
/// Clicking the map (or using the browser's geolocation via the button with
/// id `obs-geolocate-btn`) places a marker and fills the form's `latitude`
/// and `longitude` inputs; choosing a saved place in the `obs-location-select`
/// dropdown clears them. The ids are fixed because the picker and the inputs
/// it drives are only ever rendered once per page.
#[component]
pub async fn location_picker_map(
    cx: &Cx,
    #[default] mut attrs: Attributes,
) -> topcoat::Result<impl View> {
    let id = Uuid::new_v4().to_string();
    Ok(view! {
        <div
            id=(&id)
            class=(class!("h-64 w-full rounded-md overflow-hidden", attrs.remove("class")))
            (attrs)
        ></div>
        <script src=(LOCATION_PICKER_SCRIPT)></script>
        <script>
            (format!(
                "initializeLocationPicker('{}', 'obs-latitude-input', \
                 'obs-longitude-input', 'obs-location-name-input', \
                 'obs-location-select', 'obs-geolocate-btn');",
                id
            ))
        </script>
    })
}
