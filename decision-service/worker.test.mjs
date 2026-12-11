import {test} from 'node:test';
import assert from 'node:assert/strict';
import {handle,validate,DecisionQuota} from './worker.mjs';
const token='a'.repeat(64), other='b'.repeat(64), signing='c'.repeat(64);
const hash=Buffer.from(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(token))).toString('hex');
const input={model:'arbitrary',state:{status:'idle'},questions:{decision:{type:'choice',instructions:'choose',criteria:{route_1:'a',route_2:'b'}}}};
const env={DECISION_CLIENTS:JSON.stringify({[hash]:{id:'test',scopes:['relay','sprite']}}),DECISION_SIGNING_KEY:signing,OPENROUTER_SHARED:{get:async()=> 'test-key'},QUOTA:{idFromName:x=>x,get:()=>({fetch:async()=>Response.json({ok:true})})}};
function req(path,t,scope='relay',b=null){return new Request('https://api.qili2.com/decision/v1/'+path,{method:'POST',headers:{authorization:'Bearer '+t,'x-neo-decision-scope':scope},...(b?{body:JSON.stringify(b)}:{})})}
async function session(scope='relay'){const res=await handle(req('token',token,scope),env);assert.equal(res.status,200);const v=await res.json();assert.equal(v.expires_in,3600);assert.equal(v.scope,scope);assert.match(v.access_token,/^v1\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/);return v.access_token}
const response=()=>Response.json({answers:{decision:{type:'choice',choice:'route_1',confidence:.9}},secret:'never'});
test('registered Neo API key only mints short lived, scoped session',async()=>{
 const access=await session();
 assert.equal((await handle(req('decisions',token,'relay',input),env)).status,401,'root API key cannot call inference');
 assert.equal((await handle(req('decisions',access,'sprite',input),env)).status,401,'scope does not transfer');
 assert.equal((await handle(req('token',other),env)).status,403,'unregistered key rejected');
 assert.equal((await handle(req('token','not-a-neo-key'),env)).status,401);
});
test('signed session selects pinned model and never reveals provider key',async()=>{
 const access=await session();
 const result=await handle(req('decisions',access,'relay',input),env,async(url,o)=>{
  assert.equal(url,'https://openrouter.ai/api/alpha/decisions');
  assert.equal(JSON.parse(o.body).model,'typesafe/jev-1.13');
  assert.equal(o.headers.authorization,'Bearer test-key');
  return response();
 });
 assert.equal(result.status,200);assert.equal((await result.json()).secret,undefined);
});
test('tampering, revocation and expired scope all fail before upstream',async()=>{
 const access=await session();const no=()=>assert.fail('upstream must not run');
 const parts=access.split('.');parts[1]=parts[1].slice(0,-1)+(parts[1].endsWith('A')?'B':'A');
 assert.equal((await handle(req('decisions',parts.join('.'),'relay',input),env,no)).status,401);
 assert.equal((await handle(req('decisions',access,'relay',input),{...env,DECISION_CLIENTS:'{}'},no)).status,401,'registry revocation is immediate');
 assert.equal((await handle(req('decisions',access,'relay',{...input,questions:{}}),env,no)).status,400);
 assert.equal((await handle(req('decisions',other,'relay',input),env,no)).status,401);
 const unexpired=JSON.parse(Buffer.from(access.split('.')[1],'base64url').toString());
 unexpired.iat-=7200;unexpired.exp-=7200;
 const content='v1.'+Buffer.from(JSON.stringify(unexpired)).toString('base64url');
 const raw=Buffer.from(signing,'hex');
 const signingKey=await crypto.subtle.importKey('raw',raw,{name:'HMAC',hash:'SHA-256'},false,['sign']);
 const signature=Buffer.from(await crypto.subtle.sign('HMAC',signingKey,new TextEncoder().encode(content))).toString('base64url');
 assert.equal((await handle(req('decisions',content+'.'+signature,'relay',input),env,no)).status,401,'validly signed expired token rejected');
});
test('token endpoint requires signing secret',async()=>{
 assert.equal((await handle(req('token',token),{...env,DECISION_SIGNING_KEY:undefined})).status,503);
});
test('quota is transactional and stops at limit',async()=>{let value;const obj=new DecisionQuota({storage:{transaction:f=>f({get:async()=>value,put:async(k,v)=>{value=v}})}});for(let i=0;i<200;i++)assert.equal((await obj.fetch(new Request('https://quota.internal/',{method:'POST',body:JSON.stringify({id:'test'})}))).status,200);assert.equal((await obj.fetch(new Request('https://quota.internal/',{method:'POST',body:JSON.stringify({id:'test'})}))).status,429)});
test('reject unlisted response choice',async()=>assert.equal((await handle(req('decisions',await session(),'relay',input),env,async()=>Response.json({answers:{decision:{type:'choice',choice:'other',confidence:1}}}))).status,502));
test('legacy authentication is opt-in only for controlled rollout',async()=>{const res=await handle(req('decisions',token,'relay',input),{...env,DECISION_ALLOW_LEGACY:'1'},async()=>response());assert.equal(res.status,200);assert.equal((await handle(req('decisions',token,'relay',input),env)).status,401)});
