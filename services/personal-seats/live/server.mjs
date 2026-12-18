import {makeSkillCatalog} from './skill-catalog.mjs';
import {modelRequest,sweepResponses} from './responses.mjs';
import {bundleMax,makeUploads} from './attachments.mjs';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import {timingSafeEqual} from 'node:crypto';
import {AppError,archivedFiles,disconnect,expire,fresh,id,intents,mobileAgents,mobileThread,owner,publicState,reconnect,recover,register,stop,terminal,tool,upgrade} from './state.mjs';

const [root,portString='8982',...dupe]=process.argv.slice(2),port=Number(portString);
if(!path.isAbsolute(root??'')||!Number.isInteger(port)||port<1024||port>65535||dupe.length)
 throw Error('Usage: node server.mjs PRIVATE_STATE_DIR [PORT]');
const host='127.0.0.1:'+port,origin='http://'+host;
process.umask(0o077);
try{fs.mkdirSync(root,{mode:0o700});}catch(e){if(e.code!=='EEXIST')throw e;}
const meta=fs.lstatSync(root),uid=process.getuid();
if(!meta.isDirectory()||meta.uid!==uid||(meta.mode&0o077)!==0)throw Error('Expected an owner-only state directory');
const lock=path.join(root,'live.lock'),lockValue=JSON.stringify({pid:process.pid,id:id()});
fs.writeFileSync(lock,lockValue,{mode:0o600,flag:'wx'});
process.on('exit',()=>{try{if(fs.readFileSync(lock,'utf8')===lockValue)fs.unlinkSync(lock);}catch{}});
for(const sig of ['SIGTERM','SIGINT'])process.on(sig,()=>process.exit(0));
function read(file){
 const fd=fs.openSync(file,fs.constants.O_RDONLY|fs.constants.O_NOFOLLOW);
 try{
  const m=fs.fstatSync(fd);
  if(!m.isFile()||m.uid!==uid||(m.mode&0o077)!==0||m.size>16*1024*1024)throw Error('Unsafe owner state file');
  return fs.readFileSync(fd,'utf8');
 }finally{fs.closeSync(fd);}
}
function replace(file,value){
 const tmp=path.join(root,'.write-'+id());
 const fd=fs.openSync(tmp,'wx',0o600);
 try{try{fs.writeFileSync(fd,value);fs.fsyncSync(fd);}finally{fs.closeSync(fd);}
  fs.renameSync(tmp,file);
  const parent=fs.openSync(root,'r');try{fs.fsyncSync(parent);}finally{fs.closeSync(parent);}
 }finally{try{fs.unlinkSync(tmp);}catch(e){if(e.code!=='ENOENT')throw e;}}
}
function key(name){
 const file=path.join(root,name+'.key');
 let v;
 try{v=read(file);}catch(e){if(e.code!=='ENOENT')throw e;v=id();replace(file,v);}
 if(!/^[a-f0-9]{48}$/.test(v))throw Error('Invalid local key');
 return v;
}
const secret=key('bridge'), ownerKey=key('owner'),session=id();
const file=path.join(root,'history.json');
let ledger;
try{ledger=JSON.parse(read(file));}catch(e){if(e.code!=='ENOENT')throw e;ledger=fresh();}
if(!Array.isArray(ledger.seats))throw Error('Invalid transcript schema');
const migrated=reconnect(upgrade(structuredClone(ledger)));
if(JSON.stringify(migrated)!==JSON.stringify(ledger))replace(file,JSON.stringify(migrated));
ledger=migrated;
const waiters=new Map(),uploads=makeUploads(root);
const skillCatalog=makeSkillCatalog();
uploads.sweep();
setInterval(()=>{try{uploads.sweep();}catch{console.error('Attachment cleanup failed');}},60000).unref();
const headers={'Cache-Control':'no-store','X-Content-Type-Options':'nosniff','Referrer-Policy':'no-referrer',
 'Content-Security-Policy':"default-src 'none'; script-src 'self'; style-src 'self'; worker-src blob:; img-src blob:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"};
const eq=(a,b)=>{
 if(typeof a!=='string')return false;
 const x=Buffer.from(a),y=Buffer.from(b);
 return x.length===y.length&&timingSafeEqual(x,y);
};
function send(res,status,value,mime='application/json; charset=utf-8'){
 if(res.destroyed||res.writableEnded)return;
 const bytes=Buffer.isBuffer(value)?value:Buffer.from(JSON.stringify(value));
 res.writeHead(status,{...headers,'Content-Type':mime,'Content-Length':bytes.length});res.end(bytes);
}
function commit(action){
 const next=structuredClone(ledger);
 expire(next);
 sweepResponses(next,Date.now());
 const result=action(next);
 const value=JSON.stringify(next);
 if(value!==JSON.stringify(ledger)){
  if(Buffer.byteLength(value)>16*1024*1024)throw new AppError(507,'Private storage limit reached');
  try{replace(file,value);}catch{console.error('Transcript commit uncertain; service stopped');process.exit(1);}
  ledger=next;
  for(const q of ledger.seats.flatMap(s=>s.questions)){
   if(q.result&&waiters.has(q.id)){
    const r=waiters.get(q.id);
    waiters.delete(q.id);
    send(r,200,q.result);
   }
  }
 }
 return result;
}
function refresh(){commit(()=>null);}
function releaseDetachedWaiter(seatId){
 const q=ledger.seats.find(s=>s.id===seatId)?.pending;
 if(!q||!waiters.has(q.id))return;
 const w=waiters.get(q.id);waiters.delete(q.id);
 send(w,200,{ok:true,action:'dot.ask-questions',status:'disconnected',questionId:q.id,persisted:true});
}
function guard(ok,code,msg){if(!ok)throw new AppError(code,msg);}
async function data(req,max=128*1024){
 guard(req.headers['content-type']==='application/json'&&/^\d+$/.test(req.headers['content-length']??'')&&
  Number(req.headers['content-length'])<=max,415,'Expected bounded JSON');
 let n=0;const chunks=[];
 for await(const b of req){n+=b.length;guard(n<=max,413,'Body too large');chunks.push(b);}
 let a;try{a=JSON.parse(Buffer.concat(chunks).toString('utf8'));}catch{}
 guard(a&&typeof a==='object'&&!Array.isArray(a),422,'Expected JSON object');
 return a;
}
const asset=(p)=>fs.readFileSync(new URL(p,import.meta.url));
const files=new Map([
 ['/',[asset('./index.html'),'text/html; charset=utf-8']],
 ['/app.js',[Buffer.concat([asset('./rich.bundle.js'),Buffer.from('\n'),asset('./locale.js'),Buffer.from('\n'),asset('./app.js')]),'text/javascript; charset=utf-8']],
 ['/app.css',[asset('../web/app.css'),'text/css; charset=utf-8']],
]);
let receivingBundles=0;
const server=http.createServer({headersTimeout:5000,requestTimeout:90000,keepAliveTimeout:2000,connectionsCheckingInterval:1000},async(req,res)=>{
 try{
  guard(req.socket.remoteAddress==='127.0.0.1'&&req.headers.host===host,421,'Wrong loopback host');
  guard(typeof req.url==='string'&&req.url.startsWith('/')&&!req.url.startsWith('//'),400,'Invalid route');
  const u=new URL(req.url,origin),m=req.method,p=u.pathname;
  if(m==='GET'){
   if(p==='/'&&u.search)guard(u.searchParams.size===1&&u.searchParams.get('node')==='master-live',409,'Wrong Neo node');
   else guard(!u.search,404,'Unknown route');
   const f=files.get(p);
   if(f)return send(res,200,f[0],f[1]);
   if(p==='/health')return send(res,200,{ok:true,node:'master-live',loopback:true});
   guard(['/owner/state','/owner/mobile-agents'].includes(p)&&eq(req.headers.authorization,'Seat '+session),401,'Owner sign-in required');
   if(p==='/owner/mobile-agents'){refresh();return send(res,200,mobileAgents(ledger));}
   const catalog=await skillCatalog.catalog();
   const skills=catalog.map(x=>x.name),skillDescriptions=Object.fromEntries(catalog.filter(x=>x.description).map(x=>[x.name,x.description]));
   refresh();return send(res,200,{...publicState(ledger),skills,skillDescriptions});
  }
  guard(m==='POST'&&!u.search,405,'Method not allowed');
  const local=p.startsWith('/private/');
  if(local)guard(req.headers.origin===undefined&&eq(req.headers.authorization,'Dot '+secret),401,'Private Neo MCP bridge required');
  else guard(req.headers.origin===origin,403,'Same-origin owner action required');
  const bundle=['/owner/steer','/owner/answer'].includes(p);
  if(bundle)guard(eq(req.headers.authorization,'Seat '+session),401,'Owner sign-in required');
  if(bundle)guard(receivingBundles<2,429,'Two uploads are in progress; retry shortly');
  if(bundle)receivingBundles++;
  let a;
  try{a=await data(req,bundle?bundleMax:undefined);}finally{if(bundle)receivingBundles--;}
  if(p==='/owner/login'){
   guard(eq(a.key,ownerKey),401,'Wrong owner access key');
   return send(res,200,{session});
  }
  if(local){
   if(p==='/private/register')return send(res,200,commit(s=>register(s,a)));
   if(p==='/private/recover'){
    const result=commit(s=>recover(s,a));
    if(!result.duplicate)releaseDetachedWaiter(a.seatId);
    return send(res,200,result);
   }
   if(p==='/private/intents')return send(res,200,intents(ledger));
   if(p==='/private/terminal')return send(res,200,commit(s=>terminal(s,a)));
   if(p==='/private/stop'){
    const result=commit(s=>stop(s,a));
    releaseDetachedWaiter(a.seatId);
    return send(res,200,result);
   }
   guard(p==='/private/tool'&&typeof a.name==='string'&&a.arguments&&typeof a.arguments==='object',404,'Unknown tool route');
   const result=commit(s=>tool(s,a.name,a.arguments));
   if(!result.pending)return send(res,200,result);
   guard(!waiters.has(result.questionId),409,'Original question call is still waiting');
   if(res.destroyed){commit(s=>disconnect(s,result.questionId));return;}
   waiters.set(result.questionId,res);
   res.once('close',()=>{
    if(waiters.get(result.questionId)!==res)return;
    waiters.delete(result.questionId);commit(s=>disconnect(s,result.questionId));
   });
   return;
  }
  guard(eq(req.headers.authorization,'Seat '+session),401,'Owner sign-in required');
  guard(p.startsWith('/owner/'),404,'Unknown owner route');
  const command=p.slice('/owner/'.length);
  if(command==='model'){const answer=commit(s=>modelRequest(s,a,Date.now()));return send(res,answer.code,answer.value);}
 if(command==='mobile-thread'){refresh();return send(res,200,mobileThread(ledger,a));}

  const isComposed=bundle&&a.composer===1;
  const expected=command==='answer'?'answer,attachments,composer,generation,questionId,seatId,slot':Object.hasOwn(a,'forQuestionId')?'attachments,composer,forQuestionId,generation,requestId,seatId,slot,text':'attachments,composer,generation,requestId,seatId,slot,text';
  if(isComposed)guard(Object.keys(a).sort().join(',')===expected,422,'Invalid composer fields');
  else guard(!Object.hasOwn(a,'attachments')&&!Object.hasOwn(a,'composer'),422,'Unexpected composer fields');
  const prior=command==='delete-steer'?ledger.seats.find(s=>s.id===a.seatId)?.steers?.find(s=>s.id===a.steerId)?.files:[];
 const purge=command==='delete-archive'?archivedFiles(ledger.seats.find(s=>s.id===a.seatId)):[];

  // A registry failure or unrecognized slash prefix never blocks the owner's message.
  const directive=await skillCatalog.expand(command==='answer'?a.answer:command==='steer'?a.text:null);
  let stored=[],result;
  try{
   if(isComposed)stored=uploads.save(a.attachments);
   result=commit(s=>{
    const result=owner(s,command,a,id=>{const w=waiters.get(id);return w&&!w.destroyed&&!w.writableEnded;},stored,directive);
    if(command==='delete-archive'&&result.deleted)uploads.remove(purge);
    return result;
   });
  }catch(e){uploads.remove(stored);throw e;}
  if(result.duplicate)uploads.remove(stored);
  if(command==='delete-steer'&&result.removed&&prior?.length)uploads.remove(prior);
  return send(res,200,result);
 }catch(e){return send(res,e.status??500,{error:e.status?e.message:'Local service error'});}
});
server.on('error',e=>{console.error(e.code??'Listener unavailable');process.exit(1);});
server.listen(port,'127.0.0.1',()=>console.log(JSON.stringify({node:'master-live',origin,ok:true})));
