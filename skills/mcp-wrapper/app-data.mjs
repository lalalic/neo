// Neo's canonical runtime storage contract; migration is owned by the installer.
import {homedir} from 'node:os';
import {isAbsolute,join} from 'node:path';
import {lstatSync,readFileSync} from 'node:fs';

export function neoAppData(env=process.env,userHome=homedir()){
 const home=env.NEO_HOME??join(userHome,'.neo');
 if(!isAbsolute(home))throw Error('NEO_HOME must be absolute');
 const marker=join(home,'layout-v1');
 try{
  const stat=lstatSync(marker);
  if(!stat.isFile()||stat.isSymbolicLink()||readFileSync(marker,'utf8')!=='1\n')
   throw Error('Invalid Neo layout marker');
 }catch(error){
  if(error.code!=='ENOENT')throw error;
  try{lstatSync(join(home,'state','layout-migration.json'));throw Error('Neo path migration is pending');}
  catch(pending){if(pending.code!=='ENOENT')throw pending;}
 }
 return join(home,'data','app');
}
