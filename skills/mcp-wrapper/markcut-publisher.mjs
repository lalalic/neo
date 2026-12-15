// The host owns its deployment, public mounts and legacy URL policy.
// This configuration is private to the Neo publisher; never passed to Markcut.
import {readFileSync,existsSync} from 'node:fs';
import {join} from 'node:path';
import {neoAppData} from './app-data.mjs';

export function markcutPublisher(app=neoAppData()){
 const settings=JSON.parse(readFileSync(join(app,'deployment.json'),'utf8'));
 const candidate=settings.tunnelMode==='named'&&settings.publicHostname
   ? 'https://'+settings.publicHostname
   : readFileSync(join(app,'public-url'),'utf8').trim();
 const url=new URL(candidate);
 if(url.protocol!=='https:'||url.username||url.password||url.pathname!=='/'||url.search||url.hash)throw Error('Invalid publisher HTTPS origin');
 const origin=url.origin;
 const mountsFile=join(app,'file-mounts.json');
 const mounts=existsSync(mountsFile)?JSON.parse(readFileSync(mountsFile,'utf8')):{};
 const rewrite={};
 // Only this personal deployment owns the retired qili2.com origins.
 // Exact path-prefix allowlists prevent rewriting arbitrary external assets.
 const former=origin==='https://my.neo.qili2.com'
   ? ['https://neoy.qili2.com','https://neo.qili2.com',origin] : [origin];
 // Legacy input-only URL migration: output is canonical /files/ and no
 // /preview-files/ HTTP endpoint is exposed. remote-assets converts old links.
 for(const host of former){
  for(const route of ['/files/','/preview-files/']){
   rewrite[host+route+'_neoy/markcut/']=origin+route+'markcut/';
   if(host!==origin)for(const name of Object.keys(mounts)){
    if(/^[a-zA-Z0-9_-]{1,64}$/.test(name)&&name!=='_neoy')
      rewrite[host+route+name+'/']=origin+route+name+'/';
   }
  }
 }
 return {origin,exportRoot:join(app,'exports','markcut'),stateRoot:join(app,'markcut-preview'),mountsFile,rewrites:rewrite};
}
