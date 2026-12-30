import { VectorTile } from '../bundler/node_modules/@mapbox/vector-tile/index.js';
import Pbf from '../bundler/node_modules/pbf/index.js';
import { tilePosition } from './ground.mjs';

export async function streets(meta, local, get) {
  const map = { water: [], secondary: [], primary: [], motorway: [], interstate: [],
    stateLine: [], county: [], towns: [] };
  const { tiles } = await (await get('/proxy/tiles.openfreemap.org/planet')).json();
  const path = tiles[0].replace('https://tiles.openfreemap.org', '');
  if (!path.startsWith('/planet/')) throw Error('Unknown tiles');
  const corners = [-40, 40].flatMap((x) =>
    [-40, 40].map((y) => tilePosition(meta, x, y).map((v) => Math.floor(v / 2))),
  );
  const range = (i) => {
    const a = corners.map((c) => c[i]);
    return Array.from({ length: Math.max(...a) - Math.min(...a) + 1 }, (_, j) => Math.min(...a) + j);
  };
  if (range(0).length * range(1).length > 25) throw Error('Outside coverage');
  await Promise.all(
    range(0).flatMap((x) =>
      range(1).map(async (y) => {
        const response = await get(
          '/proxy/tiles.openfreemap.org' +
            path
              .replace('{z}', 9)
              .replace('{x}', (x + 512) % 512)
              .replace('{y}', y),
        );
        let bytes = new Uint8Array(await response.arrayBuffer());
        if (bytes[0] === 31 && bytes[1] === 139)
          bytes = new Uint8Array(
            await new Response(
              new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip')),
            ).arrayBuffer(),
          );
        const { layers } = new VectorTile(new Pbf(bytes));
        for (const k of ['water', 'place', 'transportation', 'boundary']) {
          const layer = layers[k];
          for (let i = 0; i < layer?.length; i++) {
            const f = layer.feature(i),
              p = f.properties;
            if (k === 'water' && f.type === 3) {
              // Cache the polygons in radar km, with holes. The same tiles
              // supply the roads and places, even when the user changes theme.
              const g = f.toGeoJSON(x, y, 9).geometry;
              for (const rings of g.type === 'Polygon' ? [g.coordinates] : g.coordinates) {
                const polygon = new Path2D();
                for (const ring of rings) {
                  ring.forEach((pt, j) => polygon[j ? 'lineTo' : 'moveTo'](...local(pt)));
                  polygon.closePath();
                }
                map.water.push(polygon);
              }
            } else if (k === 'place') {
              if (!['city', 'town', 'village'].includes(p.class) || f.type !== 1 || !p.name) continue;
              const xy = local(f.toGeoJSON(x, y, 9).geometry.coordinates);
              if (xy.every((v) => Math.abs(v) < 39))
                map.towns.push({ xy, name: p.name, rank: +p.rank || 20 });
            } else {
              if (
                f.type !== 2 ||
                (k === 'boundary'
                  ? ![4, 6].includes(+p.admin_level)
                  : !['motorway', 'trunk', 'primary', 'secondary'].includes(p.class))
              )
                continue;
              const g = f.toGeoJSON(x, y, 9).geometry;
              for (const line of g.type === 'LineString' ? [g.coordinates] : g.coordinates) {
                const pts = line.map(local);
                if ([0, 1].some((j) => pts.every((a) => a[j] > 40) || pts.every((a) => a[j] < -40))) continue;
                const group = k === 'boundary' ? (+p.admin_level === 4 ? 'stateLine' : 'county')
                  : p.network === 'us-interstate' ? 'interstate'
                  : p.class === 'trunk' ? 'motorway' : p.class;
                map[group].push(pts);
              }
            }
          }
        }
      }),
    ),
  );
  map.towns.sort((a, b) => a.rank - b.rank || a.name.localeCompare(b.name));
  return map;
}
