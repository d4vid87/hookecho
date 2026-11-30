export function archiveLink(storm) {
  return `https://app.hookecho.io/#goto=${[storm.site, storm.lon, storm.lat, storm.zoom, storm.at, ...storm.extras].join(",")}`;
}
