// Chromium proof of central adapter mode. A disposable gateway stand-in provides
// synthetic authorization; native cookie and scope are tested in NeoX.
import assert from 'node:assert/strict';
import {once} from 'node:events';
import fs from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import net from 'node:net';
import http from 'node:http';
import https from 'node:https';
import {createHash,createPublicKey,randomBytes} from 'node:crypto';
import {execFileSync,spawn} from 'node:child_process';

const root=await fs.mkdtemp(path.join(os.tmpdir(),'neo-central-adapter-')), state=path.join(root,'state');
const priv=path.join(root,'private'), keyPath=path.join(priv,'upstream'), children=[];
const host='my.neo.qili2.com',wait=ms=>new Promise(r=>setTimeout(r,ms));
const start=(cmd,args)=>{const p=spawn(cmd,args,{detached:true,stdio:'ignore'});children.push(p);return p;};
const src=f=>new URL(f,import.meta.url).pathname;
async function until(fn){for(let i=0;i<400;i++){try{const v=await fn();if(v)return v;}catch{}await wait(50);}throw Error('Fixture did not settle');}
async function port(){const n=net.createServer().listen(0,'127.0.0.1');await once(n,'listening');const p=n.address().port;await new Promise(r=>n.close(r));return p;}
const native=process.env.NEO_DOTS_NATIVE_FIXTURE;
let front,ws;
const trace=[];
try{
 await fs.mkdir(priv,{mode:0o700});const key=native?await fs.readFile(process.env.NEO_DOTS_PRIVATE_UPSTREAM,'utf8'):randomBytes(32).toString('hex'),cap=randomBytes(32).toString('hex');
 await fs.writeFile(keyPath,key,{mode:0o600});
 const backend=await port(),adapter=native?Number(process.env.NEO_DOTS_ADAPTER_PORT):await port(),origin='http://127.0.0.1:'+backend;
 start(process.execPath,[src('./server.mjs'),state,String(backend)]);
 await until(async()=> (await fetch(origin+'/health')).ok);
 const bridge=await fs.readFile(path.join(state,'bridge.key'),'utf8');
 const seeded=await fetch(origin+'/private/register',{method:'POST',headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},body:JSON.stringify({requestId:'central-seed',workers:Array.from({length:5},(_,i)=>({label:'Fixture '+(i+1),worker:'/root/central_fixture_'+i}))})});
 assert.equal(seeded.status,200);
 start(process.execPath,[src('./path-server.mjs'),priv,state,String(adapter),String(backend),keyPath]);
 const target='http://127.0.0.1:'+adapter;
 await until(async()=> (await fetch(target+'/dots')).status===401);
 assert.equal((await fetch(target+'/dots',{headers:{'X-Neo-Personal-Gateway':key}})).status,401);
 assert.equal((await fetch(target+'/dots/api/state',{headers:{Origin:'null',Authorization:'Seat '+cap}})).status,401);
 const k=path.join(root,'ssl.key'),c=path.join(root,'ssl.pem');
 execFileSync('openssl',['req','-x509','-newkey','rsa:2048','-nodes','-keyout',k,'-out',c,'-days','1','-subj','/CN='+host],{stdio:'ignore'});
 const cert=await fs.readFile(c),spki=createHash('sha256').update(createPublicKey(cert).export({type:'spki',format:'der'})).digest('base64');
 let loggedIn=true, ownerStateReads=0;
 front=https.createServer({cert,key:await fs.readFile(k)},(req,res)=>{
  const deny=(n)=>{res.writeHead(n,{'Access-Control-Allow-Origin':'null'});res.end('{}');};
  if(!native&&req.url==='/personal/login'){res.writeHead(200,{'Content-Type':'text/html'});return res.end('<h1>Central sign-in</h1>');}
  const h=req.headers,isPage=req.url==='/dots';
  if(native){
   const proxy=http.request({host:'127.0.0.1',port:Number(native),path:req.url,method:req.method,
    headers:{...h,...(h.origin?.startsWith('https://'+host+':')?{origin:'https://'+host}:{}),host,'cf-ray':'isolated-native-qa'}},up=>{
     const out={...up.headers};trace.push([req.method,req.url,up.statusCode,!!h.cookie,!!up.headers['set-cookie'],h['sec-fetch-mode'],h['sec-fetch-dest'],h.origin==='null'?'null':!h.origin?'none':'host',h['content-type']]);
     if(out['content-security-policy'])out['content-security-policy']=out['content-security-policy'].replace('connect-src https://'+host,'connect-src https://'+host+':'+front.address().port);
     if(req.url==='/dots/api/state'&&up.statusCode===200)ownerStateReads++;
     res.writeHead(up.statusCode,out);up.pipe(res);
    });proxy.on('error',()=>deny(502));return req.pipe(proxy);
  }
  if(isPage && (h['sec-fetch-mode']!=='navigate'||h['sec-fetch-dest']!=='document'))return deny(403);
  if(!isPage&&h.origin!=='null')return deny(403);
  if(!loggedIn){if(isPage){res.writeHead(303,{Location:'/personal/login'});return res.end();}return deny(401);}
  if(!isPage&&req.method!=='OPTIONS'&&h.authorization!=='Seat '+cap)return deny(401);
  if(req.url==='/dots/api/logout'&&req.method==='OPTIONS'){res.writeHead(204,{'Access-Control-Allow-Origin':'null','Access-Control-Allow-Headers':'authorization, content-type','Access-Control-Allow-Methods':'POST'});return res.end();}
  if(req.url==='/dots/api/logout'&&req.method==='POST'){loggedIn=false;return deny(200);}
  if(req.url==='/dots/api/state'&&req.method==='GET')ownerStateReads++;
  const headers={...h,host:'127.0.0.1:'+adapter,'X-Neo-Personal-Gateway':key,...(isPage?{'X-Neo-Dots-Capability':cap}:{})};
  const proxy=http.request({host:'127.0.0.1',port:adapter,path:req.url,method:req.method,headers},r=>{
   const out={...r.headers};
   if(out['content-security-policy'])out['content-security-policy']=out['content-security-policy'].replace('connect-src https://'+host,'connect-src https://'+host+':'+front.address().port);
   res.writeHead(r.statusCode,out);r.pipe(res);
  });proxy.on('error',()=>deny(502));req.pipe(proxy);
 });
 front.listen(0,'127.0.0.1');await once(front,'listening');
 if(native&&process.env.NEO_DOTS_MOBILE_TEST_BEARER){
  const authHeaders={Host:host,'CF-Ray':'isolated-mobile-native','X-Forwarded-Proto':'https',
   Authorization:'Bearer '+process.env.NEO_DOTS_MOBILE_TEST_BEARER,
   'X-Neo-Mobile-Device':process.env.NEO_DOTS_MOBILE_TEST_DEVICE};
  const rest=(route,body)=>new Promise((resolve,reject)=>{
   const payload=body?JSON.stringify(body):undefined;
   const req=http.request({host:'127.0.0.1',port:Number(native),path:'/mobile/actions/'+route,
    method:payload?'POST':'GET',headers:{...authHeaders,...(payload?{'Content-Type':'application/json','Content-Length':Buffer.byteLength(payload)}:{})}},
    res=>{const chunks=[];res.on('data',v=>chunks.push(v));res.on('end',()=>resolve({status:res.statusCode,json:()=>JSON.parse(Buffer.concat(chunks))}));});
   req.on('error',reject);req.end(payload);
  });
  const list=await rest('dots-agents');assert.equal(list.status,200);
  const agents=(await list.json()).agents;assert.equal(agents.length,5);
  assert.ok(!Object.hasOwn(agents[0],'messages'));
  const grants=(await seeded.json()).workers,[first,second]=grants;
  const [seat,other]=agents;
  const scope={seatId:seat.id,slot:seat.slot,generation:seat.generation};
  const tool=async(name,args)=>{
   const r=await fetch(origin+'/private/tool',{method:'POST',headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},
    body:JSON.stringify({name,arguments:args})});assert.equal(r.status,200);return r.json();
  };
  const question=await tool('dot.ask-questions',{seatId:first.seatId,runId:first.runId,
    action:'open',requestId:'fixture-mobile-question',question:'Which scene should I review?'});
  await tool('dot.report',{seatId:second.seatId,runId:second.runId,requestId:'fixture-mobile-other',text:'Independent fixture'});
  const chosen=await rest('dots-thread',scope);assert.equal(chosen.status,200);
  assert.equal((await chosen.json()).pending.id,question.questionId);
  const body={...scope,questionId:question.questionId,text:'Check the opening',requestId:'fixture-mobile-send'};
  assert.equal((await rest('dots-send',{...body,generation:scope.generation+1})).status,409);
  const sent=await rest('dots-send',body);assert.equal(sent.status,200);assert.equal((await sent.json()).answered,true);
  const duplicate=await rest('dots-send',body);assert.equal((await duplicate.json()).duplicate,true);
  const poll=await tool('dot.ask-questions',{seatId:first.seatId,runId:first.runId,
   action:'poll',requestId:'fixture-mobile-poll',questionId:question.questionId});
  assert.equal(poll.answer,'Check the opening');
  const otherView=await rest('dots-thread',{seatId:other.id,slot:other.slot,generation:other.generation});
  assert.equal(otherView.status,200);assert.deepEqual((await otherView.json()).messages.map(m=>m.text),['Independent fixture']);
  console.log('PASS: paired mobile list, exact seat and answer routing, authenticated receipt, and isolated second agent');
 }
 const base='https://'+host+':'+front.address().port,profile=path.join(root,'chrome');
 const pending=new Map();let id=0,browser;
 async function openChrome(){
  browser=start('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',['--headless=new','--disable-background-networking','--no-proxy-server','--no-first-run','--host-resolver-rules=MAP '+host+' 127.0.0.1','--ignore-certificate-errors-spki-list='+spki,'--remote-debugging-port=0','--user-data-dir='+profile,base+'/dots']);
  const debug=(await until(()=>fs.readFile(path.join(profile,'DevToolsActivePort'),'utf8'))).split('\n')[0];
  const tab=await until(async()=>(await (await fetch('http://127.0.0.1:'+debug+'/json/list')).json()).find(x=>x.url.startsWith(base)));
  ws=new WebSocket(tab.webSocketDebuggerUrl);await once(ws,'open');
  ws.onmessage=e=>{const v=JSON.parse(e.data);pending.get(v.id)?.(v.result);pending.delete(v.id);};
 }
 await openChrome();
 const call=(method,params={})=>new Promise(resolve=>{const i=++id;pending.set(i,resolve);ws.send(JSON.stringify({id:i,method,params}));});
 const js=async expression=>(await call('Runtime.evaluate',{expression,awaitPromise:true,returnByValue:true})).result.value;
 if(native){
  await until(()=>js("location.pathname==='/personal/login'&&!!document.querySelector('form')"));
  // The fixture TLS port is forwarded as conventional port 443 to origin.
  await js("document.querySelector('input[name=code]').value='012345';document.querySelector('form').requestSubmit();true");
 }
 try{await until(()=>js("document.querySelector('#count')?.textContent==='5 / 5'"));}catch{throw Error(JSON.stringify({trace,screen:await js("document.body.innerText.slice(0,140)") }));}
 assert.equal(await js("window.origin==='null'&&!document.querySelector('#login')&&!document.querySelector('#login-form')"),true);
 assert.equal(await js("(async()=>{try{return (await fetch('/dots',{credentials:'omit'})).status}catch{return 'blocked'}})()"),native?'blocked':403);
 const initialReads=ownerStateReads;
 await call('Page.reload');
 await until(()=>ownerStateReads>initialReads&&js("document.querySelector('#count')?.textContent==='5 / 5'"));
 const beforeReopen=ownerStateReads;
 const exited=once(browser,'exit');
 ws.send(JSON.stringify({id:++id,method:'Browser.close'}));await exited;
 await fs.rm(path.join(profile,'DevToolsActivePort'),{force:true});
 await openChrome();
 try{await until(()=>ownerStateReads>beforeReopen&&js("document.querySelector('#count')?.textContent==='5 / 5'"));}catch{throw Error(JSON.stringify({trace,screen:await js("document.body.innerText.slice(0,140)") }));}
 await js("document.querySelector('#lock').click()");
 await until(()=>js("location.pathname==='/personal/login'"));
 if(!native)assert.equal(loggedIn,false);
 console.log('PASS: direct adapter denied, real opaque Dots has no app login form, signed-in reload and browser reopen, central sign-out handoff; '+(native?'actual native Gateway':'synthetic gateway fixture'));
}finally{
 ws?.close();for(const p of children.reverse())try{process.kill(-p.pid,'SIGTERM');}catch{}
 front?.closeAllConnections();front?.close();await wait(400);await fs.rm(root,{recursive:true,force:true});
}
