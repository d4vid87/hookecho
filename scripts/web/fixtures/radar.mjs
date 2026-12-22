import fs from 'node:fs/promises';

// Reuse the Lambert grid and forecast header, replacing JPEG2000 shear data
// (unsupported on the web) with a tiny constant reflectivity field per lead.
export async function fixtureHrrr(url) {
 const [, day, cycle, hour] = url.pathname.match(/hrrr\.(\d{8})\/conus\/hrrr\.t(\d{2})z\.wrfsfcf(\d{2})\.grib2/);
 if (url.pathname.endsWith('.idx')) {
  return {status: 200, body: `1:0:d=${day}${cycle}:REFC:entire atmosphere:${hour} hour fcst:\n`};
 }
 const rap = await fs.readFile(new URL('../../../crates/wxdata/tests/data/rap-shear-pair.grib2', import.meta.url));
 const grid = rap.subarray(37, 118);
 const product = rap.subarray(118, 152);
 rap.writeUInt16BE(Number(day.slice(0, 4)), 28);
 rap.set([Number(day.slice(4, 6)), Number(day.slice(6)), Number(cycle)], 30);
 grid.writeUInt32BE(16, 6);
 grid.writeUInt32BE(4, 30);
 grid.writeUInt32BE(4, 34);
 product.set([16, 196], 9); // Composite reflectivity
 product.writeUInt32BE(Number(hour), 18);
 product.set([10, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0], 22); // HRRR entire atmosphere (RRFS uses 200)
 const packing = Buffer.alloc(21); // Section 5, simple packing, zero bits per sample
 packing.writeUInt32BE(packing.length);
 packing[4] = 5;
 packing.writeUInt32BE(16, 5);
 packing.writeFloatBE(25 + Number(hour), 11);
 const body = Buffer.concat([rap.subarray(0, 152), packing,
  Buffer.from([0, 0, 0, 6, 6, 255, 0, 0, 0, 5, 7]), Buffer.from('7777')]);
 body.writeBigUInt64BE(BigInt(body.length), 8);
 return {status: 200, contentType: 'application/octet-stream', body};
}

export async function fixtureRadar(page, options = {}) {
 const fixture = await fs.readFile(options.fixturePath ?? new URL('../../../crates/wxdata/tests/data/kdmx-one-sweep.bin',import.meta.url));
 const abi = options.abi ? await fs.readFile(new URL("../../../crates/wxdata/tests/data/g19-c13-meso.nc", import.meta.url)) : null;
 const l3 = await fs.readFile(new URL('../../../crates/nexrad-level3/tests/data/n0g_tlx.l3',import.meta.url));
 const counts = {aborted:[],radarRequests:[],radarResponses:[],list:0,volume:0,abiRequests:[],vectorRequests:[],satelliteCatalogs:0,satelliteTimes:[],satelliteMethods:[],outlookRequests:[],spotterRequests:[],alertsRequests:[],warningArchiveRequests:[]};
 const tile = options.satellite ? await fs.readFile(new URL("../../../web/icon-192.png", import.meta.url)) : null;
 await page.setRequestInterception(true);
 page.on('request',async request=>{
  const url = new URL(request.url());
  if(options.geocodeResponse && (url.href.includes('geocoding.geo.census.gov') || url.href.includes('nominatim.openstreetmap.org'))) {
   await request.respond(await options.geocodeResponse(url)); return;
  }
  if(options.tropicalResponse && (url.href.includes('www.nhc.noaa.gov/') || url.href.includes('mapservices.weather.noaa.gov/tropical/'))) {
   await request.respond(await options.tropicalResponse(url)); return;
  }
  if(options.alertZonesResponse && /\/WWA\/watch_warn_adv\/MapServer\/[01]\/query$/.test(url.pathname)) {
   await request.respond(await options.alertZonesResponse(url)); return;
  }
  if(options.emptyOverlays && ((url.href.includes('api.weather.gov/alerts/') && !options.alertsResponse)
    || url.href.includes('api.weather.gov/radar/stations')
    || url.href.includes('mapservices.weather.noaa.gov/') || url.href.includes('www.nhc.noaa.gov/CurrentStorms.json')
    || url.href.includes('ornl.opendatasoft.com/'))) {
   const body = url.href.includes('CurrentStorms.json') ? {activeStorms: []} : {type: 'FeatureCollection', features: []};
   await request.respond({status: 200, contentType: 'application/json', headers: {'Access-Control-Allow-Origin': '*'}, body: JSON.stringify(body)}); return;
  }
  if(options.alertsResponse && url.pathname.startsWith('/proxy/api.weather.gov/alerts/')) {
   counts.alertsRequests.push(url.href);
   await request.respond(await options.alertsResponse(url)); return;
  }
  if(options.watchResponse && url.pathname.includes('www.spc.noaa.gov/products/watch/')) {
   await request.respond(await options.watchResponse(url)); return;
  }
  if(options.warningArchiveResponse && /\/(?:geojson\/sbw\.py|vtec\/sbw_interval\.geojson)$/.test(url.pathname)) {
   counts.warningArchiveRequests.push(url.href);
   await request.respond(await options.warningArchiveResponse(url)); return;
  }
  if(options.spottersResponse && url.href.includes('www.spotternetwork.org/feeds/gr.txt')) {
   counts.spotterRequests.push(url.href);
   await request.respond(await options.spottersResponse(url)); return;
  }
  // Forecast fixtures use Open-Meteo. Skip the live grid lookup on hosted
  // previews too, so saved-place rows cannot resize when the network replies.
  if((options.forecast || options.forecastResponse) && url.href.includes('api.weather.gov/points/')) {
   await request.respond({status:200, contentType:'application/geo+json',
    headers:{'Access-Control-Allow-Origin':'*'}, body:JSON.stringify({properties:{}})}); return;
  }
  if(options.forecastResponse && url.href.includes('api.open-meteo.com')) {
   await request.respond(await options.forecastResponse(url)); return;
  }
  if (options.modelResponse && /noaa-(?:gfs-bdp|hrrr-bdp|rrfs-ops|gefs)-pds[.]s3[.]amazonaws[.]com|ecmwf-open-data[.]storage[.]googleapis[.]com/.test(url.href)) {
   const reply = await options.modelResponse(url);
   if (reply) await request.respond(reply);
   else await request.continue();
   return;
  }
  if (options.emptyOverlays && url.href.includes('noaa-gfs-bdp-pds.s3.amazonaws.com')) {
   await request.respond({status: 404, body: 'No GFS run available'}); return;
  }
  if (options.hrrrResponse && url.href.includes('noaa-hrrr-bdp-pds.s3.amazonaws.com')) {
   await request.respond(await options.hrrrResponse(url)); return;
  }
  if (options.mrmsResponse && url.href.includes('noaa-mrms-pds.s3.amazonaws.com')) {
   await request.respond(await options.mrmsResponse(url)); return;
  }
  if(options.forecast && url.href.includes('api.open-meteo.com')) {
   const time = Math.floor(Date.now() / 3600000) * 3600 + 3600;
   await request.respond({status:200,contentType:'application/json',headers:{'Access-Control-Allow-Origin':'*'},body:JSON.stringify({
    daily:{time:[time],temperature_2m_max:[70],precipitation_probability_max:[20],weather_code:[0]},
    hourly:{time:[time],temperature_2m:[70],precipitation_probability:[20],precipitation:[0]}
   })}); return;
  }
  if (url.href.includes("nexrad-level2.s3.amazonaws.com")) counts.radarRequests.push(url.href);
  // Simulate weather feeds going offline without blocking the app shell on a Pages preview.
  if (options.networkState?.offline && /^https?:$/.test(url.protocol)
    && (url.pathname.startsWith('/proxy/') || (options.appOrigin
      ? url.origin !== options.appOrigin : !['127.0.0.1', 'localhost'].includes(url.hostname)))) {
   counts.aborted.push(url.href);
   await request.abort('internetdisconnected');
   return;
  }
  if(options.vectorResponse && url.href.includes('tiles.openfreemap.org')) { counts.vectorRequests.push(url.href); await request.respond(await options.vectorResponse(url)); return; }
  if(options.outlooks && /\/products\/outlook\/day\d+otlk_.*\.geojson/.test(url.pathname)) {
   counts.outlookRequests.push(url.href);
   await request.respond({status:200,contentType:'application/geo+json',body:JSON.stringify({type:'FeatureCollection',features:[{type:'Feature',geometry:{type:'Polygon',coordinates:[[[-94,41],[-93,41],[-93,42],[-94,42],[-94,41]]]},properties:{LABEL2:'SLGT',fill:'#ffff00',VALID:'202610251200'}}]})});
  } else if(options.vector && (url.href.includes('tiles.openfreemap.org') || url.pathname.startsWith('/vector-fixture/'))) {
   counts.vectorRequests.push(url.href);
   if(url.href.includes('tiles.openfreemap.org')) await request.respond({status:200,contentType:'application/json',body:JSON.stringify({tiles:['http://127.0.0.1:8765/vector-fixture/{z}/{x}/{y}.pbf']})});
   else await request.respond({status:200,contentType:'application/x-protobuf',body:Buffer.alloc(0)});
  } else if(options.abi && url.href.includes('noaa-goes')) {
   counts.abiRequests.push(url.href);
   if(url.searchParams.has('list-type')) {
    const prefix=url.searchParams.get('prefix');
    const key=`${prefix}_G19_s20251001800310_e20251001800410_c20251001800510.nc`;
    await request.respond({status:200,contentType:'application/xml',body:`<ListBucketResult><Key>${key}</Key></ListBucketResult>`});
   } else await request.respond({status:200,contentType:'application/octet-stream',body:abi});
  } else if(options.satellite && url.href.includes('gibs.earthdata.nasa.gov')) {
   counts.satelliteMethods.push([request.method(),url.href,request.headers()]);
   if(url.pathname.endsWith('.xml')) {
    counts.satelliteCatalogs++;
    await request.respond({status:200,contentType:'application/xml',headers:{'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*','Access-Control-Allow-Methods':'GET,OPTIONS','Access-Control-Allow-Private-Network':'true'},body:'<Domains><Domain>2026-10-12T17:00:00Z/2026-10-12T17:20:00Z/PT10M</Domain></Domains>'});
   } else {
    counts.satelliteTimes.push(url.href);
    await request.respond({status:200,contentType:'image/png',headers:{'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*','Access-Control-Allow-Methods':'GET,OPTIONS','Access-Control-Allow-Private-Network':'true'},body:tile});
   }
  } else if(url.href.includes('nexrad-level3.s3.amazonaws.com')) {
   if(url.searchParams.has('list-type')) {
    counts.list++;
    const prefix=url.searchParams.get('prefix');
    const delay=options.networkState?.delayLevel3BaseListingMs;
    if(delay && /_N0[BG]_?$/.test(prefix)) await new Promise(resolve=>setTimeout(resolve, delay));
    await request.respond({status:200,contentType:'application/xml',body:`<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>${prefix}_17_00_00</Key></Contents></ListBucketResult>`});
   } else { counts.volume++; await request.respond({status:200,contentType:'application/octet-stream',body:l3}); }
  } else if(url.href.includes('nexrad-level2.s3.amazonaws.com')) {
   if(url.searchParams.has('list-type')) {
    counts.list++;
    const prefix=url.searchParams.get('prefix');
    const parts=prefix.split('/');
    const times=options.recordedVolumes ? Object.keys(options.recordedVolumes)
      .filter(time => !options.recordedDates || options.recordedDates[time] === parts.slice(0,3).join('-'))
      : options.loopFrames ? Array.from({length: options.frameCount ?? 6}, (_, i) => `17${String(i).padStart(2, '0')}00`) : ['170000'];
    const site=options.loopFrames || options.recordedVolumes ? parts[3] : 'KDMX';
    const contents=times.map(time=>`<Contents><Key>${prefix}/${site}${parts.slice(0,3).join('')}_${time}_V06</Key><LastModified>${parts.slice(0,3).join('-')}T17:00:00Z</LastModified><Size>${options.recordedVolumes?.[time]?.length ?? fixture.length}</Size></Contents>`).join('');
    await request.respond({status:200,contentType:'application/xml',body:`<ListBucketResult><IsTruncated>false</IsTruncated>${contents}</ListBucketResult>`});
    counts.radarResponses.push(url.href);
   } else {
    if(options.networkState?.failFrame && url.href.includes(`_${options.networkState.failFrame}_`)) { counts.aborted.push(url.href); await request.abort('failed'); return; }
    const slow = options.networkState?.slowFrame;
    const delay = slow && url.href.includes(`_${slow.time}_`) ? slow.delayMs : options.networkState?.delayMs;
    if(delay) await new Promise(resolve=>setTimeout(resolve, delay));
    counts.volume++;
    const time = /_(\d{6})_V\d{2}$/.exec(url.pathname)?.[1];
    const volume = options.recordedVolumes?.[time];
    await request.respond({status: options.recordedVolumes && !volume ? 404 : 200,
      contentType:'application/octet-stream',body:volume ?? fixture});
    counts.radarResponses.push(url.href);
   }
  } else await request.continue();
 });
 return counts;
}
