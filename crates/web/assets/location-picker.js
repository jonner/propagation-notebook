// Location picker for ripeness observation forms.
//
// initializeLocationPicker() wires up a leaflet map so that clicking the map
// (or using the browser's geolocation) fills the form's coordinate inputs and
// selects the "new location" option. Choosing a saved place clears the
// coordinate inputs so the form submits the saved location id instead.
//
// The inline script that invokes this runs as soon as the map container is
// parsed, which can be before the rest of the form (including the geolocate
// button) exists, so the setup is deferred until the DOM is ready.
function initializeLocationPicker(mapId, latInputId, lonInputId, nameInputId, selectId, geolocateBtnId) {
  const setup = () => setupLocationPicker(mapId, latInputId, lonInputId, nameInputId, selectId, geolocateBtnId);

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', setup);
  } else {
    setup();
  }
}

function setupLocationPicker(mapId, latInputId, lonInputId, nameInputId, selectId, geolocateBtnId) {
  const container = document.getElementById(mapId);
  const latInput = document.getElementById(latInputId);
  const lonInput = document.getElementById(lonInputId);
  const nameInput = nameInputId ? document.getElementById(nameInputId) : null;
  const select = document.getElementById(selectId);
  const geolocateBtn = geolocateBtnId ? document.getElementById(geolocateBtnId) : null;

  const map = L.map(mapId, {
    dragging: !L.Browser.mobile,
    tap: !L.Browser.mobile,
  }).setView([40, -95], 3);

  L.tileLayer('https://tile.openstreetmap.org/{z}/{x}/{y}.png', {
    maxZoom: 19,
    attribution: '© OpenStreetMap'
  }).addTo(map);

  // Leaflet's default marker icon is an image whose path is derived from the
  // stylesheet's location, which breaks when the CSS is self-hosted without
  // the icon images. Draw the pin as an inline SVG instead.
  const markerIcon = L.divIcon({
    className: 'location-picker-marker',
    html: '<svg width="30" height="30" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">'
        + '<path d="M12 2C8.13 2 5 5.13 5 8.5c0 5.25 7 13.5 7 13.5s7-8.25 7-13.5C19 5.13 15.87 2 12 2z" '
        + 'fill="#41852b" stroke="#ffffff" stroke-width="1.5"/>'
        + '<circle cx="12" cy="8.5" r="2.2" fill="#ffffff"/>'
        + '</svg>',
    iconSize: [30, 30],
    iconAnchor: [15, 28],
  });

  let marker = null;

  // Moves the marker and centers the map without touching the form.
  function showPoint(lat, lon, zoom) {
    if (marker) {
      marker.setLatLng([lat, lon]);
    } else {
      marker = L.marker([lat, lon], { icon: markerIcon }).addTo(map);
    }
    map.setView([lat, lon], zoom);
  }

  // Places a point picked on the map (or via geolocation): shows it and
  // fills the coordinate inputs, switching the dropdown to "new location".
  function setPoint(lat, lon, zoom) {
    showPoint(lat, lon, zoom !== undefined ? zoom : Math.max(map.getZoom(), 10));
    latInput.value = lat.toFixed(6);
    lonInput.value = lon.toFixed(6);
    if (select) {
      select.value = "";
      syncFields();
    }
  }

  // Shows the point of a saved place selected in the dropdown.
  function showSelectedPlace() {
    const option = select.selectedOptions[0];
    const lat = parseFloat(option.dataset.lat);
    const lon = parseFloat(option.dataset.lon);
    if (!isNaN(lat) && !isNaN(lon)) {
      showPoint(lat, lon, 13);
    }
  }

  // Reflects the dropdown selection in the new-location fields: coordinates
  // and name only apply when entering a new location, so they are required
  // and editable then, disabled otherwise.
  function syncFields() {
    if (!select) {
      return;
    }
    const isNew = select.value === "";
    latInput.required = isNew;
    lonInput.required = isNew;
    latInput.disabled = !isNew;
    lonInput.disabled = !isNew;
    if (nameInput) {
      nameInput.disabled = !isNew;
    }
  }

  map.on('click', (e) => setPoint(e.latlng.lat, e.latlng.lng));

  if (select) {
    select.addEventListener('change', () => {
      syncFields();
      if (select.value !== "") {
        // a saved place was chosen; the coordinates are cleared so the form
        // submits the saved location id, but the map still shows the place
        latInput.value = "";
        lonInput.value = "";
        showSelectedPlace();
      } else if (marker) {
        // entering a new location; clear the pin from the previously
        // selected place
        map.removeLayer(marker);
        marker = null;
      }
    });
    syncFields();
  }

  if (geolocateBtn) {
    geolocateBtn.addEventListener('click', () => {
      if (!navigator.geolocation) {
        alert('Geolocation is not supported by your browser.');
        return;
      }
      geolocateBtn.disabled = true;
      navigator.geolocation.getCurrentPosition(
        (pos) => {
          setPoint(pos.coords.latitude, pos.coords.longitude, 13);
          geolocateBtn.disabled = false;
        },
        (err) => {
          alert('Could not get your location: ' + err.message);
          geolocateBtn.disabled = false;
        },
        { enableHighAccuracy: true }
      );
    });
  }

  // if the inputs already have values, show that point; otherwise show the
  // place the dropdown defaults to
  if (latInput.value && lonInput.value) {
    setPoint(parseFloat(latInput.value), parseFloat(lonInput.value), 12);
  } else if (select && select.value !== "") {
    showSelectedPlace();
  }

  // Leaflet renders a zero-sized map when initialized inside a closed
  // <dialog>; re-measure whenever the dialog opens.
  const dialog = container.closest('dialog');
  if (dialog) {
    const observer = new MutationObserver(() => {
      if (dialog.open) {
        requestAnimationFrame(() => map.invalidateSize());
      }
    });
    observer.observe(dialog, { attributes: true, attributeFilter: ['open'] });
    if (dialog.open) {
      requestAnimationFrame(() => map.invalidateSize());
    }
  }

  return { map, setPoint };
}
