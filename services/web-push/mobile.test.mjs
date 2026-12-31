import assert from 'node:assert/strict';
import {test} from 'node:test';
import {DatabaseSync} from 'node:sqlite';
import {areas, matches, mobileWarnings} from './areas.mjs';
import {WatchPush} from './mobile.mjs';

const now = Date.now();
const rectangle = (x,y,w,h) => [[x,y],[x+w,y],[x+w,y+h],[x,y+h],[x,y]];
const feature = (coords, changes={}) => ({
  geometry: coords ? {type:'Polygon',coordinates:coords} : null,
  properties: {event:'Flash Flood Warning', status:'Actual', messageType:'Alert', id:'nws-id',
    sent:new Date(now-100).toISOString(),effective:new Date(now-50).toISOString(),
    expires:new Date(now+60000).toISOString(), geocode:{UGC:['TXZ118']}, ...changes}
});
const center = {lat:32,lon:-97,radius:10};
test('radii, edges, holes and dateline match only intersecting watch areas', async () => {
  const saved = await areas([center,{...center,radius:0},{ring:rectangle(-97,31,0.02,2)}]);
  const [narrow] = mobileWarnings([feature([rectangle(-97.01,32.1,0.1,0.01)])],now);
  assert.deepEqual(matches(narrow,saved),[saved[0],saved[2]]);
  const [hole] = mobileWarnings([feature([rectangle(-100,28,8,8),rectangle(-98,31,2,2)])],now);
  assert.deepEqual(matches(hole,saved.slice(0,2)),[]);
  const [island] = mobileWarnings([feature([[[179,49],[-179,49],[-179,51],[179,51],[179,49]]])],now);
  const pacific = await areas([{lon:179.5,lat:50,radius:0},{lon:0,lat:50,radius:0}]);
  assert.deepEqual(matches(island,pacific),pacific.slice(0,1));
});
test('zone fallback, cancelled, expired, future, test and superseded bulletins', async () => {
  const saved = await areas([center]);
  const [zone] = mobileWarnings([feature(null)],now);
  assert.equal(matches(zone,saved).length,0);
  saved[0].zones=['TXZ118'];
  assert.equal(matches(zone,saved).length,1);
  for(const props of [{status:'Test'},{messageType:'Cancel'},{expires:new Date(now).toISOString()},
    {sent:new Date(now+10).toISOString()},{event:'Flood Watch'},{event:'Heat Advisory'}]) {
    assert.equal(mobileWarnings([feature(null,props)],now).length,0);
  }
  assert.equal(mobileWarnings([feature(null),feature(null,{id:'cancel',messageType:'Cancel',references:[{identifier:'nws-id'}]})],now).length,0);
});
test('reject malformed input and remove place names',async()=>{
  for(const input of [[{...center,lat:99}],[{...center,radius:-1}],[{ring:[[1,2]]}],Array(21).fill(center)]) {
    await assert.rejects(areas(input));
  }
  assert.doesNotMatch(JSON.stringify(await areas([{...center,name:'Secret home'}])),/Secret/);
});

import {hexHash} from './worker.mjs';
import routes from './mobile.mjs';

const alpha='a'.repeat(64), beta='b'.repeat(64);
const secret=()=>crypto.randomUUID().replaceAll('-','').repeat(2);
async function setup(t) {
  const db=new DatabaseSync(':memory:');
  const ctx={storage:{setAlarm:time=>{ctx.alarm=time;},deleteAlarm:()=>{ctx.alarm=null;},sql:{exec(query,...params){
    if (/^SELECT/.test(query.trim())) {
      const rows=db.prepare(query).all(...params);
      return {toArray:()=>rows, one:()=>rows[0]};
    }
    if (params.length) db.prepare(query).run(...params); else db.exec(query);
  }}}};
  const env={VAPID_SUBJECT:'mailto:a@example.test',NWS_USER_AGENT:'test',
    VAPID_PUBLIC_KEY:'p'.repeat(87),VAPID_PRIVATE_KEY:'q'.repeat(43)};
  const store=new WatchPush(ctx,env);
  const post=(op,body)=>store.fetch(new Request('https://example.test/'+op,{method:'POST',
    headers:{'content-type':'application/json'},body:JSON.stringify(body)}));
  const keys=await crypto.subtle.generateKey({name:'ECDH',namedCurve:'P-256'},true,['deriveBits']);
  const p256dh=Buffer.from(await crypto.subtle.exportKey("raw",keys.publicKey)).toString("base64url");
  const subscription=id=>({endpoint:'https://fcm.googleapis.com/fcm/send/'+id,keys:{
    auth:Buffer.alloc(16).toString('base64url'),
    p256dh}});
  const pair=async(owner,areas=[center])=>{
    const claim=secret();
    assert.equal((await post('pair',{owner,claimHash:await hexHash(claim),areas})).status,200);
    return claim;
  };
  const connect=(claim,id)=>post('connect',{claim,subscription:subscription(id)});
  const join=async(owner,areas,id=secret())=>assert.equal((await connect(await pair(owner,areas),id)).status,200);
  const status=async owner=>(await post('status',{owner})).json();
  const delivered=[],previews=[];
  const native=globalThis.fetch;
  t.after(()=>{globalThis.fetch=native;db.close();});
  store.confirm=async()=>201;
  store.preview=async device=>{previews.push(device.owner);return 201;};
  store.deliver=async (device,record,state,_old,delivery)=>{
    delivered.push({owner:device.owner,...delivery.payload});
    store.saveDelivery(device,record,JSON.stringify(state),0,0);
  };
  const tick=async features=>{
    store.put('next',Date.now()-1);
    globalThis.fetch=async url=>String(url).includes('/zones?')
      ? Response.json({features:[{properties:{id:String(url).includes('32.0000')?'TXZ118':'OKZ110'}}]})
      : Response.json({features,updated:new Date().toISOString()});
    await store.alarm();
  };
  return {post,store,pair,connect,join,status,tick,delivered,previews,ctx,db};
}

test('independent installs, one-time claims and no browser takeover',async t=>{
  const {post,store,pair,connect,status,ctx,db}=await setup(t);
  assert.equal((await post('status',{owner:'bad'})).status,403);
  assert.equal((await status(alpha)).connected,false);
  assert.equal((await post('test',{owner:alpha})).status,403);
  const expired=await pair(alpha);
  db.exec('UPDATE pairings SET expires=0');
  assert.equal((await connect(expired,'a')).status,403);
  const old=await pair(alpha), a=await pair(alpha), b=await pair(beta,[]);
  assert.equal((await connect(old,'a')).status,403);
  assert.equal((await connect(a,'a')).status,200);
  assert.equal((await connect(a,'a')).status,403);
  assert.equal((await connect(b,'a')).status,409);
  assert.equal((await status(beta)).connected,false);
  assert.equal((await connect(b,'b')).status,200);
  assert.equal((await status(beta)).count,0);
  assert.equal((await status(alpha)).count,1);
  await post('disconnect',{owner:beta});
  assert.equal((await status(alpha)).connected,true);
  assert.ok(ctx.alarm);
  await post('disconnect',{owner:alpha});
  assert.equal(ctx.alarm,null);
  assert.equal(store.device(await hexHash(alpha)),undefined);
});

test('rejected provider or disconnect in flight cannot activate an install',async t=>{
  const {post,connect,pair,status,store}=await setup(t);
  store.confirm=async()=>410;
  assert.equal((await connect(await pair(alpha),'a')).status,502);
  assert.equal((await status(alpha)).connected,false);
  store.confirm=async()=>{await post('disconnect',{owner:alpha});return 201;};
  assert.equal((await connect(await pair(alpha),'a')).status,403);
  assert.equal((await status(alpha)).connected,false);
});

const inside=feature([rectangle(-97.01,32.1,0.1,0.01)]);
test('one shared feed, separate polygon and zone matches, edits, dedup and revocation',async t=>{
  const {post,join,status,tick,delivered,ctx}=await setup(t);
  await join(alpha,[center]);
  await join(beta,[{...center,lat:36}]);
  await tick([feature([rectangle(-115,36,1,1)])]);
  assert.equal(delivered.length,0);
  await tick([inside]);
  await tick([inside]);
  assert.equal(delivered.length,1);
  assert.equal(delivered[0].owner,await hexHash(alpha));
  assert.equal(delivered[0].hazard,'Flash Flood Warning');
  assert.deepEqual(Object.keys(delivered[0].places[0]).sort(),['id','revision']);
  await tick([feature(null,{id:'zone',event:'Winter Storm Warning'})]);
  assert.equal(delivered.length,2);
  assert.equal(delivered[1].owner,await hexHash(alpha));
  assert.equal((await status(alpha)).partial,false);
  await post('sync',{owner:alpha,areas:[]});
  assert.equal((await status(alpha)).checked,0);
  assert.ok(ctx.alarm);
  await post('sync',{owner:beta,areas:[center]});
  await tick([inside]);
  assert.equal(delivered.length,3);
  assert.equal(delivered.at(-1).owner,await hexHash(beta));
});

test('test timers, rate limits, lease expiry and provider revocation are per installation',async t=>{
  const {post,join,status,store,previews,db}=await setup(t);
  await join(alpha,[]);
  await join(beta,[]);
  assert.equal((await post('test',{owner:alpha})).status,200);
  assert.equal((await post('test',{owner:alpha})).status,429);
  assert.equal((await post('test',{owner:beta})).status,200);
  await post('disconnect',{owner:alpha});
  db.exec('UPDATE tests SET due=1');
  await store.alarm();
  assert.deepEqual(previews,[await hexHash(beta)]);
  assert.equal((await status(beta)).test,201);
  assert.equal((await status(alpha)).test,null);
  await join(alpha,[]);
  db.prepare('UPDATE devices SET expires=1 WHERE owner=?').run(await hexHash(alpha));
  await store.alarm();
  assert.equal((await status(alpha)).connected,false);
  assert.equal((await status(beta)).connected,true);
  store.preview=async()=>410;
  db.exec('UPDATE tests SET due=1');
  await store.alarm();
  assert.equal((await status(beta)).connected,false);
});

test('large bursts resume across alarms, with no duplicate push or extra NWS poll',async t=>{
  const {join,tick,store,delivered,ctx}=await setup(t);
  for (let i=0;i<95;i++) await join(secret());
  await tick([inside]);
  assert.ok(delivered.length>0 && delivered.length<=40);
  const next=store.get('next');
  assert.ok(ctx.alarm<next);
  for (let i=0; i<5 && delivered.length<95; i++) await store.alarm();
  assert.equal(store.get('next'),next);
  assert.equal(delivered.length,95);
  assert.equal(new Set(delivered.map(d=>d.owner)).size,95);
});

test('public routes reject third party origins and apply limits before storage', async()=>{
  const req=origin=>new Request('https://example.test/pair',{method:'POST',headers:{origin}});
  assert.equal((await routes.fetch(req('https://elsewhere.test'),{})).status,403);
  const limit=async()=>({success:false});
  assert.equal((await routes.fetch(req('https://example.test'),{REQUESTS:{limit},ENROLL:{limit}})).status,429);
});

test('FCM must prove delivery to this installation before replacing Chrome',async t=>{
  const {store,join,status,post,tick,delivered,db}=await setup(t);
  await join(alpha,[center]);
  const token='a'.repeat(155),request=secret(),revision=secret();
  const start=owner=>post('native',{owner,token,request});
  assert.equal((await start(alpha)).status,503);
  const messages=[];
  store.fcm={send:async (target,data,ttl)=>{
    assert.equal(target,token);
    messages.push({data,ttl});
    return 200;
  }};
  const activate=(owner,proof)=>post('activate',{owner,token,proof,areas:[center],revision});
  assert.equal((await start(alpha)).status,200);
  assert.equal((await status(alpha)).transport,'chrome');
  assert.equal(messages[0].data.request,request);
  const proof=messages[0].data.proof;
  assert.equal((await activate(beta,proof)).status,403);
  assert.equal((await activate(alpha,secret())).status,403);
  assert.equal((await activate(alpha,proof)).status,200);
  assert.equal((await activate(alpha,proof)).status,403);
  assert.equal((await status(alpha)).transport,'fcm');
  assert.equal((await start(beta)).status,409);
  assert.equal((await post('sync',{owner:alpha,areas:[]})).status,400);
  await tick([inside]);
  assert.equal(delivered.length,1);
  const sub=JSON.parse(store.device(await hexHash(alpha)).browser);
  await store.send({subscription:sub,payload:delivered[0]},null);
  assert.equal(messages[1].data.kind,'warning');
  assert.equal(messages[1].data.revision,revision);
  assert.equal(messages[1].data.place,'0');
  assert.equal(messages[1].data.event,'Flash Flood Warning');
  assert.ok(messages[1].ttl<=60);
  assert.doesNotMatch(JSON.stringify(messages[1]),/latitude|longitude|token|owner/);
  await WatchPush.prototype.preview.call(store,store.device(await hexHash(alpha)),[],null);
  assert.equal(messages[2].data.kind,'test');
  await post('disconnect',{owner:alpha});
  assert.equal((await start(beta)).status,200);
  db.exec('UPDATE native_claims SET expires=0');
  assert.equal((await activate(beta,messages.at(-1).data.proof)).status,403);
  assert.equal((await status(beta)).connected,false);
});

test('failed FCM proof preserves Chrome and disconnect invalidates pending native enrollment',async t=>{
  const {store,join,status,post}=await setup(t);
  await join(alpha,[]);
  const token='t'.repeat(150),request=secret();
  let proof;
  store.fcm={send:async(_,data)=>{proof=data.proof;return 410;}};
  assert.equal((await post('native',{owner:alpha,token,request})).status,502);
  const activate=()=>post('activate',{owner:alpha,token,proof,revision:secret(),areas:[]});
  assert.equal((await activate()).status,403);
  assert.equal((await status(alpha)).transport,'chrome');
  store.fcm.send=async(_,data)=>{proof=data.proof;return 200;};
  await post('native',{owner:alpha,token,request});
  await post('disconnect',{owner:alpha});
  assert.equal((await activate()).status,403);
  assert.equal((await status(alpha)).connected,false);
});
