// Station links preserve the chosen location during the first-visit tour.
// The launch marker also offers it on Family Hub. Embedded maps skip it.
export function radarUrl({site, lon, lat}, embed = false) {
  const view = `#goto=${site},${lon},${lat},8`
  return 'https://app.hookecho.io/' + (embed ? '?embed' + view : view + ',launch')
}
