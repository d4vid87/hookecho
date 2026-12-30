import {activeWarnings, inRing} from './warnings.mjs';
import {hexHash} from './worker.mjs';

const valid = (lon, lat) => Number.isFinite(lat) && Math.abs(lat) <= 90 &&
  Number.isFinite(lon) && Math.abs(lon) <= 180;
const wrap = lon => ((lon + 540) % 360) - 180;
export function mobileWarnings(features, now) {
  return activeWarnings(features, now, {
    include: event => typeof event === 'string' && / (Warning|Emergency)$/.test(event),
    zones: true,
  });
}

export async function areas(input) {
  if (!Array.isArray(input) || input.length > 20) throw new Error('Invalid area count');
  return Promise.all(input.map(async (item,i) => {
    let place;
    if (Array.isArray(item?.ring)) {
      const ring = item.ring.map(([lon,lat]) => [lon,lat]);
      if (ring.length < 3 || ring.length > 256 || !ring.every(p => valid(...p))) throw new Error('Invalid zone');
      if (ring.at(-1).some((x,j) => x !== ring[0][j])) ring.push(ring[0]);
      place = {ring, lon:ring[0][0], lat:ring[0][1]};
    } else {
      const {lat,lon,radius} = item;
      if (!valid(lon,lat) || !Number.isFinite(radius) || radius < 0 || radius > 500) throw new Error('Invalid radius');
      place = {lat,lon,radius};
    }
    return {...place, id:String(i), revision:(await hexHash(JSON.stringify(place))).slice(0,32)};
  }));
}

// Unwrap each short edge relative to the previous vertex, including near 180°.
function project(ring, place) {
  const scale = Math.cos(place.lat * Math.PI / 180) * 69.172;
  let previous = 0;
  return ring.map(([lon,lat]) => {
    previous += wrap(lon - place.lon - previous);
    return [previous * scale, (lat - place.lat) * 69];
  });
}
const cross = ([x,y],[a,b],[c,d]) => (a-x)*(d-y)-(b-y)*(c-x);
function contact(ring, place, zone) {
  for (let i=1; i<ring.length; i++) {
    const a=ring[i-1], b=ring[i];
    if (zone) {
      for (let j=1; j<zone.length; j++) {
        const c=zone[j-1], d=zone[j];
        if ([0,1].every(k => Math.min(a[k],b[k]) <= Math.max(c[k],d[k]) &&
            Math.max(a[k],b[k]) >= Math.min(c[k],d[k])) &&
            cross(a,b,c)*cross(a,b,d) <= 0 && cross(c,d,a)*cross(c,d,b) <= 0) return true;
      }
    } else {
      const dx=b[0]-a[0], dy=b[1]-a[1];
      const t=Math.max(0,Math.min(1,-(a[0]*dx+a[1]*dy)/(dx*dx+dy*dy || 1)));
      if (Math.hypot(a[0]+t*dx,a[1]+t*dy) <= place.radius) return true;
    }
  }
  return false;
}

const bounds = new WeakMap();
export function matches(warning, places) {
  return places.filter(place => {
    if (warning.zones) return place.zones?.some(z => warning.zones.includes(z));
    // Most national warnings are nowhere near this area. Reject by latitude
    // before projecting all the vertices. This also works across the dateline.
    let south = place.lat - (place.radius ?? 0) / 69;
    let north = place.lat + (place.radius ?? 0) / 69;
    for (const [,lat] of place.ring ?? []) {
      south = Math.min(south,lat);
      north = Math.max(north,lat);
    }
    let zone;
    return warning.polygons.some(polygon => {
      if (!bounds.has(polygon)) {
        let min = 90, max = -90;
        for (const [,lat] of polygon[0]) { min = Math.min(min,lat); max = Math.max(max,lat); }
        bounds.set(polygon,{min,max});
      }
      const {min,max}=bounds.get(polygon);
      if (south > max || north < min) return false;
      if (place.ring) zone ??= project(place.ring,place);
      const [outer,...holes] = polygon.map(ring => project(ring,place));
      if (inRing(0,0,outer) >= 0 && !holes.some(h => inRing(0,0,h) === 1)) return true;
      if (zone && inRing(...outer[0],zone) >= 0) return true;
      return contact(outer,place,zone) || holes.some(h => contact(h,place,zone));
    });
  });
}
