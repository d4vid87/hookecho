import { icon as i } from './icons.js'
import { temperature, percent } from '../scripts/weather-data.js'

export const esc = (s) =>
  String(s).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;')

export const iconButton = (action, name, label, size = 18) =>
  `<button class="square" data-do="${action}" aria-label="${label}" title="${label}">${i(name, size)}</button>`
export const ext = (url, body, cls = '') =>
  `<a class="${cls}" target="_blank" rel="noopener noreferrer" href="${url}">${body}</a>`
const mark = `<img class="mark" src="/stormfront/mark.svg" width="37" height="37" alt="" />`
export const brand = `<a class="brand" href="#top">${mark}HookEcho</a>`

export const github = 'https://github.com/d4vid87/hookecho'

export const stormLaunch = `<a href="https://app.hookecho.io/" class="btn radar-launch" data-do="live" aria-controls="radar">
  <span class="launch-scope" aria-hidden="true">
    <svg viewBox="0 0 48 48" fill="none">
      <g stroke="#60fada" stroke-width="1">
        <circle cx="24" cy="24" r="19" opacity=".75"/>
        <circle cx="24" cy="24" r="12" opacity=".55"/>
        <circle cx="24" cy="24" r="6" opacity=".45"/>
        <path d="M24 3v42M3 24h42" opacity=".35"/>
      </g>
      <g fill="#71ffdb">
        <circle cx="24" cy="24" r="2.4"/>
        <circle cx="15" cy="32" r="2.5"/>
        <circle cx="33" cy="18" r="2.2"/>
        <circle cx="17" cy="12" r="1.6"/>
      </g>
    </svg>
  </span>
  Open live radar ${i('arrow-right', 25)}
</a>`

export function community() {
  return `<section class="wrap community featured">
    ${i('github', 51)}
    <div><h2>Help build HookEcho.</h2><p>Star the project, suggest a feature, or contribute code.</p></div>
    ${contributionFlow()}
    ${ext(github + '#start-here', 'Get started on GitHub ' + i('arrow-up-right'), 'primary btn')}
  </section>`
}

// The three commit paths converge at the featured GitHub link.
function contributionFlow() {
  const routes = ['M0 94H95C150 94 110 60 170 60H448', 'M0 60H448', 'M0 26H214C268 26 235 60 295 60H448']
  return `<span class="git-flow" aria-hidden="true">
    <svg viewBox="0 0 440 120" preserveAspectRatio="none" fill="none" stroke-linecap="round">
      <g stroke="#05615e" stroke-width="1.7" opacity=".32">
        ${routes.map((d) => `<path d="${d}"/>`).join('')}
        <path d="M21 -4C21 36 88 0 88 60M166 26C209 26 187 -5 233 -5M190 60C247 60 213 94 272 94H335C388 94 357 127 415 127"/>
        <g stroke-width="2.8" fill="#6aedce">
          ${[
            [66, 94],
            [88, 60],
            [134, 26],
            [190, 60],
            [295, 60],
            [329, 94],
            [387, 60],
          ]
            .map(([x, y]) => `<circle cx="${x}" cy="${y}" r="5"/>`)
            .join('')}
        </g>
      </g>
      ${routes
        .map(
          (d, n) => `<g class="git-current" style="--delay:${n * 0.19}s">
        <path d="${d}" pathLength="100" stroke="#008581" stroke-width="3.5" stroke-dasharray="14 110"/>
        <path d="${d}" pathLength="100" stroke="#fff" stroke-width="7" stroke-dasharray=".1 124"/>
      </g>`,
        )
        .join('')}
    </svg>
  </span>`
}

export const products = [
  [
    'reflectivity',
    'Reflectivity',
    'Where is it raining?',
    'Brighter greens, yellows and reds mark progressively stronger echoes. Find the band just west of Moore and play the loop to follow its path.',
  ],
  [
    'velocity',
    'Velocity',
    'Which way is it moving?',
    'Green shows motion toward the radar and red shows motion away. Compare nearby colors to see how the wind changes across the storm.',
  ],
  [
    'correlation',
    'Correlation coefficient',
    'What’s in the air?',
    'Compare how similar the objects in a radar sample are. A mix of shapes and sizes can lower the correlation coefficient.',
  ],
  [
    'differential',
    'Differential reflectivity',
    'What shape are the drops?',
    'Compare the horizontal and vertical radar returns. Large raindrops tend to flatten as they fall, giving a stronger horizontal return.',
  ],
]

export function radarUrl(place, embed = false) {
  return `https://app.hookecho.io/${embed ? '?embed' : ''}#goto=${place.site},${place.lon},${place.lat},8`
}
export function radarBody({ place, live, product = 0, expanded = false }) {
  const [file, title] = products[product]
  return `<div class="rhead">
  <div class="rname">${i('radar', 21)}<b>${live ? 'Live radar' : 'Radar'} </b></div>
  <div class="mode" aria-label="Radar mode"><button data-do="replay" aria-pressed="${!live}">Replay</button><button data-do="live" aria-pressed="${live}"><span class="dot"></span>Live</button></div>
  <div class="rtools">${live ? ext(radarUrl(place), i('arrow-up-right') + ' Open app', 'app-link') : `<button data-do="layer" aria-label="Choose radar layer">${i('layers', 16)}<span>${title}</span>${i('chevron-down', 14)}</button>`}${iconButton('expand', expanded ? 'minimize' : 'maximize', expanded ? 'Collapse radar' : 'Expand radar', 17)}</div>
 </div>
 ${
   live
     ? `<div class="frame"><iframe src="${radarUrl(place, true)}" loading="lazy" title="Live HookEcho radar at ${esc(place.label)}" referrerpolicy="no-referrer" allowfullscreen></iframe></div><div class="rfoot">${locationButton(place)}${ext(radarUrl(place), 'Open in a new tab ' + i('arrow-up-right', 14))}</div>`
     : `<div class="map">
 <video muted loop playsinline preload="none" aria-label="Archived ${title} radar scans over Moore, Oklahoma on May 20, 2013" poster="/showcase/moore-2013-${file}.webp" src="/showcase/moore-2013-${file}.mp4"></video>
 <div class="map-tag">${i('history', 15)} KTLX &nbsp;·&nbsp; 20 May 2013 · Archive</div>
 <div class="zoom">${iconButton('zoom-in', 'plus', 'Zoom in')}${iconButton('zoom-out', 'minus', 'Zoom out')}</div>
 <div class="scrub">${iconButton('play', 'play', 'Play radar replay', 16)}<input aria-label="Replay position" type="range" min="0" max="1000" value="0"><span>Moore, OK</span></div>
 </div>`
 }`
}

export function sky(kind, description = 'Weather') {
  const clouds = `<path fill="var(--cloud)" d="M14 41a10 10 0 0 1-1-20 13.7 13.7 0 0 1 26.5 1.8A9.2 9.2 0 1 1 41 41Z"/>`
  const sun = `<g stroke="#ffba38" stroke-width="3.4" stroke-linecap="round"><circle cx="28" cy="28" r="11" fill="#ffca52"/>${Array.from({ length: 8 }, (_, n) => `<path transform="rotate(${45 * n} 28 28)" d="M28 5v5"/>`).join('')}</g>`
  const rain = `<path stroke="var(--rain)" d="M17 40l-3 7m14-7-3 7m14-7-3 7" stroke-width="3.3" stroke-linecap="round"/>`
  const scene = {
    sun,
    moon: '<path d="M34 6a22 22 0 1 0 16 30A21 21 0 0 1 34 6" fill="#f7ca68"/><path fill="#ffe199" d="m41 6 2 6 6 2-6 2-2 6-2-6-6-2 6-2z"/>',
    partly: `<g transform="translate(15 -2) scale(.76)">${sun}</g><g transform="translate(1 10) scale(.86)">${clouds}</g>`,
    cloud: `<g transform="translate(12 -1) scale(.8)" opacity=".62">${clouds}</g><g transform="translate(-1 7) scale(.92)">${clouds}</g>`,
    storm: `${clouds}<path fill="#ffb11d" d="M25 28h10l-6 10h7L20 54l5-12h-7z"/>`,
    rain: `<g transform="translate(0 -6)">${clouds}</g>${rain}`,
    fog: `<g transform="translate(0 -8)">${clouds}</g><path d="M10 39h30m-24 7h30" stroke="var(--cloud)" stroke-width="3" stroke-linecap="round"/>`,
    snow: `<g transform="translate(0 -7)">${clouds}</g><g fill="var(--cloud)"><circle cx="16" cy="42" r="3"/><circle cx="27" cy="46" r="3"/><circle cx="38" cy="42" r="3"/></g>`,
  }
  return `<svg role="img" aria-label="${esc(description)}" class="sky" viewBox="0 0 56 56"><title>${esc(description)}</title>${scene[kind] || scene.cloud}</svg>`
}

export function locationButton(place) {
  return `<button class="place" data-do="search" title="Choose location">${i('map-pin')}<span>${esc(place.label)}</span>${i('chevron-down', 15)}</button>`
}

function units(unit) {
  return `<button class="units" data-do="unit" aria-label="Switch to degrees ${unit === 'C' ? 'Fahrenheit' : 'Celsius'}"><b>°${unit === 'C' ? 'C' : 'F'}</b> / °${unit === 'C' ? 'F' : 'C'}</button>`
}
export function facts(h, unit) {
  return `<div class="facts"><span role="img" title="Chance of precipitation" aria-label="Chance of precipitation ${percent(h.rain)}">${i('droplet', 17)}<em>Precip.</em> ${percent(h.rain)}</span><span role="img" title="Wind" aria-label="Wind ${wind(h.wind, unit)}">${i('wind', 17)}<em>Wind</em> ${wind(h.wind, unit)}</span><span role="img" title="Relative humidity" aria-label="Relative humidity ${percent(h.humidity)}">${i('droplets', 17)}<em>Humidity</em> ${percent(h.humidity)}</span></div>`
}

function period(p, n, day, unit) {
  return `<button class="period" data-do="period" data-n="${n}" data-day="${day}" title="${esc(p.condition)}" aria-label="${esc(p.label)}, ${esc(p.condition)}, ${temperature(p.temp, 'F', unit)}${unit}, ${percent(p.rain)} precipitation chance"><span>${esc(p.label)}</span>${sky(p.kind, p.condition)}<b>${temperature(p.temp, 'F', unit)}${day && p.low != null ? `<small> ${temperature(p.low, 'F', unit)}</small>` : ''}</b><small>${i('droplet', 12)} ${percent(p.rain)}</small></button>`
}
export function periods(data, day, unit, all = false) {
  const arr = day ? data.days : data.hours
  return `<div class="periods ${day ? 'days' : 'hours'} ${all ? 'all' : ''}">${arr.map((p, n) => period(p, n, day, unit)).join('')}</div>`
}
function tabs(weekly) {
  return `<div class="tabs"><button data-do="hourly" aria-pressed="${!weekly}">Hourly</button><button data-do="week" aria-pressed="${weekly}">7-day</button><span></span>${weekly ? '' : iconButton('back', 'chevron-left', 'Earlier hours', 16) + iconButton('ahead', 'chevron-right', 'Later hours', 16)}</div>`
}

function wind(value, unit) {
  return esc(
    unit === 'C'
      ? value.replace(/\d+/g, (number) => Math.round(Number(number) * 1.609)).replace(/mph/g, 'km/h')
      : value,
  )
}

export function nws(place) {
  return `https://forecast.weather.gov/MapClick.php?lat=${place.lat}&lon=${place.lon}`
}

export function forecast({ place, unit, data, loading, weekly }) {
  const heading = `<div class="whead">${locationButton(place)}${units(unit)}</div>`
  const official = ext(nws(place), 'Official NWS forecast ' + i('arrow-up-right', 14))
  if (!data) {
    return `${heading}<div class="unavailable"><p role="status">${loading ? 'Getting the NWS forecast…' : 'Forecast temporarily unavailable.'}</p>${loading ? '' : '<button class="btn outline" data-do="refresh">Try again</button>'}${official}</div>`
  }
  const hour = data.hours[0]
  const issued = new Date(data.issued).toLocaleTimeString('en-US', {
    hour: 'numeric',
    minute: '2-digit',
    timeZone: data.tz,
    timeZoneName: 'short',
  })
  const current = hour
    ? `<div class="glance" aria-label="Forecast for this hour"><strong>${temperature(hour.temp, 'F', unit)}</strong><div>${sky(hour.kind, hour.condition)}<span>${esc(hour.condition)}</span></div></div>${facts(hour, unit)}`
    : '<p class="unavailable">Hourly forecast unavailable.</p>'
  const outlook = (weekly ? data.days : data.hours).length
    ? periods(data, weekly, unit)
    : '<p class="forecast-message">This forecast view is temporarily unavailable.</p>'
  return `<div class="current">${heading}${current}</div>
    <div class="outlook">${tabs(weekly)}${outlook}</div>
    <div class="wfoot"><div class="source">${ext(nws(place), 'NWS ' + i('arrow-up-right', 12))} · Issued ${esc(issued)} ${iconButton('refresh', 'refresh-cw', 'Refresh NWS forecast', 14)}</div><button data-do="detail">Full forecast ${i('arrow-right', 14)}</button></div>`
}
