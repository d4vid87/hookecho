import stations from '../data/nexrad-sites.json'
import { milesBetween } from '../data/geo'
import { currentPeriods, validLocation, alertState } from '../scripts/weather-data.js'

export const areas = stations.filter((site) => site.network === 'nexrad' && site.country === 'US')
export function fromSite(site) {
  return { label: `${site.city}, ${site.state}`, lat: site.lat, lon: site.lon, site: site.id, tz: site.tz }
}
export const defaultPlace = {
  ...fromSite(areas.find((site) => site.id === 'KTLX')),
  label: 'Oklahoma City, OK',
  lat: 35.4676,
  lon: -97.5164,
}

export function nearestPlace(point) {
  const site = areas.reduce((best, next) =>
    milesBetween(point, next) < milesBetween(point, best) ? next : best,
  )
  return {
    ...fromSite(site),
    ...point,
    site: site.id,
    tz: site.tz,
    label: point.label || `Near ${site.city}, ${site.state}`,
  }
}

export function knownPlace(place) {
  return validLocation(place) && areas.some((site) => site.id === place.site)
}

function kind(description, daytime) {
  if (/thunder/i.test(description)) return 'storm'
  if (/snow|sleet|flurr|ice pellets/i.test(description)) return 'snow'
  if (/rain|shower|drizzle/i.test(description)) return 'rain'
  if (/fog|haze|smoke|mist/i.test(description)) return 'fog'
  if (/partly|mostly sunny|mostly clear/i.test(description)) return daytime ? 'partly' : 'moon'
  if (/cloud|overcast/i.test(description)) return 'cloud'
  if (/sun|clear|fair/i.test(description)) return daytime ? 'sun' : 'moon'
  return 'cloud'
}

const degrees = (period) =>
  period.temperatureUnit === 'C' ? period.temperature * 1.8 + 32 : period.temperature
function summary(period, label) {
  return {
    label,
    temp: degrees(period),
    rain: period.probabilityOfPrecipitation?.value,
    humidity: period.relativeHumidity?.value,
    wind: [period.windDirection, period.windSpeed].filter(Boolean).join(' ') || '—',
    condition: period.shortForecast,
    kind: kind(period.shortForecast, period.isDaytime),
    time: period.startTime,
    detail: period.detailedForecast || period.shortForecast,
  }
}

async function fetchNws(url, signal) {
  if (new URL(url).origin !== 'https://api.weather.gov') throw new Error('Unexpected forecast source')
  const response = await fetch(url, {
    signal,
    headers: { Accept: 'application/geo+json' },
    credentials: 'omit',
    referrerPolicy: 'no-referrer',
  })
  if (!response.ok) throw new Error(`NWS returned ${response.status}`)
  return response.json()
}

const point = (place) => `${place.lat.toFixed(4)},${place.lon.toFixed(4)}`

function usablePeriods(data, now) {
  const age = now - Date.parse(data?.updateTime)
  if (!Number.isFinite(age) || age < -3600000 || age > 18 * 3600000) return []
  return currentPeriods(data.periods, now).filter(
    (p) => Number.isFinite(p.temperature) && ['F', 'C'].includes(p.temperatureUnit),
  )
}

export async function loadForecast(place, signal) {
  const { properties: metadata } = await fetchNws(`https://api.weather.gov/points/${point(place)}`, signal)
  const [hourlyResult, dailyResult] = await Promise.allSettled([
    fetchNws(metadata.forecastHourly, signal),
    fetchNws(metadata.forecast, signal),
  ])
  const hourly = hourlyResult.value?.properties
  const daily = dailyResult.value?.properties
  const now = Date.now()
  const hourPeriods = usablePeriods(hourly, now)
  const dayPeriods = usablePeriods(daily, now)
  if (!hourPeriods.length && !dayPeriods.length) throw new Error('Forecast unavailable')
  const tz = metadata.timeZone || place.tz || 'America/Chicago'
  const hoursClock = new Intl.DateTimeFormat('en-US', { timeZone: tz, hour: 'numeric' })
  const weekday = new Intl.DateTimeFormat('en-US', { timeZone: tz, weekday: 'short' })
  const date = new Intl.DateTimeFormat('en-US', { timeZone: tz })
  const hours = hourPeriods.slice(0, 24).map((period) => {
    const start = Date.parse(period.startTime)
    return summary(period, start <= now ? 'Now' : hoursClock.format(start))
  })
  const days = []
  for (const [index, period] of dayPeriods.entries()) {
    if (!period.isDaytime) continue
    const start = Date.parse(period.startTime)
    const day = summary(period, date.format(start) === date.format(now) ? 'Today' : weekday.format(start))
    const night = dayPeriods[index + 1]
    if (night && !night.isDaytime && Date.parse(night.startTime) === Date.parse(period.endTime))
      day.low = degrees(night)
    days.push(day)
    if (days.length === 7) break
  }
  return { hours, days, tz, issued: hourPeriods.length ? hourly.updateTime : daily.updateTime }
}

export async function loadAlerts(place, signal) {
  const response = await fetchNws(`https://api.weather.gov/alerts/active?point=${point(place)}`, signal)
  return alertState(response.features)
}
