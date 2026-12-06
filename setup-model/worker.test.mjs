import test from "node:test";
import assert from "node:assert/strict";
import {handle,SetupBudget,validate,completion} from "./worker.mjs";
const body={model:"neo-setup",messages:[{role:"user",content:"Inspect Neo setup"}],tools:[{type:"function",function:{name:"read"}},{type:"function",function:{name:"webhelm_exec"}}]};
test("restricted model, tools and message types",()=>{
 assert.equal(validate(body).tools.map(t=>t.function.name).join(","),"read,webhelm_exec");
 for(const b of [{...body,model:"neo"},{...body,tools:[{function:{name:"bash"}}]},{...body,messages:[{role:"user",content:[{type:"image_url"}]}]}])assert.throws(()=>validate(b));
});
test("normalize OpenRouter tool results and reject invalid JavaScript tool arguments",()=>{
 assert.equal(completion({choices:[{message:{tool_calls:[{id:"call_123",function:{name:"webhelm_exec",arguments:'{"code":"console.log(await page_info())"}'}}]}}]}).choices[0].message.tool_calls[0].function.arguments,'{"code":"console.log(await page_info())"}');
 assert.throws(()=>completion({tool_calls:[{name:"bash",arguments:{}}]}));
 assert.throws(()=>completion({tool_calls:[{name:"webhelm_exec",arguments:{operation:"shell"}}]}));
});
test("real route contract and per-lease quota, no inference for rejected calls",async()=>{
 const data=new Map();const obj=new SetupBudget({storage:{transaction:fn=>fn({get:k=>data.get(k),put:(k,v)=>data.set(k,v)})}});
 let calls=0;const env={BUDGET:{idFromName:x=>x,get:()=>({fetch:(url,init)=>obj.fetch(new Request(url,init))})},OPENROUTER_API_KEY:"test-secret"};
 const request=(path,ip="192.0.2.1",token,b)=>handle(new Request("https://api.qili2.com/neo-setup/v1/"+path,{method:"POST",headers:{"CF-Connecting-IP":ip,...(token?{Authorization:"Bearer "+token}:{} )},...(b?{body:JSON.stringify(b)}:{})}),env,async(url,init)=>{calls++;assert.equal(url,"https://openrouter.ai/api/v1/chat/completions");assert.equal(init.headers.Authorization,"Bearer test-secret");const sent=JSON.parse(init.body);assert.equal(sent.model,"deepseek/deepseek-v4-flash");assert.equal(sent.tools.map(t=>t.function.name).join(","),"read,webhelm_exec");assert.equal(sent.max_tokens,768);return Response.json({choices:[{message:{content:"{}"}}]});});
 const lease=await(await request("session")).json();
 assert.equal((await request("chat/completions","192.0.2.2","0".repeat(64),body)).status,401);
 for(let i=0;i<8;i++)assert.equal((await request("chat/completions",i%2?"192.0.2.1":"192.0.2.2",lease.token,{...body,stream:true})).status,200);
 assert.equal((await request("chat/completions","192.0.2.1",lease.token,body)).status,429);
 assert.equal(calls,8);for(let i=0;i<5;i++)assert.equal((await request("session")).status,200);assert.equal((await request("session")).status,429);
});

test("OpenRouter tool transcript round trip",()=>{
 const result=validate({...body,messages:[...body.messages,{role:"assistant",content:null,tool_calls:[{id:"call_123",function:{name:"webhelm_exec",arguments:'{"code":"console.log(await page_info())"}'}}]},{role:"tool",tool_call_id:"call_123",content:'{"path":"settings"}'}]});
 assert.deepEqual(result.messages.slice(-2),[{role:"assistant",content:null,tool_calls:[{id:"call_123",type:"function",function:{name:"webhelm_exec",arguments:'{"code":"console.log(await page_info())"}'}}]},{role:"tool",tool_call_id:"call_123",content:'{"path":"settings"}'}]);
 assert.equal(result.tool_choice,"auto");
});

test("preserves upstream call ID and fails closed without key",async()=>{
 const c=completion({choices:[{message:{tool_calls:[{id:"call_upstream",function:{name:"webhelm_exec",arguments:'{"code":"console.log(await page_info())"}'}}]}}]});
 assert.equal(c.choices[0].message.tool_calls[0].id,"call_upstream");
 assert.equal((await handle(new Request("https://api.qili2.com/neo-setup/v1/health"),{})).status,503);
});

test("single JavaScript tool contract rejects extra parameters and oversized code",()=>{
 for(const args of [{code:""},{code:" ".repeat(5)},{code:"a".repeat(12001)},{code:"console.log(1)",session_id:"another"},{operation:"inspect"}]){
  assert.throws(()=>completion({choices:[{message:{tool_calls:[{id:"c",function:{name:"webhelm_exec",arguments:JSON.stringify(args)}}]}}]}));
 }
 assert.deepEqual(Object.keys(validate(body).tools.find(t=>t.function.name==="webhelm_exec").function.parameters.properties),["code"]);
});

test("native read accepts path and line range; rejects malformed tools and args",()=>{
 const args={path:"/skill/SKILL.md",offset:1,limit:50};
 const mk=(name,args)=>({choices:[{message:{tool_calls:[{id:"c",function:{name,arguments:JSON.stringify(args)}}]}}]});
 assert.deepEqual(JSON.parse(completion(mk("read",args)).choices[0].message.tool_calls[0].function.arguments),args);
 for(const v of [{path:""},{path:"/a",limit:0},{path:"/a",offset:1.5},{path:"/a",code:"x"}])assert.throws(()=>completion(mk("read",v)));
 for(const name of ["bash","write","edit"])assert.throws(()=>completion(mk(name,args)));
 assert.throws(()=>validate({...body,tools:[body.tools[0],body.tools[0]]}));
 assert.throws(()=>validate({...body,tools:[body.tools[0]]}));
 const t=validate({...body,messages:[...body.messages,{role:"assistant",content:null,tool_calls:[{id:"c",function:{name:"read",arguments:JSON.stringify(args)}}]},{role:"tool",tool_call_id:"c",content:"fixture skill"}]});
 assert.equal(t.messages[1].tool_calls[0].function.name,"read");
 assert.equal(t.messages[2].tool_call_id,"c");
});
