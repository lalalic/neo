import {readFileSync,mkdirSync,writeFileSync,existsSync,realpathSync,renameSync,copyFileSync,statSync} from "node:fs";
import {join,resolve,sep,isAbsolute,extname,basename} from "node:path";
import {fileURLToPath} from "node:url";
import {createHash} from "node:crypto";

// Neo owns resource publication and URL conversion.
import {EXPORT_ROOT,hostPublisher,hostRuntime} from "./runtime.mjs";
export {EXPORT_ROOT};
const DATA_URI = /data:(image|audio|video)\/[a-z0-9.+-]+(?:;base64)?,[a-z0-9%+\/=._~!$&()*,:;@?-]+/gi;
const MAX_BYTES = 16 * 1024 * 1024;
export function publicOrigin() {return hostPublisher().origin;}
function configuredMounts(){
  const file=hostPublisher().mountsFile;
  return file&&existsSync(file)?JSON.parse(readFileSync(file,"utf8")):{};
}
export function rewritePublishedUrls(value,rules=hostPublisher().rewrites){
  const prefixes=Object.entries(rules).sort((a,b)=>b[0].length-a[0].length);
  for(const [from,to] of prefixes){
    for(const prefix of [from,to]){
      const u=new URL(prefix);
      if(u.protocol!=="https:"||u.username||u.password||u.search||u.hash||!prefix.endsWith("/"))
        throw Error("Invalid hosted preview URL prefix");
    }
  }
  function walk(v){
    if(typeof v==="string")return v.replace(/https:\/\/[^\s"'<>\x60)]+/g,url=>{
      const match=prefixes.find(([from])=>url.startsWith(from));
      return match?match[1]+url.slice(match[0].length):url;
    });
    if(Array.isArray(v))return v.map(walk);
    if(v&&typeof v==="object")return Object.fromEntries(Object.entries(v).map(([k,x])=>[k,walk(x)]));
    return v;
  }
  return walk(value);
}

export function resolveMountedFile(path,origin=null,mountedRoots=null) {
  const mounts=mountedRoots||configuredMounts();
  const absolute=resolve(path);
  for(const [name,base] of Object.entries(mounts)){
    if(name==="markcut"||!/^[a-z0-9_-]{1,64}$/i.test(name)||typeof base!=="string")continue;
    const root=resolve(base);
    if(!absolute.startsWith(root+sep))continue;
    const relative=absolute.slice(root.length+1).split(sep);
    if(relative.some(part=>part.startsWith(".")||part===".."||part===""))continue;
    return (origin||publicOrigin())+"/files/"+encodeURIComponent(name)+"/"+relative.map(encodeURIComponent).join("/");
  }
  return null;
}

export function resolvePreviewPath(input, origin=publicOrigin(), mountedRoots=null) {
  if(typeof input!=="string")throw new Error("Preview path must be a string");
  if(isAbsolute(input) && !input.startsWith("/files/"))return input;
  const url=new URL(input.startsWith("/files/") ? origin+input : input);
  if(url.origin!==origin || url.search || url.hash || !url.pathname.startsWith("/files/"))
    throw new Error("Only host file URLs under /files/<mount>/ are accepted");
  const parts=url.pathname.slice("/files/".length).split("/").map(decodeURIComponent);
  const [name,...relative]=parts;
  if(!name || name==="markcut" || !/^[a-z0-9_-]{1,64}$/i.test(name) || !relative.length ||
     relative.some(part=>!part || part==="." || part===".." || part.startsWith(".") || part.includes("/")))
    throw new Error("Invalid mounted preview path");
  const roots=mountedRoots||configuredMounts();
  const base=roots[name];
  if(typeof base!=="string" || !base.startsWith("/"))throw new Error("Unknown host file mount: "+name);
  const root=realpathSync(base);
  const file=realpathSync(resolve(root,...relative));
  if(!file.startsWith(root+sep))throw new Error("Preview path escapes host mounted root");
  return file;
}

export function publishPlayerBundle(bundlePath, origin=publicOrigin()) {
  const bytes=readFileSync(bundlePath);
  const hash=createHash("sha256").update(bytes).digest("hex").slice(0,20);
  const directory=join(EXPORT_ROOT,"player");
  mkdirSync(directory,{recursive:true});
  const filename=hash+".js";
  const target=join(directory,filename);
  if(!existsSync(target))writeFileSync(target,bytes,{flag:"wx",mode:0o644});
  return origin+"/files/markcut/player/"+filename;
}

// Preview media URLs are a transport view, not the authored Markdown source.
// Include a stable revision of the source file in their cache key. A CDN may
// otherwise keep serving an old large original after the publisher activates a
// smaller preview proxy under the same mounted source path.
export function versionPreviewMedia(compiled, origin=publicOrigin(), mountedRoots=null, exportRoot=EXPORT_ROOT) {
  const prefix=origin+"/preview-files/";
  const originalPrefix=origin+"/files/";
  const mounts=mountedRoots||configuredMounts();
  const versioned=(value)=>{
    if(typeof value!=="string"||(!value.startsWith(prefix)&&!value.startsWith(originalPrefix)))return value;
    let url;
    try {url=new URL(value);}catch{return value;}
    if(url.origin!==origin)return value;
    // Old previews and generated snapshots used regular /files/ URLs, which
    // bypassed the proxy entirely. Redirect only real video source URLs;
    // /files/ still returns the original outside the Markcut preview tree.
    if(url.pathname.startsWith("/files/")){
      if(!/\.(?:mp4|mov|m4v|webm|png|jpe?g|heic|webp)$/i.test(url.pathname))return value;
      const mount=url.pathname.slice("/files/".length).split("/")[0];
      const generated=url.pathname.startsWith("/files/markcut/generated/");
      if(!generated && (mount==="markcut" || typeof mounts[mount]!=="string"))return value;
      url.pathname="/preview-files/"+url.pathname.slice("/files/".length);
    }
    if(!url.pathname.startsWith("/preview-files/"))return value;
    const parts=url.pathname.slice("/preview-files/".length).split("/");
    let mount,relative;
    try {[mount,...relative]=parts.map(decodeURIComponent);}catch{return value;}
    let fingerprint="unmounted";
    if(/^[A-Za-z0-9_-]{1,64}$/.test(mount) && relative.length &&
       relative.every(s=>s&&!s.startsWith(".")&&s!==".."&&!s.includes("/")&&!s.includes("\\"))){
      try{
        let root, pathParts;
        if(mount==="markcut" && relative[0]==="generated" && relative.length>=3){
          root=realpathSync(join(exportRoot,"generated"));
          pathParts=relative.slice(1);
        } else if(mount!=="markcut" && typeof mounts[mount]==="string"){
          root=realpathSync(mounts[mount]);
          pathParts=relative;
        }
        if(root && pathParts){
          const source=realpathSync(resolve(root,...pathParts));
          if(source.startsWith(root+sep)){
            const stats=statSync(source);
            fingerprint=`${stats.size}:${stats.mtimeMs}`;
          }
        }
      }catch{}
    }
    const version=createHash("sha256").update("markcut-preview-proxy-v2\0")
      .update(url.pathname).update("\0").update(fingerprint).digest("hex").slice(0,16);
    url.searchParams.set("pv",version);
    return url.href;
  };
  const walk=(value)=>{
    if(typeof value==="string"){
      if(value.includes("<video") && value.includes("src=")){
        return value.replace(/(\bsrc\s*=\s*)(['"])(https:\/\/[^'"\n]+)\2/g,
          (all,prefix,quote,uri)=>prefix+quote+versioned(uri)+quote);
      }
      return versioned(value);
    }
    if(Array.isArray(value))return value.map(walk);
    if(value&&typeof value==="object")return Object.fromEntries(Object.entries(value).map(([k,v])=>[k,value.type==="alpha"&&k==="src"?v:walk(v)]));
    return value;
  };
  return walk(rewritePublishedUrls(compiled));
}

export function resolvePreviewSource(src,sourceDir,origin=publicOrigin(),mounts=null) {
  if(src.startsWith("data:"))return src;
  if(src.startsWith("https://"))return src;
  if(src.startsWith("http://"))throw new Error("Preview media URL must be HTTPS");
  if(src.startsWith("blob:"))throw new Error("Blob URLs cannot be shared with MCP App");
  if(!sourceDir && !src.startsWith("file://") && !isAbsolute(src))return src;
  const path=src.startsWith("file://")?fileURLToPath(src):isAbsolute(src)?src:resolve(sourceDir,src);
  const mapped=resolveMountedFile(path,origin,mounts);
  if(!mapped)throw new Error("Preview media file is not under a host mounted root: "+path);
  return mapped;
}

export function externalizePreviewMedia(compiled,revisionId,origin=publicOrigin(),sourceDir=null) {
  if(!/^(?:[a-f0-9-]{36}|[a-f0-9]{64})$/i.test(revisionId))throw new Error("Invalid revision identity");
  const directory=join(EXPORT_ROOT,"generated",revisionId);
  const assets=[];
  let bytes=0;
  const frozenPaths=new Map();
  function snapshotSource(src,alphaMask=false){
    if(src.startsWith("http://")||src.startsWith("blob:"))
      throw new Error("Preview media must use HTTPS or local source files");
    if(!sourceDir||src.startsWith("https://")||src.startsWith("data:"))return src;
    const full=src.startsWith("file://")?fileURLToPath(src):isAbsolute(src)?src:resolve(sourceDir,src);
    const root=realpathSync(sourceDir);
    let real;
    try {real=realpathSync(full);} catch {if(alphaMask)throw Error("Missing alpha mask: "+src);return resolvePreviewSource(src,sourceDir,origin);}
    if(!real.startsWith(root+sep)){if(alphaMask)throw Error("Alpha mask escapes preview source folder");return resolvePreviewSource(src,sourceDir,origin);}
    const cacheKey=alphaMask?"alpha:"+real:real;
    if(frozenPaths.has(cacheKey))return frozenPaths.get(cacheKey);
    // Dedicated preview route lets host reuse normalized media proxies without changing video.md.
    // If no proxy exists, host serves the original media at the same preview URL.
    if(!alphaMask && /\.(mov|mp4|m4v|webm|png|jpe?g|heic|webp)$/i.test(real)) {
      const mounted=resolveMountedFile(real,origin);
      if(mounted) {
        const previewUrl=mounted.replace(origin+"/files/",origin+"/preview-files/");
        frozenPaths.set(cacheKey,previewUrl);
        return previewUrl;
      }
    }
    const stats=statSync(real);
    if(!stats.isFile()||stats.size>512*1024*1024)throw new Error("Preview local media must be a file of at most 512 MB");
    const ext=extname(real).toLowerCase();
    if(!/^[.](png|jpg|jpeg|webp|svg|gif|mp4|mov|webm|wav|mp3|m4a|ogg|vtt|srt|glb)$/.test(ext))
      throw new Error("Unsupported local preview media extension: "+ext);
    mkdirSync(directory,{recursive:true});
    const filename="file-"+frozenPaths.size+ext;
    const target=join(directory,filename);
    if(existsSync(target)){
      const existing=statSync(target);
      if(existing.size!==stats.size||(alphaMask&&!readFileSync(target).equals(readFileSync(real))))throw new Error("Immutable preview media collision");
    }else copyFileSync(real,target);
    const url=origin+"/files/markcut/generated/"+revisionId+"/"+filename;
    frozenPaths.set(cacheKey,url);
    assets.push(filename);
    return url;
  }
  function replace(value){
    if(typeof value==="string"){
      if(/https?:\/\/(?:localhost|127\.0\.0\.1)(?=[:/]|$)/i.test(value))
        throw new Error("Preview contains local media URL");
      const converted = sourceDir ? value.replace(/(\bsrc\s*=\s*)(['"])([^'"\n]+)\2/g,
        (all,prefix,quote,path)=>prefix+quote+snapshotSource(path)+quote) : value;
      return converted.replace(DATA_URI,uri=>{
        const comma=uri.indexOf(",");
        const mime=uri.slice(5,comma).split(";")[0].toLowerCase();
        const data=uri.slice(comma+1);
        const buffer=uri.slice(0,comma).includes(";base64") ? Buffer.from(data,"base64") : Buffer.from(decodeURIComponent(data));
        bytes+=buffer.length;
        if(bytes>MAX_BYTES||assets.length>=64)throw new Error("Preview media asset limit exceeded");
        const ext=({ "audio/wav":"wav","audio/mpeg":"mp3","audio/mp4":"m4a","audio/ogg":"ogg",
          "image/png":"png","image/jpeg":"jpg","image/webp":"webp","image/svg+xml":"svg","video/mp4":"mp4" })[mime];
        if(!ext)throw new Error("Unsupported media MIME type: "+mime);
        mkdirSync(directory,{recursive:true});
        const filename=assets.length+"."+ext;
        const target=join(directory,filename);
        if(existsSync(target)) {
          if(!readFileSync(target).equals(buffer))throw new Error("Immutable preview asset collision");
        }else writeFileSync(target,buffer,{flag:"wx",mode:0o644});
        assets.push(filename);
        return origin+"/files/markcut/generated/"+revisionId+"/"+filename;
      });
    }
    if(Array.isArray(value))return value.map(replace);
    if(value&&typeof value==="object")return Object.fromEntries(Object.entries(value).map(([key,v])=>
      [key,key==="src" && typeof v==="string" && !v.startsWith("data:")
        ? snapshotSource(v,value.type==="alpha") : replace(v)]));
    return value;
  }
  return {compiled:replace(compiled),assets};
}

export function publishPreviewRevision(requestedPath,payload,{
  root=EXPORT_ROOT,origin=publicOrigin(),mount=resolveMountedFile,
}={}) {
  const dir=join(root,"revisions");
  mkdirSync(dir,{recursive:true});
  function writePointer(identity,data){
    const key=createHash("sha256").update(identity).digest("hex");
    const target=join(dir,key+".json");
    const temp=join(dir,key+"."+process.pid+".tmp");
    writeFileSync(temp,JSON.stringify(data),{mode:0o644});
    renameSync(temp,target);
    return origin+"/files/markcut/revisions/"+key+".json";
  }
  const url=writePointer(requestedPath,payload);
  if(typeof payload?.path==="string"){
    const mounted=mount(payload.path,origin);
    if(mounted){
      const canonical=new URL(mounted).pathname;
      if(canonical!==requestedPath)writePointer(canonical,{...payload,requestedPath:canonical});
    }
  }
  return url;
}


export function publishCompiledCache(hash, compiled, origin=publicOrigin()) {
  if(!/^[a-f0-9]{64}$/.test(hash))throw new Error("Invalid compiled hash");
  const dir=join(EXPORT_ROOT,"cache");
  mkdirSync(dir,{recursive:true});
  const bytes=JSON.stringify(compiled);
  const canonical=join(dir,hash+".json");
  // An old immutable revision may reference the pre-proxy scene tree. Never
  // overwrite it: publish a content-addressed transport variant instead.
  const suffix=existsSync(canonical) && readFileSync(canonical,"utf8")!==bytes
    ? "-"+createHash("sha256").update(bytes).digest("hex").slice(0,16) : "";
  const filename=hash+suffix+".json";
  const file=join(dir,filename);
  if(existsSync(file)){
    if(readFileSync(file,"utf8")!==bytes)throw new Error("Immutable compiled cache collision");
  }else writeFileSync(file,bytes,{flag:"wx",mode:0o644});
  return origin+"/files/markcut/cache/"+filename;
}

export async function prunePublishedCache(hash) {
  if(!/^[a-f0-9]{64}$/.test(hash))throw new Error("Invalid compiled hash");
  const {rm,readdir}=await import("node:fs/promises");
  const cache=join(EXPORT_ROOT,"cache");
  const variants=(await readdir(cache).catch(()=>[])).filter(name=>
    name===hash+".json" || name===hash+".documents.json" || name===hash+".variants.json" || new RegExp("^"+hash+"-[a-f0-9]{16}\\.json$").test(name));
  const variantsFile=join(cache,hash+".variants.json");
  if(existsSync(variantsFile)){
    for(const name of Object.keys(JSON.parse(readFileSync(variantsFile,"utf8")))){
      const variantHash=createHash("sha256").update(hash+"\0"+name).digest("hex");
      await rm(join(EXPORT_ROOT,"generated",variantHash),{recursive:true,force:true});
    }
  }
  await Promise.all(variants.map(name=>rm(join(cache,name),{force:true})));
  await rm(join(EXPORT_ROOT,"generated",hash),{recursive:true,force:true});
}

// File Server's existing /files/markcut/ mount serves each video's published
// browser artifact. This is the *same* Markcut Player JS as MCP + Neo Mobile;
// do not create a design.html/preview.html route or modify source /files/ URLs.
// The File Server serves mounted Markcut Markdown directly as the Player on
// browser navigation, while tool/data requests still get Markdown. Unmounted
// sources use the *same* shared bootstrap through a source hash query.
const SOURCE_TEMPLATE_KEY="f".repeat(64);
export function browserPlayerUrl(path,origin=publicOrigin(),mount=resolveMountedFile){
  if(typeof path!=="string"||!isAbsolute(path)||extname(path).toLowerCase()!==".md")
    throw Error("File Server Preview requires an absolute Markdown path");
  const mounted=mount(path,origin);
  if(mounted)return mounted;
  const key=createHash("sha256").update(path).digest("hex");
  return origin+"/files/markcut/player/browser.html?source="+key;
}
export function publishBrowserPlayerPage(path,{
  root=EXPORT_ROOT,origin=publicOrigin(),bundle=hostRuntime().player.playerBundlePath,
  render=hostRuntime().player.buildFileServerPlayerHtml,mount=resolveMountedFile,
}={}){
  const playerScriptUrl=publishPlayerBundle(bundle,origin);
  const revisionDataUrl=origin+"/files/markcut/revisions/"+SOURCE_TEMPLATE_KEY+".browser.json";
  const html=render({playerScriptUrl,revisionDataUrl});
  const dir=join(root,"player");mkdirSync(dir,{recursive:true});
  const target=join(dir,"browser.html"),temp=target+"."+process.pid+".tmp";
  if(!existsSync(target)||readFileSync(target,"utf8")!==html){
    writeFileSync(temp,html,{mode:0o644});
    renameSync(temp,target);
  }
  return browserPlayerUrl(path,origin,mount);
}
export function publishBrowserPlayerRevision(path,result,media,{
  root=EXPORT_ROOT,origin=publicOrigin(),mount=resolveMountedFile,
}={}){
  const key=createHash("sha256").update(path).digest("hex");
  if(!/^[a-f0-9]{64}$/.test(result?.contentHash) ||
     result.contentHash!==result.revisionId ||
     !media?.compiled || !(media.compiled.root||media.compiled).type)
    throw Error("Invalid compiled Markcut browser revision");
  const payload={
    revisionId:result.revisionId,contentHash:result.contentHash,
    compiled:media.compiled,
    ...(media.variants?{variants:media.variants}:{}),
    ...(media.documents?{documents:media.documents}:{}),
    path:mount(path,origin)||basename(path),
    compiledUrl:result.compiledUrl,
    review:{readonly:true,delivery:"text"},
  };
  const folder=join(root,"revisions");
  mkdirSync(folder,{recursive:true});
  const target=join(folder,key+".browser.json"),temp=target+"."+process.pid+".tmp";
  writeFileSync(temp,JSON.stringify(payload),{mode:0o644});
  renameSync(temp,target);
  return browserPlayerUrl(path,origin,mount);
}
