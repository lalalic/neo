import fs from 'node:fs';
import path from 'node:path';
import {attachmentDir} from './storage-layout.mjs';
import {randomBytes,createHash} from 'node:crypto';
export const bundleMax=14050000;
const fileMax=5*1024*1024, totalMax=10*1024*1024, lifetime=86400000, diskMax=128*1024*1024;
const generated=/^[a-f0-9]{48}\.upload$/;
const bad=(status,message)=>Object.assign(Error(message),{status});
export const publicFiles=(files=[])=>files.map(({name,size,expiresAt})=>({name,size,expiresAt}));
export function makeUploads(stateDir){
 const root=attachmentDir(stateDir);
 function setup(){
  try{fs.mkdirSync(root,{mode:0o700});}catch(e){if(e.code!=='EEXIST')throw e;}
  const st=fs.lstatSync(root);
  if(!st.isDirectory()||st.uid!==process.getuid()||(st.mode&0o077))throw Error('Unsafe upload directory');
 }
 function sweep(now=Date.now()){
  setup();let used=0;
  for(const n of fs.readdirSync(root)){
   if(!generated.test(n))continue;
   const f=path.join(root,n),st=fs.lstatSync(f);
   if(!st.isFile()||st.uid!==process.getuid()||(st.mode&0o077))throw Error('Unsafe stored attachment');
   if(st.mtimeMs+lifetime<=now)fs.unlinkSync(f);else used+=st.size;
  }
  return used;
 }
 function remove(files){for(const f of files){
  if(path.dirname(f.localPath)===root&&generated.test(path.basename(f.localPath)))fs.rmSync(f.localPath,{force:true});
 }}
 return {sweep,remove,save(input){
  if(!Array.isArray(input)||input.length>3)throw bad(413,'Attach up to three files');
  let size=0;const rows=input.map(f=>{
   if(!f||typeof f.name!=='string'||f.name.length>1024||typeof f.data!=='string'||f.data.length>Math.ceil(fileMax/3)*4)throw bad(413,'Each attachment must be 5 MiB or less');
   const data=Buffer.from(f.data,'base64');
   if(!data.length||data.toString('base64')!==f.data)throw bad(422,'Invalid attachment data');
   if(data.length>fileMax)throw bad(413,'Each attachment must be 5 MiB or less');
   const name=f.name.replace(/[\x00-\x1f\x7f/\\\u202a-\u202e\u2066-\u2069]/g,'_').trim().slice(0,160)||'attachment';
   size+=data.length;return {name,data};
  });
  if(size>totalMax)throw bad(413,'Combined attachments exceed 10 MiB');
  const now=Date.now();if(size&&sweep(now)+size>diskMax)throw bad(507,'Temporary attachment storage is full');
  const files=[];
  try{for(const {name,data} of rows){
   const localPath=path.join(root,randomBytes(24).toString('hex')+'.upload');
   const fd=fs.openSync(localPath,'wx',0o600);
   files.push({name,localPath,size:data.length,sha256:createHash('sha256').update(data).digest('hex'),expiresAt:now+lifetime});
   try{fs.writeFileSync(fd,data);fs.fsyncSync(fd);}finally{fs.closeSync(fd);}
  }return files;
  }catch(e){remove(files);throw e;}
 }};
}
