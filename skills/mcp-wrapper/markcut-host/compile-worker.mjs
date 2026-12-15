import {createHash} from "node:crypto";
import {ensureVideoPreview,getPreviewMedia} from "./preview.mjs";
import {publishPreviewRevision,publishBrowserPlayerRevision} from "./remote-assets.mjs";
import {writeOperation} from "./compile-operation.mjs";
import {initializeHost} from "./runtime.mjs";
const [root,id,path,requestedPath,sourceHash,reviewText]=process.argv.slice(2);
const {fingerprint:{fingerprintInputs}}=await initializeHost(root);
const startedAt=Date.now();
const review=JSON.parse(reviewText||'{"delivery":"text"}');
function update(stage){writeOperation(id,{id,state:"compiling",stage,startedAt,updatedAt:Date.now(),requestedPath});}
try{
 update("resolving-and-compiling");
 const input=fingerprintInputs(path);
 const actualHash=createHash("sha256").update(input.source).update("\0").update(JSON.stringify(input.assets)).digest("hex");
 if(actualHash!==sourceHash)throw new Error("Source changed while queued; retry preview");
 const result=await ensureVideoPreview(path,{onProgress:update,expectedSourceHash:sourceHash});
 update("publishing");
 publishPreviewRevision(requestedPath,{...result,requestedPath,...(review.title ? {title:review.title} : {})});
 // Like Neo Mobile Review, give the shared Player a fully resolved media
 // snapshot. Markcut Vision attaches an explicit normalized field to each
 // eligible media stream; the Player chooses it without modifying src.
 publishBrowserPlayerRevision(path,result,getPreviewMedia(result.contentHash));
 // Markcut is a pure preview provider. The embedding host owns review delivery.
 writeOperation(id,{id,state:"ready",stage:"complete",startedAt,updatedAt:Date.now(),requestedPath,
   result:{...result,requestedPath,requestId:id,review,...(review.title ? {title:review.title} : {})}});

}catch(e){
 writeOperation(id,{id,state:"failed",stage:"failed",startedAt,updatedAt:Date.now(),requestedPath,review,error:e?.message||String(e)});
 process.exitCode=1;
}
