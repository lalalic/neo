// The host owns its deployment, public mounts and legacy URL policy.
// Markcut receives only a generic publisher configuration.
import {readFileSync,existsSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {neoAppData} from './app-data.mjs';

export function markcutPublisherEnv(env=process.env,app=neoAppData(env)){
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
 for(const host of former){
  for(const route of ['/files/','/preview-files/']){
   rewrite[host+route+'_neoy/markcut/']=origin+route+'markcut/';
   if(host!==origin)for(const name of Object.keys(mounts)){
    if(/^[a-zA-Z0-9_-]{1,64}$/.test(name)&&name!=='_neoy')
      rewrite[host+route+name+'/']=origin+route+name+'/';
   }
  }
 }
 return {...env,MARKCUT_PUBLIC_ORIGIN:origin,MARKCUT_EXPORT_ROOT:join(app,'exports','markcut'),
   MARKCUT_MOUNTS_FILE:mountsFile,MARKCUT_URL_REWRITES:JSON.stringify(rewrite),
   MARKCUT_REVIEW_ADAPTER:fileURLToPath(new URL('./markcut.mjs',import.meta.url))};
}
