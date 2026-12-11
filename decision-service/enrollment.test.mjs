import {test} from 'node:test';
import assert from 'node:assert/strict';
import {handle,DecisionQuota} from './worker.mjs';
import {sha256} from './registry.mjs';

const master='a'.repeat(64);
const child='b'.repeat(64);
const masterHash=await sha256(master);
const childHash=await sha256(child);
const url='https://api.qili2.com/decision/v1/';
const body={state:{status:'idle'},questions:{decision:{type:'choice',instructions:'Pick eligible',criteria:{route_1:'first',route_2:'second'}}}};
function fresh(){
 const values=new Map();
 const storage={
  get:async k=>values.get(k),
  put:async(k,v)=>{values.set(k,structuredClone(v))},
  delete:async k=>values.delete(k),
  transaction:async fn=>fn(storage)
 };
 const quota=new DecisionQuota({storage});
 const env={
  DECISION_CLIENTS:JSON.stringify({[masterHash]:{id:'master',scopes:['sprite','relay']}}),
  DECISION_ENROLL_ADMINS:JSON.stringify({[masterHash]:{owner:'personal',maxDevices:2}}),
  DECISION_SIGNING_KEY:'c'.repeat(64),
  OPENROUTER_SHARED:{get:async()=> 'test-provider-key'},
  QUOTA:{idFromName:name=>name,get:()=>({fetch:(url,options)=>quota.fetch(new Request(url,options))})}
 };
 return {env,values};
}
const request=(route,token,obj={},scope)=>new Request(url+route,{method:'POST',headers:{
 authorization:'Bearer '+token,'content-type':'application/json',
 ...(scope?{'x-neo-decision-scope':scope}:{})
},body:JSON.stringify(obj)});
test('registered owner invites and device claims only its hash',async()=>{
 const {env}=fresh();
 const invitation=await handle(request('invite',master,{label:'home98'}),env);
 assert.equal(invitation.status,200);
 const {invite,expires_in}=await invitation.json();
 assert.equal(expires_in,600);assert.match(invite,/^[a-f0-9]{64}$/);
 const claimed=await handle(request('enroll',invite,{keyHash:childHash}),env);
 assert.equal(claimed.status,200);
 assert.deepEqual(await claimed.json(),{enrolled:true,id:'personal-home98',label:'home98'});
 const tokenResult=await handle(request('token',child,{},'relay'),env);
 assert.equal(tokenResult.status,200);
 const access=(await tokenResult.json()).access_token;
 const chosen=await handle(request('decisions',access,body,'relay'),env,async()=>Response.json({answers:{decision:{type:'choice',choice:'route_1',confidence:.8}}}));
 assert.equal(chosen.status,200);
 const devices=await handle(request('devices',master,{}),env);
 assert.deepEqual((await devices.json()).devices,['home98']);
 // Retrying an uncertain network result is idempotent only for the same key.
 assert.equal((await handle(request('enroll',invite,{keyHash:childHash}),env)).status,200);
 assert.equal((await handle(request('enroll',invite,{keyHash:await sha256('other')}),env)).status,409);
 const revoked=await handle(request('revoke',master,{label:'home98'}),env);
 assert.equal(revoked.status,200);
 assert.equal((await handle(request('token',child,{},'relay'),env)).status,403);
 assert.equal((await handle(request('decisions',access,body,'relay'),env)).status,401);
 assert.equal((await handle(request('enroll',invite,{keyHash:childHash}),env)).status,409,'revoked identity cannot be reanimated by replay');
});
test('unregistered user cannot invite/revoke and invitations are single-user',async()=>{
 const {env}=fresh();const bad='e'.repeat(64);
 assert.equal((await handle(request('invite',bad,{label:'work'}),env)).status,403);
 assert.equal((await handle(request('revoke',bad,{label:'work'}),env)).status,403);
 assert.equal((await handle(request('enroll',bad,{keyHash:childHash}),env)).status,401);
 assert.equal((await handle(request('invite',master,{label:'UPPER'}),env)).status,400);
 assert.equal((await handle(request('invite',master,{label:'work',extra:true}),env)).status,400);
 const invitation=await handle(request('invite',master,{label:'work'}),env);
 const invite=(await invitation.json()).invite;
 assert.equal((await handle(request('enroll',invite,{keyHash:'broken'}),env)).status,400);
 assert.equal((await handle(request('enroll',invite,{keyHash:childHash,extra:'x'}),env)).status,400);
 assert.equal((await handle(request('enroll',invite,{keyHash:childHash}),env)).status,200);
 assert.equal((await handle(request('invite',master,{label:'work'}),env)).status,409);
});
test('per-owner quota enforces max devices; signed session is scope-limited',async()=>{
 const {env,values}=fresh();
 for(const [label,key] of [['work',child],['home98','d'.repeat(64)]]){
  const invitation=await handle(request('invite',master,{label}),env);
  assert.equal(invitation.status,200);
  const invite=(await invitation.json()).invite;
  assert.equal((await handle(request('enroll',invite,{keyHash:await sha256(key)}),env)).status,200);
 }
 assert.equal((await handle(request('invite',master,{label:'third'}),env)).status,429);
 const t=await handle(request('token',child,{},'relay'),env);
 const access=(await t.json()).access_token;
 assert.equal((await handle(request('decisions',access,body,'sprite'),env)).status,401);
 const unauthToken=await handle(request('token',child,{},'enroll'),env);
 assert.equal(unauthToken.status,403);
});
test('expired invitation cannot register; no enroll admin means deny',async()=>{
 const {env,values}=fresh();
 const res=await handle(request('invite',master,{label:'old'}),env);
 const invite=(await res.json()).invite;
 const hash=await sha256(invite);
 const record=values.get('ticket:'+hash);
 record.expires=Date.now()-1;
 assert.equal((await handle(request('enroll',invite,{keyHash:childHash}),env)).status,401);
 const missing={...env,DECISION_ENROLL_ADMINS:undefined};
 assert.equal((await handle(request('invite',master,{label:'notallowed'}),missing)).status,403);
});

test('outstanding invitations cannot exceed device cap when claimed',async()=>{
 const {env}=fresh();
 const invites=[];
 for(const label of ['first','second','third']){
  const r=await handle(request('invite',master,{label}),env);
  assert.equal(r.status,200);invites.push((await r.json()).invite);
 }
 for(let i=0;i<2;i++)assert.equal((await handle(request('enroll',invites[i],{keyHash:await sha256('device-'+i)}),env)).status,200);
 assert.equal((await handle(request('enroll',invites[2],{keyHash:await sha256('device-2')}),env)).status,429);
});
