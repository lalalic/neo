#!/usr/bin/env node
// Owner-authorized Neo Decision enrollment. No API keys or tickets on argv.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import {pathToFileURL} from 'node:url';

const api='https://api.qili2.com/decision/v1';
const hex64=s=>typeof s==='string'&&/^[a-f0-9]{64}$/.test(s);
const labelRE=/^[a-z][a-z0-9-]{0,23}$/;

function privateText(file){
 const stat=fs.lstatSync(file);
 if(!stat.isFile()||stat.isSymbolicLink()||(stat.mode&0o077)!==0)throw Error('Credential file must be a private regular file (0600)');
 return fs.readFileSync(file,'utf8').trim();
}
function privateFile(file,value){
 fs.mkdirSync(path.dirname(file),{recursive:true,mode:0o700});
 const fd=fs.openSync(file,'wx',0o600);
 try{fs.writeFileSync(fd,value+'\n')}finally{fs.closeSync(fd)}
}
async function post(fetcher,route,token,body){
 const response=await fetcher(api+'/'+route,{
  method:'POST',redirect:'error',headers:{
   authorization:'Bearer '+token,'content-type':'application/json'
  },body:JSON.stringify(body),signal:AbortSignal.timeout(12000)
 });
 const data=await response.json().catch(()=>({error:'malformed_response'}));
 if(!response.ok)throw Error('Neo Decision '+route+' denied: HTTP '+response.status+' '+String(data.error??'unknown'));
 return data;
}
export async function issue({label,out,root=path.join(os.homedir(),'.neo/data/identity/api-key'),fetcher=fetch}){
 if(!labelRE.test(label))throw Error('Invalid device label');
 if(!path.isAbsolute(out))throw Error('Invitation output must be an absolute path');
 if(fs.existsSync(out))throw Error('Invitation output already exists');
 const key=privateText(root);
 if(!hex64(key))throw Error('Invalid existing Neo root identity');
 const result=await post(fetcher,'invite',key,{label});
 if(!hex64(result.invite)||result.expires_in!==600)throw Error('Invalid invitation response');
 privateFile(out,result.invite);
 return {label,expires_in:600,output:out};
}
export async function claim({inviteFile,identity=path.join(os.homedir(),'.neo/data/identity/api-key'),fetcher=fetch}){
 if(!path.isAbsolute(inviteFile)||!path.isAbsolute(identity))throw Error('Device paths must be absolute');
 if(fs.existsSync(identity))throw Error('Neo device already has an identity; refusing overwrite');
 const invite=privateText(inviteFile);
 if(!hex64(invite))throw Error('Invalid private enrollment invite');
 const pending=path.join(path.dirname(identity),'.pending-api-key');
 const candidate=fs.existsSync(pending)?privateText(pending):crypto.randomBytes(32).toString('hex');
 if(!hex64(candidate))throw Error('Invalid pending installation identity');
 if(!fs.existsSync(pending))privateFile(pending,candidate);
 const keyHash=crypto.createHash('sha256').update(candidate).digest('hex');
 const result=await post(fetcher,'enroll',invite,{keyHash});
 if(result.enrolled!==true||!labelRE.test(result.label)||typeof result.id!=='string')throw Error('Invalid claim response');
 fs.renameSync(pending,identity);
 fs.chmodSync(identity,0o600);
 fs.rmSync(inviteFile);
 return {enrolled:true,label:result.label,identity_path:identity};
}
export async function revoke({label,root=path.join(os.homedir(),'.neo/data/identity/api-key'),fetcher=fetch}){
 if(!labelRE.test(label))throw Error('Invalid device label');
 const key=privateText(root);
 if(!hex64(key))throw Error('Invalid Neo owner identity');
 return post(fetcher,'revoke',key,{label});
}
export async function devices({root=path.join(os.homedir(),'.neo/data/identity/api-key'),fetcher=fetch}){
 const key=privateText(root);
 if(!hex64(key))throw Error('Invalid Neo owner identity');
 return post(fetcher,'devices',key,{});
}

if(process.argv[1]&&import.meta.url===pathToFileURL(fs.realpathSync(process.argv[1])).href){
 const [verb,...args]=process.argv.slice(2);
 const options={};
 try{
  for(let i=0;i<args.length;i+=2){
   if(!args[i]?.startsWith('--')||!args[i+1])throw Error('Expected --name value pairs');
   const key=args[i].slice(2);
   if(options[key])throw Error('Repeated argument');
   options[key]=args[i+1];
  }
  const result=verb==='issue'?await issue({label:options.label,out:options.out})
   :verb==='claim'?await claim({inviteFile:options['invite-file']})
   :verb==='revoke'?await revoke({label:options.label})
   :verb==='devices'?await devices({})
   :null;
  if(!result)throw Error('Use: issue --label LABEL --out ABS_PATH | claim --invite-file ABS_PATH | revoke --label LABEL | devices');
  console.log(JSON.stringify(result));
 }catch(error){console.error(error.message);process.exitCode=1}
}
