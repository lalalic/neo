// Every hosted Markcut project uses the standard published Preview document.
// Browser/Design sessions are external consumers of this page, not Markcut modes.
import {readFileSync,writeFileSync,mkdirSync,renameSync} from 'node:fs';
import {join,isAbsolute} from 'node:path';
import {createHash} from 'node:crypto';
import {EXPORT_ROOT,publicOrigin} from './remote-assets.mjs';
import {buildPreviewHtml} from './preview.mjs';

export function previewPageUrl(path,origin=publicOrigin()){
  if(typeof path!== 'string'||!isAbsolute(path)||!path.endsWith('.md'))
    throw Error('Preview source must be an absolute Markdown file');
  // This is the existing published revision index key; it is not a file mount
  // and does not create a second project-specific page or editable timeline.
  const source=createHash('sha256').update(path).digest('hex');
  return origin+'/files/markcut/preview.html?source='+source;
}

function writeStatic(root,name,html){
  mkdirSync(root,{recursive:true});
  const target=join(root,name);
  try{if(readFileSync(target,'utf8')===html)return target;}catch{}
  const temp=target+'.'+process.pid+'.tmp';
  writeFileSync(temp,html,{mode:0o644});
  renameSync(temp,target);
  return target;
}

// Legacy URLs use a tiny redirect, not a second Markcut Player or an alternate
// bridge implementation. Old ?path= links retain their lookup identity.
export function legacyPreviewRedirect(){
  return `<!doctype html><html><head><meta charset="utf-8"><title>Markcut Preview</title></head><body><script>
(async()=>{
 const args=new URLSearchParams(location.search);
 let source=args.get('source');
 if(!source && args.has('path')){
  const raw=args.get('path');
  if(!/^\\/files\\/(?!markcut\\/)[A-Za-z0-9_-]+\\/(?:[^/?#]+\\/)*[^/?#]+\\.md$/i.test(raw) ||
    raw.split('/').some(p=>p==='.'||p==='..'||p.startsWith('.')))throw Error('Invalid legacy Preview path');
  const digest=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(raw));
  source=Array.from(new Uint8Array(digest),b=>b.toString(16).padStart(2,'0')).join('');
 }
 if(!/^[a-f0-9]{64}$/.test(source||''))throw Error('Invalid legacy Preview identity');
 location.replace('/files/markcut/preview.html?source='+source);
})().catch(error=>{document.body.textContent='Invalid Preview link: '+String(error.message||error)});
</script></body></html>`;
}
export function publishPreviewPage({root=EXPORT_ROOT,html=buildPreviewHtml(),legacy=true}={}){
  const target=writeStatic(root,'preview.html',html);
  if(legacy)writeStatic(root,'design.html',legacyPreviewRedirect());
  return target;
}
