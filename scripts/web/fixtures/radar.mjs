import fs from 'node:fs/promises';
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
  if(options.warningArchiveResponse && /\/(?:geojson\/sbw\.py|vtec\/sbw_interval\.geojson)$/.test(url.pathname)) {
   counts.warningArchiveRequests.push(url.href);
   await request.respond(await options.warningArchiveResponse(url)); return;
  }
  if(options.spottersResponse && url.href.includes('www.spotternetwork.org/feeds/gr.txt')) {
   counts.spotterRequests.push(url.href);
   await request.respond(await options.spottersResponse(url)); return;
  }
  if(options.forecastResponse && url.href.includes('api.open-meteo.com')) {
   await request.respond(await options.forecastResponse(url)); return;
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
  if(options.networkState?.offline && (url.pathname.startsWith("/proxy/") || !["127.0.0.1", "localhost"].includes(url.hostname))) { counts.aborted.push(url.href); await request.abort("internetdisconnected"); return; }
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
