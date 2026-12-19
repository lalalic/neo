// Exact-path Dots adapter. Cloudflare TLS termination is external; this is loopback only.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import {createHash,randomBytes,timingSafeEqual} from 'node:crypto';
import {codeStore} from './path-code.mjs';

// Proxy ceiling for the Rust composer's base64 attachment bundle.
const bundleMax=14050000;

const [privateDir,stateDir,portText,localText,centralFile,...extra]=process.argv.slice(2),port=Number(portText),localPort=Number(localText);
const goodPort=p=>Number.isInteger(p)&&p>=1024&&p<=65535;
if(extra.length||(centralFile&&!path.isAbsolute(centralFile))||!path.isAbsolute(privateDir??'')||!path.isAbsolute(stateDir??'')||!goodPort(port)||!goodPort(localPort)||port===localPort)throw Error('Expected two private directories and two ports');
const host='my.neo.qili2.com',local='http://127.0.0.1:'+localPort;
const secret=()=>randomBytes(24).toString('hex');
function checkDir(p){
 const m=fs.lstatSync(p);
 if(!m.isDirectory()||m.uid!==process.getuid()||(m.mode&0o077))throw Error('Unsafe private directory');
}
function read(file){
 const fd=fs.openSync(file,fs.constants.O_RDONLY|fs.constants.O_NOFOLLOW);
 try{
  const m=fs.fstatSync(fd);
  if(!m.isFile()||m.uid!==process.getuid()||(m.mode&0o077)||m.size>4096)throw Error('Unsafe private file');
  return fs.readFileSync(fd,'utf8');
 }finally{fs.closeSync(fd);}
}
checkDir(privateDir);checkDir(stateDir);
const sessions=new Map(),ttl=15*60*1000;
const isSecret=x=>typeof x==='string'&&/^[a-f0-9]{48}$/.test(x);
const centralKey=centralFile?read(centralFile):null;
if(centralFile&&!/^[a-f0-9]{64}$/.test(centralKey))throw Error('Invalid private Neo gateway trust key');
const codes=centralKey?null:codeStore(privateDir);
const capOk=value=>typeof value==='string'&&/^[a-f0-9]{64}$/.test(value);
function matchesKey(v){return capOk(v)&&timingSafeEqual(Buffer.from(v),Buffer.from(centralKey));}
// Shared limiter, deliberately independent of all spoofable client headers.
let tokens=6,last=Date.now();
function take(){
 const now=Date.now();tokens=Math.min(6,tokens+Math.max(0,now-last)/15000);last=now;
 if(tokens<1)return false;tokens--;return true;
}
function authenticate(code){
 if(!codes.redeem(code))return null;
 for(const [k,s] of sessions)if(s.deadline<=Date.now())sessions.delete(k);
 if(sessions.size>=8)sessions.delete(sessions.keys().next().value);
 const token=secret();sessions.set(token,{deadline:Date.now()+ttl});return token;
}
function approved(token){
 const s=sessions.get(token);
 if(!s||s.deadline<=Date.now()){sessions.delete(token);return false;}
 return true;
}
const baseHtml=fs.readFileSync(new URL('./index.html',import.meta.url),'utf8')
 .replace('<link rel="stylesheet" href="/app.css">','')
 .replace('THIS MAC ONLY','PRIVATE · SHORT SESSION')
 .replace('Owner access key','Six-digit Neo code')
 .replace('type="password" autocomplete="off"','type="text" inputmode="numeric" pattern="[0-9]{6}" maxlength="6" autocomplete="one-time-code"')
 .replace(/<script src="\/app\.js"(?: defer)?><\/script>/,'');
const baseApp=fs.readFileSync(new URL('./app.js',import.meta.url),'utf8')
 .replace("sessionStorage.getItem('neo-live-session')||''","''")
 .replaceAll("sessionStorage.removeItem('neo-live-session');","")
 .replaceAll("sessionStorage.setItem('neo-live-session',session);","")
 .replace("fetch('/owner/'+route,","fetch('/dots/api/'+route,")
 .replace("signal:AbortSignal.timeout(","credentials:'omit',signal:AbortSignal.timeout(")
 .replace("by('lock').onclick=()=>{if(!busy)clear();};","by('lock').onclick=()=>perform(async()=>{await request('logout',{});clear();});");
const html=centralKey?baseHtml.replace(/<main id="login">[^]*?<\/main>/,''):baseHtml;
const app=centralKey?baseApp
 .replace("let session='',","let session=document.querySelector('meta[name=neo-dots-capability]').content,")
 .replaceAll("by('login').hidden=", "if(by('login'))by('login').hidden=")
 .replace(/^by\('login-form'\)\.onsubmit=.*$/m,'')
 .replace("if(f.status===401&&route!=='login')clear();","if(f.status===401)location.replace('/dots');")
 .replace("await request('logout',{});clear();","await request('logout',{});location.replace('/personal/login');"):baseApp;
const css=fs.readFileSync(new URL('../web/app.css',import.meta.url),'utf8');
const rich=fs.readFileSync(new URL('./rich.bundle.js',import.meta.url),'utf8');
if(/<\/script/i.test(rich))throw Error('Unsafe classically bundled Dots renderer');
const locale=fs.readFileSync(new URL('./locale.js',import.meta.url),'utf8');
if(/<\/script/i.test(locale))throw Error('Unsafe locale bundle');
const script=rich+'\n'+locale+'\n'+app;
if(/sessionStorage|<script[^>]*src=|\/app\.css/.test(html+app)||!app.includes("credentials:'omit'"))throw Error('Unsafe Dots page bundle');
const hash=s=>createHash('sha256').update(s).digest('base64');
const page=html.replace('</head>',()=>'<style>'+css+'</style></head>').replace('</body>',()=>'<script>'+script+'</script></body>');
const safe={'Cache-Control':'no-store','X-Content-Type-Options':'nosniff','Referrer-Policy':'no-referrer','Cross-Origin-Opener-Policy':'same-origin'};
const csp="sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox; default-src 'none'; script-src 'sha256-"+hash(script)+"'; style-src 'sha256-"+hash(css)+"'; worker-src blob:; img-src blob:; connect-src https://"+host+"; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const jsonCors={'Access-Control-Allow-Origin':'null','Vary':'Origin'};
const api=new Set(['login','logout','state','mobile-agents','mobile-thread','answer','steer','delete-steer','delete-archive','close','mode']);
const postOnly=new Set(['login','logout','mobile-thread','answer','steer','delete-steer','delete-archive','close','mode']);
const send=(res,n,body='',more={})=>{res.writeHead(n,{...safe,'Content-Type':'application/json; charset=utf-8',...more});res.end(body);};
const deny=(res,n,msg,more)=>send(res,n,JSON.stringify({error:msg}),more);
let innerSession='';
async function innerLogin(){
 const key=read(path.join(stateDir,'owner.key'));
 if(!isSecret(key))throw Error('Local key invalid');
 const r=await fetch(local+'/owner/login',{method:'POST',headers:{Origin:local,'Content-Type':'application/json'},body:JSON.stringify({key}),signal:AbortSignal.timeout(3000)});
 if(!r.ok)throw Error('Local auth unavailable');
 const x=await r.json();if(!isSecret(x.session))throw Error('Local session invalid');
 return (innerSession=x.session);
}
async function bodyOf(req,max=65536){
 if(req.headers['content-type']!=='application/json'||!/^[0-9]{1,7}$/.test(req.headers['content-length']??'')||Number(req.headers['content-length'])>max)throw Error('Bad body');
 let n=0;const chunks=[];for await(const b of req){n+=b.length;if(n>max)throw Error('Body too large');chunks.push(b);}
 return Buffer.concat(chunks).toString('utf8');
}
let receivingBundles=0;
http.createServer({headersTimeout:5000,requestTimeout:90000,connectionsCheckingInterval:1000},async(req,res)=>{
 const h=req.headers,p=req.url;
 if(req.socket.remoteAddress!=='127.0.0.1'||(h.host!==host&&(!centralKey||h.host!=='127.0.0.1:'+port)))return deny(res,421,'Wrong host');
 if(centralKey&&!matchesKey(h['x-neo-personal-gateway']))return deny(res,401,'Neo gateway required');
 if(p==='/dots'&&['GET','HEAD'].includes(req.method)){
  const cap=h['x-neo-dots-capability'];
  if(centralKey&&!capOk(cap))return deny(res,401,'Neo owner sign-in required');
  const document=centralKey?page.replace('</head>',()=>'<meta name="neo-dots-capability" content="'+cap+'"></head>'):page;
  return send(res,200,req.method==='HEAD'?'':document,{'Content-Type':'text/html; charset=utf-8','Content-Security-Policy':csp,'X-Frame-Options':'DENY'});
 }
 const machine=centralKey&&p==='/dots/_machine/responses';
 if(machine){
  if(req.method!=='POST'||h.origin!==undefined)return deny(res,403,'Machine route only');
  try{
   const body=await bodyOf(req);
   const forward=session=>fetch(local+'/owner/model',{method:'POST',body,
    headers:{Authorization:'Seat '+session,Origin:local,'Content-Type':'application/json'},signal:AbortSignal.timeout(4000),redirect:'error'});
   let r=await forward(innerSession||await innerLogin());
   if(r.status===401){await r.body?.cancel();r=await forward(await innerLogin());}
   return send(res,r.status,await r.text());
  }catch{return deny(res,502,'Local Dots unavailable');}
 }
 const route=p.startsWith('/dots/api/')?p.slice(10):'';
 if(!api.has(route)||(centralKey&&['login','logout'].includes(route)))return deny(res,404,'Not found');
 if(h.origin!=='null')return deny(res,403,'Opaque Dots origin required');
 const actualMethod=postOnly.has(route)?'POST':'GET';
 if(req.method==='OPTIONS'){
  if(h['access-control-request-method']!==actualMethod)return deny(res,405,'Wrong method');
  return send(res,204,'',{...jsonCors,'Access-Control-Allow-Methods':actualMethod,'Access-Control-Allow-Headers':'authorization, content-type','Access-Control-Max-Age':'60'});
 }
 if(req.method!==actualMethod)return deny(res,405,'Wrong method',jsonCors);
 if(!centralKey&&route==='login'){
  try{
   const b=JSON.parse(await bodyOf(req));
   if(!take())return deny(res,429,'Sign-in temporarily unavailable',jsonCors);
   const token=Object.keys(b).join(',')==='key'&&authenticate(b.key);
   return token?send(res,200,JSON.stringify({session:token}),jsonCors):deny(res,401,'Sign-in failed',jsonCors);
  }catch{return deny(res,401,'Sign-in failed',jsonCors);}
 }
 const token=/^Seat ([a-f0-9]{48})$/.exec(h.authorization??'')?.[1];
 if(!centralKey&&(!token||!approved(token)))return deny(res,401,'Sign in again',jsonCors);
 if(route==='logout'){sessions.delete(token);return send(res,200,JSON.stringify({ok:true}),jsonCors);}
 const bundle=['answer','steer'].includes(route);
 if(bundle&&receivingBundles>=2)return deny(res,429,'Two uploads are in progress; retry shortly',jsonCors);
 if(bundle)receivingBundles++;
 try{
  const body=actualMethod==='POST'?await bodyOf(req,bundle?bundleMax:undefined):undefined;
  const forward=session=>fetch(local+'/owner/'+route,{method:actualMethod,body,headers:{Authorization:'Seat '+session,...(body?{Origin:local,'Content-Type':'application/json'}:{})},signal:AbortSignal.timeout(bundle?20000:4000),redirect:'error'});
  let r=await forward(innerSession||await innerLogin());
  if(r.status===401){await r.body?.cancel();r=await forward(await innerLogin());}
  if(r.status>=500||r.status===401)return deny(res,502,'Local Dots unavailable',jsonCors);
  return send(res,r.status,await r.text(),jsonCors);
 }catch{return deny(res,502,'Local Dots unavailable',jsonCors);}
 finally{if(bundle)receivingBundles--;}
}).listen(port,'127.0.0.1');
