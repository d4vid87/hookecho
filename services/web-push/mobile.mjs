import {PushStore, boundedJson, hexHash, sendPush, vapid} from './worker.mjs';
import {ownerKey, validateSubscription} from './warnings.mjs';
import {FcmSender, sendNative} from './fcm.mjs';
import {areas, matches, mobileWarnings} from './areas.mjs';

const PERIOD = 30000, LEASE = 90 * 86400000;
const feed = 'https://api.weather.gov/alerts/active?status=actual&message_type=alert,update';
const json = (data,status=200) => Response.json(data,{status,headers:{'cache-control':'no-store'}});
const reject = () => json({error:'Not paired'},403);
const valid = value => typeof value === 'string' && ownerKey.test(value);

async function nws(url,env,limit) {
  const response = await fetch(url,{headers:{accept:'application/geo+json','user-agent':env.NWS_USER_AGENT},
    redirect:'error',signal:AbortSignal.timeout(12000)});
  if (!response.ok) throw new Error('NWS HTTP '+response.status);
  const data = await boundedJson(response,limit);
  if (!Array.isArray(data.features) || data.pagination?.next) throw new Error('Incomplete NWS response');
  return data;
}

// All installations share the feed clock. Only the digest of each Android
// credential can address its own geometry, pairing, receipts and test timer.
export class WatchPush extends PushStore {
  constructor(ctx,env) {
    super(ctx,env);
    this.fcm=FcmSender.fromSecret(env.FCM_SERVICE_ACCOUNT);
    this.db.exec(`
      CREATE TABLE IF NOT EXISTS feed_state (k TEXT PRIMARY KEY, value TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS pairings (
        owner TEXT PRIMARY KEY, hash TEXT NOT NULL UNIQUE, places TEXT NOT NULL,
        expires INTEGER NOT NULL, sending INTEGER NOT NULL DEFAULT 0
      );
      CREATE TABLE IF NOT EXISTS native_claims (
        owner TEXT PRIMARY KEY, endpoint TEXT NOT NULL, proof TEXT NOT NULL, expires INTEGER NOT NULL
      );
      CREATE INDEX IF NOT EXISTS native_expiry ON native_claims(expires);
      CREATE TABLE IF NOT EXISTS tests (owner TEXT PRIMARY KEY, requested INTEGER, due INTEGER, result INTEGER);
      CREATE TABLE IF NOT EXISTS tracking (owner TEXT PRIMARY KEY, changed INTEGER, lookup INTEGER);
      CREATE INDEX IF NOT EXISTS tests_due ON tests(due);
      CREATE INDEX IF NOT EXISTS devices_expiry ON devices(expires);
      CREATE INDEX IF NOT EXISTS pairings_expiry ON pairings(expires);
      CREATE INDEX IF NOT EXISTS tracking_lookup ON tracking(lookup);
      CREATE INDEX IF NOT EXISTS delivery_expiry ON deliveries(expires);
      INSERT OR IGNORE INTO tracking SELECT owner,0,0 FROM devices WHERE places <> '[]';
    `);
  }

  first(sql,...args) { return this.db.exec(sql,...args).toArray()[0]; }
  get(k) {
    const row=this.first('SELECT value FROM feed_state WHERE k=?',k);
    return row && JSON.parse(row.value);
  }
  put(k,v) {
    if (v == null) this.db.exec('DELETE FROM feed_state WHERE k=?',k);
    else this.db.exec('INSERT OR REPLACE INTO feed_state VALUES (?,?)',k,JSON.stringify(v));
  }
  device(owner) {
    return this.first('SELECT * FROM devices WHERE owner=? AND expires>?',owner,Date.now());
  }
  match(part,places) { return matches(part,places); }
  deleteDevice(owner,version) {
    if (version && !this.first('SELECT 1 FROM devices WHERE owner=? AND version=?',owner,version)) return;
    super.deleteDevice(owner);
    this.db.exec('DELETE FROM native_claims WHERE owner=?',owner);
    this.db.exec('DELETE FROM tracking WHERE owner=?',owner);
    this.db.exec('DELETE FROM tests WHERE owner=?',owner);
    this.db.exec('DELETE FROM pairings WHERE owner=?',owner);
  }
  track(owner,places) {
    if (places.length) {
      this.db.exec('INSERT OR REPLACE INTO tracking VALUES (?,?,?)',
        owner,Date.now(),places.some(p=>!p.zones) ? 0 : null);
    } else {
      this.db.exec('DELETE FROM tracking WHERE owner=?',owner);
      this.db.exec('DELETE FROM deliveries WHERE owner=?',owner);
      this.db.exec('UPDATE tests SET due=NULL WHERE owner=?',owner);
    }
  }
  async schedule() {
    const now=Date.now();
    const due=[
      this.first('SELECT MIN(expires) AS t FROM native_claims').t,
      this.first('SELECT MIN(expires) AS t FROM pairings').t,
      this.first('SELECT MIN(expires) AS t FROM devices').t,
      this.first('SELECT MIN(due) AS t FROM tests').t,
    ];
    if (this.first('SELECT 1 FROM tracking LIMIT 1')) {
      if (!this.get('next')) this.put('next',Math.max(now,(this.get('started')??0)+PERIOD));
      due.push(this.get('next'));
      if (this.get('cursor') != null) due.push(now+750);
    } else if (this.get('next')) {
      this.snapshot=null;
      for (const k of ['next','cursor','last','cause']) this.put(k,null);
    }
    const times=due.filter(Number.isFinite);
    if (times.length) await this.storage.setAlarm(Math.max(now+250,Math.min(...times)));
    else await this.storage.deleteAlarm();
  }
  status(owner) {
    const device=this.device(owner);
    const tracking=device && this.first('SELECT * FROM tracking WHERE owner=?',owner);
    const pending=this.first('SELECT 1 FROM pairings WHERE owner=? AND expires>?',owner,Date.now());
    const last=this.get('last')??0;
    const checked=tracking && last>=tracking.changed ? last : 0;
    const cause=tracking && (this.get('cause') || (checked && tracking.lookup!=null && 'Zone lookup unfinished'));
    const transport=device ? (device.endpoint.startsWith('fcm:')?'fcm':'chrome') : null;
    return json({connected:!!device,transport,count:device?JSON.parse(device.places).length:0,pending:!!pending,
      checked,partial:!!cause,cause:cause||null,test:this.first('SELECT result FROM tests WHERE owner=?',owner)?.result??null});
  }

  // Verify the provider accepts a real, encrypted, fixed confirmation before
  // admitting the subscription. No caller can supply notification text.
  confirm(subscription,keys) {
    return sendPush({subscription,payload:{connected:true,tag:'hookecho-connected',expires:Date.now()+60000}},keys);
  }
  async connect(body,keys) {
    if (!valid(body?.claim)) return reject();
    const hash=await hexHash(body.claim);
    const sub=await validateSubscription(body.subscription);
    if (!sub || new URL(sub.endpoint).hostname!=='fcm.googleapis.com') return json({error:'Use Chrome on Android'},400);
    const pending=this.first('SELECT owner FROM pairings WHERE hash=? AND expires>? AND sending=0',hash,Date.now());
    if (!pending) return reject();
    const {owner}=pending;
    const conflict=()=>this.first('SELECT 1 FROM devices WHERE endpoint=? AND owner<>?',sub.endpoint,owner);
    if (conflict()) return json({error:'Already linked'},409);
    this.db.exec('UPDATE pairings SET sending=1 WHERE hash=?',hash);
    let status;
    try { status=await this.confirm(sub,keys); } catch { /* Provider unavailable. */ }
    // A disconnect, newer claim or area edit can arrive during provider I/O.
    const pair=this.first('SELECT places FROM pairings WHERE hash=? AND owner=? AND expires>? AND sending=1',
      hash,owner,Date.now());
    if (!pair) return reject();
    this.db.exec('DELETE FROM pairings WHERE owner=?',owner);
    if (!(status>=200 && status<300)) return json({error:'Chrome rejected delivery'},502);
    if (conflict()) return json({error:'Already linked'},409);
    const expires=Math.min(Date.now()+LEASE,sub.expirationTime??Infinity);
    this.db.exec(`INSERT INTO devices VALUES (?,?,?,?,?,?)
      ON CONFLICT(owner) DO UPDATE SET endpoint=excluded.endpoint,browser=excluded.browser,
      places=excluded.places,version=excluded.version,expires=excluded.expires`,
      owner,sub.endpoint,JSON.stringify(sub),pair.places,crypto.randomUUID(),expires);
    const places=JSON.parse(pair.places);
    this.track(owner,places);
    await this.schedule();
    return json({connected:true,count:places.length});
  }

  send(delivery,keys) {
    return delivery.subscription.type==='fcm' ? sendNative(this.fcm,delivery) : super.send(delivery,keys);
  }

  async native(owner,body,activate) {
    if (!this.fcm) return json({error:'Firebase unavailable'},503);
    const {token,request,proof,revision}=body;
    if (typeof token!=='string'|| !/^[a-zA-Z0-9_:-]{32,2048}$/.test(token)) return json({error:'Invalid token'},400);
    const endpoint='fcm:'+await hexHash(token);
    const conflict=()=>this.first('SELECT 1 FROM devices WHERE endpoint=? AND owner<>?',endpoint,owner);
    if (conflict()) return json({error:'Already linked'},409);
    if (!activate) {
      if (!valid(request)) return reject();
      const challenge=crypto.randomUUID().replaceAll('-','')+crypto.randomUUID().replaceAll('-','');
      const digest=await hexHash(challenge);
      if (this.first('SELECT COUNT(*) AS n FROM native_claims').n>=1000) return json({error:'Busy'},429);
      this.db.exec('INSERT OR REPLACE INTO native_claims VALUES (?,?,?,?)',owner,endpoint,digest,Date.now()+90000);
      await this.schedule();
      let status;
      try { status=await this.fcm.send(token,{kind:'verify',request,proof:challenge},60); } catch { /* Retry manually. */ }
      if (!(status>=200 && status<300)) {
        this.db.exec('DELETE FROM native_claims WHERE owner=? AND proof=?',owner,digest);
        return json({error:'Could not deliver verification'},502);
      }
      return json({sent:true});
    }
    if (!valid(proof) || !valid(revision)) return reject();
    const digest=await hexHash(proof);
    let places;
    try { places=await areas(body.areas); } catch { return json({error:'Invalid areas'},400); }
    if (!this.first(`SELECT 1 FROM native_claims WHERE owner=? AND endpoint=? AND proof=? AND expires>?`,
        owner,endpoint,digest,Date.now())) return reject();
    if (conflict()) return json({error:'Already linked'},409);
    // No await between the proof check, transport switch and claim removal.
    // Existing Chrome users keep delivery until the handset receives FCM.
    const browser=JSON.stringify({type:'fcm',token,revision});
    this.db.exec(`INSERT INTO devices VALUES (?,?,?,?,?,?)
      ON CONFLICT(owner) DO UPDATE SET endpoint=excluded.endpoint,browser=excluded.browser,
      places=excluded.places,version=excluded.version,expires=excluded.expires`,
      owner,endpoint,browser,JSON.stringify(places),crypto.randomUUID(),Date.now()+LEASE);
    this.db.exec('DELETE FROM native_claims WHERE owner=?',owner);
    this.db.exec('DELETE FROM pairings WHERE owner=?',owner);
    this.db.exec('DELETE FROM tests WHERE owner=?',owner);
    this.track(owner,places);
    await this.schedule();
    return this.status(owner);
  }

  async fetch(request) {
    const op=new URL(request.url).pathname,keys=vapid(this.env);
    if (!keys) return json({error:'Offline'},503);
    if (op==='/key' && request.method==='GET') return json({key:keys.publicKey});
    if (request.method!=='POST' || request.headers.get('content-type')!=='application/json') return reject();
    let body;
    try { body=await boundedJson(request,256000); } catch { return json({error:'Invalid request'},400); }
    if (op==='/connect') return this.connect(body,keys);
    if (!valid(body?.owner)) return reject();
    const owner=await hexHash(body.owner),now=Date.now();
    if (op==='/native' || op==='/activate') return this.native(owner,body,op==='/activate');
    if (op==='/status') return this.status(owner);
    if (op==='/disconnect') {
      this.deleteDevice(owner);
    } else if (op==='/pair' || op==='/sync') {
      let places;
      try { places=await areas(body.areas); } catch { return json({error:'Invalid areas'},400); }
      const device=this.device(owner);
      const old=device ? JSON.parse(device.places) : [];
      for (const place of places) {
        const same=old.find(p=>p.revision===place.revision);
        if (same?.zones) place.zones=same.zones;
      }
      const encoded=JSON.stringify(places);
      if (op==='/pair') {
        if (!valid(body.claimHash) || this.first('SELECT 1 FROM pairings WHERE hash=?',body.claimHash)) return reject();
        if (this.first('SELECT COUNT(*) AS n FROM pairings').n>=1000) return json({error:'Busy'},429);
        this.db.exec(`INSERT INTO pairings VALUES (?,?,?,?,0) ON CONFLICT(owner) DO UPDATE SET
          hash=excluded.hash,places=excluded.places,expires=excluded.expires,sending=0`,
          owner,body.claimHash,encoded,now+300000);
      } else {
        this.db.exec('UPDATE pairings SET places=? WHERE owner=? AND expires>?',encoded,owner,now);
        if (device) {
          const sub=JSON.parse(device.browser);
          const expires=Math.min(now+LEASE,sub.expirationTime??Infinity);
          if (sub.type==='fcm') {
            if (!valid(body.revision)) return json({error:'Missing area revision'},400);
            sub.revision=body.revision;
          }
          const changed=device.places!==encoded || device.browser!==JSON.stringify(sub);
          this.db.exec('UPDATE devices SET places=?,version=?,expires=?,browser=? WHERE owner=?',
            encoded,changed?crypto.randomUUID():device.version,expires,JSON.stringify(sub),owner);
          if (changed) this.track(owner,places);
        }
      }
    } else if (op==='/test') {
      if (!this.device(owner)) return reject();
      const previous=this.first('SELECT requested FROM tests WHERE owner=?',owner);
      if (previous && previous.requested+60000>now) return json({error:'Wait a minute'},429);
      this.db.exec('INSERT OR REPLACE INTO tests VALUES (?,?,?,NULL)',owner,now,now+15000);
    } else return json({},404);
    await this.schedule();
    return this.status(owner);
  }

  async runTests(now,keys) {
    const jobs=this.db.exec('SELECT owner,requested FROM tests WHERE due<=? ORDER BY due LIMIT 4',now).toArray();
    await Promise.all(jobs.map(async ({owner,requested})=>{
      const device=this.device(owner);
      this.db.exec('UPDATE tests SET due=NULL WHERE owner=?',owner);
      if (!device) return;
      let status=0;
      try { status=await this.preview(device,JSON.parse(device.places),keys); } catch { /* Record a failed test. */ }
      if (!this.currentDevice(device)) return;
      if ([404,410].includes(status)) this.deleteDevice(owner,device.version);
      else this.db.exec('UPDATE tests SET result=? WHERE owner=? AND requested=?',status,owner,requested);
    }));
  }

  async lookupZones() {
    // Oldest first. An unavailable NWS point must not block the queue.
    const devices=this.db.exec(`SELECT d.* FROM tracking t JOIN devices d USING(owner)
      WHERE t.lookup<=? ORDER BY t.lookup,owner LIMIT 4`,Date.now()).toArray();
    const jobs=[];
    for (const device of devices) {
      device.places=JSON.parse(device.places);
      for (const p of device.places.filter(p=>!p.zones && !(p.retry>Date.now()))) {
        if (jobs.length===4) break;
        jobs.push((async()=>{
          try {
            const result=await nws('https://api.weather.gov/zones?point='+p.lat.toFixed(4)+','+p.lon.toFixed(4),this.env,512000);
            const zones=[...new Set(result.features.map(f=>f.properties?.id).filter(id=>/^[A-Z]{2}[CZ]\d{3}$/.test(id)))];
            if (!zones.length) throw new Error('Missing zone codes');
            p.zones=zones;
            delete p.retry;
          } catch { p.retry=Date.now()+300000; }
        })());
      }
      if (jobs.length===4) break;
    }
    await Promise.all(jobs);
    for (const device of devices) {
      if (typeof device.places==='string' || !this.currentDevice(device)) continue;
      this.db.exec('UPDATE devices SET places=? WHERE owner=?',JSON.stringify(device.places),device.owner);
      const remaining=device.places.filter(p=>!p.zones).map(p=>p.retry??Date.now());
      this.db.exec('UPDATE tracking SET lookup=? WHERE owner=?',remaining.length?Math.min(...remaining):null,device.owner);
    }
  }

  async fanout(keys) {
    const {warnings,checked}=this.snapshot;
    let cursor=this.get('cursor')??'';
    let budget=40;
    // Bound memory and subrequests, including when many subscribers match
    // the same storm. The next alarm resumes from the first unfinished page.
    for (let page=0;page<8;page++) {
      const devices=this.db.exec(`SELECT * FROM devices WHERE owner>? AND places<>'[]'
        ORDER BY owner LIMIT 32`,cursor).toArray();
      if (!devices.length) break;
      for (const d of devices) d.places=JSON.parse(d.places);
      const end=devices.at(-1).owner;
      const deliveries=this.db.exec('SELECT * FROM deliveries WHERE owner>? AND owner<=?',cursor,end).toArray();
      budget=await this.dispatch(keys,warnings,{devices,deliveries,budget});
      if (budget<0) { this.put('cursor',cursor); return; }
      cursor=end;
      if (devices.length<32) break;
      if (page===7 || !budget) { this.put('cursor',cursor); return; }
    }
    this.put('cursor',null);
    this.put('last',checked);
    this.put('cause',null);
  }

  async alarm() {
    const now=Date.now(),keys=vapid(this.env);
    this.db.exec('DELETE FROM pairings WHERE expires<=?',now);
    this.db.exec('DELETE FROM native_claims WHERE expires<=?',now);
    for (const {owner} of this.db.exec('SELECT owner FROM devices WHERE expires<=?',now).toArray()) this.deleteDevice(owner);
    const due=this.get('next')<=now && this.first('SELECT 1 FROM tracking LIMIT 1');
    if (due) {
      this.put('started',now);
      this.put('next',now+PERIOD);
      this.db.exec('DELETE FROM deliveries WHERE expires<=?',now);
    }
    // Re-arm before network I/O so a timeout cannot stop future checks.
    await this.schedule();
    if (!keys) return;
    try {
      const tests=this.runTests(now,keys);
      await Promise.all([tests,this.checkFeed(due,keys)]);
    } finally { await this.schedule(); }
  }

  async checkFeed(due,keys) {
    try {
      if (due) {
        this.snapshot=null;
        const snapshot=await nws(feed,this.env,16*1024*1024);
        if (Date.parse(snapshot.updated)>Date.now()+60000) throw new Error('Invalid NWS time');
        const checked=Date.now();
        this.snapshot={warnings:mobileWarnings(snapshot.features,checked),checked};
      } else if (this.get('cursor')==null) return;
      // A cold object can resume at the next normal poll without hammering NWS.
      if (!this.snapshot) { this.put('cursor',null); return; }
      await this.fanout(keys);
      if (due) await this.lookupZones();
    } catch (error) {
      this.put('cursor',null);
      const message=String(error?.message??'');
      this.put('cause',/^(NWS HTTP \d{3}|Incomplete NWS response|Body too large or missing|Invalid NWS time)$/.test(message)
        ? message : 'Feed check incomplete');
      console.warn('Watch push feed check incomplete');
    }
  }

  async preview(device,places,keys) {
    // The only test is a fixed, clearly labelled message. Exercise the same
    // intersection check without ever injecting a bulletin into the live feed.
    const point=places[0];
    if (point) {
      const {lon:x,lat:y}=point;
      const hit=matches({polygons:[[[[x-.01,y-.01],[x+.01,y-.01],[x+.01,y+.01],[x-.01,y+.01],[x-.01,y-.01]]]]},places);
      if (!hit.length) throw new Error('Test area did not match');
    }
    return this.send({subscription:JSON.parse(device.browser),payload:{
      test:true,tag:'hookecho-test',expires:Date.now()+60000,area:!!point,
    }},keys);
  }
}

export default {
  async fetch(request,env) {
    const url=new URL(request.url);
    if (['/key','/native','/activate','/pair','/connect','/status','/sync','/disconnect','/test'].includes(url.pathname)) {
      const origin=request.headers.get('origin');
      if (origin && origin!==url.origin) return reject();
      const ip=request.headers.get('CF-Connecting-IP')??'unknown';
      const enrolling=['/native','/activate','/pair','/connect','/test'].includes(url.pathname);
      const limiter=enrolling ? env.ENROLL : env.REQUESTS;
      if (!(await limiter.limit({key:ip+':'+url.pathname})).success) return json({error:'Slow down'},429);
      // Keep the original storage identifier across upgrades to retain existing subscriptions.
      const store=env.WATCH.get(env.WATCH.idFromName('android-pilot'));
      return store.fetch(request);
    }
    if (!['/','/app.js','/sw.js','/icon.png','/style.css'].includes(url.pathname)) return new Response(null,{status:404});
    const result=await env.ASSETS.fetch(request);
    const response=new Response(result.body,result);
    response.headers.set('Content-Security-Policy',"default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'");
    response.headers.set('Referrer-Policy','no-referrer');
    response.headers.set('Cache-Control','no-store');
    response.headers.set('X-Content-Type-Options','nosniff');
    return response;
  },
};
