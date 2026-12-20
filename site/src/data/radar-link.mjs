// Station links set the initial map for first-visit setup.
// The launch marker also offers it on Family Hub. Embedded maps skip it.
export function radarUrl({site, lon, lat}, embed = false) {
  const view = `#goto=${site},${lon},${lat},8`
  return 'https://app.hookecho.io/' + (embed ? '?embed' + view : view + ',launch')
}
