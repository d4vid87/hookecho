import {SignJWT, importPKCS8} from 'jose';

const oauth='https://oauth2.googleapis.com/token';
const scope='https://www.googleapis.com/auth/firebase.messaging';

// Keep credentials and short-lived access tokens in the Worker. Neither
// registration tokens nor provider error bodies belong in response logs.
export class FcmSender {
  static fromSecret(secret) {
    if (!secret) return null;
    try {
      const {project_id,client_email,private_key}=JSON.parse(secret);
      if (!/^[a-z][a-z0-9-]{4,28}[a-z0-9]$/.test(project_id??'') ||
          !client_email?.endsWith('@'+project_id+'.iam.gserviceaccount.com') ||
          !private_key?.startsWith('-----BEGIN PRIVATE KEY-----')) return null;
      return new FcmSender(project_id,client_email,private_key);
    } catch { return null; }
  }

  // Workers rejects unbound platform functions called as methods of this sender.
  constructor(project,email,key,fetcher=(url,init)=>fetch(url,init)) {
    this.project=project;
    this.email=email;
    this.key=key;
    this.fetcher=fetcher;
  }

  async authorize() {
    const iat=Math.floor(Date.now()/1000);
    const assertion=await new SignJWT({scope}).setProtectedHeader({alg:'RS256'})
      .setIssuer(this.email).setAudience(oauth).setIssuedAt(iat).setExpirationTime(iat+3600)
      .sign(await importPKCS8(this.key,'RS256'));
    const result=await this.fetcher(oauth,{method:'POST',redirect:'error',signal:AbortSignal.timeout(7000),
      body:new URLSearchParams({grant_type:'urn:ietf:params:oauth:grant-type:jwt-bearer',assertion})});
    if (!result.ok) throw new Error('FCM authorization failed');
    const data=await result.json();
    if (typeof data.access_token!=='string' || !(data.expires_in>60)) throw new Error('Invalid FCM authorization');
    this.access=data.access_token;
    this.refresh=(iat+Number(data.expires_in)-60)*1000;
    return this.access;
  }

  async send(token,data,ttl) {
    if (!this.access || Date.now()>=this.refresh) {
      this.authorizing??=this.authorize().finally(()=>{this.authorizing=null;});
      await this.authorizing;
    }
    const result=await this.fetcher('https://fcm.googleapis.com/v1/projects/'+this.project+'/messages:send',{
      method:'POST',redirect:'error',signal:AbortSignal.timeout(8000),
      headers:{authorization:'Bearer '+this.access,'content-type':'application/json'},
      body:JSON.stringify({message:{token,data,android:{
        priority:data.kind==='verify'?'NORMAL':'HIGH',ttl:ttl+'s',restricted_package_name:'io.hookecho.HookEcho',
      }}}),
    });
    if (result.ok) return result.status;
    if (result.status===401) this.access=null;
    // A project-level 404 is an operational issue. Only remove a device if
    // FCM specifically identifies the registration as unregistered.
    if (result.status===404 || result.status===410) {
      const body=await result.json().catch(()=>null);
      if (body?.error?.details?.some(d=>d['@type']==='type.googleapis.com/google.firebase.fcm.v1.FcmError'
          && d.errorCode==='UNREGISTERED')) return 410;
      return 503;
    }
    return result.status;
  }
}

export function sendNative(sender,{subscription,payload},now=Date.now()) {
  const ttl=Math.min(90,Math.floor((payload.expires-now)/1000));
  if (!sender || ttl<1) return 503;
  const data={until:String(now+ttl*1000),revision:subscription.revision};
  if (payload.test) {
    Object.assign(data,{kind:'test',area:String(!!payload.area)});
  } else {
    Object.assign(data,{kind:'warning',event:payload.hazard,change:payload.change,
      bulletin:payload.bulletin,place:payload.places[0].id,expires:String(payload.expires)});
  }
  return sender.send(subscription.token,data,ttl);
}
