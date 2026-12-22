// Isolated trusted Chromium proof; no production network, state or credentials.
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import https from 'node:https';
import net from 'node:net';
import {createHash,createPublicKey,randomBytes,scryptSync} from 'node:crypto';
import {execFileSync,spawn} from 'node:child_process';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import {startNativeBackend} from './qa-native-backend.mjs';
import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
const d=await fs.mkdtemp(path.join(os.tmpdir(),'dots-path-test-')),priv=path.join(d,'priv'),state=path.join(d,'state');
await fs.mkdir(priv,{mode:0o700});
const wait=ms=>new Promise(r=>setTimeout(r,ms)), children=[];
async function until(fn){for(let i=0;i<285;i++){try{const x=await fn();if(x)return x;}catch{}await wait(45);}throw Error('Fixture did not settle');}
async function port(){const s=net.createServer();s.listen(0,'127.0.0.1');await once(s,'listening');const p=s.address().port;await new Promise(r=>s.close(r));return p;}
const run=(cmd,args,env=process.env)=>{const p=spawn(cmd,args,{stdio:'ignore',detached:true,env});children.push(p);return p;};
const source=(p)=>new URL(p,import.meta.url).pathname;
const hostname='my.neo.qili2.com',key=path.join(d,'ssl.key'),cert=path.join(d,'ssl.crt');
const nativeFront=Number(process.argv[2]??0),promptRequests=[];
let front,ws;
try{
 execFileSync('openssl',['req','-x509','-newkey','rsa:2048','-nodes','-keyout',key,'-out',cert,'-days','1','-subj','/CN='+hostname],{stdio:'ignore'});
 const n=nativeFront?nativeFront+1:await port();let p,db;
 const testSkill=path.join(d,'catalog','SKILL.md'),skillCLI=path.join(d,'neo-skill-fixture');
 await fs.mkdir(path.dirname(testSkill),{mode:0o700});
 await fs.writeFile(testSkill,'# Fixture skill\n',{mode:0o600});
 await fs.writeFile(skillCLI,`#!${process.execPath}\nif(process.argv.slice(2).join(' ')!=='skill list')process.exit(1);\nconsole.log(${JSON.stringify(JSON.stringify([{name:'design-fixture',path:testSkill,description:'Review the demo storyboard. This detail is not needed in the picker.'}]))});\n`,{mode:0o700});
 p=await port();
 const gatewayKey=nativeFront?process.argv[3]:path.join(priv,'gateway.key');
 const trust=nativeFront?await fs.readFile(gatewayKey,'utf8'):randomBytes(32).toString('hex'),cap=randomBytes(32).toString('hex');
 if(!nativeFront)await fs.writeFile(gatewayKey,trust,{mode:0o600});
 ({db}=await startNativeBackend({parent:state,port:p,children,skillCLI,gatewayPort:n,gatewayKey}));
 const master='http://127.0.0.1:'+p;
 await until(async()=> (await fetch(master+'/health')).ok);
 const bridge=await fs.readFile(path.join(state,'bridge.key'),'utf8');
 const seed=await fetch(master+'/private/register',{method:'POST',headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},body:JSON.stringify({requestId:'safe-path-fixture',workers:Array.from({length:5},(_,i)=>({label:'Fixture '+(i+1),worker:'/root/path_fixture_'+i}))})});
 assert.equal(seed.status,200);
 const {workers}=await seed.json(), {seatId,runId}=workers[0];
 const paths=[];
 const localKey=await fs.readFile(path.join(state,'owner.key'),'utf8');
 const ownerPost=async(route,body,session)=>{
  const res=await fetch(master+'/owner/'+route,{method:'POST',headers:{Origin:master,'Content-Type':'application/json',...(session?{Authorization:'Seat '+session}:{})},body:JSON.stringify(body)});
  return [res.status,await res.json()];
 };
 const [loginStatus,login]=await ownerPost('login',{key:localKey});assert.equal(loginStatus,200);
 const localHeaders={Authorization:'Seat '+login.session};
 const scope={composer:1,slot:1,generation:1,seatId};
 const bundle=[{name:'../safe-fixture.txt',data:Buffer.from('fixture').toString('base64')}];
 const uploadCount=async()=> (await fs.readdir(path.join(state,'uploads'))).length;

 const bridgeCall=async(name,arguments_,status=200)=>{const r=await fetch(master+'/private/tool',{
  method:'POST',headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},
  body:JSON.stringify({name,arguments:arguments_})
 });assert.equal(r.status,status);return r.json();};
 const provider=spawn(process.execPath,[source('./provider.mjs'),state,String(p)],{stdio:['pipe','pipe','ignore'],detached:true});children.push(provider);
 const lines=createInterface({input:provider.stdout}),providerReplies=new Map();let rpcId=0;
 lines.on('line',line=>{const response=JSON.parse(line);providerReplies.get(response.id)?.(response.result);providerReplies.delete(response.id);});
 function rpc(method,params={}){
  const id=++rpcId;
  return new Promise((resolve,reject)=>{
   const timer=setTimeout(()=>{providerReplies.delete(id);reject(Error('Provider reply timed out'));},5000);
   providerReplies.set(id,value=>{clearTimeout(timer);resolve(value);});
   provider.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');
  });
 }
 const declarations=(await rpc('tools/list')).tools,reportSchema=declarations.find(t=>t.name==='dot.report').inputSchema;
 assert.equal(reportSchema.properties.title.maxLength,80);assert.ok(!reportSchema.required.includes('title'));
 assert.deepEqual(reportSchema.oneOf[0].anyOf,[{required:['text']},{required:['title']}]);
 const providerReport=async arguments_=>{
  const value=await rpc('tools/call',{name:'dot.report',arguments:arguments_});
  return {error:value.isError,body:JSON.parse(value.content[0].text)};
 };
 const ask=(action,args={})=>bridgeCall('dot.ask-questions',{seatId,runId,action,...args});
 for(let i=0;i<20;i++)await bridgeCall('dot.report',{seatId,runId,requestId:'working-'+i,text:'Fixture report '+i+' '+('Long enough for transcript scrolling. '.repeat(10))});
 const sample=path.join(d,'qa-file.txt'),discard=path.join(d,'discard-file.txt');
 const sampleBytes=Buffer.alloc(2*1024*1024,65);await fs.writeFile(sample,sampleBytes,{mode:0o600});await fs.writeFile(discard,'remove me',{mode:0o600});
 let signedIn=true;
 front=https.createServer({key:await fs.readFile(key),cert:await fs.readFile(cert)},(req,res)=>{
  paths.push(req.url);
  if(req.url==='/link-target'){
   res.writeHead(200,{'Content-Type':'text/html','Cache-Control':'no-store'});
   return res.end('<title>Fixture destination</title><p>Destination loaded</p>');
  }
  if(req.url==='/files/hostile.html'){
   res.writeHead(200,{'Content-Type':'text/html','Set-Cookie':'ambient=fake; Path=/; Secure; HttpOnly; SameSite=Strict'});
   return res.end(`<iframe id="f" src="/dots"></iframe><script>
   (async()=>{window.proof={};
      try{proof.read=(await fetch('/dots/api/state')).status}catch{proof.read='blocked'}
      try{proof.write=(await fetch('/dots/api/steer',{method:'POST',headers:{'Content-Type':'application/json'},body:'{}'})).status}catch{proof.write='blocked'}
      try{proof.frame=!!document.querySelector('#f').contentWindow.document.querySelector('#key')}catch{proof.frame=false}
      const child=window.open('/dots');await new Promise(r=>setTimeout(r,400));
      try{proof.popup=!!child.document.body}catch{proof.popup=false}
      proof.done=true;
   })();</script>`);
  }
  const deny=(status,headers={})=>{res.writeHead(status,headers);res.end('{}');};
  const isPage=req.url==='/dots', headers=req.headers;
  const cors={'Access-Control-Allow-Origin':'null','Vary':'Origin'};
  if(req.url==='/dots/api/prompt'&&req.method==='POST')promptRequests.push({
   scoped:/^Seat [0-9a-f]{64}$/.test(headers.authorization??''),cookie:!!headers.cookie,origin:headers.origin
  });
  if(!nativeFront&&req.url==='/personal/login'){res.writeHead(200,{'Content-Type':'text/html'});return res.end('<h1>Fixture personal sign-in</h1>');}
  if(!nativeFront&&isPage) {
   if(headers['sec-fetch-mode']!=='navigate'||headers['sec-fetch-dest']!=='document')return deny(403);
   if(!signedIn){res.writeHead(303,{Location:'/personal/login'});return res.end();}
  } else if(!nativeFront) {
   if(headers.origin!=='null')return deny(403);
   if(req.method!=='OPTIONS'&&(!signedIn||headers.authorization!=='Seat '+cap))return deny(401,cors);
   if(req.url==='/dots/api/logout'){
    if(req.method==='OPTIONS')return deny(204,{...cors,'Access-Control-Allow-Methods':'POST','Access-Control-Allow-Headers':'authorization, content-type'});
    signedIn=false;return deny(200,cors);
   }
  }
  // Native fixture owns the real origin/proof rules. Translate only the
  // ephemeral TLS front's external port to the fixture's canonical origin.
  const fwd={...headers,host:hostname};
  if(nativeFront){
   fwd['cf-ray']='neo-dots-composer-fixture';
   if(fwd.origin==='https://'+hostname+':'+front.address().port)fwd.origin='https://'+hostname;
  }else{
   fwd['X-Neo-Personal-Gateway']=trust;
   if(isPage)fwd['X-Neo-Dots-Capability']=cap;
  }
  const proxy=http.request({host:'127.0.0.1',port:nativeFront||n,path:req.url,method:req.method,headers:fwd},r=>{
   const headers={...r.headers}; // Fixture TLS uses an ephemeral port, production uses 443.
   if(headers['content-security-policy'])headers['content-security-policy']=headers['content-security-policy'].replace('connect-src https://'+hostname,'connect-src https://'+hostname+':'+front.address().port);
   res.writeHead(r.statusCode,headers);r.pipe(res);
  });proxy.on('error',()=>{res.writeHead(502);res.end();});req.pipe(proxy);
 });
 front.listen(0,'127.0.0.1');await once(front,'listening');
 const base='https://'+hostname+':'+front.address().port,profile=path.join(d,'chrome');
 const spki=createHash('sha256').update(createPublicKey(await fs.readFile(cert)).export({type:'spki',format:'der'})).digest('base64');
 run('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',['--headless=new','--disable-background-networking','--no-first-run','--no-default-browser-check','--no-proxy-server','--disable-popup-blocking','--host-resolver-rules=MAP '+hostname+' 127.0.0.1','--ignore-certificate-errors-spki-list='+spki,'--remote-debugging-port=0','--user-data-dir='+profile,base+'/dots']);
 const debug=(await until(()=>fs.readFile(path.join(profile,'DevToolsActivePort'),'utf8'))).split('\n')[0];
 const tabs=await (await fetch('http://127.0.0.1:'+debug+'/json/list')).json();
 ws=new WebSocket(tabs.find(t=>t.url.startsWith(base)).webSocketDebuggerUrl);await once(ws,'open');
 const queue=new Map();let seq=0;
 ws.addEventListener('message',e=>{const x=JSON.parse(e.data);queue.get(x.id)?.(x);queue.delete(x.id);});
 const cdp=(method,params={})=>new Promise(r=>{const id=++seq;queue.set(id,r);ws.send(JSON.stringify({id,method,params}));});
 const js=async expression=>(await cdp('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true})).result?.result?.value;
 await cdp('Emulation.setDeviceMetricsOverride',{width:1280,height:900,deviceScaleFactor:1,mobile:false});
 if(nativeFront){
  await until(()=>js("location.pathname==='/personal/login'&&!!document.querySelector('#sign-in-code')"));
  await js("document.querySelector('#sign-in-code').value='012345';document.querySelector('form').requestSubmit()");
 }
 await until(()=>js("document.readyState==='complete'&&!!document.querySelector('meta[name=neo-dots-capability]')"));
 assert.equal(await js('window.origin'),'null');
 assert.equal(await js("(async()=>{try{return (await fetch('/dots/api/state',{credentials:'omit'})).status}catch{return 'failed'}})()"),401);
 await until(()=>js("document.querySelectorAll('#seats button.seat').length===5"));
 assert.equal(await js("document.documentElement.lang==='zh-CN'&&document.querySelector('.neo-agents-header h1').textContent==='Neos'&&!document.querySelector('#count')&&document.querySelector('.neo-agents-header [role=switch]').getAttribute('aria-checked')==='true'&&document.querySelector('#lock svg')&&document.querySelector('#lock').getAttribute('aria-label')==='退出登录'"),true);
 await js("document.querySelector('.neo-agents-header [role=switch]').click()");
 await until(()=>js("document.documentElement.lang==='en'&&document.querySelector('#lock').getAttribute('aria-label')==='Sign out'"));

 const atEnd="(()=>{const t=document.querySelector('#transcript');return t.scrollHeight-t.clientHeight-t.scrollTop<3&&t.scrollTop>0;})()";
 assert.equal(await js(atEnd),true);
 assert.equal(await js("document.querySelector('.heading #lock')?.getAttribute('aria-label')==='Sign out' && !document.querySelector('.sidebar .eyebrow')"),true);
 assert.equal(await js("getComputedStyle(document.querySelector('.seat-name')).whiteSpace==='nowrap' && getComputedStyle(document.querySelector('.seat-name')).textOverflow==='ellipsis'"),true);
 assert.equal(await js("document.querySelector('time.message-time')?.textContent==='Just now' && !!document.querySelector('time.message-time')?.dateTime"),true);
 assert.equal(await js("formatMessageTime(new Date(2026,7,4,14,0),new Date(2026,7,5,12,0)).startsWith('Yesterday,')"),true);

 assert.equal(await js("(()=>{const a=document.querySelector('#transcript .message-role');return a.textContent==='Fixture 1'&&a.getBoundingClientRect().height===1&&getComputedStyle(a).clipPath!=='none';})()"),true);
 const diagram=(data)=>['```mermaid',data,'```'].join('\n');
 assert.equal(await js("document.querySelector('#seats button.seat').innerText.trim()"),'Fixture 1');
 await js("document.querySelector('#transcript').scrollTop=50;window.qaFirstBubble=document.querySelector('#transcript li')");
 const titlePayload={seatId,runId,requestId:'first-title',title:'  Review  Dots  '};
 const firstTitle=await providerReport(titlePayload);
 assert.equal(firstTitle.error,false);assert.equal(firstTitle.body.title,'Review Dots');
 const duplicateTitle=await providerReport({...titlePayload,title:'Review Dots'});
 assert.equal(duplicateTitle.body.duplicate,true);assert.equal(duplicateTitle.body.receiptId,firstTitle.body.receiptId);
 assert.equal((await providerReport({...titlePayload,title:'Different'})).error,true);
 assert.equal((await providerReport({...titlePayload,requestId:'wrong-grant',runId:'8'.repeat(48)})).error,true);
 await until(()=>js("document.querySelector('#seats button.seat').innerText.trim()==='Review Dots'"));
 assert.equal(await js("document.querySelector('#transcript').scrollTop===50&&document.querySelector('#transcript li')===qaFirstBubble&&document.querySelector('#transcript').children.length===20"),true);
 await js("document.querySelector('#transcript').scrollTop=document.querySelector('#transcript').scrollHeight");
 const md=['## Fixture Markdown','**bold** and _italic_ and ~~gone~~.','- [x] checked','- [ ] open','',
  '|name|value|','|---|---|','|plan|ready|','','> Quote here','',
  '```js','console.log("<not-html>");','```','','[Safe]('+base+'/link-target)',
  '<img src="/dots/should-not-load" onerror="window.testInjected=true">','',
  '[bad](javascript:alert(1)) ![Remote](/dots/should-not-load)'].join('\n');
 const both=await providerReport({seatId,runId,requestId:'markdown',title:'Verify Dots',text:md});
 assert.equal(both.error,false);assert.equal(both.body.title,'Verify Dots');
 await until(()=>js("!!document.querySelector('#transcript .dots-message h2')"));
 assert.equal(await js("(()=>{const t=document.querySelector('#transcript');return ['h2','strong','em','s','table','blockquote','pre code','input:checked'].every(x=>!!t.querySelector('.dots-message '+x))&&t.querySelector('a').rel==='noopener noreferrer'&&t.querySelectorAll('a').length===1&&!t.querySelector('img')&&!window.testInjected;})()"),true);
 assert.equal(paths.includes('/link-target'),false);
 const clickAt=await js("(()=>{const a=document.querySelector('#transcript .dots-message a');a.scrollIntoView({block:'center'});const r=a.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};})()");
 for(const type of ['mousePressed','mouseReleased'])await cdp('Input.dispatchMouseEvent',{type,...clickAt,button:'left',clickCount:1});
 const opened=await until(async()=> (await (await fetch('http://127.0.0.1:'+debug+'/json/list')).json()).find(t=>t.url===base+'/link-target'&&t.title==='Fixture destination'));
 const popup=new WebSocket(opened.webSocketDebuggerUrl);await once(popup,'open');
 try{
  const result=once(popup,'message');
  popup.send(JSON.stringify({id:1,method:'Runtime.evaluate',params:{expression:"({opener:!!window.opener,referrer:document.referrer,ordinaryOrigin:location.origin===window.origin,loaded:document.body.innerText.includes('Destination loaded')})",returnByValue:true}}));
  const [message]=await result;
  assert.deepEqual(JSON.parse(message.data).result.result.value,{opener:false,referrer:'',ordinaryOrigin:true,loaded:true});
 }finally{popup.close();}
 await cdp('Page.bringToFront');
 await js("document.querySelector('#transcript .dots-message a').focus()");
 const keyboard={key:'Enter',code:'Enter',windowsVirtualKeyCode:13,nativeVirtualKeyCode:36};
 await cdp('Input.dispatchKeyEvent',{type:'rawKeyDown',...keyboard});
 await cdp('Input.dispatchKeyEvent',{type:'keyUp',...keyboard});
 await until(async()=> (await (await fetch('http://127.0.0.1:'+debug+'/json/list')).json()).some(t=>t.id!==opened.id&&t.url===base+'/link-target'));
 await cdp('Page.bringToFront');
 assert.equal(await js('window.origin'),'null');
 await js("document.querySelector('#transcript').scrollTop=document.querySelector('#transcript').scrollHeight");
 const chartCases=[
   'flowchart LR\nA[Build] --> B{Ready?}',
   'sequenceDiagram\nAlice->>Bob: Hello\nBob-->>Alice: OK',
   'classDiagram\nclass User\nclass Store\nUser --> Store',
   'stateDiagram-v2\n[*] --> Waiting\nWaiting --> Done\nDone --> [*]',
   'erDiagram\nCUSTOMER ||--o{ ORDER : places',
   'gantt\ndateFormat YYYY-MM-DD\nsection Launch\nPlan :a1, 2026-12-15, 2d',
   'pie title Share\n"One" : 2\n"Two" : 5',
   'xychart-beta\nx-axis [A, B]\ny-axis 0 --> 10\nbar [3, 7]'
 ];
 for(const [i,value] of chartCases.entries()){
  await bridgeCall('dot.report',{seatId,runId,requestId:'chart-'+i,text:diagram(value)});
  try{await until(()=>js("(()=>{const f=document.querySelector('#transcript > li:last-child figure');const img=f?.querySelector('img');return img?.complete&&img.naturalWidth>0;})()"));}
  catch{throw Error('Chart failed: '+i+': '+await js("document.querySelector('#transcript > li:last-child').innerText.slice(-256)"));}
  assert.equal(await js("document.querySelector('#transcript > li:last-child figure img').getAttribute('src').startsWith('blob:')"),true);
 }
 for(const [i,value] of ['flowchart LR\nA -->','flowchart TD\nA --> B\nclick A "https://example.test/no-request"','flowchart TD\n'+('A'.repeat(3090))].entries()){
  await bridgeCall('dot.report',{seatId,runId,requestId:'rejected-'+i,text:diagram(value)});
  await until(()=>js("document.querySelector('#transcript > li:last-child figure')?.innerText.includes('Mermaid source:')&&!document.querySelector('#transcript > li:last-child figure img')"));
 }
 assert.ok(paths.every(p=>!p.includes('should-not-load')&&!p.includes('no-request')));
 assert.equal(await js("(()=>{const h=document.querySelector('.neo-agents-header'),title=h.querySelector('h1'),sw=h.querySelector('[role=switch]'),out=h.querySelector('#lock'),v=[title,sw,out].map(e=>e.getBoundingClientRect());return getComputedStyle(title).whiteSpace==='nowrap'&&v.every(b=>b.right<=h.getBoundingClientRect().right+1)&&Math.max(...v.map(b=>(b.top+b.bottom)/2))-Math.min(...v.map(b=>(b.top+b.bottom)/2))<1})()"),true);
 const noTopBanner=await js("!document.querySelector('body > header')&&document.querySelector('#workspace').getBoundingClientRect().top===0&&document.querySelector('#transcript').getBoundingClientRect().top<68&&!!document.querySelector('.sidebar #lock')");
 assert.equal(noTopBanner,true);
 const geometry=()=>js("(()=>{const p=document.querySelector('.compose-pill'),a=document.querySelector('#attach'),t=document.querySelector('#prompt'),b=document.querySelector('#send-button'),r=p.getBoundingClientRect(),l=a.getBoundingClientRect(),m=t.getBoundingClientRect(),n=b.getBoundingClientRect();return {height:r.height,width:r.width,left:l.right<=m.left,right:m.right<=n.left,inside:r.right<=innerWidth,white:getComputedStyle(p).backgroundColor==='rgb(255, 255, 255)',blue:getComputedStyle(b).backgroundColor==='rgb(37, 99, 235)',arrow:!!b.querySelector('svg')};})()");
 const viewport=()=>js("(()=>{const w=document.querySelector('#workspace').getBoundingClientRect(),c=document.querySelector('#chat').getBoundingClientRect(),t=document.querySelector('#transcript'),r=t.getBoundingClientRect(),p=document.querySelector('.compose-pill').getBoundingClientRect(),left=document.querySelector('.sidebar');return {height:innerHeight,workspace:w.height,chat:c.height,list:r.height,top:c.top,bottom:c.bottom,gap:p.top-r.bottom,pill:p.bottom,doc:document.documentElement.scrollHeight,scrolls:t.scrollHeight>t.clientHeight,leftIndependent:getComputedStyle(left).overflowY==='auto',leftOverflow:left.scrollHeight>left.clientHeight};})()");
 const checkViewport=async(minFraction)=>{
  const v=await viewport();assert.equal(v.workspace,v.height);assert.ok(v.doc<=v.height+1);
  assert.ok(v.bottom>=v.height-10&&v.pill<=v.height&&v.gap>=0&&v.list>=v.chat*minFraction&&v.scrolls&&v.leftIndependent,JSON.stringify(v));
  return v;
 };
 const desktopHeight=await checkViewport(.70);assert.ok(desktopHeight.chat>=desktopHeight.height-10);
 const desktop=await geometry();
 assert.ok(desktop.height>=54&&desktop.left&&desktop.right&&desktop.inside&&desktop.white&&desktop.arrow);
 await cdp('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:2,mobile:true});
 const mobileHeight=await checkViewport(.65);assert.ok(mobileHeight.leftOverflow);
 const mobile=await geometry();
 assert.ok(mobile.width<desktop.width&&mobile.height>=54&&mobile.left&&mobile.right&&mobile.inside&&mobile.white&&mobile.arrow);
 assert.equal((await cdp('Page.captureScreenshot',{format:'png'})).result.data.slice(0,8),'iVBORw0K');
 await js("document.querySelector('#transcript').scrollTop=document.querySelector('#transcript').scrollHeight");
 await bridgeCall('dot.report',{seatId,runId,requestId:'incoming-bottom',text:'Incoming report at bottom'});
 await until(()=>js("document.querySelector('#transcript').innerText.includes('Incoming report at bottom')"));
 assert.equal(await js(atEnd),true);
 await js("document.querySelector('#transcript').scrollTop=115");
 await bridgeCall('dot.report',{seatId,runId,requestId:'incoming-up',text:'Incoming report while reading'});
 await until(()=>js("document.querySelector('#transcript').innerText.includes('Incoming report while reading')"));
 assert.equal(await js("document.querySelector('#transcript').scrollTop"),115);
 const ledger=async()=>{
  const conn=new DatabaseSync(db,{readOnly:true});
  try{
   const row=JSON.parse(conn.prepare('SELECT payload FROM seats WHERE seat_id=?').get(seatId).payload);
   for(const [key,table] of [['questions','questions'],['messages','messages'],['steers','directions']]){
    row[key]=conn.prepare('SELECT payload FROM '+table+' WHERE seat_id=? ORDER BY ordinal').all(seatId).map(r=>JSON.parse(r.payload));
   }
   return row;
  }finally{conn.close();}
 };
 const enter=async(modifiers=0)=>{const p={key:'Enter',code:'Enter',windowsVirtualKeyCode:13,nativeVirtualKeyCode:36,modifiers};await cdp('Input.dispatchKeyEvent',{...p,type:'keyDown',text:'\r',unmodifiedText:'\r'});await cdp('Input.dispatchKeyEvent',{...p,type:'keyUp'});};
 const focus=()=>js("document.querySelector('#prompt').focus()");
 await focus();await cdp('Input.insertText',{text:'Line one'});await enter(8);await cdp('Input.insertText',{text:'Line two'});
 assert.equal(await js("document.querySelector('#prompt').value"),'Line one\nLine two');
 assert.equal((await geometry()).blue,true);
 const q=await ask('open',{requestId:'q',question:'Fixture question?'});
 await until(()=>js("document.querySelector('#seats button.seat').dataset.state==='waiting'"));
 assert.equal(await js("(()=>{const b=document.querySelector('#seats button.seat');return b.innerText.trim()==='Verify Dots'&&b.getAttribute('aria-label').includes('Waiting for your answer')&&!!b.querySelector('.seat-status-icon')&&document.querySelector('#transcript > li:last-child').dataset.role==='assistant';})()"),true);
 assert.equal(await js("document.title==='Neos' && document.querySelector('#workspace .heading h1').textContent==='Neos' && document.querySelector('#prompt').placeholder==='Answer neo' && !document.querySelector('#send').classList.contains('agent-running')"),true);
 assert.equal(await js("document.querySelector('.compose-heading').getBoundingClientRect().height===1 && document.querySelector('#compose-mode').textContent==='Answer neo'"),true);
 assert.equal(await js("document.querySelector('#send').dataset.chatPhase==='wait-answer' && getComputedStyle(document.querySelector('.compose-pill')).animationName==='none'"),true);
 await js("document.querySelector('#workspace [data-language-toggle]').click()");
 await until(()=>js("document.documentElement.lang==='zh-CN'&&new URLSearchParams(location.hash.slice(1)).get('lang')==='zh'&&document.querySelector('#prompt').placeholder==='回复 Neo'&&document.querySelector('#lock').getAttribute('aria-label')==='退出登录'"));
 assert.equal(await js("document.querySelector('#transcript').textContent.includes('Fixture question?') && document.querySelector('#prompt').value==='Line one\\nLine two'"),true);
 await js("document.querySelector('#workspace [data-language-toggle]').click()");
 await until(()=>js("document.documentElement.lang==='en'&&document.querySelector('#prompt').placeholder==='Answer neo'"));
 await until(()=>js("!document.querySelector('#compose-changed').hidden"));
 assert.equal((await ownerPost('steer',{...scope,requestId:'wrong-mode',text:'Do not send',attachments:bundle},login.session))[0],409);
 assert.equal((await ownerPost('answer',{...scope,generation:2,questionId:q.questionId,answer:'Stale worker',attachments:bundle},login.session))[0],409);
 assert.equal((await ownerPost('answer',{...scope,questionId:'a'.repeat(48),answer:'Stale question',attachments:bundle},login.session))[0],409);
 assert.equal((await ownerPost('answer',{...scope,questionId:q.questionId,answer:'Unauthenticated',attachments:bundle}))[0],401);
 assert.equal((await ownerPost('answer',{...scope,questionId:q.questionId,answer:'Too large',attachments:[{name:'large',data:Buffer.alloc(5*1024*1024+1).toString('base64')}]},login.session))[0],413);
 assert.equal((await ownerPost('answer',{...scope,questionId:q.questionId,answer:'Too many',attachments:[...bundle,...bundle,...bundle,...bundle]},login.session))[0],413);
 assert.equal(await uploadCount(),0);
 assert.equal(await js("document.querySelector('#send-button').disabled"),true);
 await enter();assert.equal((await ledger()).pending.status,'waiting');
 await js("document.querySelector('#confirm-mode').click()");
 // Exercise actual Chrome file chooser control by assigning OS paths to its file input.
 const doc=await cdp('DOM.getDocument');
 const picker=await cdp('DOM.querySelector',{nodeId:doc.result.root.nodeId,selector:'#file-picker'});
 await cdp('DOM.setFileInputFiles',{nodeId:picker.result.nodeId,files:[sample,discard]});
 await until(()=>js("document.querySelector('#attachment-list').children.length===2"));
 await cdp('Emulation.setDeviceMetricsOverride',{width:390,height:320,deviceScaleFactor:2,mobile:true});
 const shortHeight=await checkViewport(.38);assert.ok(shortHeight.list>95&&shortHeight.leftOverflow);
 assert.equal(await js("document.querySelector('#attach').getBoundingClientRect().bottom<=innerHeight&&document.querySelector('#send-button').getBoundingClientRect().bottom<=innerHeight"),true);
 await cdp('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:2,mobile:true});
 await js("document.querySelectorAll('#attachment-list button')[1].click()");
 assert.equal(await js("document.querySelector('#attachment-list').children.length"),1);
 await focus();await cdp('Input.imeSetComposition',{text:'測',selectionStart:1,selectionEnd:1});
 await enter();assert.equal((await ledger()).pending.status,'waiting');
 await cdp('Input.imeSetComposition',{text:'',selectionStart:0,selectionEnd:0});
 await enter();await until(async()=> (await ledger()).pending.status==='answered');
 await until(()=>js("document.querySelector('#send-button').getAttribute('aria-label')==='Send direction'&&document.body.getAttribute('aria-busy')==='false'"));
 assert.equal((await ledger()).state,'waiting'); // Still no worker poll or ACK.
 assert.equal(await js("document.querySelector('#send').dataset.chatPhase==='working'&&document.querySelector('#prompt').placeholder==='Working, steer neo'"),true);
 await until(()=>js("document.querySelector('#owner-progress').dataset.progress==='queued'"));

 await focus();await cdp('Input.insertText',{text:'Before answer snapshot'});await enter();
 await until(async()=> (await ledger()).steers?.some(x=>x.text==='Before answer snapshot'));
 await until(()=>js("document.querySelector('#steer-list').textContent.includes('Before answer snapshot')"));
 assert.equal(await js("!document.querySelector('#transcript').textContent.includes('Before answer snapshot')"),true);
 const queuedMob=await ownerPost('mobile-thread',{seatId,slot:1,generation:1},login.session);
 assert.equal(queuedMob[0],200);
 assert.ok(!queuedMob[1].messages.some(x=>x.text==='Before answer snapshot'));

 assert.equal((await ledger()).pending.steerBatch,undefined);
 const got=await ask('poll',{requestId:'poll',questionId:q.questionId});
 assert.deepEqual(got.steers.map(x=>x.text),['Before answer snapshot']);
 await until(()=>js("document.querySelector('#owner-progress').dataset.progress==='delivered'"));
 assert.equal(await js("!document.querySelector('#transcript').textContent.includes('Before answer snapshot') && document.querySelector('#steer-list').textContent.includes('Before answer snapshot')"),true);


 await until(()=>js("document.body.getAttribute('aria-busy')==='false'"));
 await focus();await cdp('Input.insertText',{text:'After answer snapshot'});await enter();
 await until(async()=> (await ledger()).steers?.some(x=>x.text==='After answer snapshot'));
 const replay=await ask('poll',{requestId:'poll-repeat',questionId:q.questionId});assert.deepEqual(replay.steers,got.steers);
 const deferred=await ask('steer-poll',{requestId:'steer-deferred'});assert.equal(deferred.status,'deferred');
 assert.equal(got.answer.trimEnd(),'Line one\nLine two');assert.equal(got.files.length,1);assert.equal(got.files[0].name,'qa-file.txt');
 assert.deepEqual(await fs.readFile(got.files[0].localPath),sampleBytes);
 assert.equal(got.files[0].size,sampleBytes.length);
 assert.equal((await fs.stat(got.files[0].localPath)).mode&0o777,0o600);
 await until(()=>js("document.querySelector('#transcript').innerText.includes('qa-file.txt')&& !document.querySelector('#transcript').innerText.includes('/uploads/')"));
 assert.equal(await js(atEnd),true);
 await bridgeCall('dot.ask-questions',{seatId:workers[1].seatId,runId,action:'poll',requestId:'bad',questionId:q.questionId},403);
 await ask('ack',{requestId:'ack',questionId:q.questionId,steerIds:got.steers.map(x=>x.id)});
 await until(()=>js("document.querySelector('#transcript').textContent.includes('Before answer snapshot')&&!document.querySelector('#steer-list').textContent.includes('Before answer snapshot')"));
 const receivedMob=await ownerPost('mobile-thread',{seatId,slot:1,generation:1},login.session);
 assert.equal(receivedMob[1].messages.filter(x=>x.text==='Before answer snapshot').length,1);

 const after=await ask('steer-poll',{requestId:'after-snapshot'});assert.equal(after.steer.text,'After answer snapshot');
 await ask('steer-ack',{requestId:'after-ack',steerId:after.steer.id});
 await until(()=>js("document.querySelector('#owner-progress').dataset.progress==='working'"));
 assert.equal(await js("document.querySelector('#prompt').placeholder==='Working, steer neo' && getComputedStyle(document.querySelector('.compose-pill')).animationName==='neo-running-border'"),true);
 const gradient=await js("getComputedStyle(document.querySelector('.compose-pill'),'::before').backgroundImage");
 assert.ok(gradient.includes('conic-gradient'));
 await until(()=>js("getComputedStyle(document.querySelector('.compose-pill'),'::before').backgroundImage!=="+JSON.stringify(gradient)));
 assert.equal(await js("document.querySelector('#send').dataset.chatPhase==='working'"),true);
 await cdp('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});
 assert.equal(await js("getComputedStyle(document.querySelector('.compose-pill')).animationName==='none'"),true);
 await cdp('Emulation.setEmulatedMedia',{features:[]});
 const next=await ask('open',{requestId:'continuation-q',question:'Which part should I review next?'});
 await until(()=>js("!document.querySelector('#queue-direction').hidden"));
 const queueDirection=async text=>{
  await focus();await cdp('Input.insertText',{text});
  await js("document.querySelector('#queue-direction').click()");
  await until(async()=> (await ledger()).steers?.some(v=>v.text===text));
  await until(()=>js("document.body.getAttribute('aria-busy')==='false' && document.querySelector('#prompt').value===''"));
 };
 await queueDirection('Remove this one');
 await until(()=>js("!!document.querySelector('#steer-list button.steer-delete svg')"));
 assert.equal(await js("(()=>{const r=document.querySelector('#steer-list li'),b=r.querySelector('button');return r.lastElementChild===b&&r.getBoundingClientRect().right-b.getBoundingClientRect().right<8&&!b.textContent.trim()})()"),true);
 assert.equal((await ledger()).pending.status,'waiting');
 await js("document.querySelector('#steer-list .steer-delete').click()");
 await until(()=>js("document.body.getAttribute('aria-busy')==='false' && !document.querySelector('#steer-list').textContent.includes('Remove this one')"));
 await queueDirection('Review the opening paragraph');
 const wanted=(await ledger()).steers.find(v=>v.text==='Review the opening paragraph');
 const continueBody={seatId,slot:1,generation:1,questionId:next.questionId,steerIds:[wanted.id]};
 assert.equal((await ownerPost('answer',{...continueBody,steerIds:['f'.repeat(48)]},login.session))[0],409);
 await js("document.querySelector('#continue-directions').click()");
 await until(async()=> (await ledger()).pending.status==='answered');
 assert.equal((await ownerPost('answer',continueBody,login.session))[1].duplicate,true);
 assert.equal((await ownerPost('delete-steer',{seatId,slot:1,generation:1,steerId:wanted.id},login.session))[0],409);
 await until(()=>js("document.body.getAttribute('aria-busy')==='false' && document.querySelector('#send-button').getAttribute('aria-label')==='Send direction'"));
 await focus();await cdp('Input.insertText',{text:'Later correction'});await enter();
 await until(async()=> (await ledger()).steers?.some(v=>v.text==='Later correction'));
 const batch=await ask('poll',{requestId:'continue-poll',questionId:next.questionId});
 assert.deepEqual(batch.steers.map(v=>v.text),['Review the opening paragraph']);
 assert.match(batch.answer,/not consent or approval/);
 await ask('ack',{requestId:'continue-ack',questionId:next.questionId,steerIds:[wanted.id]});
 const later=await ask('steer-poll',{requestId:'continue-later-poll'});
 assert.equal(later.steer.text,'Later correction');
 await ask('steer-ack',{requestId:'continue-later-ack',steerId:later.steer.id});
 console.log('PASS: right-edge delete, pending-question direction queue, confirmed continuation, frozen steer order and exact acknowledgement');
 if(process.env.NEO_DOTS_RUST_NATIVE){
  await until(()=>js("document.body.getAttribute('aria-busy')==='false'&&document.querySelector('#send-button').getAttribute('aria-label')==='Send direction'"));
  await focus();await cdp('Input.insertText',{text:'Steer wins over next ask'});await enter();
  await until(()=>js("document.querySelector('#steer-list').textContent.includes('Steer wins over next ask')"));
  const first=await ask('open',{requestId:'steer-first-test',question:'This question must never show'});
  assert.equal(first.steerReady,true);
  const gotFirst=await ask('poll',{requestId:'steer-first-poll',questionId:first.questionId});
  assert.equal(gotFirst.continuation,'steer');
  assert.deepEqual(gotFirst.steers.map(s=>s.text),['Steer wins over next ask']);
  await ask('ack',{requestId:'steer-first-ack',questionId:first.questionId,steerIds:gotFirst.steers.map(s=>s.id)});
  await until(()=>js("!document.querySelector('#steer-list').textContent.includes('Steer wins over next ask') && document.querySelector('#transcript').textContent.includes('Steer wins over next ask')"));
  assert.equal(await js("!document.querySelector('#transcript').textContent.includes('This question must never show')"),true);
  console.log('PASS: browser steer is delivered before new ask; no click, answer, or synthetic question bubble');
 }
 await until(()=>js("document.body.getAttribute('aria-busy')==='false' && document.querySelector('#send-button').getAttribute('aria-label')==='Send direction'"));
 await focus();await cdp('Input.insertText',{text:'/'});
 await until(()=>js("!document.querySelector('#skill-menu').hidden && document.querySelector('#skill-menu [role=option] strong')?.textContent==='/design-fixture' && document.querySelector('#skill-menu [role=option] .skill-summary')?.textContent==='Review the demo storyboard.'"));
 await enter();await until(()=>js("document.querySelector('#prompt').value==='/design-fixture ' && document.querySelector('#skill-menu').hidden"));
 await cdp('Input.insertText',{text:'review only'});await enter();
 await until(async()=>(await ledger()).steers.some(v=>v.text==='/design-fixture review only'));
 const resolved=await ask('steer-poll',{requestId:'resolved-slash'});
 assert.equal(resolved.steer.text,`【user require use skill (${testSkill})】\nreview only`);
 await ask('steer-ack',{requestId:'resolved-slash-ack',steerId:resolved.steer.id});
 await until(()=>js("document.body.getAttribute('aria-busy')==='false' && document.querySelector('#prompt').value===''"));
 await focus();await cdp('Input.insertText',{text:'/not-installed keep this verbatim'});await enter();
 await until(async()=>(await ledger()).steers.some(v=>v.text==='/not-installed keep this verbatim'));
 const unresolved=await ask('steer-poll',{requestId:'unresolved-slash'});
 assert.equal(unresolved.steer.text,'/not-installed keep this verbatim');
 await ask('steer-ack',{requestId:'unresolved-slash-ack',steerId:unresolved.steer.id});
 const slashQ=await ask('open',{requestId:'slash-answer-q',question:'What skill should I use?'});
 const slashAnswer={...scope,questionId:slashQ.questionId,answer:'/design-fixture answer task',attachments:[]};
 assert.equal((await ownerPost('answer',slashAnswer,login.session))[0],200);
 assert.equal((await ownerPost('answer',slashAnswer,login.session))[1].duplicate,true);
 const workerAnswer=await ask('poll',{requestId:'slash-answer-poll',questionId:slashQ.questionId});
 assert.equal(workerAnswer.answer,`【user require use skill (${testSkill})】\nanswer task`);
 assert.equal((await ledger()).messages.at(-1).text,'/design-fixture answer task');
 await ask('ack',{requestId:'slash-answer-ack',questionId:slashQ.questionId,steerIds:[]});
 console.log('PASS: Slash picker, keyboard selection, verified path expansion, unchanged transcript, and unknown-command fallback');



 // Two fixture API seats: browser selecting 4 must not pin the request to 4.
 const apiSeat=(idx)=>workers[idx-1];
 const apiCall=(idx,action,requestId)=>bridgeCall('dot.ask-questions',
  {seatId:apiSeat(idx).seatId,runId:apiSeat(idx).runId,action,requestId});
 const apiResult=(idx,j,kind,text)=>bridgeCall('dot.report',{
  seatId:apiSeat(idx).seatId,runId:apiSeat(idx).runId,requestId:'api-ui-'+kind,
  api:{responseId:j.responseId,leaseId:j.leaseId,kind,...(text?{text}:{})}
 });
 for(const slot of [4,5]){
  const w=apiSeat(slot);
  assert.equal((await ownerPost('mode',{seatId:w.seatId,slot,generation:1,mode:'api'},login.session))[0],200);
 }
 const payload={model:'neo/dots',input:'private fixture',requestId:'api-ui-shared-key'};
 const machine=(action,body)=>ownerPost('model',{action,...body},login.session);
 const edge=(body,headers={},method='POST')=>fetch('http://127.0.0.1:'+n+'/dots/api/prompt',{
  method,headers:{'Content-Type':'application/json',...headers},...(method==='POST'?{body:JSON.stringify(body)}:{})
 });
 assert.equal((await edge(payload,{Origin:'null'})).status,401);
 assert.equal((await edge(payload,{Origin:'https://example.invalid','X-Neo-Personal-Gateway':trust})).status,403);
 assert.equal((await edge(payload,{Origin:'null','X-Neo-Personal-Gateway':trust},'GET')).status,405);
 const preflight=await edge(payload,{Origin:'null','X-Neo-Personal-Gateway':trust,'Access-Control-Request-Method':'POST'},'OPTIONS');
 assert.equal(preflight.status,204);assert.equal(preflight.headers.get('access-control-allow-origin'),'null');
 assert.equal((await ownerPost('api-prompt',{...payload,seatId:apiSeat(4).seatId},login.session))[0],422);
 assert.deepEqual(await ownerPost('api-prompt',payload,login.session),[503,{error:'No Dots API worker online'}]);
 await until(()=>js("document.querySelectorAll('#seats .seat')[3].textContent.includes('API')"));
 await js("document.querySelectorAll('#seats .seat')[3].click()");
 const getHeight=()=>js("(async()=>{await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));return document.querySelector('#prompt').getBoundingClientRect().height})()");

 const postCount=()=>promptRequests.length;
 await until(()=>js("document.querySelector('#prompt').placeholder==='Send a prompt to neo/dots'"));
 assert.equal(await js("document.querySelector('#attach').hidden&&!document.querySelector('#send').hidden"),true);
 await focus();const single=await getHeight();await cdp('Input.insertText',{text:'/'});
 await until(()=>js("document.querySelector('#skill-menu').hidden"));
 await enter(8);await cdp('Input.insertText',{text:'Line two'});
 assert.equal(await js("document.querySelector('#prompt').value"),'/\nLine two');
 assert.ok(await getHeight()>single+8, 'multiline composer grows after Shift+Enter');
 const over=('Fixture overflow\n').repeat(30);
 await cdp('Input.insertText',{text:'\n'+over});
 await until(()=>js("(()=>{const p=document.querySelector('#prompt');return p.scrollHeight>p.clientHeight})()"));
 assert.ok(await getHeight()<=193);
 await enter();
 await until(()=>js("document.querySelector('#notice').textContent==='No Dots API worker online'"));
 assert.ok((await js("document.querySelector('#prompt').value")).endsWith(over));
 await until(()=>js("document.body.getAttribute('aria-busy')==='false'"));
 // Open browser jobs and machine jobs share queue order, while browser retry
 // and machine reads/cancel/previous-response chains keep separate authority.
 await apiCall(4,'api-poll','api-ui-idle-4');
 await apiCall(5,'api-poll','api-ui-idle-5');
 await focus();
 await js("document.querySelector('#prompt').select()");
 await cdp('Input.insertText',{text:'Synthetic browser line 1'});
 await enter(8);await cdp('Input.insertText',{text:'Line 2'});
 await cdp('Input.imeSetComposition',{text:'待',selectionStart:1,selectionEnd:1});
 const beforeCommit=postCount();await enter();assert.equal(postCount(),beforeCommit);
 await cdp('Input.imeSetComposition',{text:'',selectionStart:0,selectionEnd:0});
 const exactInput=await js("document.querySelector('#prompt').value");
 await enter();await enter();
 await until(()=>js("document.querySelector('#transcript [data-kind=api-stage]')?.textContent==='Queued for an API agent'"));
 assert.equal(await js("document.querySelector('#prompt').value"),'');
 assert.equal(postCount(),beforeCommit+1);
 assert.ok(await getHeight()<=single+1);
 const claim=(await apiCall(5,'api-poll','api-ui-claim-5')).job;
 assert.equal(claim.input,exactInput);
 await until(()=>js("Array.from(document.querySelectorAll('#transcript [data-kind=api-stage]')).some(x=>x.textContent==='API agent is working · Served by Agent 5')"));
 assert.equal((await machine('get',{id:claim.responseId}))[0],404);
 assert.equal((await machine('cancel',{id:claim.responseId}))[0],404);
 const [second,secondDuplicate]=await Promise.all([
  ownerPost('api-prompt',payload,login.session),ownerPost('api-prompt',payload,login.session)
 ]);
 const machineFirst=await machine('create',{key:payload.requestId,body:{model:'neo/dots',input:'machine separate',stream:false}});
 assert.equal(second[0],202);assert.deepEqual(secondDuplicate,second);
 assert.equal(machineFirst[0],202);assert.notEqual(machineFirst[1].id,second[1].id);
 assert.equal((await ownerPost('api-prompt',{...payload,input:'intent different'},login.session))[0],409);
 assert.equal((await apiCall(5,'api-poll','api-ui-claim-retry')).job.responseId,claim.responseId);
 const claim2=(await apiCall(4,'api-poll','api-ui-claim-4')).job;
 assert.equal(claim2.responseId,second[1].id);
 await apiResult(5,claim,'completed','## API fixture output\n\n**Visible result** <img src="/dots/should-not-load" onerror="window.testInjected=true">');
 await apiResult(4,claim2,'failed');
 await until(()=>js("!!document.querySelector('#transcript .dots-message h2')&&document.querySelector('#transcript').textContent.includes('API request failed · Served by Agent 4')"));
 assert.equal(await js("document.querySelector('#transcript .dots-message h2').textContent==='API fixture output' && !document.querySelector('#transcript img') && !window.testInjected"),true);
 assert.equal((await machine('create',{key:'api-private-chain',body:{model:'neo/dots',input:'do not expose',previous_response_id:claim.responseId,stream:false}}))[0],409);
 assert.equal((await ownerPost('api-prompt',payload,login.session))[0],200);
 const ownerSnapshot=await (await fetch(master+'/owner/state',{headers:localHeaders})).json();
 assert.equal(ownerSnapshot.apiPrompts.length,2);
 assert.deepEqual(ownerSnapshot.apiPrompts.map(j=>j.servingSlot),[5,4]);
 for(const j of ownerSnapshot.apiPrompts)assert.ok(!['lease','key','fp','referenceAuthorization','viewSeatId'].some(k=>Object.hasOwn(j,k)));
 assert.ok(!JSON.stringify(ownerSnapshot.apiPrompts).includes('machine separate'));
 assert.equal((await ownerPost('api-prompt',{...payload,input:'界'.repeat(5334),requestId:'over-byte-limit'},login.session))[0],422);
 assert.equal((await ownerPost('api-prompt',{...payload,model:'neo/not-a-real-pool'},login.session))[0],422);
 for(let i=0;i<9;i++)assert.equal((await ownerPost('api-prompt',{...payload,requestId:'capacity-'+i},login.session))[0],202);
 assert.equal((await ownerPost('api-prompt',{...payload,requestId:'over-queue-limit'},login.session))[0],429);
 await js("document.querySelector('#seats .seat').click()");
 assert.equal(await js("document.querySelector('#send-button').getAttribute('aria-label')"),'Send direction');
 assert.equal(await js("document.querySelector('#transcript').textContent.includes('API fixture output')"),false);
 assert.ok(promptRequests.length>=2&&promptRequests.every(h=>h.scoped&&!h.cookie&&h.origin==='null'));
 if(nativeFront){
  const proofHeaders=await js("({auth:'Seat '+session})");
  const throughNative=(origin,extra={})=>new Promise((resolve,reject)=>{
   // Raw loopback request preserves the canonical Host, unlike fetch.
   const body=JSON.stringify({...payload,requestId:'must-not-queue'});
   const req=http.request({host:'127.0.0.1',port:nativeFront,path:'/dots/api/prompt',method:'POST',
    headers:{Host:hostname,'CF-Ray':'neo-dots-composer-fixture',Origin:origin,
     'Content-Type':'application/json','Content-Length':Buffer.byteLength(body),...extra}
   },res=>{res.resume();resolve(res.statusCode);});
   req.on('error',reject);req.end(body);
  });
  assert.equal(await throughNative('null'),401);
  assert.equal(await throughNative('https://example.invalid',{Authorization:proofHeaders.auth}),403);
  assert.equal(await throughNative('https://'+hostname,{Authorization:proofHeaders.auth}),403);
  console.log('PASS: native signed Dots composer (scoped proof only, no cookie, hostile origins rejected, normal Responses scheduler)');
 } else {
 console.log('PASS: scoped API composer, real Chromium multiline/paste/IME, offline draft retention, FIFO/duplicate isolation, rendered result and actual serving seat');
 const local=(await (await fetch(master+'/owner/state',{headers:localHeaders})).text());
 assert.ok(local.includes('qa-file.txt'));assert.ok(!local.includes('localPath'));
 assert.equal((await fetch(master+'/uploads/'+path.basename(got.files[0].localPath),{headers:localHeaders})).ok,false);
 const steer={...scope,text:'',attachments:bundle,requestId:'file-only'};
 assert.equal((await ownerPost('steer',steer,login.session))[0],200);
 assert.equal((await ownerPost('steer',steer,login.session))[1].duplicate,true);
 assert.equal(await uploadCount(),2);
 const queued=(await ledger()).steers.find(x=>x.requestId==='file-only');
 assert.equal((await ownerPost('delete-steer',{seatId,slot:1,generation:1,steerId:queued.id},login.session))[0],200);
 assert.equal(await uploadCount(),1);
 const empty=await ask('steer-poll',{requestId:'empty'});assert.equal(empty.status,'empty');
 assert.equal((await ownerPost('steer',{...steer,requestId:'working-file'},login.session))[0],200);
 const gotSteer=await ask('steer-poll',{requestId:'working-poll'});
 assert.equal(gotSteer.steer.text,'');assert.equal(gotSteer.steer.files[0].name,'.._safe-fixture.txt');
 assert.equal(await fs.readFile(gotSteer.steer.files[0].localPath,'utf8'),'fixture');
 assert.equal((await ownerPost('delete-steer',{seatId,slot:1,generation:1,steerId:gotSteer.steer.id},login.session))[0],409);
 // Close the first slot from the list while the second slot remains selected.
 await js("document.querySelectorAll('#seats button.seat')[1].click()");
 const selected=await js("document.querySelector('#seats [aria-current=true]').dataset.seat");
 assert.equal(selected,workers[1].seatId);
 assert.equal(await js("!!document.querySelector('#chat .chat-head')"),false);
 assert.equal(await js("(()=>{const x=document.querySelector(`#seats [aria-label='Clear Fixture 1']`);return x.title==='Clear Verify Dots'&&x.textContent===''&&!!x.querySelector(`svg[aria-hidden='true']`)})()"),true);
 await js("document.querySelector(`#seats [aria-label='Clear Fixture 1']`).click()");
 assert.equal((await ledger()).state,'working');
 assert.equal(await js("document.querySelector('#confirm-copy').textContent.includes('archived, not deleted')&&document.querySelector('#confirm').textContent==='Clear agent'"),true);
 await js("document.querySelector('#cancel-close').click()");
 assert.equal((await ledger()).state,'working');
 await js("document.querySelector(`#seats [aria-label='Clear Fixture 1']`).click();document.querySelector('#confirm').click()");
 await until(async()=> (await ledger()).state==='closing');
 assert.equal(await js("document.querySelector('#seats [aria-current=true]').dataset.seat"),selected);
 await until(()=>js("!document.querySelector(`#seats [aria-label='Clear Fixture 1']`)"));
 await js("document.querySelectorAll('#seats button.seat')[0].click()");
 assert.equal((await ownerPost('steer',{...steer,requestId:'closed-file'},login.session))[0],409);
 assert.equal(await uploadCount(),2);
 await until(()=>js("document.querySelector('#prompt').disabled&&document.querySelector('#send-button').disabled"));
 const closed=await geometry();assert.equal(closed.height,mobile.height);assert.ok(closed.left&&closed.right);
 const oldSession=await js("session");
 await js("document.querySelector('.sidebar #lock').click()");
 await until(()=>js("location.pathname==='/personal/login'"));
 const rejected=await fetch('http://127.0.0.1:'+n+'/dots/api/state',{headers:{Origin:'null',Authorization:'Seat '+oldSession}});
 assert.equal(rejected.status,401);
 await cdp('Page.navigate',{url:base+'/dots'});
 await until(()=>js("location.pathname==='/personal/login'"));
 await cdp('Page.navigate',{url:master+'/'});
 await until(()=>js("document.readyState==='complete'&&!!document.querySelector('#key')&&location.protocol==='http:'&&typeof renderDotsMessage==='function'"));
 await js("document.querySelector('#key').value="+JSON.stringify(localKey)+";document.querySelector('#login-form').requestSubmit();true");
 await until(()=>js("!document.querySelector('#workspace').hidden"));
 for(let n=0;n<5 && await js("!document.querySelector('#transcript h2')&&!!document.querySelector('.history-pages button')");n++)
  await js("document.querySelector('.history-pages button').click()");
 try{await until(()=>js("!!document.querySelector('#transcript h2')"));}catch{throw Error('Local rich fixture: '+await js("document.querySelector('#notice').textContent+' seats='+String(document.querySelectorAll('#seats button.seat').length)+' ready='+document.readyState"));}
 await js("document.querySelector('#transcript figure').scrollIntoView()");
 await until(()=>js("document.querySelector('#transcript figure img')?.naturalWidth>0"));
 const first=await ledger(),gonePaths=[got.files[0].localPath,gotSteer.steer.files[0].localPath];
 const oldClose=first.close.id;
 assert.equal((await ownerPost('delete-archive',{seatId,slot:1,generation:1,confirmed:true},login.session))[0],409);
 const ackClose=await bridgeCall('dot.report',{seatId,runId,requestId:'archive-close',closeAck:{slot:1,generation:1,closeId:oldClose,quiescent:true}});
 const op=async(name,body)=>{
  const response=await fetch(master+'/private/'+name,{method:'POST',headers:{Authorization:'Dot '+bridge,'Content-Type':'application/json'},body:JSON.stringify(body)});
  assert.equal(response.status,200);
  return response.json();
 };
 await op('terminal',{seatId,runId,slot:1,generation:1,closeId:oldClose,requestId:'archive-terminal',worker:workers[0].worker,
  evidence:{nativeWorker:workers[0].worker,nativeStatus:'completed',receiptId:ackClose.receiptId,observedAt:Date.now()}});
 const {workers:[newWorker]}=await op('register',{requestId:'archive-replace',slot:1,generation:1,replaceSeatId:seatId,closeId:oldClose,
  workers:[{label:'Fixture 1',worker:'/root/archive_replacement'}]});
 const ready={seatId:newWorker.seatId,runId:newWorker.runId,requestId:'archive-ready',ready:{slot:1,generation:2,closeId:oldClose,replaceSeatId:seatId,replacesGeneration:1,worker:newWorker.worker}};
 await bridgeCall('dot.report',ready);
 await until(()=>js("document.querySelectorAll('#archived-seats .archive-delete').length===1"));
 assert.equal((await ownerPost('delete-archive',{seatId,slot:1,generation:2,confirmed:true},login.session))[0],409);
 assert.equal((await ownerPost('delete-archive',{seatId,slot:1,generation:1,confirmed:true}))[0],401);
 await js("document.querySelector('#archive').open=true;document.querySelector('#archived-seats .archive-delete').click()");
 assert.equal(await js("!document.querySelector('#confirm-delete').hidden"),true);
 await js("document.querySelector('#cancel-delete').click()");
 assert.equal((await ledger()).messages.length>0,true);
 signedIn=true;
 await cdp('Page.navigate',{url:base+'/dots'});
 await until(()=>js("document.querySelectorAll('#archived-seats .archive-delete').length===1"));
 await js("document.querySelector('#archive').open=true;document.querySelector('#archived-seats .archive-delete').click();document.querySelector('#delete-archived').click()");
 await until(()=>js("document.querySelector('#archive').hidden"));
 assert.ok(paths.includes('/dots/api/delete-archive'));
 assert.equal((await ledger()).messages.length,0);
 assert.equal((await ledger()).questions.length,0);
 assert.equal((await ledger()).title,undefined);
 assert.equal(await uploadCount(),0);
 for(const file of gonePaths)await assert.rejects(fs.access(file),{code:'ENOENT'});
 assert.equal((await bridgeCall('dot.report',ready)).duplicate,true);
 console.log('PASS: smart times, honest work status, top sign-out, compact titles and confirmed archived deletion with files removed');
 await cdp('Page.navigate',{url:base+'/files/hostile.html'});
 const proof=await until(()=>js('window.proof?.done?window.proof:null'));
 assert.deepEqual(proof,{read:403,write:403,frame:false,popup:false,done:true});
 console.log(JSON.stringify({opaqueOrigin:true,safeMarkdown:true,realLinkClickNoOpenerOrReferrer:true,realLinkKeyboard:true,providerTaskTitle:true,titleOnlyNoBubbleOrScroll:true,waitingAccessibleOnly:true,mermaidTypes:chartCases.length,localAndRemoteRich:true,invalidDiagramSourceFallback:true,anonymousNullDenied:true,sameSeatRead:true,unifiedComposer:true,staleModeConfirmation:true,reloadRequiresSignIn:true,authorizedAnswer:1,limits:true,closedRace:true,postAnswerSteeringBeforePoll:true,immutableAnsweredSnapshot:true,desktopAndMobilePill:true,fullHeight:{desktop:desktopHeight.list,mobile:mobileHeight.list,shortWithFiles:shortHeight.list},noTopBanner:true,screenReaderOnlyBylines:true,sidebarSignOutRevokes:true,fixedClosedHeight:true,independentSidebarClear:true,accessibleEraser:true,queuedDelete:true,fileOnlySteer:true,scrollAfterSend:true,scrollIncomingOnlyNearEnd:true,hostile:proof,tls:'isolated-test'}));
 }
}finally{
 ws?.close();for(const p of children.reverse())try{process.kill(-p.pid,'SIGTERM');}catch{}
 await wait(400);front?.closeAllConnections();front?.close();await fs.rm(d,{recursive:true,force:true});
}
