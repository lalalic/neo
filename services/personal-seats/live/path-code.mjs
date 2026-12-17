import fs from 'node:fs';
import path from 'node:path';
import {createHmac,randomBytes,randomInt,timingSafeEqual} from 'node:crypto';
import {fileURLToPath} from 'node:url';

export function codeStore(dir){
 const d=fs.lstatSync(dir);
 if(!path.isAbsolute(dir)||!d.isDirectory()||d.uid!==process.getuid()||(d.mode&0o077))throw Error('Unsafe Dots code directory');
 const lock=path.join(dir,'.code-lock'),pepper=path.join(dir,'dots-code-key'),file=path.join(dir,'dots-once.json');
 function read(p){
  const fd=fs.openSync(p,fs.constants.O_RDONLY|fs.constants.O_NOFOLLOW);
  try{const s=fs.fstatSync(fd);if(!s.isFile()||s.uid!==process.getuid()||(s.mode&0o077)||s.size>4096)throw Error('Unsafe code file');return fs.readFileSync(fd,'utf8');}
  finally{fs.closeSync(fd);}
 }
 function put(p,v){
  const tmp=path.join(dir,'.code-'+randomBytes(16).toString('hex'));
  try{fs.writeFileSync(tmp,v,{mode:0o600,flag:'wx',flush:true});fs.renameSync(tmp,p);}
  finally{fs.rmSync(tmp,{force:true});}
 }
 function locked(fn){fs.mkdirSync(lock,{mode:0o700});try{return fn();}finally{fs.rmdirSync(lock);}}
 function mac(key,id,code){return createHmac('sha256',key).update(id+':'+code).digest();}
 function getKey(mint){
  let key;
  try{key=read(pepper);}catch(e){if(!mint||e.code!=='ENOENT')throw e;key=randomBytes(32).toString('hex');put(pepper,key);}
  if(!/^[0-9a-f]{64}$/.test(key))throw Error('Invalid Dots code key');
  return Buffer.from(key,'hex');
 }
 return {
  mint(){return locked(()=>{
   const key=getKey(true),id=randomBytes(16).toString('hex'),code=String(randomInt(1000000)).padStart(6,'0');
   put(file,JSON.stringify({id,expiresAt:Date.now()+120000,failures:0,mac:mac(key,id,code).toString('hex')}));
   return code;
  });},
  redeem(code){
   try{return locked(()=>{
    const key=getKey(false),v=JSON.parse(read(file)),now=Date.now();
    if(!/^[a-f0-9]{32}$/.test(v.id)||!/^[a-f0-9]{64}$/.test(v.mac)||!Number.isSafeInteger(v.expiresAt)||v.expiresAt<=now||v.expiresAt>now+120000||!Number.isInteger(v.failures)||v.failures<0||v.failures>=5)return false;
    const valid=typeof code==='string'&&/^[0-9]{6}$/.test(code)&&timingSafeEqual(mac(key,v.id,code),Buffer.from(v.mac,'hex'));
    if(valid){fs.unlinkSync(file);return true;}
    v.failures++;put(file,JSON.stringify(v));return false;
   });}catch{return false;}
  }
 };
}
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 if(process.argv.length!==3||!process.stdin.isTTY||!process.stdout.isTTY){console.error('Run this from your local Terminal with the private Dots directory.');process.exit(1);}
 try{console.log('Dots sign-in code (one use, expires in 2 minutes): '+codeStore(process.argv[2]).mint());}
 catch{console.error('Could not issue a Dots code. Check private directory access and retry.');process.exitCode=1;}
}
