import {enrollmentAdmins,registeredClient,registryStorageFetch} from './registry.mjs';
const prefix='/decision/v1';
const models={sprite:'typesafe/jev-1.14',relay:'typesafe/jev-1.13'};
const json=(v,status=200)=>Response.json(v,{status,headers:{'cache-control':'no-store'}});
const fail=(status,error)=>json({error},status);
const digest=async v=>Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(v))),x=>x.toString(16).padStart(2,'0')).join('');
// A long-lived Neo installation identity is presented only to /token.
// Decisions use one-hour, HMAC-authenticated, scope-bound session credentials.
const hexKey=v=>typeof v==='string'&&/^[a-f0-9]{64}$/.test(v);
const b64=v=>btoa(String.fromCharCode(...v)).replace(/\+/g,'-').replace(/\//g,'_').replace(/=+$/,'');
const bytes=s=>Uint8Array.from(atob(s.replace(/-/g,'+').replace(/_/g,'/')+'='.repeat((4-s.length%4)%4)),c=>c.charCodeAt(0));
async function signingKey(env){
 const secret=env.DECISION_SIGNING_KEY;
 if(!hexKey(secret))throw Error('signing_not_configured');
 const raw=Uint8Array.from(secret.match(/../g),h=>parseInt(h,16));
 return crypto.subtle.importKey('raw',raw,{name:'HMAC',hash:'SHA-256'},false,['sign','verify']);
}
async function mint(env,clientHash,scope){
 const now=Math.floor(Date.now()/1000);
 const payload=b64(new TextEncoder().encode(JSON.stringify({v:1,cid:clientHash,scope,iat:now,exp:now+3600})));
 const base='v1.'+payload;
 const sig=b64(new Uint8Array(await crypto.subtle.sign('HMAC',await signingKey(env),new TextEncoder().encode(base))));
 return {access_token:base+'.'+sig,token_type:'Bearer',expires_in:3600,scope};
}
async function verifySession(env,token,scope,clients){
 if(typeof token!=='string'||token.length>1024)return null;
 const parts=token.split('.');
 if(parts.length!==3||parts[0]!=='v1'||!/^[A-Za-z0-9_-]+$/.test(parts[1])||!/^[A-Za-z0-9_-]+$/.test(parts[2]))return null;
 try{
  const valid=await crypto.subtle.verify('HMAC',await signingKey(env),bytes(parts[2]),new TextEncoder().encode('v1.'+parts[1]));
  if(!valid)return null;
  const obj=JSON.parse(new TextDecoder().decode(bytes(parts[1])));
  const now=Math.floor(Date.now()/1000);
  if(obj.v!==1||obj.scope!==scope||!hexKey(obj.cid)||!Number.isSafeInteger(obj.iat)||!Number.isSafeInteger(obj.exp)||obj.iat>now+60||obj.exp<=now||obj.exp>obj.iat+3600)return null;
  const client=await registeredClient(env,obj.cid,clients);
  return client?.scopes?.includes(scope)?client:null;
 }catch{return null}
}
function registry(env){const value=JSON.parse(env.DECISION_CLIENTS??'{}');if(!value||typeof value!=='object'||Array.isArray(value))throw Error();return value;}
export class DecisionQuota {
 constructor(ctx){this.storage=ctx.storage}
 async fetch(req){if(req.headers.get('X-Neo-Registry-Op')?.startsWith('/registry/')||new URL(req.url).pathname.startsWith('/registry/'))return registryStorageFetch(this.storage,req);const {id}=await req.json();const day=new Date().toISOString().slice(0,10);return this.storage.transaction(async tx=>{let q=await tx.get('quota');if(q?.day!==day)q={day,total:0,clients:{}};if(q.total>=1000||(q.clients[id]??0)>=200)return fail(429,'daily_limit');q.total++;q.clients[id]=(q.clients[id]??0)+1;await tx.put('quota',q);return json({ok:true});});}
}
async function body(req){const reader=req.body?.getReader();if(!reader)throw Error();let len=0;const chunks=[];for(;;){const {done,value}=await reader.read();if(done)break;len+=value.length;if(len>32768){await reader.cancel();throw Error()}chunks.push(value)}const data=new Uint8Array(len);let at=0;for(const c of chunks){data.set(c,at);at+=c.length}return JSON.parse(new TextDecoder().decode(data))}
export function validate(b,scope){if(!b||typeof b!=='object'||Array.isArray(b)||Object.keys(b).some(k=>!['model','state','questions'].includes(k))||!b.state||typeof b.state!=='object'||Array.isArray(b.state)||!b.questions||typeof b.questions!=='object'||Array.isArray(b.questions))throw Error();const names=Object.keys(b.questions);if(scope==='sprite'?(names.length!==3||!['gesture','destination','arrival'].every(k=>names.includes(k))):(names.length!==1||names[0]!=='decision'))throw Error();for(const q of Object.values(b.questions)){if(q?.type!=='choice'||typeof q.instructions!=='string'||q.instructions.length>4000||!q.criteria||typeof q.criteria!=='object'||Array.isArray(q.criteria)||Object.keys(q).some(k=>!['type','instructions','criteria'].includes(k)))throw Error();const choices=Object.entries(q.criteria);if(!choices.length||choices.length>64||choices.some(([k,v])=>!k||k.length>128||typeof v!=='string'||v.length>2000))throw Error()}return {model:models[scope],state:b.state,questions:b.questions}}
export async function handle(req,env,fetcher=(...args)=>fetch(...args)) {
 const path=new URL(req.url).pathname;
 if(path===prefix+'/health'&&req.method==='GET'){
  const ready=Boolean(env.DECISION_CLIENTS&&env.OPENROUTER_SHARED&&env.QUOTA&&hexKey(env.DECISION_SIGNING_KEY));
  return json({status:ready?'ready':'unconfigured',enrollmentEnabled:!!env.DECISION_ENROLL_ADMINS},ready?200:503);
 }
 if(req.method!=='POST'||![prefix+'/token',prefix+'/decisions',prefix+'/invite',prefix+'/enroll',prefix+'/revoke',prefix+'/devices'].includes(path))return fail(404,'not_found');
 // One-time invitation authorization is owner-only: only hashes explicitly
 // listed in DECISION_ENROLL_ADMINS can register or revoke device identities.
 if([prefix+'/invite',prefix+'/revoke',prefix+'/devices',prefix+'/enroll'].includes(path)){
  const presented=req.headers.get('authorization')?.match(/^Bearer ([a-f0-9]{64})$/)?.[1];
  if(!presented)return fail(401,'unauthorized');
  let input;
  try{input=await body(req)}catch{return fail(400,'invalid_request')}
  if(!input||typeof input!=='object'||Array.isArray(input))return fail(400,'invalid_request');
  const store=env.QUOTA.get(env.QUOTA.idFromName('global'));
  if(path===prefix+'/enroll'){
   if(Object.keys(input).sort().join(',')!=='keyHash'||typeof input.keyHash!=='string'||!/^[a-f0-9]{64}$/.test(input.keyHash))return fail(400,'invalid_claim');
   return store.fetch('https://quota.internal/registry/claim',{method:'POST',headers:{'X-Neo-Registry-Op':'/registry/claim'},body:JSON.stringify({invite:presented,keyHash:input.keyHash})});
  }
  let admins,registered;
  try{admins=enrollmentAdmins(env);registered=registry(env)}catch{return fail(503,'configuration_error')}
  const hash=await digest(presented);
  const admin=admins[hash];
  if(!admin||!registered[hash])return fail(403,'forbidden');
  if(path===prefix+'/invite'){
   if(Object.keys(input).sort().join(',')!=='label')return fail(400,'invalid_invitation');
   return store.fetch('https://quota.internal/registry/invite',{method:'POST',headers:{'X-Neo-Registry-Op':'/registry/invite'},body:JSON.stringify({owner:admin.owner,label:input.label,maxDevices:admin.maxDevices})});
  }
  if(path===prefix+'/devices'){
   if(Object.keys(input).length!==0)return fail(400,'invalid_request');
   return store.fetch('https://quota.internal/registry/list',{method:'POST',headers:{'X-Neo-Registry-Op':'/registry/list'},body:JSON.stringify({owner:admin.owner})});
  }
  if(Object.keys(input).sort().join(',')!=='label')return fail(400,'invalid_revoke');
  return store.fetch('https://quota.internal/registry/revoke',{method:'POST',headers:{'X-Neo-Registry-Op':'/registry/revoke'},body:JSON.stringify({owner:admin.owner,label:input.label})});
 }

 const scope=req.headers.get('x-neo-decision-scope');
 if(!Object.hasOwn(models,scope))return fail(403,'forbidden');
 let clients;
 try{clients=registry(env)}catch{return fail(503,'configuration_error')}
 const bearer=req.headers.get('authorization')?.match(/^Bearer (.{1,1024})$/)?.[1];
 if(!bearer)return fail(401,'unauthorized');
 let client;
 if(path===prefix+'/token'){
  // The root API credential is never accepted at the inference endpoint.
  if(!hexKey(bearer))return fail(401,'unauthorized');
  client=await registeredClient(env,await digest(bearer),clients);
  if(!client?.scopes?.includes(scope)||!/^[a-zA-Z0-9_-]{1,64}$/.test(client.id))return fail(403,'forbidden');
  try{return json(await mint(env,await digest(bearer),scope))}catch{return fail(503,'configuration_error')}
 }
 client=await verifySession(env,bearer,scope,clients);
 // Only during a controlled in-place rollout. Remove this secret after clients
 // are upgraded: the permanent root credential must not authorize inference.
 if(!client&&env.DECISION_ALLOW_LEGACY==='1'&&hexKey(bearer))client=await registeredClient(env,await digest(bearer),clients);
 if(!client||!client.scopes?.includes(scope)||!/^[a-zA-Z0-9_-]{1,64}$/.test(client.id))return fail(401,'unauthorized');
 let input;
 try{input=validate(await body(req),scope)}catch{return fail(400,'invalid_decision')}
 let key;
 try{key=await env.OPENROUTER_SHARED.get();if(!/^[A-Za-z0-9._~+/-]+=*$/.test(key))throw Error()}catch{return fail(503,'provider_unavailable')}
 const quota=await env.QUOTA.get(env.QUOTA.idFromName('global')).fetch('https://quota.internal/',{method:'POST',body:JSON.stringify({id:client.id})});
 if(!quota.ok)return fail(quota.status,'quota_unavailable');
 try{
  const r=await fetcher('https://openrouter.ai/api/alpha/decisions',{method:'POST',redirect:'manual',headers:{authorization:'Bearer '+key,'content-type':'application/json'},body:JSON.stringify(input),signal:AbortSignal.timeout(10000)});
  if(!r.ok)return fail(502,'provider_failed');
  const v=await r.json();
  if(!v?.answers||typeof v.answers!=='object')return fail(502,'invalid_provider_result');
  for(const [name,a] of Object.entries(v.answers)){
   if(!Object.hasOwn(input.questions,name)||a?.type!=='choice'||!Object.hasOwn(input.questions[name].criteria,a.choice)||typeof a.confidence!=='number'||a.confidence<0||a.confidence>1)return fail(502,'invalid_provider_result');
  }
  const out={answers:v.answers,model:input.model};
  if(v.usage&&typeof v.usage==='object')out.usage=v.usage;
  return json(out);
 }catch{return fail(502,'provider_failed')}
}
export default {fetch:(req,env)=>handle(req,env)};
