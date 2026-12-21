import readline from 'node:readline';
import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';

const [root,portText='8982',...rest]=process.argv.slice(2),port=Number(portText);
if(!path.isAbsolute(root??'')||!Number.isInteger(port)||port<1024||port>65535||rest.length)
 throw Error('Usage: node provider.mjs PRIVATE_STATE_DIR [PORT]');
const file=path.join(root,'bridge.key');
const fd=fs.openSync(file,fs.constants.O_RDONLY|fs.constants.O_NOFOLLOW);
let secret;
try{
 const m=fs.fstatSync(fd);
 if(!m.isFile()||m.uid!==process.getuid()||(m.mode&0o077)!==0)throw Error('Invalid private bridge key');
 secret=fs.readFileSync(fd,'utf8');
}finally{fs.closeSync(fd);}
if(!/^[a-f0-9]{48}$/.test(secret))throw Error('Invalid private bridge key format');
const uri='ui://dot/owner-panel.html', mimeType='text/html;profile=mcp-app';
const launcher='http://127.0.0.1:'+port+'/?node=master-live';
const ownerPanel='<!doctype html><meta charset="utf-8"><meta name="referrer" content="no-referrer"><title>Dots owner panel</title><main><h1>Dots owner panel</h1><p>On Neo Master, open your private workspace and sign in locally to answer the active question or close an agent. Reports and questions appear in the same transcript.</p><a href="'+launcher+'" target="_blank" rel="noopener noreferrer">Open the private Neo Master workspace</a></main>';
const properties={seatId:{type:'string',pattern:'^[a-f0-9]{48}$'},runId:{type:'string',pattern:'^[a-f0-9]{48}$'},requestId:{type:'string',pattern:'^[A-Za-z0-9_-]{1,96}$'}};
const declaration=(name,description,fields,required,oneOf)=>({name,description,inputSchema:{
 type:'object',additionalProperties:false,required:['seatId','requestId',...required],
 properties:{...properties,seatId:{type:'string',pattern:'^(?:[a-f0-9]{48}|[a-z][a-z0-9-]{0,23}\\.[1-9][0-9]?)$'},bindingProof:{type:'string',pattern:'^[a-f0-9]{48}$'},...fields},
 allOf:[{if:{properties:{seatId:{pattern:'^[a-f0-9]{48}$'}}},then:{required:['runId'],not:{required:['bindingProof']}},else:{not:{required:['runId']}}}],
 ...(oneOf?{oneOf}:{})},
 _meta:{ui:{resourceUri:uri}}});
const tuple={
 slot:{type:'integer',minimum:1,maximum:63040},generation:{type:'integer',minimum:1},
 closeId:{type:'string',pattern:'^[a-f0-9]{48}$'},
};
const object=properties=>({type:'object',properties,required:Object.keys(properties),additionalProperties:false});
const reportControls=['closeAck','ready','resumeAck','api'];
const required=x=>({required:[x]});
const reportVariants=[
 {anyOf:['text','title'].map(required),not:{anyOf:reportControls.map(required)}},
 ...reportControls.map(x=>({...required(x),not:{anyOf:['text','title',...reportControls].filter(y=>y!==x).map(required)}})),
];
export const tools=[
 declaration('dot.report','Report to the owner, optionally set the current task title, acknowledge an explicit generation-fenced Close after safely stopping, or announce a Dot-assigned replacement. Raw finals do not publish. First report uses the assigned provider-qualified slot and its private binding proof; subsequent calls use returned seatId and runId.',{
  text:{type:'string',minLength:1,maxLength:24000},
  title:{type:'string',minLength:1,maxLength:80,description:'Short single-line plain-text task title in the Dots sidebar. May be sent alone without a chat bubble.'},
  api:{type:'object',additionalProperties:false,required:['responseId','leaseId','kind'],properties:{
   responseId:{type:'string',pattern:'^resp_dots_[a-f0-9]{48}$'},leaseId:properties.seatId,
   kind:{type:'string',enum:['completed','question','failed','stopped']},text:{type:'string',minLength:1,maxLength:24000}}},
  closeAck:object({...tuple,quiescent:{const:true}}),
  ready:object({...tuple,replaceSeatId:properties.seatId,replacesGeneration:tuple.generation,worker:{type:'string',maxLength:240,pattern:'^[A-Za-z0-9_./:-]+$'}}),
  resumeAck:object({resumeId:properties.seatId,slot:tuple.slot,generation:tuple.generation,worker:{type:'string',maxLength:240,pattern:'^[A-Za-z0-9_./:-]+$'}})
 },[],reportVariants),
 declaration('dot.ask-questions','Ask one question in this seat and wait for the authenticated owner answer or Close. The same MCP call returns the result. Use a stable request ID to reconcile after disconnection. Renewed workers can use history with a before cursor from their private grant. For first open use the provider-qualified slot and its private binding proof; subsequent calls use returned seatId and runId.',{
  action:{type:'string',enum:['open','poll','ack','steer-poll','steer-ack','api-poll','history']},before:{type:"integer",minimum:1},steerId:properties.seatId,steerIds:{type:"array",items:properties.seatId,maxItems:500},questionId:properties.seatId,question:{type:'string',minLength:1,maxLength:2400},waitMs:{type:'integer',minimum:1000,maximum:120000,deprecated:true}},[]),
];
const pending=new Map();
const write=o=>process.stdout.write(JSON.stringify(o)+'\n');
const result=(i,x)=>write({jsonrpc:'2.0',id:i,result:x});
const reply=(i,data,error=false)=>result(i,{content:[{type:'text',text:JSON.stringify(data)}],isError:error});
function requestLocal(name,args,signal){
 return new Promise((resolve,reject)=>{
  const data=Buffer.from(JSON.stringify({name,arguments:args}));
  const req=http.request({host:'127.0.0.1',port,path:'/private/tool',method:'POST',agent:false,signal,
   headers:{Authorization:'Dot '+secret,'Content-Type':'application/json','Content-Length':data.length}},res=>{
   const chunks=[];let size=0;
   res.on('data',chunk=>{size+=chunk.length;if(size>262144){res.destroy(Error('Large local reply'));return;}chunks.push(chunk);});
   res.on('error',reject);
   res.on('end',()=>{try{resolve({code:res.statusCode,body:JSON.parse(Buffer.concat(chunks).toString())});}catch(e){reject(e);}});
  });
  req.on('error',reject);req.end(data);
 });
}
async function request(i,name,input) {
 if(!tools.some(t=>t.name===name))return reply(i,{error:'Unknown dot tool'},true);
 if(pending.has(i)||pending.size>=10)return reply(i,{error:'Duplicate or excessive request'},true);
 const controller=new AbortController();
 pending.set(i,controller);
 try{
  const signal=name==='dot.ask-questions'&&!input?.action?controller.signal:
   AbortSignal.any([controller.signal,AbortSignal.timeout(8000)]);
  const {code,body}=await requestLocal(name,input,signal);
  if(!controller.signal.aborted)reply(i,body,code!==200);
 }catch{
  if(!controller.signal.aborted)reply(i,{error:'Dots transport disconnected; any persisted question remains answerable'},true);
 }finally{pending.delete(i);}
}
for await(const line of readline.createInterface({input:process.stdin,crlfDelay:Infinity})){
 if(line.length>256*1024)continue;
 let p;
 try{p=JSON.parse(line);}catch{continue;}
 if(p?.jsonrpc!=='2.0')continue;
 const i=p.id;
 if(p.method==='notifications/cancelled'){pending.get(p.params?.requestId)?.abort();continue;}
 if(i===undefined)continue;
 if(p.method==='initialize')result(i,{protocolVersion:'2025-06-18',capabilities:{tools:{},resources:{}},serverInfo:{name:'neo-personal-dot',version:'0.1.0'}});
 else if(p.method==='tools/list')result(i,{tools});
 else if(p.method==='resources/list')result(i,{resources:[{uri,name:'Dots owner panel',description:'Inert link to the private owner-controlled transcript for both tools.',mimeType}]});
 else if(p.method==='resources/read'&&p.params?.uri===uri)result(i,{contents:[{uri,mimeType,text:ownerPanel}]});
 else if(p.method==='tools/call')void request(i,p.params?.name,p.params?.arguments);
 else if(p.method==='ping')result(i,{});
 else write({jsonrpc:'2.0',id:i,error:{code:-32601,message:'Method not found'}});
}
for(const c of pending.values())c.abort();
