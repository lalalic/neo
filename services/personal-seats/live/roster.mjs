// Trusted Dot-side roster management. Browser sessions cannot call these endpoints.
import fs from 'node:fs';
import path from 'node:path';
const [root,port,action,grantPath]=process.argv.slice(2);
if(!path.isAbsolute(root??'')||!/^\d{4,5}$/.test(port??'')||!['register','stop','terminal','intents','recover'].includes(action))
 throw Error('Usage: node roster.mjs STATE PORT register|stop|terminal|intents|recover [PRIVATE_GRANT] < roster.json');
function read(file){
 const fd=fs.openSync(file,fs.constants.O_RDONLY|fs.constants.O_NOFOLLOW);
 try{const m=fs.fstatSync(fd);if(!m.isFile()||m.uid!==process.getuid()||(m.mode&0o077)!==0)throw Error('Unsafe private roster file');return fs.readFileSync(fd,'utf8');}finally{fs.closeSync(fd);}
}
process.umask(0o077);
const key=read(path.join(root,'bridge.key'));
async function input(){
 let n=0;const parts=[];
 for await(const c of process.stdin){n+=c.length;if(n>32000)throw Error('Roster input too large');parts.push(c);}
 return JSON.parse(Buffer.concat(parts).toString('utf8'));
}
let payload;
if(action==='register')payload=await input();
else if(action==='intents')payload={};
else{
 if(!path.isAbsolute(grantPath??''))throw Error('Private grant path is required');
 const {seatId,runId,worker}=JSON.parse(read(grantPath));payload={seatId,runId,worker};
 if(action==='recover'){
  const {requestId,slot,generation,evidence}=await input();
  payload={...payload,requestId,slot,generation,evidence};
 }
 if(action==='terminal'){
  const {requestId,slot,generation,closeId,evidence}=await input();
  payload={...payload,requestId,slot,generation,closeId,evidence};
 }
}
const reply=await fetch('http://127.0.0.1:'+port+'/private/'+action,{method:'POST',
 headers:{Authorization:'Dot '+key,'Content-Type':'application/json'},body:JSON.stringify(payload),signal:AbortSignal.timeout(5000)});
const data=await reply.json();
if(!reply.ok){console.error(JSON.stringify({error:data.error??'Roster request failed',status:reply.status}));process.exitCode=1;}
else if(!['register','recover'].includes(action)){console.log(JSON.stringify(data));}
else{
 const dir=path.join(root,'grants');
 try{fs.mkdirSync(dir,{mode:0o700});}catch(e){if(e.code!=='EEXIST')throw e;}
 const m=fs.lstatSync(dir);
 if(!m.isDirectory()||m.uid!==process.getuid()||(m.mode&0o077)!==0)throw Error('Unsafe roster grant directory');
 const roster=[];
 for(const g of data.workers??[data.grant]){
  if(!/^[a-f0-9]{48}$/.test(g.seatId))throw Error('Unexpected roster result identity');
  if(g.grantId&&!/^[a-f0-9]{48}$/.test(g.grantId))throw Error('Unexpected resume grant identity');
  const file=path.join(dir,g.seatId+(g.grantId?'.'+g.grantId:'')+'.json'),body=JSON.stringify(g);
  try{fs.writeFileSync(file,body,{flag:'wx',mode:0o600});}
  catch(e){if(e.code!=='EEXIST'||read(file)!==body)throw e;}
  roster.push({seatId:g.seatId,worker:g.worker,label:g.label,grantPath:file,expiresAt:g.expiresAt,slot:g.slot,generation:g.generation,closeId:g.closeId,replaceSeatId:g.replaceSeatId,replacesGeneration:g.replacesGeneration,resumeId:g.resumeId,recover:g.recover?{requestId:g.recover.requestId,answerSaved:g.recover.answerSaved}:null});
 }
 console.log(JSON.stringify({workers:roster,duplicate:data.duplicate}));
}
