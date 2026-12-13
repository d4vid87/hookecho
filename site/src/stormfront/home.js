import { icon } from './icons.js'
import {
  esc,
  ext,
  facts,
  forecast,
  iconButton,
  nws,
  periods,
  products,
  radarBody,
  radarUrl,
  sky,
} from './markup.js'
import {
  areas,
  defaultPlace,
  fromSite,
  knownPlace,
  loadAlerts,
  loadForecast,
  nearestPlace,
} from './weather.js'
import { temperature } from '../scripts/weather-data.js'

const radar = document.querySelector('#radar')
const forecastPanel = document.querySelector('#forecast')
const alertsPanel = document.querySelector('#weather-alerts')
const dialog = document.querySelector('#modal')
const status = document.querySelector('#status')
const motion = matchMedia('(prefers-reduced-motion: reduce)')

function read(key) {
  try {
    return JSON.parse(localStorage.getItem('hookecho:weather-' + key))
  } catch {
    return null
  }
}
function write(key, value) {
  try {
    localStorage.setItem('hookecho:weather-' + key, JSON.stringify(value))
  } catch {
    /* The forecast is also usable without storage. */
  }
}

const remembered = read('place')
let place = knownPlace(remembered) ? remembered : defaultPlace
let unit = read('unit') === 'C' ? 'C' : 'F'
const stored = read('saved')
let saved = Array.isArray(stored) ? stored.filter(knownPlace).slice(0, 8) : []
let data = null
let loading = true
let weekly = false
let live = true
let product = 0
let expanded = false
let zoom = 1
let weatherRequest
let searchRequest
let results = []
let statusTimer
let dialogTrigger

function notify(text) {
  clearTimeout(statusTimer)
  status.textContent = text
  statusTimer = setTimeout(() => {
    status.textContent = ''
  }, 5000)
}

function showDialog(title, html, trigger, className = '') {
  if (!dialog.open) dialogTrigger = trigger
  dialog.className = className
  dialog.innerHTML = `<div class="modal-title"><h2 id="modal-title">${esc(title)}</h2>${iconButton('close', 'x', 'Close', 21)}</div>${html}`
  if (!dialog.open) dialog.showModal()
  dialog.scrollTop = 0
}

dialog.addEventListener('close', () => {
  searchRequest?.abort()
  dialogTrigger?.focus({ preventScroll: true })
})

function jump(panel) {
  panel.focus({ preventScroll: true })
  panel.scrollIntoView({ block: 'center', behavior: motion.matches ? 'instant' : 'smooth' })
}

function updateRadar() {
  radar.innerHTML = radarBody({ place, live, product, expanded })
  radar.classList.toggle('is-live', live)
  document.querySelector('.radar-launch').href = radarUrl(place)
}

function switchRadar(next, moveToRadar, focusControl) {
  if (live !== next) {
    live = next
    zoom = 1
    updateRadar()
    if (focusControl)
      radar.querySelector(`.mode [data-do="${next ? 'live' : 'replay'}"]`)?.focus({ preventScroll: true })
  }
  if (moveToRadar) jump(radar)
}

function expandRadar() {
  expanded = !expanded
  document.body.classList.toggle('expanded', expanded)
  const button = radar.querySelector('[data-do=expand]')
  button.outerHTML = iconButton(
    'expand',
    expanded ? 'minimize' : 'maximize',
    expanded ? 'Collapse radar' : 'Expand radar',
    17,
  )
  radar.querySelector('[data-do=expand]').focus({ preventScroll: true })
  if (!expanded) radar.scrollIntoView({ block: 'nearest' })
}

function updateForecast(action) {
  forecastPanel.innerHTML = forecast({ place, unit, data, loading, weekly })
  if (action) forecastPanel.querySelector(`[data-do="${action}"]`)?.focus({ preventScroll: true })
}

function renderAlerts(alerts) {
  alertsPanel.hidden = alerts !== null && !alerts.length
  if (alertsPanel.hidden) {
    alertsPanel.replaceChildren()
    return
  }
  if (alerts === null) {
    alertsPanel.innerHTML = `<p>Official alerts unavailable. ${ext(nws(place), 'Check weather.gov')}</p>`
    return
  }
  alertsPanel.innerHTML = `<h2>Official NWS alerts for ${esc(place.label)}</h2>${alerts
    .map(
      (alert) =>
        `<details><summary>${esc(alert.event)}</summary><p>${esc(alert.description || '')}</p>${alert.instruction ? `<p>${esc(alert.instruction)}</p>` : ''}</details>`,
    )
    .join('')}`
}

async function refresh({ changed = false } = {}) {
  weatherRequest?.abort()
  weatherRequest = new AbortController()
  const { signal } = weatherRequest
  const timed = AbortSignal.any([signal, AbortSignal.timeout(15000)])
  if (changed) {
    data = null
    alertsPanel.hidden = true
    alertsPanel.replaceChildren()
  }
  loading = true
  updateForecast()
  const forecastTask = loadForecast(place, timed)
    .then((next) => {
      if (!signal.aborted) data = next
    })
    .catch(() => {
      if (!signal.aborted && changed) data = null
    })
    .finally(() => {
      if (!signal.aborted) {
        const action = forecastPanel.contains(document.activeElement)
          ? document.activeElement.dataset.do
          : null
        loading = false
        updateForecast(action)
      }
    })
  const alertsTask = loadAlerts(place, timed)
    .then((alerts) => {
      if (!signal.aborted) renderAlerts(alerts)
    })
    .catch(() => {
      if (!signal.aborted) renderAlerts(null)
    })
  await Promise.all([forecastTask, alertsTask])
}

function sameLocation(first, second) {
  return first.lat === second.lat && first.lon === second.lon
}

function choosePlace(next) {
  if (!knownPlace(next)) return
  place = next
  write('place', place)
  dialog.close()
  if (live) updateRadar()
  else document.querySelector('.radar-launch').href = radarUrl(place)
  refresh({ changed: true })
  jump(forecastPanel)
}

function placeResults(entries) {
  results = entries
  dialog.querySelector('#results').innerHTML = entries
    .map(
      (entry, index) =>
        `<button data-do="choose-place" data-n="${index}">${icon('map-pin', 16)} ${esc(entry.address || entry.label)}<span>${esc(entry.site)}</span></button>`,
    )
    .join('')
}
function localMatches(query) {
  if (!query) return saved
  const match = query.toLowerCase()
  const exact = areas.find((site) => site.id.toLowerCase() === match)
  if (exact) return [fromSite(exact)]
  return areas
    .filter((site) => `${site.city}, ${site.state} ${site.id}`.toLowerCase().includes(match))
    .slice(0, 8)
    .map(fromSite)
}

function searchPlaces(trigger) {
  const isSaved = saved.some((item) => sameLocation(item, place))
  showDialog(
    'Choose a location',
    `<form class="place-form">
    <label class="query">${icon('search', 20)}<input id="query" type="search" autocomplete="off" maxlength="120" placeholder="City, ZIP, address or radar ID" aria-label="City, ZIP, address or radar ID" required autofocus /></label>
    <button class="btn primary" type="submit">Search</button>
    </form>
    <div class="place-tools"><button class="nearby" data-do="nearby">${icon('locate-fixed', 17)} Locate me</button>
    <button class="nearby" data-do="save-place">${icon('star', 17)} ${isSaved ? 'Remove saved location' : 'Save this location'}</button></div>
    <div id="results"></div><p class="hint" role="status" id="search-message">${saved.length ? 'Saved locations' : 'Searches for an address or ZIP use OpenStreetMap.'}</p>`,
    trigger,
  )
  placeResults(saved)
  const form = dialog.querySelector('form')
  const input = form.querySelector('input')
  const feedback = dialog.querySelector('#search-message')
  input.addEventListener('input', () => {
    searchRequest?.abort()
    const query = input.value.trim()
    placeResults(localMatches(query))
    feedback.textContent = query
      ? 'Search uses OpenStreetMap for additional results.'
      : saved.length
        ? 'Saved locations'
        : ''
  })
  form.addEventListener('submit', async (event) => {
    event.preventDefault()
    const query = input.value.trim()
    if (!query) return
    const exact = areas.find((site) => site.id === query.toUpperCase())
    if (exact) {
      choosePlace(fromSite(exact))
      return
    }
    searchRequest?.abort()
    searchRequest = new AbortController()
    const { signal } = searchRequest
    feedback.textContent = 'Finding matching locations…'
    try {
      const response = await fetch('/api/place?q=' + encodeURIComponent(query), { signal })
      if (!response.ok)
        throw new Error(
          response.status === 404
            ? 'No matching U.S. locations found.'
            : 'Location search is temporarily unavailable.',
        )
      const matches = await response.json()
      if (!Array.isArray(matches)) throw new Error('Location search is temporarily unavailable.')
      const mapped = matches
        .filter((match) => Number.isFinite(match.lat) && Number.isFinite(match.lon))
        .map(nearestPlace)
        .filter(knownPlace)
      if (signal.aborted) return
      if (mapped.length) placeResults(mapped)
      feedback.textContent = mapped.length
        ? 'Choose a matching location.'
        : 'No matching U.S. locations found.'
    } catch (error) {
      if (!signal.aborted) feedback.textContent = error.message
    }
  })
}

function locate(button) {
  const feedback = dialog.querySelector('#search-message')
  const fail = () => {
    feedback.textContent = 'Location unavailable. Search for a city or ZIP above.'
    button.disabled = false
  }
  if (!navigator.geolocation) {
    fail()
    return
  }
  button.disabled = true
  feedback.textContent = 'Waiting for location permission…'
  navigator.geolocation.getCurrentPosition(
    ({ coords }) => {
      if (!dialog.open || !button.isConnected) return
      choosePlace(
        nearestPlace({
          lat: Math.round(coords.latitude * 100) / 100,
          lon: Math.round(coords.longitude * 100) / 100,
        }),
      )
    },
    fail,
    { timeout: 8000, maximumAge: 60000 },
  )
}

function savePlace(button) {
  const alreadySaved = saved.some((entry) => sameLocation(entry, place))
  if (!alreadySaved && saved.length >= 8) {
    dialog.querySelector('#search-message').textContent =
      'Eight locations are saved. Remove one to save another.'
    return
  }
  saved = alreadySaved ? saved.filter((entry) => !sameLocation(entry, place)) : [...saved, place]
  write('saved', saved)
  button.textContent = alreadySaved ? 'Save this location' : 'Remove saved location'
  placeResults(saved)
  dialog.querySelector('#search-message').textContent = alreadySaved
    ? 'Location removed.'
    : 'Location saved in this browser.'
}

function periodDetail(period, trigger) {
  if (!period) return
  const label = new Date(period.time).toLocaleString('en-US', {
    timeZone: data.tz,
    weekday: 'long',
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
  })
  showDialog(
    label,
    `<p>${esc(place.label)}</p><div class="detail-now">${sky(period.kind, period.condition)} ${temperature(period.temp, 'F', unit)}${unit}</div><h3>${esc(period.condition)}</h3>${facts(period, unit)}<p>${esc(period.detail)}</p>${ext(nws(place), 'Forecast on weather.gov', 'textlink')}`,
    trigger,
  )
}

function fullForecast(trigger) {
  if (!data) return
  const outlook = (day, title) =>
    `<h3>${title}</h3>${(day ? data.days : data.hours).length ? periods(data, day, unit, true) : '<p>Unavailable.</p>'}`
  showDialog(
    place.label,
    `<p>National Weather Service · °${unit}</p>${outlook(false, 'Next 24 hours')}${outlook(true, '7-day forecast')}${ext(nws(place), 'Forecast on weather.gov', 'textlink')}`,
    trigger,
    'details',
  )
}

function playReplay(button) {
  const video = radar.querySelector('video')
  if (!video.paused) {
    video.pause()
    return
  }
  video.ontimeupdate = () => {
    if (video.duration && video.isConnected)
      radar.querySelector('.scrub input').value = (video.currentTime / video.duration) * 1000
  }
  video.onplay = video.onpause = () => {
    if (!button.isConnected) return
    const label = video.paused ? 'Play radar replay' : 'Pause radar replay'
    button.innerHTML = icon(video.paused ? 'play' : 'pause', 16)
    button.ariaLabel = label
    button.title = label
  }
  video.play().catch(() => {
    if (video.isConnected) notify('Replay could not start. Try again or open the archive.')
  })
}

function zoomReplay(delta) {
  zoom = Math.max(1, Math.min(2.8, zoom + delta))
  radar.querySelector('video').style.transform = `scale(${zoom})`
}

function layers(trigger) {
  showDialog(
    'Replay layers',
    `<p>Moore, Oklahoma · May 20, 2013</p><div id="results">${products
      .map(
        ([, title], index) =>
          `<button data-do="product" data-n="${index}" aria-pressed="${index === product}">${icon('layers', 17)}${title}</button>`,
      )
      .join('')}</div>`,
    trigger,
  )
}

const actions = {
  live: (button) => switchRadar(true, !radar.contains(button), radar.contains(button)),
  replay: () => switchRadar(false, false, true),
  expand: expandRadar,
  search: searchPlaces,
  nearby: locate,
  'save-place': savePlace,
  'choose-place': (_, number) => choosePlace(results[number]),
  refresh: () => refresh(),
  unit: () => {
    unit = unit === 'F' ? 'C' : 'F'
    write('unit', unit)
    updateForecast('unit')
  },
  hourly: () => {
    weekly = false
    updateForecast('hourly')
  },
  week: () => {
    weekly = true
    updateForecast('week')
  },
  ahead: () => {
    const row = forecastPanel.querySelector('.periods')
    row?.scrollBy({ left: row.clientWidth })
  },
  back: () => {
    const row = forecastPanel.querySelector('.periods')
    row?.scrollBy({ left: -row.clientWidth })
  },
  period: (button, number) =>
    periodDetail((button.dataset.day === 'true' ? data?.days : data?.hours)?.[number], button),
  detail: fullForecast,
  layer: layers,
  product: (_, number) => {
    if (!products[number]) return
    product = number
    zoom = 1
    dialog.close()
    updateRadar()
    radar.querySelector('[data-do=layer]').focus({ preventScroll: true })
  },
  play: playReplay,
  'zoom-in': () => zoomReplay(0.3),
  'zoom-out': () => zoomReplay(-0.3),
  close: () => dialog.close(),
  scan: (button) =>
    showDialog(
      'About this radar scan',
      `<p>Both views come from the same 0.5° scan over Moore, Oklahoma, on May 20, 2013 at 3:25 PM CDT. These images use custom colors for reflectivity and raw radial velocity.</p><p>The velocity view shows motion along the radar beam. Strong winds can wrap to the opposite color.</p>${ext('https://www.ncei.noaa.gov/products/radar/next-generation-weather-radar', 'NOAA NEXRAD archive ' + icon('arrow-up-right', 15), 'textlink')}`,
      button,
    ),
}

document.addEventListener('click', (event) => {
  const trigger = event.target.closest('[data-do]')
  if (!trigger || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
  const action = actions[trigger.dataset.do]
  if (!action) return
  event.preventDefault()
  action(trigger, Number(trigger.dataset.n))
})

document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && expanded && !dialog.open) expandRadar()
})

radar.addEventListener('input', (event) => {
  if (!event.target.matches('.scrub input')) return
  const video = radar.querySelector('video')
  const fraction = Number(event.target.value) / 1000
  video.pause()
  const seek = () => {
    if (Number.isFinite(video.duration)) video.currentTime = fraction * Math.max(0, video.duration - 0.05)
  }
  if (video.readyState) seek()
  else {
    const needsLoad = !video.onloadedmetadata
    video.onloadedmetadata = () => {
      seek()
      video.onloadedmetadata = null
    }
    if (needsLoad) video.load()
  }
})

const comparison = document.querySelector('.end-swipe input')
comparison.addEventListener('input', () => {
  const split = Number(comparison.value)
  const panel = comparison.parentElement
  panel.style.setProperty('--split', split + '%')
  comparison.setAttribute('aria-valuetext', `${split}% reflectivity, ${100 - split}% velocity`)
  const [left, right] = panel.querySelectorAll('b')
  left.style.visibility = (panel.clientWidth * split) / 100 < left.offsetWidth + 28 ? 'hidden' : ''
  right.style.visibility = (panel.clientWidth * (100 - split)) / 100 < right.offsetWidth + 28 ? 'hidden' : ''
})

if (place !== defaultPlace) updateRadar()
refresh()
setInterval(
  () => {
    if (!document.hidden && !loading) refresh()
  },
  5 * 60 * 1000,
)
