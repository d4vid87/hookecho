import assert from 'node:assert/strict';
import {test} from 'node:test';
import {exportPKCS8, generateKeyPair, jwtVerify} from 'jose';
import {FcmSender, sendNative} from './fcm.mjs';

test('FCM HTTP v1 uses a scoped short-lived server credential and a data-only app message',async()=>{
  assert.equal(FcmSender.fromSecret('bad credentials'),null);
  const keys=await generateKeyPair('RS256',{extractable:true});
  const email='sender@hookecho-test.iam.gserviceaccount.com';
  const sender=FcmSender.fromSecret(JSON.stringify({
    project_id:'hookecho-test',client_email:email,private_key:await exportPKCS8(keys.privateKey),
  }));
  let authorized=0;
  const messages=[];
  const oauth='https://oauth2.googleapis.com/token';
  sender.fetcher=async(url,init)=>{
    assert.equal(init.redirect,'error');
    if (url===oauth) {
      authorized++;
      const {payload}=await jwtVerify(init.body.get('assertion'),keys.publicKey,{issuer:email,audience:oauth,algorithms:['RS256']});
      assert.equal(payload.scope,'https://www.googleapis.com/auth/firebase.messaging');
      assert.ok(payload.exp-payload.iat<=3600);
      return Response.json({access_token:'example',expires_in:3600});
    }
    assert.equal(url,'https://fcm.googleapis.com/v1/projects/hookecho-test/messages:send');
    assert.equal(init.headers.authorization,'Bearer example');
    const {message}=JSON.parse(init.body);
    assert.equal(message.notification,undefined);
    assert.equal(message.android.restricted_package_name,'io.hookecho.HookEcho');
    assert.ok(Object.values(message.data).every(value=>typeof value==='string'));
    messages.push(message);
    return Response.json({name:'message-id'});
  };
  const request={subscription:{type:'fcm',token:'mock-registration',revision:'abc'},payload:{
    test:true,area:true,expires:120000,
  }};
  await Promise.all([sendNative(sender,request,1),sendNative(sender,request,1)]);
  assert.equal(authorized,1);
  assert.equal(messages.length,2);
  assert.equal(messages[0].android.priority,'HIGH');
  assert.equal(messages[0].android.ttl,'90s');
  assert.equal(messages[0].data.kind,'test');
  assert.equal(messages[0].data.area,'true');
  await sender.send('mock-registration',{kind:'verify'},60);
  assert.equal(messages.at(-1).android.priority,'NORMAL');
  await sendNative(sender,request,120001);
  assert.equal(messages.length,3);
  sender.fetcher=async()=>Response.json({}, {status:404});
  assert.equal(await sendNative(sender,request,1),503);
  sender.fetcher=async()=>Response.json({error:{details:[{
    '@type':'type.googleapis.com/google.firebase.fcm.v1.FcmError',errorCode:'UNREGISTERED',
  }]}},{status:404});
  assert.equal(await sendNative(sender,request,1),410);
});

test('the Workers fetch function never receives FcmSender as its receiver',async t=>{
  const keys=await generateKeyPair('RS256',{extractable:true});
  const calls=[];
  t.mock.method(globalThis,'fetch',function(url){
    assert.ok(this===undefined || this===globalThis,'Workers rejects a foreign fetch receiver');
    calls.push(new URL(url).hostname);
    return calls.length===1 ? Response.json({access_token:'example',expires_in:3600}) : Response.json({});
  });
  const active=new FcmSender('hookecho-test','sender@hookecho-test.iam.gserviceaccount.com',
    await exportPKCS8(keys.privateKey));
  assert.equal(await active.send('test-token',{kind:'verify'},60),200);
  assert.deepEqual(calls,['oauth2.googleapis.com','fcm.googleapis.com']);
});
