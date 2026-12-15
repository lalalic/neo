import {createHash} from "node:crypto";
import {readFileSync,existsSync} from "node:fs";
import {mkdir,writeFile,rename,rm,readFile,stat,open} from "node:fs/promises";
import {dirname,resolve,basename,isAbsolute,extname} from "node:path";
import {buildPreviewBridgeScript} from "./bridge.mjs";
import {externalizePreviewMedia,publicOrigin,resolvePreviewPath,publishPlayerBundle,publishCompiledCache,prunePublishedCache,versionPreviewMedia,EXPORT_ROOT} from "./remote-assets.mjs";
import {hostRuntime,hostPublisher} from "./runtime.mjs";
export const TOOL_NAME = "markcut.preview";
// One source of truth for preview resources. Every historical version (and
// the versionless alias) serves the same current UI and player bundle.
// Increment the version only to bypass clients that cache an already-open UI.
export const PREVIEW_VERSION_NUMBER = 62;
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
const previewTransport=(tree,id)=>versionPreviewMedia(tree,undefined,null,undefined,id);
export function getPreviewMedia(contentHash) {
  if (!/^[a-f0-9]{64}$/.test(contentHash)) throw new Error("Invalid Markcut content hash");
  try {
    const compiled=previewTransport(JSON.parse(readFileSync(resolve(EXPORT_ROOT,"cache",contentHash+".json"),"utf8")),contentHash);
    const variantsFile=resolve(EXPORT_ROOT,"cache",contentHash+".variants.json");
    const variants=existsSync(variantsFile)
      ? Object.fromEntries(Object.entries(JSON.parse(readFileSync(variantsFile,"utf8")))
          .map(([name,tree])=>[name,previewTransport(tree,digest(contentHash+"\0"+name))])) : null;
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


export function validateMarkdownPath(path){
 if(typeof path!=="string"||!isAbsolute(path))throw Error("path must be an absolute filesystem path");
 if(extname(path).toLowerCase()!==".md")throw Error("path must point to a Markdown file (.md)");
 return path;
}
async function atomicJson(path,data,mode=0o600){
 const tmp=path+"."+process.pid+"."+Math.random().toString(16).slice(2)+".tmp";
 await writeFile(tmp,JSON.stringify(data,null,2),{flag:"wx",mode});
 try{await rename(tmp,path);}finally{await rm(tmp,{force:true});}
}
const digest=(value)=>createHash("sha256").update(value).digest("hex");
const sourceIdentity=input=>createHash("sha256").update(input.source).update("\0").update(JSON.stringify(input.assets)).digest("hex");
const KEEP=10;
// Detached compile workers share a private per-source revision lock.
async function withSourceLock(lock,task){
 const deadline=Date.now()+300000;
 while(true){
  let fd;
  try{fd=await open(lock,"wx",0o600);}
  catch(error){
   if(error.code!=="EEXIST")throw error;
   try{
    const owner=Number(await readFile(lock,"utf8"));
    let stale=false;
    if(Number.isSafeInteger(owner)&&owner>0){
     try{process.kill(owner,0);}catch(e){if(e.code==="ESRCH")stale=true;}
    }else if(Date.now()-(await stat(lock)).mtimeMs>60000)stale=true;
    if(stale){await rm(lock,{force:true});continue;}
   }catch(e){if(e.code!=="ENOENT")throw e;}
   if(Date.now()>deadline)throw Error("Timed out waiting for source compilation");
   await new Promise(done=>setTimeout(done,150));continue;
  }
  try{await fd.writeFile(String(process.pid));await fd.close();return await task();}
  finally{await fd.close().catch(()=>{});await rm(lock,{force:true});}
 }
}
export async function ensureVideoPreview(path,options={}){
 const source=validateMarkdownPath(resolvePreviewPath(path));
 const {compiler,fingerprint,settings,maps}=hostRuntime();
 const stateRoot=hostPublisher().stateRoot||resolve(EXPORT_ROOT,"..","..","markcut-preview");
 await mkdir(stateRoot,{recursive:true,mode:0o700});
 const key=digest(source),indexFile=resolve(stateRoot,key+".json");
 return withSourceLock(resolve(stateRoot,key+".lock"),async()=>{
  const report=options.onProgress||(()=>{});
  report("checking-cache");
  const input=fingerprint.fingerprintInputs(source),sourceHash=sourceIdentity(input),markdown=input.source.toString("utf8");
  if(options.expectedSourceHash && options.expectedSourceHash!==sourceHash)throw Error("Source changed while queued; retry preview");
  // Cache policy and identity belong solely to Neo. A new salt keeps earlier
  // published revisions valid while the shared compiler changes semantics.
  const hash=digest(JSON.stringify(["shared-pipeline-v1",source,sourceHash,settings.PROFILE_CACHE_KEY||"",process.env.GOOGLE_MAPS_API_KEY||""]));
  const cache=resolve(EXPORT_ROOT,"cache");
  const file=resolve(cache,hash+".json");
  let history=[];
  try{const state=JSON.parse(await readFile(indexFile,"utf8"));history=state.entries||[];}catch{}
  const parse=file=>JSON.parse(readFileSync(file,"utf8"));
  const freeze=(tree,id)=>previewTransport(externalizePreviewMedia(tree,id,publicOrigin(),dirname(source)).compiled,id);
  compiler.readCompanionAudio(source,markdown);
  const variantNames=[...compiler.parseMarkdownVariants(markdown).variants.keys()].filter(name=>/^[\p{L}\p{N}][\p{L}\p{N}_-]{0,63}$/u.test(name));
  for(const name of variantNames)if(["default","__proto__","constructor","prototype"].includes(name))throw Error("Reserved Markcut video variant name: "+name);
  let compiled,variants={},documents=input.documents;
  // Only a completed index entry can be reused, including all companions.
  if(history.includes(hash)&&existsSync(file)&&(!variantNames.length||existsSync(resolve(cache,hash+".variants.json")))&&(!documents.length||existsSync(resolve(cache,hash+".documents.json")))){
   compiled=previewTransport(parse(file),hash);
   if(variantNames.length)variants=parse(resolve(cache,hash+".variants.json"));
  }else{
   report("parsing-markdown");
   const baseDir=dirname(source),generated=resolve(baseDir,".markcut","generated");
   const compile=async(name)=>{
    const chain=name?name.split("-"):undefined;
    const id=name?digest(hash+"\0"+name):hash;
    const subtitleOutputDir=resolve(baseDir,".markcut",basename(source,".md"),name||"default",...(settings.PROFILE_CACHE_KEY?[settings.PROFILE_CACHE_KEY]:[]));
    const tree=await compiler.resolveAndCompileMarkdown(markdown,{
     sourcePath:source,baseDir,scriptOutputDir:resolve(generated,"tts"),
     mediaOutputDir:resolve(generated,"media"),includeOutputDir:resolve(generated,"includes"),
     subtitleOutputDir,variants:chain,persistSeed:false,
     onProgress:(phase)=>report(phase),
    });
    // Optional map rasterization is a hosted presentation transform, not a compiler.
    const footage=await maps.renderMapFootage(tree,{generatedDir:resolve(generated,"map-footage",id),key:process.env.GOOGLE_MAPS_API_KEY,onProgress:report});
    return freeze(footage.compiled,id);
   };
   report("resolving-assets-and-generating-media");
   compiled=await compile();
   for(const name of variantNames){report("compiling-variant:"+name);variants[name]=await compile(name);}
   if(sourceIdentity(fingerprint.fingerprintInputs(source))!==sourceHash)throw Error("Source changed during compilation; retry preview");
   report("freezing-preview-assets");
   await mkdir(cache,{recursive:true});
   if(variantNames.length)await atomicJson(resolve(cache,hash+".variants.json"),variants,0o644);
   if(documents.length)await atomicJson(resolve(cache,hash+".documents.json"),documents,0o644);
  }
  report("publishing-static-preview");
  const compiledUrl=publishCompiledCache(hash,compiled);
  const unique=[hash,...history.filter(old=>old!==hash)];
  await atomicJson(indexFile,{path:source,latest:hash,entries:unique.slice(0,KEEP)});
  for(const retired of unique.slice(KEEP))await prunePublishedCache(retired);
  return {id:hash,revisionId:hash,contentHash:hash,sourceHash,path:source,compiledUrl,
   ...(documents.length?{hasDocuments:true}:{}),resourceUri:RESOURCE_URI,
   assetBaseUrl:publicOrigin()+"/files/markcut/generated/"+hash+"/"};
 });
}
export function stopManagedVideoPreview(){}
export function buildPreviewHtml(){
 const {player}=hostRuntime();
 return player.buildPreviewHtml({playerScriptUrl:publishPlayerBundle(player.playerBundlePath),
  bridgeScript:buildPreviewBridgeScript().replaceAll("__MARKCUT_ORIGIN__",JSON.stringify(publicOrigin())),version:PREVIEW_VERSION});
}
