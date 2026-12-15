#!/usr/bin/env node
/** Standalone terminal preview compiler. Notification is owned by the embedding application. */
import {readFileSync} from 'node:fs';
import {join,resolve,basename} from 'node:path';
import {hostRuntime} from './runtime.mjs';
const delay = ms => new Promise(done => setTimeout(done,ms));

export function parseEventPreviewOptions(input) {
  const {extractProfileArgument,readCliProfile}=hostRuntime().profile;
  const {argv, profilePath, cliOverrides} = extractProfileArgument(input);
  readCliProfile(profilePath);
  if (argv[0] !== 'preview' || !argv[1] || argv[1].startsWith('--')) throw new Error('Usage: Neo Markcut wrapper cli <markcut> preview <file.md> --delivery event --event-template <file.json>');
  const allowed=new Set(['--delivery','--event-template','--timeout-ms']);
  const options={file:resolve(argv[1]), profilePath, cliOverrides};
  for(let i=2;i<argv.length;i+=2){
    const flag=argv[i],value=argv[i+1];
    if(!allowed.has(flag) || !value || value.startsWith('--'))throw new Error('Missing or unsupported preview event flag: '+flag);
    const key={'--delivery':'delivery','--event-template':'eventTemplatePath','--timeout-ms':'timeoutMs'}[flag];
    if(Object.hasOwn(options,key))throw new Error('Duplicate flag: '+flag);
    options[key]=value;
  }
  if(!['text','event'].includes(options.delivery) || (options.delivery==='event')!==Boolean(options.eventTemplatePath))
    throw new Error('Event delivery requires --event-template; Text delivery must omit it');
  const limit=options.timeoutMs===undefined ? 300000 : Number(options.timeoutMs);
  if(!Number.isSafeInteger(limit) || limit<1000 || limit>1800000)throw new Error('--timeout-ms must be 1000..1800000');
  options.timeoutMs=limit;
  return options;
}

export function buildReviewRequest(options,config,state,operationId){
  const data=state?.result;
  if(!data||typeof data.contentHash!=='string'||typeof data.revisionId!=='string'||
     !data.contentHash.match(/^[a-f0-9]{64}$/)||!data.revisionId)
    throw Error('Compiled Preview has no immutable revision identity');
  const request={id:operationId,previewId:data.id,title:basename(options.file,'.md'),delivery:config.delivery};
  if(config.delivery==='event'){
    request.mediaHash=data.contentHash; // Transport-only lookup for the compiled player, never the review identity.
    request.eventTemplate=config.eventTemplate;
    request.groupId=options.file;
  }else {request.contentHash=data.contentHash;request.revisionId=data.revisionId;request.groupId=options.file;}
  return request;
}
export async function submitReview(request,{deliver}={}){
 if(typeof deliver!=="function")throw Error("Neo review delivery callback required");
 const receipt=await deliver(request);
 if(receipt?.stored!==true||receipt.requestId!==request.id)
   throw Error('Review adapter did not acknowledge durable delivery');
 return receipt;
}

export async function runMobilePreview(argv,{deliver}={}){
  const {normalizeReviewConfig}=hostRuntime().review;
  const opts=parseEventPreviewOptions(argv);
  const config=opts.delivery==='event' ? normalizeReviewConfig({delivery:'event',
    eventTemplate:JSON.parse(readFileSync(resolve(opts.eventTemplatePath),'utf8'))}) : {delivery:'text'};
  const [{startCompileOperation},{EXPORT_ROOT}]=await Promise.all([
    import('./compile-operation.mjs'),import('./remote-assets.mjs'),
  ]);
  const operation=startCompileOperation(opts.file,config,{profilePath:opts.profilePath,cliOverrides:opts.cliOverrides});
  const stateFile=join(EXPORT_ROOT,'operations',operation.operationId+'.json');
  let state;
  const until=Date.now()+opts.timeoutMs;
  while(Date.now()<until){
    try{state=JSON.parse(readFileSync(stateFile,'utf8'));}catch{}
    if(state?.state==='ready')break;
    if(state?.state==='failed')throw new Error('Preview compile failed: '+state.error);
    await delay(300);
  }
  if(state?.state!=='ready')throw new Error('Preview compile timed out; operation '+operation.operationId);
  const request=buildReviewRequest(opts,config,state,operation.operationId);
  const receipt=await submitReview(request,{deliver});
  return {status:'review_requested',operationId:operation.operationId,requestId:request.id,
    ...(opts.delivery==='event' ? {} : {contentHash:state.result.contentHash,revisionId:state.result.revisionId}),
    delivery:config.delivery,notification:receipt.accepted?'adapter_notified':'adapter_stored'};
}
