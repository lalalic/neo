// Private owner Worknode bridge: loopback only; paired SSH tunnel is the transport.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import {timingSafeEqual} from 'node:crypto';
import {createEngine} from './facefusion-engine.mjs';
const runtime=path.join(os.homedir(),'.neo/data/app/studio-live-facefusion/v3.5.4');
const token=fs.readFileSync(path.join(runtime,'work-token'),'utf8').trim();
if(!/^[a-f0-9]{64}$/.test(token))throw Error('Invalid private bridge configuration');
const fail=(message,status=422)=>{throw Object.assign(new Error(message),{status});};
const engine=createEngine({runtime,fail});
function authorized(q){
  const a=Buffer.from(q.headers.authorization||''),b=Buffer.from('Bearer '+token);
  return a.length===b.length&&timingSafeEqual(a,b)&&!q.headers.origin;
}
const server=http.createServer(async(q,r)=>{
  const reply=(status,data)=>{r.writeHead(status,{'content-type':'application/json','cache-control':'no-store'});r.end(JSON.stringify(data));};
  if(!authorized(q))return reply(404,{error:'Not found'});
  const op=q.url.slice(1),handler=engine[q.method+' api/facefusion/'+op];
  if(!handler)return reply(404,{error:'Not found'});
  try{
    let body={};
    if(q.method==='POST'){
      let size=0;const chunks=[];
      for await(const chunk of q){size+=chunk.length;if(size>420000){reply(413,{error:'Frame too large'});return;}chunks.push(chunk);}
      body=JSON.parse(Buffer.concat(chunks).toString());
    }
    reply(200,await handler({who:'owner',body}));
  }catch(e){reply(e.status||500,{error:e.status?e.message:'Worknode inference failed'});}
});
server.requestTimeout=10000;
server.listen(18790,'127.0.0.1');
for(const sig of ['SIGTERM','SIGINT'])process.on(sig,()=>process.exit(0));
