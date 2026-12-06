// Dedicated setup-only inference; no access to the owner's generic model API.
const PREFIX="/neo-setup/v1",MODEL="deepseek/deepseek-v4-flash",ALIAS="neo-setup";
const LIMIT=Object.freeze({leases:10,ipLeases:6,turns:8,dayTurns:40,body:32768,output:768,ttl:300000});
const TOOL={type:"function",function:{name:"webhelm_exec",description:"Run WebHelm Session JavaScript in the original setup Session. Use console.log for relevant, non-sensitive observations. Do not read credentials, grant permissions, or create/switch/close tabs or sessions.",parameters:{type:"object",properties:{code:{type:"string",minLength:1,maxLength:12000}},required:["code"],additionalProperties:false}}};
const READ={type:"function",function:{name:"read",description:"Pi native read: read WebHelm Skill Markdown and the setup context. Paths are checked by the local adapter.",parameters:{type:"object",properties:{path:{type:"string"},offset:{type:"integer",minimum:1},limit:{type:"integer",minimum:1}},required:["path"],additionalProperties:false}}};
const TOOLS=[READ,TOOL];
const toolNames=new Set(TOOLS.map(t=>t.function.name));
const headers={"Cache-Control":"no-store","Content-Type":"application/json"};
const json=(x,status=200)=>Response.json(x,{status,headers});
const err=(status,message)=>json({error:{message,type:"setup_model_error"}},status);
const day=()=>new Date().toISOString().slice(0,10);
const sha=async s=>Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",new TextEncoder().encode(s))),n=>n.toString(16).padStart(2,"0")).join("");
const secret=()=>Array.from(crypto.getRandomValues(new Uint8Array(32)),n=>n.toString(16).padStart(2,"0")).join("");
export class SetupBudget {
 constructor(ctx){this.storage=ctx.storage}
 async fetch(req){
  const v=await req.json();
  // No network calls inside the serialized quota transaction. Reservation is
  // consumed even if inference fails. No retry may bypass the daily ceiling.
  return this.storage.transaction(async tx=>{
   const today=day();
   let state=await tx.get("budget");
   if(!state||state.day!==today)state={day:today,leases:0,turns:0,ips:{},tokens:{}};
   for(const [k,t] of Object.entries(state.tokens))if(t.exp<=Date.now())delete state.tokens[k];
   if(v.kind==="issue"){
    if(state.leases>=LIMIT.leases||(state.ips[v.ip]||0)>=LIMIT.ipLeases)return err(429,"Setup pilot daily lease limit reached");
    state.leases++;state.ips[v.ip]=(state.ips[v.ip]||0)+1;
    state.tokens[v.hash]={exp:Date.now()+LIMIT.ttl,turns:0};
   }else{
    const t=state.tokens[v.hash];
    if(!t)return err(401,"Setup lease expired or invalid");
    if(t.turns>=LIMIT.turns||state.turns>=LIMIT.dayTurns)return err(429,"Setup inference budget exhausted");
    t.turns++;state.turns++;
   }
   await tx.put("budget",state);return json({ok:true});
  });
 }
}
async function bounded(req){
 const reader=req.body?.getReader();if(!reader)throw Error("Missing body");
 const chunks=[];let len=0;
 for(;;){const {value,done}=await reader.read();if(done)break;len+=value.byteLength;if(len>LIMIT.body){await reader.cancel();throw Error("Request too large")}chunks.push(value)}
 const data=new Uint8Array(len);let at=0;for(const c of chunks){data.set(c,at);at+=c.byteLength}
 return JSON.parse(new TextDecoder().decode(data));
}
function toolArgs(name,v){
 let p;try{p=typeof v==="string"?JSON.parse(v):v}catch{return null}
 if(!p||typeof p!=="object"||Array.isArray(p))return null;
 if(name==="read"){
  if(Object.keys(p).some(k=>!["path","offset","limit"].includes(k))||typeof p.path!=="string"||!p.path.trim()||p.path.length>2048||["offset","limit"].some(k=>k in p&&(!Number.isSafeInteger(p[k])||p[k]<1||p[k]>1000000)))return null;
 }else if(name==="webhelm_exec"){
  if(Object.keys(p).length!==1||typeof p.code!=="string"||!p.code.trim()||new TextEncoder().encode(p.code).byteLength>12000)return null;
 }else return null;
 return p;
}
export function validate(body){
 if(body?.model!==ALIAS||!Array.isArray(body.messages)||body.messages.length<1||body.messages.length>25||!Array.isArray(body.tools)||body.tools.length!==2||new Set(body.tools.map(t=>t?.function?.name)).size!==2||body.tools.some(t=>!toolNames.has(t?.function?.name)))throw Error("Only Neo setup-browser inference is supported");
 const messages=body.messages.map(m=>{
  if(!m||!["system","developer","user","assistant","tool"].includes(m.role))throw Error("Invalid message");
  let content=m.content;
  if(Array.isArray(content)&&content.every(p=>p?.type==="text"&&typeof p.text==="string"))content=content.map(p=>p.text).join("\n");
  if(content!==null&&typeof content!=="string")throw Error("Text-only setup requests");
  const result={role:m.role==="developer"?"system":m.role,content};
  if(m.role==="tool"){
   if(typeof m.tool_call_id!=="string"||m.tool_call_id.length>128)throw Error("Invalid tool result");
   if(!m.tool_call_id)throw Error("Missing tool call id");
   result.tool_call_id=m.tool_call_id;
  }
  if(m.tool_calls!==undefined){
   if(m.role!=="assistant"||!Array.isArray(m.tool_calls)||m.tool_calls.length>2)throw Error("Invalid tool calls");
   result.tool_calls=m.tool_calls.map(c=>{
    const args=toolArgs(c.function?.name,c.function?.arguments);
    if(!args||typeof c.id!=="string"||c.id.length>128)throw Error("Invalid tool call");
    return {id:c.id,type:"function",function:{name:c.function.name,arguments:JSON.stringify(args)}};
   });
  }
  return result;
 });
 return {model:MODEL,messages,tools:TOOLS,tool_choice:messages.some(m=>m.role==="tool")?"auto":"required",temperature:0.1,max_tokens:LIMIT.output,stream:false,reasoning:{enabled:false},parallel_tool_calls:false,provider:{require_parameters:true}};
}
export function completion(out){
 const choice=out?.choices?.[0],msg=choice?.message??out;
 const raw=msg?.tool_calls??[],text=msg?.content??msg?.response??"";
 if(!Array.isArray(raw)||raw.length>2||typeof text!=="string"||text.length>12000)throw Error("Invalid model result");
 const calls=raw.map(c=>{
  const f=c.function??c,args=toolArgs(f.name,f.arguments);
  if(!args)throw Error("Invalid model tool");
  if(typeof c.id!=="string"||!c.id||c.id.length>128)throw Error("Invalid upstream tool ID");
  return {id:c.id,type:"function",function:{name:f.name,arguments:JSON.stringify(args)}};
 });
 if(!calls.length&&!text.trim())throw Error("Empty inference");
 return {id:"chatcmpl-"+crypto.randomUUID(),object:"chat.completion",created:Math.floor(Date.now()/1000),model:ALIAS,choices:[{index:0,message:{role:"assistant",content:text||null,...(calls.length?{tool_calls:calls}:{})},finish_reason:calls.length?"tool_calls":"stop"}],usage:out.usage??{prompt_tokens:0,completion_tokens:0,total_tokens:0}};
}
function sse(c){
 const ch=c.choices[0],base={id:c.id,object:"chat.completion.chunk",created:c.created,model:c.model};
 const chunks=[{...base,choices:[{index:0,delta:{role:"assistant",...(ch.message.content?{content:ch.message.content}:{}),...(ch.message.tool_calls?{tool_calls:ch.message.tool_calls.map((t,index)=>({...t,index}))}:{})},finish_reason:null}]},{...base,choices:[{index:0,delta:{},finish_reason:ch.finish_reason}]},{...base,choices:[],usage:c.usage}];
 return new Response(chunks.map(x=>"data: "+JSON.stringify(x)+"\n\n").join("")+"data: [DONE]\n\n",{headers:{"Content-Type":"text/event-stream","Cache-Control":"no-store"}});
}
export async function handle(req,env,fetcher=fetch){
 const url=new URL(req.url);
 if(req.method==="GET"&&url.pathname===PREFIX+"/health")return json({status:env.OPENROUTER_API_KEY?"ready":"unconfigured",model:ALIAS,provider:"openrouter",upstream_model:MODEL},env.OPENROUTER_API_KEY?200:503);
 if(req.method!=="POST"||![PREFIX+"/session",PREFIX+"/chat/completions"].includes(url.pathname))return err(404,"Not found");
 if(!env.OPENROUTER_API_KEY)return err(503,"Setup model not configured");
 const ip=req.headers.get("CF-Connecting-IP");
 if(!ip)return err(403,"Cloudflare connection required");
 const key=await sha(day()+":"+ip);
 const budget=env.BUDGET.get(env.BUDGET.idFromName("setup-pilot"));
 const reserve=v=>budget.fetch("https://budget.internal/",{method:"POST",body:JSON.stringify(v)});
 if(url.pathname===PREFIX+"/session"){
  // Anonymous, tightly capped pilot enrollment, not device attestation.
  if(req.headers.get("Content-Length")&&req.headers.get("Content-Length")!=="0")return err(400,"No enrollment body");
  const token=secret(),r=await reserve({kind:"issue",hash:await sha(token),ip:key});
  if(!r.ok)return r;
  return json({token,expires_in:LIMIT.ttl/1000,model:ALIAS});
 }
 const bearer=req.headers.get("Authorization")?.match(/^Bearer ([a-f0-9]{64})$/);
 if(!bearer)return err(401,"Setup lease required");
 let body,request;try{body=await bounded(req);request=validate(body)}catch(e){return err(400,e.message)}
 const r=await reserve({kind:"turn",hash:await sha(bearer[1]),ip:key});
 if(!r.ok)return r;
 let out;
 try{
  const upstream=await fetcher("https://openrouter.ai/api/v1/chat/completions",{
   method:"POST",redirect:"error",signal:AbortSignal.timeout(45000),
   headers:{Authorization:"Bearer "+env.OPENROUTER_API_KEY,"Content-Type":"application/json"},
   body:JSON.stringify(request)
  });
  if(!upstream.ok)return err(502,"Setup inference provider failed (HTTP "+upstream.status+")");
  out=await upstream.json();
 }catch{return err(502,"Setup inference provider failed")}
 try{const c=completion(out);return body.stream===true?sse(c):json(c)}catch{return err(502,"Setup inference result invalid")}
}
export default {fetch:(req,env)=>handle(req,env)};
