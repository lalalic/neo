import {spawn} from "node:child_process";
import {randomUUID,createHash} from "node:crypto";
import {mkdirSync,writeFileSync,renameSync,statSync,readFileSync,readdirSync,rmSync} from "node:fs";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {EXPORT_ROOT,publicOrigin,resolvePreviewPath,publishPreviewOperation} from "./remote-assets.mjs";
import {validateMarkdownPath} from "./preview.mjs";
import {hostRuntime} from "./runtime.mjs";
const operationFolder=()=>join(EXPORT_ROOT,"operations");
const RETAIN_MS=24*60*60*1000;
function cleanupOldOperations(){
 const folder=operationFolder();
 try{
  const cutoff=Date.now()-RETAIN_MS;
  for(const entry of readdirSync(folder,{withFileTypes:true})){
   if(!entry.isFile()||!entry.name.endsWith(".json"))continue;
   const file=join(folder,entry.name);
   const info=statSync(file);
   if(info.mtimeMs<cutoff)rmSync(file,{force:true});
  }
 }catch{}
}

export function writeOperation(id,data){
 const folder=operationFolder();
 if(!/^[a-f0-9-]{36}$/.test(id))throw new Error("Invalid operation ID");
 mkdirSync(folder,{recursive:true});
 const temp=join(folder,id+"."+process.pid+".tmp");
 writeFileSync(temp,JSON.stringify(data),{mode:0o644});
 renameSync(temp,join(folder,id+".json"));
}
export function startCompileOperation(path,review={delivery:"text"},selection={}){
 const folder=operationFolder();
 const {root,fingerprint:{fingerprintInputs},profile:{templateArguments}}=hostRuntime();
 const valid=validateMarkdownPath(resolvePreviewPath(path));
 if(!statSync(valid).isFile())throw new Error("Preview source must be a Markdown file");
 const input=fingerprintInputs(valid);
 const sourceHash=createHash("sha256").update(input.source).update("\0").update(JSON.stringify(input.assets)).digest("hex");
 cleanupOldOperations();
 const id=randomUUID(),startedAt=Date.now();
  writeOperation(id,{id,state:"compiling",stage:"queued",startedAt,requestedPath:path});
 publishPreviewOperation(valid,id);
 const worker=fileURLToPath(new URL("./compile-worker.mjs",import.meta.url));
  const child=spawn(process.execPath,[worker,root,id,valid,path,sourceHash,JSON.stringify(review),...(selection.profilePath ? ["--profile",selection.profilePath] : []),...templateArguments(selection.cliOverrides)],{detached:true,stdio:"ignore"});
 child.on("error",e=>{
  writeOperation(id,{id,state:"failed",stage:"failed",startedAt,requestedPath:path,error:e.message});
 });
 child.on("exit",(code,signal)=>{
  try{
   const state=JSON.parse(readFileSync(join(folder,id+".json"),"utf8"));
   if(state.state==="compiling"){
    writeOperation(id,{id,state:"failed",stage:"failed",startedAt,requestedPath:path,
      error:"Compiler exited unexpectedly: "+(signal||code)});
   }
  }catch{}
 });
 child.unref();
 return {operationId:id,operationUrl:publicOrigin()+"/files/markcut/operations/"+id+".json",path:valid,requestedPath:path,state:"compiling",requestId:id,review};
}
