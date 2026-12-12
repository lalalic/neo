import {test} from 'node:test';import assert from 'node:assert/strict';import {handle,validate,DecisionQuota} from './worker.mjs';
const token='a'.repeat(64);const hash=Buffer.from(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(token))).toString('hex');const input={model:'arbitrary',state:{status:'idle'},questions:{decision:{type:'choice',instructions:'choose',criteria:{route_1:'a',route_2:'b'}}}};const env={DECISION_CLIENTS:JSON.stringify({[hash]:{id:'test',scopes:['relay']}}),OPENROUTER_SHARED:{get:async()=> 'test-key'},QUOTA:{idFromName:x=>x,get:()=>({fetch:async()=>Response.json({ok:true})})}};const req=(t=token,scope='relay',b=input)=>new Request('https://api.qili2.com/decision/v1/decisions',{method:'POST',headers:{authorization:'Bearer '+t,'x-neo-decision-scope':scope},body:JSON.stringify(b)});
test('model pinned, typed response, key server side',async()=>{const result=await handle(req(),env,async(url,o)=>{assert.equal(url,'https://openrouter.ai/api/alpha/decisions');assert.equal(JSON.parse(o.body).model,'typesafe/jev-1.13');assert.equal(o.headers.authorization,'Bearer test-key');return Response.json({answers:{decision:{type:'choice',choice:'route_1',confidence:.9}},secret:'never'})});assert.equal(result.status,200);assert.equal((await result.json()).secret,undefined)});
test('reject auth, scope and malformed choices before upstream',async()=>{const no=()=>assert.fail('upstream called');assert.equal((await handle(req('bad'),env,no)).status,401);assert.equal((await handle(req('b'.repeat(64)),env,no)).status,403);assert.equal((await handle(req(token,'sprite'),env,no)).status,403);assert.equal((await handle(req(token,'relay',{...input,questions:{}}),env,no)).status,400)});
test('legacy quota Durable Object is inert and never writes counts',async()=>{
 const storage={transaction:()=>assert.fail('no quota storage allowed')};
 const legacy=new DecisionQuota({storage});
 for(let i=0;i<210;i++){
  const r=await legacy.fetch(new Request('https://quota.internal/',{method:'POST',body:JSON.stringify({id:'test'})}));
  assert.equal(r.status,200);
 }
});
test('authorized decisions never consult quota binding even if it fails closed',async()=>{
 let calls=0;
 const noQuota={...env,QUOTA:{idFromName:()=>assert.fail('legacy quota must never be consulted')}};
 const provider=async()=>{calls++;return Response.json({answers:{decision:{type:'choice',choice:'route_1',confidence:0.95}}})};
 for(let i=0;i<2;i++){
  const r=await handle(req(),noQuota,provider);
  assert.equal(r.status,200);
  assert.equal((await r.json()).model,'typesafe/jev-1.13');
 }
 assert.equal(calls,2);
 const withoutBinding={DECISION_CLIENTS:env.DECISION_CLIENTS,OPENROUTER_SHARED:env.OPENROUTER_SHARED};
 assert.equal((await handle(new Request('https://api.qili2.com/decision/v1/health'),withoutBinding)).status,200);
});
test('reject unlisted response choice',async()=>assert.equal((await handle(req(),env,async()=>Response.json({answers:{decision:{type:'choice',choice:'other',confidence:1}}}))).status,502));

test('only direct scoped decisions endpoint remains',async()=>{
 const no=()=>assert.fail('upstream not called');
 for (const path of ['/decision/v1/token','/decision/v1/invite','/decision/v1/enroll','/decision/v1/devices','/decision/v1/revoke']){
  const r=await handle(new Request('https://api.qili2.com'+path,{method:'POST',headers:{authorization:'Bearer '+token,'x-neo-decision-scope':'relay'},body:'{}'}),env,no);
  assert.equal(r.status,404,path);
 }
});
test('revocation by allowlist removal immediately blocks key',async()=>{
 const no=()=>assert.fail('upstream not called');
 const r=await handle(req(),{...env,DECISION_CLIENTS:'{}'},no);
 assert.equal(r.status,403);
});

test('sprite and relay both pin Jev 1.13 even when clients request other models',async()=>{
 const spriteInput={model:'client-proposed-model-ignored',state:{status:'idle'},questions:{
  gesture:{type:'choice',instructions:'choose a quiet action',criteria:{rest:'Rest',wave:'Wave'}},
  destination:{type:'choice',instructions:'choose a safe region',criteria:{stay:'Stay',near:'Near'}},
  arrival:{type:'choice',instructions:'choose a quiet reaction',criteria:{observe:'Observe',stand:'Stand'}}
 }};
 const spriteEnv={...env,DECISION_CLIENTS:JSON.stringify({[hash]:{id:'test',scopes:['relay','sprite']}})};
 let upstreamCalls=0;
 const fake=async(url,options)=>{
  upstreamCalls++;
  assert.equal(url,'https://openrouter.ai/api/alpha/decisions');
  assert.equal(options.headers.authorization,'Bearer test-key');
  const parsed=JSON.parse(options.body);
  assert.equal(parsed.model,'typesafe/jev-1.13');
  assert.deepEqual(Object.keys(parsed.questions).sort(),['arrival','destination','gesture']);
  return Response.json({answers:{
   gesture:{type:'choice',choice:'wave',confidence:0.9},
   destination:{type:'choice',choice:'stay',confidence:0.8},
   arrival:{type:'choice',choice:'observe',confidence:0.95}
  }});
 };
 const response=await handle(req(token,'sprite',spriteInput),spriteEnv,fake);
 assert.equal(response.status,200);
 const body=await response.json();
 assert.equal(body.model,'typesafe/jev-1.13');
 assert.deepEqual(Object.keys(body.answers).sort(),['arrival','destination','gesture']);
 assert.equal(upstreamCalls,1);
 assert.equal(validate(spriteInput,'sprite').model,'typesafe/jev-1.13');
 assert.equal(validate(input,'relay').model,'typesafe/jev-1.13');
});

test('health advertises unified active Jev model for both scopes',async()=>{
 const result=await handle(new Request('https://api.qili2.com/decision/v1/health'),env);
 assert.equal(result.status,200);
 const health=await result.json();
 assert.deepEqual(health.models,{sprite:'typesafe/jev-1.13',relay:'typesafe/jev-1.13'});
 assert.equal(health.applicationQuota,'none');
});

test('upstream provider rate limits are identified separately from removed Qili limits',async()=>{
 const result=await handle(req(),{DECISION_CLIENTS:env.DECISION_CLIENTS,OPENROUTER_SHARED:env.OPENROUTER_SHARED},async()=>new Response('rate limited',{status:429}));
 assert.equal(result.status,429);
 assert.deepEqual(await result.json(),{error:'provider_rate_limited'});
});
