import {createHash} from "node:crypto";
import {readFileSync,existsSync} from "node:fs";
import {mkdir,writeFile,rename,rm} from "node:fs/promises";
import {dirname,resolve} from "node:path";
import {buildPreviewBridgeScript} from "./bridge.mjs";
import {externalizePreviewMedia,publicOrigin,resolvePreviewPath,publishPlayerBundle,publishCompiledCache,prunePublishedCache,versionPreviewMedia,EXPORT_ROOT} from "./remote-assets.mjs";
import {hostRuntime} from "./runtime.mjs";
export const TOOL_NAME = "markcut.preview";
// One source of truth for preview resources. Every historical version (and
// the versionless alias) serves the same current UI and player bundle.
// Increment the version only to bypass clients that cache an already-open UI.
export const PREVIEW_VERSION_NUMBER = 61;
export const RESOURCE_URI = `ui://markcut/video-preview-v${PREVIEW_VERSION_NUMBER}.html`;
export const STABLE_RESOURCE_URI = "ui://markcut/video-preview.html";
const PREVIEW_VERSION = `v${PREVIEW_VERSION_NUMBER}`;
export const LEGACY_RESOURCE_URIS = [
  STABLE_RESOURCE_URI,
  ...Array.from({length: PREVIEW_VERSION_NUMBER - 1}, (_, index) =>
    `ui://markcut/video-preview-v${index + 1}.html`),
];
export const RESOURCE_MIME_TYPE = "text/html;profile=mcp-app";
// Google Maps JS loads libraries, tiles and Routes RPCs from these HTTPS origins.
// The MCP app sandbox enforces the declared domains; native localhost does not.
export const MAPS_CSP_DOMAINS = Object.freeze([
  "https://maps.googleapis.com",
  "https://maps.gstatic.com",
  "https://maps-api-v3.googleapis.com",
  "https://routes.googleapis.com",
]);
export function previewCsp() {
  return {
    connectDomains: [publicOrigin(), ...MAPS_CSP_DOMAINS],
    resourceDomains: [publicOrigin(), ...MAPS_CSP_DOMAINS],
    frameDomains: [],
  };
}
export function getPreviewMedia(contentHash) {
  if (!/^[a-f0-9]{64}$/.test(contentHash)) throw new Error("Invalid Markcut content hash");
  try {
    const compiled=versionPreviewMedia(JSON.parse(readFileSync(resolve(EXPORT_ROOT,"cache",contentHash+".json"),"utf8")));
    const variantsFile=resolve(EXPORT_ROOT,"cache",contentHash+".variants.json");
    const variants=existsSync(variantsFile)
      ? Object.fromEntries(Object.entries(JSON.parse(readFileSync(variantsFile,"utf8")))
          .map(([name,tree])=>[name,versionPreviewMedia(tree)])) : null;
    const documentsFile=resolve(EXPORT_ROOT,"cache",contentHash+".documents.json");
    const documents=existsSync(documentsFile)?JSON.parse(readFileSync(documentsFile,"utf8")):null;
    return {compiled,...(documents?{documents}:{}),...(variants?{variants}:{})};
  } catch {throw new Error("Unknown or expired Markcut compiled scenes");}
}

export function previewResourceUri(contentHash) {
  return `${RESOURCE_URI}/${contentHash}`;
}

export function buildPreviewResourceResult(resourceUri = RESOURCE_URI) {
  return {
    ttlMs: 0,
    cacheScope: "private",
    contents: [{
      uri: resourceUri,
      mimeType: RESOURCE_MIME_TYPE,
      text: buildPreviewHtml(),
      _meta: {
        ui: {
          prefersBorder: true,
          csp: previewCsp(),
        },
      },
    }],
  };
}


export function validateMarkdownPath(path){return hostRuntime().compiler.validateMarkdownPath(path);}
export function readPreviewAudio(path){return hostRuntime().compiler.readPreviewAudio(path);}
export function withPreviewAudio(compiled,audio){return hostRuntime().compiler.withPreviewAudio(compiled,audio);}
async function atomicJson(path,data){
 const tmp=path+"."+process.pid+"."+Math.random().toString(16).slice(2)+".tmp";
 await writeFile(tmp,JSON.stringify(data,null,2),{flag:"wx"});
 try{await rename(tmp,path);}finally{await rm(tmp,{force:true});}
}
export async function ensureVideoPreview(path,options={}){
 const local=await hostRuntime().compiler.compilePreview(validateMarkdownPath(resolvePreviewPath(path)),options);
 const {contentHash:hash,id,revisionId,sourceHash,path:source,compiledPath,variantsPath,documentsPath,retiredHashes}=local;
 const report=options.onProgress||(()=>{});
 const parse=file=>JSON.parse(readFileSync(file,"utf8"));
 const freeze=(tree,key)=>versionPreviewMedia(externalizePreviewMedia(tree,key,publicOrigin(),dirname(source)).compiled);
 report("freezing-preview-assets");
 const compiled=freeze(parse(compiledPath),id);
 const variants=Object.fromEntries(Object.entries(parse(variantsPath)).map(([name,tree])=>[
  name,freeze(tree,createHash("sha256").update(hash+"\0"+name).digest("hex"))
 ]));
 const documents=parse(documentsPath);
 await mkdir(resolve(EXPORT_ROOT,"cache"),{recursive:true});
 if(Object.keys(variants).length)await atomicJson(resolve(EXPORT_ROOT,"cache",hash+".variants.json"),variants);
 if(documents.length)await atomicJson(resolve(EXPORT_ROOT,"cache",hash+".documents.json"),documents);
 report("publishing-static-preview");
 const compiledUrl=publishCompiledCache(hash,compiled);
 for(const retired of retiredHashes||[])await prunePublishedCache(retired);
 return {id,revisionId,contentHash:hash,sourceHash,path:source,compiledUrl,
  ...(documents.length?{hasDocuments:true}:{}),resourceUri:RESOURCE_URI,
  assetBaseUrl:publicOrigin()+"/files/markcut/generated/"+id+"/"};
}
export function stopManagedVideoPreview(){}
export function buildPreviewHtml(){
 const {player}=hostRuntime();
 return player.buildPreviewHtml({playerScriptUrl:publishPlayerBundle(player.playerBundlePath),
  bridgeScript:buildPreviewBridgeScript().replaceAll("__MARKCUT_ORIGIN__",JSON.stringify(publicOrigin())),version:PREVIEW_VERSION});
}
