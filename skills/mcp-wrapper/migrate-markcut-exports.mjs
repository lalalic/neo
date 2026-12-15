// Offline, explicit host migration. Old HTTP namespace must not be served.
// Preserve the prior bytes in a private backup and keep compiled IDs and assets.
import {existsSync,lstatSync,readFileSync,writeFileSync,mkdirSync,readdirSync,renameSync,rmSync,rmdirSync} from 'node:fs';
import {join,relative,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {neoAppData} from './app-data.mjs';
import {markcutPublisherEnv} from './markcut-publisher.mjs';

export function migrateExports({app=neoAppData(),apply=false,backup}={}){
 const source=join(app,'exports','_neoy','markcut'),target=join(app,'exports','markcut');
 if(!existsSync(source)||existsSync(target))throw Error('Expected only the legacy export tree; refusing ambiguous migration');
 if(lstatSync(source).isSymbolicLink()||!lstatSync(source).isDirectory())throw Error('Unsafe export root');
 const env=markcutPublisherEnv(process.env,app),rules=JSON.parse(env.MARKCUT_URL_REWRITES);
 const prefixes=Object.entries(rules).sort((a,b)=>b[0].length-a[0].length);
 const changes=[],archive=[];let jsonCount=0,legacyOriginCount=0,cacheLegacyOriginCount=0,unresolved=0;
 function walk(dir){
  for(const entry of readdirSync(dir,{withFileTypes:true})){
   const file=join(dir,entry.name),rel=relative(source,file);
   if(entry.isSymbolicLink())throw Error('Unexpected symlink in public export tree');
   if(entry.isDirectory()){walk(file);continue;}
   if(!entry.isFile())throw Error('Unexpected export entry');
   if(rel==='design.html'||rel.startsWith('player/')&&rel.endsWith('.js')){archive.push(rel);continue;}
   if(!entry.name.endsWith('.json'))continue;
   jsonCount++;
   const bytes=readFileSync(file,'utf8');JSON.parse(bytes);
   const oldOrigin=/https:\/\/(?:neoy|neo)\.qili2\.com\/(?:preview-)?files\//.test(bytes);
   if(oldOrigin){legacyOriginCount++;if(rel.startsWith('cache/'))cacheLegacyOriginCount++;}
   // Replace exact allowlisted URL prefixes in serialized JSON while retaining
   // all other bytes, including revision identifiers and source metadata.
   const updated=bytes.replace(/https:\/\/[^\s"'<>\x60)]+/g,url=>{
     const m=prefixes.find(([from])=>url.startsWith(from));return m?m[1]+url.slice(m[0].length):url;
   });
   if(/https:\/\/(?:neoy|neo)\.qili2\.com\/(?:preview-)?files\//.test(updated)||/\/(?:preview-)?files\/_neoy\//.test(updated))unresolved++;
   if(bytes!==updated){JSON.parse(updated);changes.push({rel,updated});}
  }
 }
 walk(source);
 const result={jsonCount,changed:changes.length,legacyOriginCount,cacheLegacyOriginCount,unresolved,archivedPlayers:archive.length};
 if(!apply)return result;
 if(unresolved)throw Error('Unresolved legacy URLs; migration refused');
 if(!backup||existsSync(backup)||!backup.startsWith(join(app,'migration-backups')+'/'))throw Error('Require a new private migration backup below app/migration-backups');
 mkdirSync(backup,{recursive:true,mode:0o700});
 const mountsFile=join(app,'file-mounts.json'),mountBytes=readFileSync(mountsFile),mounts=JSON.parse(mountBytes);
 if(Object.hasOwn(mounts,'markcut'))throw Error('Markcut mount already exists');
 writeFileSync(join(backup,'file-mounts.json'),mountBytes,{mode:0o600});
 const save=(rel)=>{const dest=join(backup,'exports',rel);mkdirSync(dirname(dest),{recursive:true,mode:0o700});writeFileSync(dest,readFileSync(join(source,rel)),{mode:0o600});};
 for(const change of changes)save(change.rel);
 // Retire old player code entirely; regenerate the player and design page.
 for(const rel of archive)save(rel);
 writeFileSync(join(backup,'receipt.json'),JSON.stringify(result,null,2)+'\n',{mode:0o600});
 renameSync(source,target);
 try{
  for(const {rel,updated} of changes){
   const file=join(target,rel),tmp=file+'.migration.tmp';
   writeFileSync(tmp,updated,{flag:'wx',mode:0o644});renameSync(tmp,file);
  }
  for(const rel of archive)rmSync(join(target,rel));
  mounts.markcut=target;
  const tmp=mountsFile+'.migration.tmp';writeFileSync(tmp,JSON.stringify(mounts,null,2)+'\n',{flag:'wx',mode:0o600});renameSync(tmp,mountsFile);
  if(readdirSync(dirname(source)).length===0)rmdirSync(dirname(source));
 }catch(error){
  // Restore the old tree and config if the offline switch fails.
  for(const rel of [...changes.map(c=>c.rel),...archive]){
   const file=join(target,rel);mkdirSync(dirname(file),{recursive:true});writeFileSync(file,readFileSync(join(backup,'exports',rel)));
   rmSync(file+'.migration.tmp',{force:true});
  }
  mkdirSync(dirname(source),{recursive:true});renameSync(target,source);
  writeFileSync(mountsFile,mountBytes,{mode:0o600});rmSync(mountsFile+'.migration.tmp',{force:true});
  throw error;
 }
 return result;
}
if(process.argv[1]&&fileURLToPath(import.meta.url)===process.argv[1]){
 const apply=process.argv[2]==='--apply';
 if(process.argv.length>2&&!apply)throw Error('Usage: migrate-markcut-exports.mjs [--apply PRIVATE_BACKUP]');
 console.log(JSON.stringify(migrateExports({apply,backup:process.argv[3]}),null,2));
}
