// Exact-path Dots adapter. Cloudflare TLS termination is external; this is loopback only.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import {createHash,randomBytes,scrypt,timingSafeEqual} from 'node:crypto';

const [privateDir,stateDir,portText,localText]=process.argv.slice(2),port=Number(portText),localPort=Number(localText);
const goodPort=p=>Number.isInteger(p)&&p>=1024&&p<=65535;
if(!path.isAbsolute(privateDir??'')||!path.isAbsolute(stateDir??'')||!goodPort(port)||!goodPort(localPort)||port===localPort)throw Error('Expected two private directories and two ports');
import {promisify} from 'node:util';
const derive=promisify(scrypt);
const host='my.neo.qili2.com',local='http://127.0.0.1:'+localPort;
const secret=()=>randomBytes(24).toString('hex'),passwordFile=path.join(privateDir,'dots-password.json');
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
function config(){
 const raw=read(passwordFile),v=JSON.parse(raw);
 if(v.v!==1||!/^[a-f0-9]{64}$/.test(v.salt??'')||!/^[a-f0-9]{128}$/.test(v.hash??''))throw Error('Invalid password configuration');
 return {...v,revision:createHash('sha256').update(raw).digest('hex')};
}
config(); // Refuse to listen until the owner provisions a valid password verifier.
// Shared limiter, deliberately independent of all spoofable client headers.
let tokens=6,last=Date.now(),checking=false;
function take(){
 const now=Date.now();tokens=Math.min(6,tokens+(now-last)/15000);last=now;
 if(tokens<1||checking)return false;tokens--;return true;
}
async function authenticate(password){
 checking=true;
 try{
  const v=config();
  if(typeof password!=='string'||Buffer.byteLength(password)>512||password.length<24)return null;
  const result=await derive(password,Buffer.from(v.salt,'hex'),64,{N:32768,r:8,p:1,maxmem:67108864});
  if(!timingSafeEqual(result,Buffer.from(v.hash,'hex'))||config().revision!==v.revision)return null;
  for(const [k,s] of sessions)if(s.deadline<=Date.now()||s.revision!==v.revision)sessions.delete(k);
  if(sessions.size>=8)sessions.delete(sessions.keys().next().value);
  const token=secret();sessions.set(token,{deadline:Date.now()+ttl,revision:v.revision});return token;
 }catch{return null;}finally{checking=false;}
}
function approved(token){
 const s=sessions.get(token);
 if(!s||s.deadline<=Date.now()){sessions.delete(token);return false;}
 try{return s.revision===config().revision;}catch{return false;}
}
const html=fs.readFileSync(new URL('./index.html',import.meta.url),'utf8')
 .replace('<link rel="stylesheet" href="/app.css">','')
 .replace('THIS MAC ONLY','PRIVATE · SHORT SESSION')
 .replace('Owner access key','Dots password')
 .replace(/<script src="\/app\.js"(?: defer)?><\/script>/,'');
const script=fs.readFileSync(new URL('./app.js',import.meta.url),'utf8')
 .replace("sessionStorage.getItem('neo-live-session')||''","''")
 .replaceAll("sessionStorage.removeItem('neo-live-session');","")
 .replaceAll("sessionStorage.setItem('neo-live-session',session);","")
 .replace("fetch('/owner/'+route,","fetch('/dots/api/'+route,")
 .replace("signal:AbortSignal.timeout(5000)","credentials:'omit',signal:AbortSignal.timeout(5000)")
 .replace("by('lock').onclick=()=>{if(!busy)clear();};","by('lock').onclick=()=>perform(async()=>{await request('logout',{});clear();});");
const css=fs.readFileSync(new URL('../web/app.css',import.meta.url),'utf8');
if(/sessionStorage|<script[^>]*src=|\/app\.css/.test(html+script)||!script.includes("credentials:'omit'"))throw Error('Unsafe Dots page bundle');
const hash=s=>createHash('sha256').update(s).digest('base64');
const page=html.replace('</head>','<style>'+css+'</style></head>').replace('</body>','<script>'+script+'</script></body>');
const safe={'Cache-Control':'no-store','X-Content-Type-Options':'nosniff','Referrer-Policy':'no-referrer','Cross-Origin-Opener-Policy':'same-origin'};
const csp="sandbox allow-scripts allow-forms; default-src 'none'; script-src 'sha256-"+hash(script)+"'; style-src 'sha256-"+hash(css)+"'; connect-src https://"+host+"; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const jsonCors={'Access-Control-Allow-Origin':'null','Vary':'Origin'};
const api=new Set(['login','logout','state','answer','steer','delete-steer','close']);
const postOnly=new Set(['login','logout','answer','steer','delete-steer','close']);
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
async function bodyOf(req){
 if(req.headers['content-type']!=='application/json'||!/^[0-9]{1,5}$/.test(req.headers['content-length']??'')||Number(req.headers['content-length'])>65536)throw Error('Bad body');
 let n=0;const chunks=[];for await(const b of req){n+=b.length;if(n>65536)throw Error('Body too large');chunks.push(b);}
 return Buffer.concat(chunks).toString('utf8');
}
http.createServer({headersTimeout:5000,requestTimeout:8000},async(req,res)=>{
 const h=req.headers,p=req.url;
 if(req.socket.remoteAddress!=='127.0.0.1'||h.host!==host)return deny(res,421,'Wrong host');
 if(p==='/dots'&&['GET','HEAD'].includes(req.method)){
  return send(res,200,req.method==='HEAD'?'':page,{'Content-Type':'text/html; charset=utf-8','Content-Security-Policy':csp,'X-Frame-Options':'DENY'});
 }
 const route=p.startsWith('/dots/api/')?p.slice(10):'';
 if(!api.has(route))return deny(res,404,'Not found');
 if(h.origin!=='null')return deny(res,403,'Opaque Dots origin required');
 const actualMethod=postOnly.has(route)?'POST':'GET';
 if(req.method==='OPTIONS'){
  if(h['access-control-request-method']!==actualMethod)return deny(res,405,'Wrong method');
  return send(res,204,'',{...jsonCors,'Access-Control-Allow-Methods':actualMethod,'Access-Control-Allow-Headers':'authorization, content-type','Access-Control-Max-Age':'60'});
 }
 if(req.method!==actualMethod)return deny(res,405,'Wrong method',jsonCors);
 if(route==='login'){
  try{
   const b=JSON.parse(await bodyOf(req));
   if(!take())return deny(res,429,'Sign-in temporarily unavailable',jsonCors);
   const token=Object.keys(b).join(',')==='key'&&await authenticate(b.key);
   return token?send(res,200,JSON.stringify({session:token}),jsonCors):deny(res,401,'Sign-in failed',jsonCors);
  }catch{return deny(res,401,'Sign-in failed',jsonCors);}
 }
 const token=/^Seat ([a-f0-9]{48})$/.exec(h.authorization??'')?.[1];
 if(!token||!approved(token))return deny(res,401,'Sign in again',jsonCors);
 if(route==='logout'){sessions.delete(token);return send(res,200,JSON.stringify({ok:true}),jsonCors);}
 try{
  const body=actualMethod==='POST'?await bodyOf(req):undefined;
  const forward=session=>fetch(local+'/owner/'+route,{method:actualMethod,body,headers:{Authorization:'Seat '+session,...(body?{Origin:local,'Content-Type':'application/json'}:{})},signal:AbortSignal.timeout(4000),redirect:'error'});
  let r=await forward(innerSession||await innerLogin());
  if(r.status===401){await r.body?.cancel();r=await forward(await innerLogin());}
  if(r.status>=500||r.status===401)return deny(res,502,'Local Dots unavailable',jsonCors);
  return send(res,r.status,await r.text(),jsonCors);
 }catch{return deny(res,502,'Local Dots unavailable',jsonCors);}
}).listen(port,'127.0.0.1');
