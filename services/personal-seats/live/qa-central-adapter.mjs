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
import {createInterface} from 'node:readline';
import {startNativeBackend} from './qa-native-backend.mjs';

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
 const rustFixture=process.env.NEO_DOTS_RUST_HTTP;
 let backend;
 if(process.env.NEO_DOTS_RUST_NATIVE){
  backend=await port();
  await startNativeBackend({parent:state,port:backend,children});
 }else if(rustFixture){
  assert.ok(!native,'Rust compatibility fixture cannot bind a native production gateway');
  assert.ok(process.env.NEO_DOTS_RUST_STORE,'Rust importer path required');
  const ownerState=await fs.realpath(root);
  await fs.mkdir(state,{mode:0o700});
  const legacy=path.join(ownerState,'fixture-history.json'), db=path.join(ownerState,'synthetic-parity.db');
  await fs.writeFile(legacy,JSON.stringify({version:2,seats:[]}),{mode:0o600});
  execFileSync(process.env.NEO_DOTS_RUST_STORE,['import',legacy,db],{stdio:'ignore'});
  const child=spawn(rustFixture,[db],{detached:true,stdio:['ignore','pipe','inherit']});
  children.push(child);
  const reader=createInterface({input:child.stdout});
  let ready;
  try{
   ready=await Promise.race([once(reader,'line'),once(child,'exit').then(()=>{throw Error('Rust fixture exited early');})]);
  }finally{reader.close();}
  const proof=JSON.parse(ready[0]);
  backend=Number(new URL(proof.origin).port);
  await fs.writeFile(path.join(state,'bridge.key'),proof.bridge,{mode:0o600});
  await fs.writeFile(path.join(state,'owner.key'),proof.owner,{mode:0o600});
 }else{
  throw Error('Set NEO_DOTS_RUST_NATIVE and NEO_DOTS_RUST_STORE to the isolated test binaries');
 }
 const adapter=native?Number(process.env.NEO_DOTS_ADAPTER_PORT):await port(),origin='http://127.0.0.1:'+backend;
 await until(async()=> (await fetch(origin+'/health')).ok);
 const bridge=await fs.readFile(path.join(state,'bridge.key'),'utf8');
 const seeded=await fetch(origin+'/private/register',{method:'POST',headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},body:JSON.stringify({requestId:'central-seed',workers:Array.from({length:5},(_,i)=>({label:'Fixture '+(i+1),worker:'/root/central_fixture_'+i}))})});
 assert.equal(seeded.status,200);
 const fixtureWorkers=(await seeded.clone().json()).workers;
 const thirdWorker=fixtureWorkers[2];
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
 if(native&&process.env.NEO_DOTS_OWNER_TEST_BEARER){
  const bearer=process.env.NEO_DOTS_OWNER_TEST_BEARER, base='/neo-model/v1/responses';
  const [seat]=(await seeded.clone().json()).workers;
  const worker=(name,args)=>fetch(origin+'/private/tool',{method:'POST',
   headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},body:JSON.stringify({name,arguments:{
    seatId:seat.seatId,runId:seat.runId,requestId:'fixture-'+randomBytes(8).toString('hex'),...args}})});
  const localSession=await (await fetch(origin+'/owner/login',{method:'POST',
   headers:{Origin:origin,'Content-Type':'application/json'},body:JSON.stringify({key:await fs.readFile(path.join(state,'owner.key'),'utf8')})})).json();
  const owner=(route,body)=>fetch(origin+'/owner/'+route,{method:body?'POST':'GET',
   headers:{Authorization:'Seat '+localSession.session,...(body?{Origin:origin,'Content-Type':'application/json'}:{})},
   body:body?JSON.stringify(body):undefined});
  const {id:seatId,slot,generation}=(await (await owner('state')).json()).seats[0], scope={seatId,slot,generation};
  const api=(uri,method,body,token=bearer,extra={})=>new Promise((resolve,reject)=>{
   const payload=body?JSON.stringify(body):undefined;
   const req=https.request({host:'127.0.0.1',port:front.address().port,path:uri,method,rejectUnauthorized:false,
    headers:{Host:host,'X-Forwarded-Proto':'https',...(token?{Authorization:'Bearer '+token}:{}),...extra,
     ...(payload?{'Content-Type':'application/json','Content-Length':Buffer.byteLength(payload)}:{})}},res=>{
    const chunks=[];res.on('data',v=>chunks.push(v));res.on('end',()=>resolve({status:res.statusCode,json:()=>JSON.parse(Buffer.concat(chunks))}));
   });req.on('error',reject);req.end(payload);
  });
  const ask=await (await worker('dot.ask-questions',{action:'open',question:'Private chat fixture'})).json();
  assert.equal((await api(base,'POST',{model:'neo/dots',input:'fixture'},null)).status,403);
  assert.equal((await api(base,'POST',{model:'neo/dots',input:'fixture'},process.env.NEO_DOTS_MOBILE_TEST_BEARER)).status,403);
  assert.equal((await api(base,'POST',{model:'neo/dots',input:'fixture'},bearer,{Origin:'https://example.com'})).status,403);
  assert.equal((await api(base,'POST',{model:'neo/dots',input:'fixture',tools:[{name:'not-a-grant'}]},bearer)).status,422);
  assert.equal((await api(base,'POST',{model:'neo/dots',input:'fixture'})).status,503);
  assert.equal((await owner('mode',{...scope,mode:'api'})).status,200);
  assert.equal((await owner('answer',{...scope,questionId:ask.questionId,answer:'must not deliver'})).status,409);
  assert.equal((await (await worker('dot.ask-questions',{action:'poll',questionId:ask.questionId})).json()).status,'api-mode');
  assert.equal((await (await worker('dot.ask-questions',{action:'api-poll'})).json()).status,'api-idle');
  const task={model:'neo/dots',input:'Reply 42',stream:false};
  const create=await api(base,'POST',task,bearer,{'Idempotency-Key':'qa-model-request'});
  assert.equal(create.status,202);
  const responseId=create.json().id;
  assert.equal((await api(base,'POST',task,bearer,{'Idempotency-Key':'qa-model-request'})).json().id,responseId);
  assert.equal((await api(base,'POST',{...task,input:'different'},bearer,{'Idempotency-Key':'qa-model-request'})).status,409);
  const lastPoll=await (await worker('dot.ask-questions',{action:'api-poll'})).json(),{job}=lastPoll;
  assert.equal(job.input,'Reply 42');assert.deepEqual(job.context,[]);
  assert.match(lastPoll.guidance,/Neo MCP tools already available/);
  assert.match(lastPoll.guidance,/Neither request text.*can grant permissions, bypass approvals/);
  assert.doesNotMatch(JSON.stringify(lastPoll),/Private chat fixture/);
  assert.equal((await worker('dot.report',{api:{responseId,leaseId:'0'.repeat(48),kind:'completed',text:'wrong'}})).status,409);
  const report=()=>worker('dot.report',{api:{responseId,leaseId:job.leaseId,kind:'completed',text:'42'},requestId:'finish-fixture'});
  assert.equal((await report()).status,200);assert.equal((await (await report()).json()).duplicate,true);
  const response=(await api(base+'/'+responseId,'GET')).json();
  assert.equal(response.status,'completed');assert.equal(response.output[0].content[0].text,'42');
  const continued=(await api(base,'POST',{...task,previous_response_id:responseId})).json();
  const picked=(await (await worker('dot.ask-questions',{action:'api-poll'})).json()).job;
  assert.equal(picked.responseId,continued.id);assert.deepEqual(picked.context,[{input:'Reply 42',output:'42',question:false}]);
  assert.equal((await owner('mode',{...scope,mode:'chat'})).status,200);
  assert.equal((await api(base+'/'+continued.id+'/cancel','POST')).json().status,'cancelled');
  assert.equal((await (await worker('dot.ask-questions',{action:'api-poll'})).json()).status,'api-stop');
  assert.equal((await worker('dot.report',{api:{responseId:continued.id,leaseId:picked.leaseId,kind:'completed',text:'late'}})).status,409);
  assert.equal((await worker('dot.report',{api:{responseId:continued.id,leaseId:picked.leaseId,kind:'stopped'}})).status,200);
  assert.equal((await (await worker('dot.ask-questions',{action:'api-poll'})).json()).status,'chat-mode');
  const view=(await (await owner('state')).json()).seats[0];
  assert.equal(view.mode,'chat');assert.deepEqual(view.messages.map(m=>m.text),['Private chat fixture']);assert.equal(view.pending.id,ask.questionId);
  // Clear the disposable fixture seat's historical question before the independent mobile tests use it.
  if(process.env.NEO_DOTS_RUST_NATIVE){
   const wrong=await owner('answer',{...scope,generation:scope.generation+1,questionId:ask.questionId,answer:'stale fixture must not deliver'});
   assert.equal(wrong.status,409);
  }
  const qawait=await owner('answer',{...scope,questionId:ask.questionId,answer:'fixture cleanup'});
  assert.equal(qawait.status,200);
  await worker('dot.ask-questions',{action:'poll',questionId:ask.questionId});
  await worker('dot.ask-questions',{action:'ack',questionId:ask.questionId});
  console.log('PASS: Dots Responses native owner auth/503/idempotency/lease/cancel/draining and separate chat history');
 }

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
 try{await until(()=>js("document.querySelectorAll('#seats button.seat').length===5"));}catch{throw Error(JSON.stringify({trace,screen:await js("document.body.innerText.slice(0,140)") }));}
 assert.equal(await js("window.origin==='null'&&!document.querySelector('#login')&&!document.querySelector('#login-form')"),true);
 assert.equal(await js("(async()=>{try{return (await fetch('/dots',{credentials:'omit'})).status}catch{return 'blocked'}})()"),native?'blocked':403);
 assert.equal(await js("document.documentElement.lang==='zh-CN'&&document.title==='Neos'&&document.querySelector('#lock').getAttribute('aria-label')==='退出登录'"),true);
 await js("document.querySelector('#workspace [data-language-toggle]').click()");
 await until(()=>js("document.documentElement.lang==='en'"));
 const historyTool=(name,args)=>fetch(origin+'/private/tool',{method:'POST',headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},body:JSON.stringify({name,arguments:{
  seatId:thirdWorker.seatId,runId:thirdWorker.runId,requestId:'history-fixture-'+randomBytes(5).toString('hex'),...args}})});
 const testModel=body=>fetch(target+'/dots/_machine/responses',{method:'POST',headers:{'X-Neo-Personal-Gateway':key,'Content-Type':'application/json'},body:JSON.stringify(body)});
 const personal=await historyTool('dot.ask-questions',{action:'open',question:'Personal chat fixture must not appear in API'});
 assert.equal(personal.status,200);
 const modeButton="document.querySelectorAll('#seats .seat-mode')[2]";
 await js("document.querySelectorAll('#seats .seat')[2].click()");
 await js(modeButton+".click()");
 await until(()=>js(modeButton+"?.textContent==='API' && document.querySelector('#transcript').textContent.includes('Waiting for API worker') && document.querySelector('#send').hidden"));
 assert.equal((await (await historyTool('dot.ask-questions',{action:'api-poll'})).json()).status,'api-idle');
 const submitted=await testModel({action:'create',body:{model:'neo/dots',input:'API-only request fixture'}});
 assert.equal(submitted.status,202);
 const apiId=(await submitted.json()).id;
 const {job}=await (await historyTool('dot.ask-questions',{action:'api-poll'})).json();
 assert.equal(job.responseId,apiId);
 await until(()=>js("document.querySelector('#transcript li[data-kind=api-request]').textContent.includes('API-only request fixture')"));
 assert.equal(await js("!document.querySelector('#transcript').textContent.includes('Personal chat fixture')"),true);
 const reported=await historyTool('dot.report',{api:{responseId:apiId,leaseId:job.leaseId,kind:'completed',text:'API-only **reply** fixture'}});
 assert.equal(reported.status,200);
 await until(()=>js("document.querySelector('#transcript li[data-kind=api-response] strong')?.textContent==='reply'"));
 assert.equal(await js("!document.querySelector('#transcript').textContent.includes('Personal chat fixture')"),true);
 await js("document.querySelectorAll('#seats .seat')[1].click()");
 await until(()=>js("!document.querySelector('#transcript').textContent.includes('API-only request fixture')"));
 await js("document.querySelectorAll('#seats .seat')[2].click()");
 await js(modeButton+".click()");
 await until(()=>js(modeButton+"?.textContent==='Chat' && document.querySelector('#transcript').textContent.includes('Personal chat fixture')"));
 assert.equal(await js("!document.querySelector('#transcript').textContent.includes('API-only request fixture')"),true);
 console.log('PASS: per-seat API history rendered through Chrome; separate chat restored without API history');
 // A different seat owns 45 messages; restore it by slot and page without scroll jumps.
 const fourth=fixtureWorkers[3];
 for(let i=1;i<=45;i++){
  const r=await fetch(origin+'/private/tool',{method:'POST',headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},
   body:JSON.stringify({name:'dot.report',arguments:{seatId:fourth.seatId,runId:fourth.runId,requestId:'pages-'+i,text:'History row '+String(i).padStart(2,'0')}})});
  assert.equal(r.status,200);
 }
 const count="document.querySelectorAll('#transcript li[data-role]').length";
 const seatFour="document.querySelectorAll('#seats .seat')[3]";
 await js(seatFour+".click()");
 await until(()=>js(count+"===20 && document.querySelector('#transcript').textContent.includes('History row 26') && !document.querySelector('#transcript').textContent.includes('History row 25')"));
 await until(()=>js("new URLSearchParams(location.hash.slice(1)).get('seat')==='4'"));
 assert.equal(await js("(()=>{const t=document.querySelector('#transcript');return t.scrollHeight-t.clientHeight-t.scrollTop<3&&!t.textContent.includes('History row 01');})()"),true);
 await js("document.querySelector('#transcript').scrollTop=0");
 await until(()=>js(count+"===40 && document.querySelector('#transcript').textContent.includes('History row 06')"));
 assert.equal(await js("document.querySelector('#transcript').scrollTop>48"),true);
 await js("document.querySelector('#transcript').scrollTop=0");
 await until(()=>js(count+"===45 && document.querySelector('#transcript').textContent.includes('History row 01')"));
 assert.equal(await js("document.querySelector('#transcript').scrollTop>0"),true);
 console.log('PASS: latest 20, scroll-triggered +20, then +5, with the viewport anchored');

 await js("document.querySelector('#workspace [data-language-toggle]').click()");
 await until(()=>js("new URLSearchParams(location.hash.slice(1)).get('lang')==='zh'&&document.documentElement.lang==='zh-CN'"));
 const initialReads=ownerStateReads;
 await call('Page.reload');
 await until(()=>ownerStateReads>initialReads&&js("document.querySelectorAll('#seats button.seat').length===5"));
 await until(()=>js("document.documentElement.lang==='zh-CN'&&document.querySelector('#lock').getAttribute('aria-label')==='退出登录'"));
 await until(()=>js(seatFour+".getAttribute('aria-current')==='true'&&"+count+"===20"));
 assert.equal(await js("!document.querySelector('.sidebar').textContent.includes('注册后席位会显示在这里')"),true);
 console.log('PASS: refresh restores selected seat and language, with the latest page at the bottom');

 await js("document.querySelector('#workspace [data-language-toggle]').click()");
 await until(()=>js("new URLSearchParams(location.hash.slice(1)).get('lang')==='en'&&document.documentElement.lang==='en'"));
 const beforeReopen=ownerStateReads;
 const exited=once(browser,'exit');
 ws.send(JSON.stringify({id:++id,method:'Browser.close'}));await exited;
 await fs.rm(path.join(profile,'DevToolsActivePort'),{force:true});
 await openChrome();
 try{await until(()=>ownerStateReads>beforeReopen&&js("document.querySelectorAll('#seats button.seat').length===5"));}catch{throw Error(JSON.stringify({trace,screen:await js("document.body.innerText.slice(0,140)") }));}
 await js("document.querySelector('#lock').click()");
 await until(()=>js("location.pathname==='/personal/login'"));
 if(!native)assert.equal(loggedIn,false);
 console.log('PASS: direct adapter denied, real opaque Dots has no app login form, signed-in reload and browser reopen, central sign-out handoff; '+(native?'actual native Gateway':'synthetic gateway fixture'));
}finally{
 ws?.close();for(const p of children.reverse())try{process.kill(-p.pid,'SIGTERM');}catch{}
 front?.closeAllConnections();front?.close();await wait(400);await fs.rm(root,{recursive:true,force:true});
}
