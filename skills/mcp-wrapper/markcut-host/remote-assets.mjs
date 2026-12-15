import {readFileSync,mkdirSync,writeFileSync,existsSync,realpathSync,renameSync,copyFileSync,statSync,linkSync,unlinkSync} from "node:fs";
import {join,resolve,sep,isAbsolute,extname,basename} from "node:path";
import {fileURLToPath} from "node:url";
import {createHash,randomUUID} from "node:crypto";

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

// Markcut Vision owns normalized asset selection. The publisher only resolves
// source URLs against user-approved file mounts and provides an HTTPS address
// for the already-existing proxy. Each media stream retains its original src
// and gains an optional normalized field. No transport rewrite of src and no
// File Server-specific /preview-files/ routing is required.
export function versionPreviewMedia(compiled,origin=publicOrigin(),mountedRoots=null,exportRoot=EXPORT_ROOT,revisionId=null){
  const mounts=mountedRoots||configuredMounts();
  const {normalizedMediaFile,withNormalizedStreams}=hostRuntime().normalizedMedia;
  const repairLegacy=(value)=>{
    if(typeof value==="string")return value.replace(/https:\/\/[^/\s"'<>\x60)]+\/preview-files\/[^\s"'<>\x60)]+/g,uri=>
      uri.replace("/preview-files/","/files/").replace(/\?pv=[a-f0-9]{16}(?=$|#)/,""));
    if(Array.isArray(value))return value.map(repairLegacy);
    if(value&&typeof value==="object")return Object.fromEntries(Object.entries(value)
      .map(([k,v])=>[k,repairLegacy(v)])
      .filter(([k,v])=>!(k==="normalized"&&typeof v==="string"&&
        v.startsWith(origin+"/files/")&&v.includes("/.normalized/"))));
    return value;
  };
  const restored=repairLegacy(rewritePublishedUrls(compiled));
  return withNormalizedStreams(restored,src=>{
    if(typeof src!=="string"||!src.startsWith(origin+"/files/"))return null;
    let url;
    try{url=new URL(src);}catch{return null;}
    if(url.origin!==origin||!url.pathname.startsWith("/files/"))return null;
    const parts=url.pathname.slice("/files/".length).split("/").map(p=>{try{return decodeURIComponent(p);}catch{return "";}});
    const [mount,...relative]=parts;
    if(mount==="markcut"||!/^[A-Za-z0-9_-]{1,64}$/.test(mount)||!relative.length||
       relative.some(p=>!p||p.startsWith(".")||p===".."||p.includes("/")||p.includes("\\")))return null;
    const mountPath=mounts[mount];
    if(typeof mountPath!=="string"||!isAbsolute(mountPath))return null;
    let root,original;
    try{
      root=realpathSync(mountPath);
      original=realpathSync(resolve(root,...relative));
      if(!original.startsWith(root+sep))return null;
    }catch{return null;}
    const file=normalizedMediaFile(original);
    if(!file)return null;
    // Export only the selected asset. Never make the private Vision cache a mount.
    if(!revisionId || !/^[a-f0-9]{64}$/.test(revisionId))return null;
    const ext=extname(file).toLowerCase();
    if(!file.startsWith(root+sep)||!/^\.(mp4|jpg|jpeg|png|webp|wav|mp3|m4a)$/.test(ext))return null;
    const stat=statSync(file);
    if(!stat.isFile()||stat.size<=0||stat.size>512*1024*1024)return null;
    const key=createHash("sha256").update(file+"\0"+stat.size+"\0"+stat.mtimeMs+"\0"+stat.ctimeMs).digest("hex");
    const directory=join(exportRoot,"generated",revisionId);
    mkdirSync(directory,{recursive:true});
    const name="preview-"+key+ext,target=join(directory,name);
    if(!existsSync(target)){
      const temp=join(directory,".preview-"+randomUUID());
      try{
        copyFileSync(file,temp);
        const after=statSync(file);
        if(after.size!==stat.size||after.mtimeMs!==stat.mtimeMs||after.ctimeMs!==stat.ctimeMs)
          throw Error("Normalized preview asset changed during publication");
        try{linkSync(temp,target);}catch(error){if(error.code!=="EEXIST")throw error;}
      }finally{if(existsSync(temp))unlinkSync(temp);}
    }
    return origin+"/files/markcut/generated/"+revisionId+"/"+name;
  });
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
    // Preserve the authored source URL. Markcut Vision separately chooses
    // normalized media during publish; the Player selects it at preview time.
    if(!alphaMask && /\.(mov|mp4|m4v|webm|png|jpe?g|heic|webp|wav|mp3|m4a|ogg)$/i.test(real)){
      const mounted=resolveMountedFile(real,origin);
      if(mounted){frozenPaths.set(cacheKey,mounted);return mounted;}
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
      [key,(key==="src"||key==="normalized") && typeof v==="string" && !v.startsWith("data:")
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
