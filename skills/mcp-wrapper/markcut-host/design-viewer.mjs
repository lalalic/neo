// host hosts the existing Markcut player as a standalone read-only document
// view. Browser session lifecycles belong to the caller.
import {readFileSync,writeFileSync,mkdirSync,renameSync} from 'node:fs';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
import {EXPORT_ROOT,publicOrigin,resolveMountedFile} from './remote-assets.mjs';
import {buildPreviewHtml} from './preview.mjs';

export function designViewerUrl(path,origin=publicOrigin(),mount=resolveMountedFile){
  const mounted=mount(path,origin);
  if(!mounted){
    // An already published readonly preview has a path-hash revision index,
    // even if the source itself is deliberately NOT exported via /files/.
    // Expose only the existing compiled preview, never a new source mount.
    if(typeof path!=="string"||!path.startsWith("/")||!path.endsWith(".md"))
      throw Error('Design source must be an absolute Markdown file');
    const key=createHash("sha256").update(path).digest("hex");
    return origin+'/files/markcut/design.html?source='+key;
  }
  const url=new URL(mounted);
  if(url.origin!==origin || url.search || url.hash ||
     !/^\/files\/(?!markcut\/)[a-zA-Z0-9_-]+\/(?:[^/?#]+\/)*[^/?#]+\.md$/i.test(url.pathname) ||
     url.pathname.split('/').some(part=>part==='.'||part==='..'||part.startsWith('.')))
    throw Error('Design source must be a mounted Markdown file');
  return origin+'/files/markcut/design.html?path='+encodeURIComponent(url.pathname);
}

// The published HTML and MCP iframe share exactly one React player and bridge.
// Publish once on provider startup; compiling does not own a browser process.
export function publishDesignViewer({root=EXPORT_ROOT,html=buildPreviewHtml()}={}){
  mkdirSync(root,{recursive:true});
  const target=join(root,'design.html');
  try{if(readFileSync(target,'utf8')===html)return target;}catch{}
  const temp=target+'.'+process.pid+'.tmp';
  writeFileSync(temp,html,{mode:0o644});
  renameSync(temp,target);
  return target;
}
