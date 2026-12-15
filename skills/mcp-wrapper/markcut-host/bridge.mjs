export function buildPreviewBridgeScript() {
return `
const feedback=document.getElementById('feedback'),status=document.getElementById('status'),pathLabel=document.getElementById('path-label');
let nextId=0,identity=null,busy=false,expectedPath=null,activePath=null,activeReview={delivery:"text"},expectedDelivery="text",expectedReadonly=false,submittedRevision=null,submission=null;
const standaloneDesign=typeof location!=='undefined' && location.pathname.endsWith('/markcut/design.html');
if(standaloneDesign){window.__markcutDesignMode=true;document.body.classList.add('markcut-design-mode');}

const comments=[];
let questions=[],questionAnswers={};
const isQuestionMode=()=>activeReview?.mode==='questions';
window.addEventListener('markcut:questions-change',event=>{
 if(isQuestionMode())questionAnswers={...(event.detail?.answers||{})};
});
let currentScene={sceneId:null,sceneName:null,sceneStart:0,timeSeconds:0},selectedId=0,nextCommentId=0;
const mode=document.getElementById('comment-mode');
const isViewOnly=()=>expectedReadonly||activeReview?.readonly===true;
const sceneKey=c=>String(c?.sceneName||c?.sceneId||'Overall');
function updateDeliveryMode(){
 const el=document.getElementById('review-delivery-mode');
 if(!el)return;
 const bound=activeReview?.delivery==='event'&&Boolean(activeReview.eventTemplate);
 if(isViewOnly()){el.textContent='Read-only mode';el.title='Watch without submitting review';return;}
 el.textContent=bound?'Event mode':expectedDelivery==='event'?'Event mode · unavailable':'Text mode';
 el.title=bound?'Review decisions publish via the bound Events provider':
  expectedDelivery==='event'?'Waiting for authenticated event delivery configuration':
  'Review decisions are sent as messages in this conversation';
}
function allComments(){
 return comments.filter(x=>x.text.trim()).map(({scope,text,context})=>({scope,text:text.trim(),playbackContext:context}));
}
function redrawComments(){
 const names=[...new Set(comments.filter(x=>x.text.trim()&&x.scope!=='overall').map(x=>sceneKey(x.context)))];
 window.dispatchEvent(new CustomEvent('markcut:comments-change',{detail:{sceneNames:names}}));
 const remove=document.getElementById('remove-spot');
 if(remove)remove.disabled=selectedId===null||selectedId===0;
 const overall=selectedId===0||comments.some(x=>x.id===selectedId&&x.scope==='overall');
 mode.hidden=overall;document.getElementById('overall-mode').hidden=!overall;
 const spots=comments.map(x=>({...x,selected:x.id===selectedId}));
 if(!spots.some(x=>x.scope==='overall'))spots.unshift({id:0,scope:'overall',text:'',context:{timeSeconds:0},selected:selectedId===0,placeholder:true});
 window.dispatchEvent(new CustomEvent('markcut:spots-change',{detail:{spots}}));
}
function clearComments(){
 comments.length=0;selectedId=0;currentScene={sceneId:null,sceneName:null,sceneStart:0,timeSeconds:0};feedback.value='';mode.value='spot';redrawComments();
}
window.addEventListener('markcut:scene-change',event=>{currentScene={...(event.detail||{})};});
function autoSaveBeforeSwitch(){
 const value=feedback.value.trim();
 if(!value)return true; // Empty text never implicitly deletes a saved comment; use −.
 const existing=comments.find(x=>x.id===selectedId);
 if(existing){
  existing.text=value;
  if(existing.scope!=='overall'){
   existing.scope=mode.value;
   if(existing.scope==='scene')existing.context.timeSeconds=Number(existing.context.sceneStart)||0;
  }
  return true;
 }
 const scope=selectedId===0?'overall':mode.value;
 const live=window.__markcutPlaybackContext||currentScene;
 if(scope!=='overall'&&!live.sceneId&&!live.sceneName){status.textContent='Choose a scene first.';return false;}
 comments.push({id:++nextCommentId,scope,text:value,context:scope==='overall'?{sceneId:null,sceneName:null,timeSeconds:0}:
  {...live,timeSeconds:scope==='scene'?(Number(live.sceneStart)||0):(Number(live.timeSeconds)||0)}});
 return true;
}
window.addEventListener('markcut:spot-select',event=>{
 const id=event.detail?.id;
 if(!comments.some(x=>x.id===id)&&id!==0)return;
 if(!autoSaveBeforeSwitch())return;
 const targetId=id===0?(comments.find(x=>x.scope==='overall')?.id??0):id;
 const note=comments.find(x=>x.id===targetId);
 if(selectedId===targetId){
  selectedId=null;feedback.value='';redrawComments();return;
 }
 selectedId=targetId;feedback.value=note?.text||'';if(note&&note.scope!=='overall')mode.value=note.scope;
 if(note&&note.scope!=='overall')window.dispatchEvent(new CustomEvent('markcut:comment-select',{detail:note.context}));
 redrawComments();
});
mode.onchange=()=>redrawComments();
document.getElementById('remove-spot').onclick=()=>{
 if(selectedId===null)return;
 const at=comments.findIndex(x=>x.id===selectedId);
 if(at>=0)comments.splice(at,1);
 selectedId=null;feedback.value='';
 redrawComments();
};
function saveDraft({fallbackOverall=false}={}){
 const value=feedback.value.trim();
 if(!value){status.textContent='Write a comment first.';return false;}
 let scope=(selectedId===0||comments.some(x=>x.id===selectedId&&x.scope==='overall'))?'overall':mode.value;
 const live=window.__markcutPlaybackContext||currentScene;
 if(scope!=='overall'&&!live.sceneId&&!live.sceneName){
  if(!fallbackOverall){status.textContent='Choose a scene first.';return false;}
  scope='overall';
 }
 const context=scope==='overall'?{sceneId:null,sceneName:null,timeSeconds:0}:
  {...live,timeSeconds:scope==='scene'?(Number(live.sceneStart)||0):(Number(live.timeSeconds)||0)};
 const existing=comments.find(x=>x.id===selectedId) ||
  (selectedId===0?comments.find(x=>x.scope==='overall'):null);
 const saved=existing||{id:++nextCommentId,scope,text:value,context};
 if(existing){existing.text=value;existing.scope=scope;existing.context=context;}
 else comments.push(saved);
 selectedId=scope==='overall'?saved.id:null;
 feedback.value='';status.textContent='';redrawComments();
 return true;
}
document.getElementById('save-spot').onclick=()=>saveDraft({fallbackOverall:true});
const pending=new Map();
const resultsByPath=new Map();
let fallbackGeneration=0;
async function loadRemoteScenes(path){
 const generation=++fallbackGeneration;
 try{
  const digest=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(path));
  const hash=Array.from(new Uint8Array(digest),x=>x.toString(16).padStart(2,'0')).join('');
  const url=__MARKCUT_ORIGIN__+'/files/markcut/revisions/'+hash+'.json';
  for(let attempt=0;attempt<25 && generation===fallbackGeneration;attempt++){
   try{
    const response=await fetch(url+'?try='+attempt,{cache:'no-store'});
    if(response.ok){const data=await response.json();
      if(data.requestedPath===path && (data.compiledUrl||data.compiled) && generation===fallbackGeneration){
       // Public path cache contains media only, never a caller's private
       // eventTemplate. Event delivery cannot be reconstructed from it.
       if(window.__markcutRevision?.requestedPath===path)return;
       resultsByPath.set(path,data);renderRevision(data);return;
      }
    }
   }catch(e){if(attempt===24)status.textContent='Scene fetch failed: '+String(e);}
   await new Promise(resolve=>setTimeout(resolve,600));
  }
  if(generation===fallbackGeneration && !window.__markcutRevision)status.textContent='Scene data unavailable from host';
 }catch(e){status.textContent='Scene lookup failed: '+String(e);}
}
function send(msg){window.parent.postMessage(msg,'*');}
function request(method,params){const id=++nextId;return new Promise((resolve,reject)=>{const timer=setTimeout(()=>{pending.delete(id);reject(new Error('MCP request timed out'));},15000);pending.set(id,{resolve,reject,timer});send({jsonrpc:'2.0',id,method,params});});}
function showVideoName(path,title){const el=document.getElementById('video-md-version');if(!el)return;const file=typeof path==='string'?decodeURIComponent(path.split('/').pop()||'video.md'):'video.md';el.textContent=typeof title==='string'&&title.trim()?title.trim():file.replace(/\.md$/i,'').replace(/[-_]+/g,' ');}
function applyToolInput(params){
 const input=params?.arguments||params?.input||params?.toolInput||params||{};
 if(typeof input.path!=='string')return;
 expectedPath=input.path;
 expectedDelivery=input.review?.delivery==='event'?'event':'text';
 expectedReadonly=input.readonly===true;
 updateDeliveryMode();
 // The selection has no authority to change delivery; only the compiled
 // operation result supplies the provider-bound review configuration.
 loadRemoteScenes(expectedPath);
 showVideoName(expectedPath);
 const cached=resultsByPath.get(expectedPath);
 if(cached){if(cached.operationUrl)trackOperation(cached);else renderRevision(cached);return;}
 if(window.__markcutRevision?.path!==expectedPath && window.__markcutRevision?.requestedPath!==expectedPath){
  identity=null;activeReview={delivery:"text"};updateDeliveryMode();
  window.__markcutRevision=null;
  window.dispatchEvent(new CustomEvent('markcut:revision',{detail:null}));
  pathLabel.textContent=expectedPath;
  status.textContent='Waiting for matching video scenes…';
 }
}
let operationGeneration=0;
function eventEnvelope(template,review){
 // Markcut delivers caller-authored events without inspecting their business type or identity.
 if(!template || typeof template.type!=='string'||typeof template.source!=='string'||
    !template.data||typeof template.data!=='object'||Array.isArray(template.data))
  throw new Error('Invalid caller event template');
 const key=template.responseKey||'review';
 if(!/^[A-Za-z_][A-Za-z0-9_-]{0,63}$/.test(key)||['__proto__','constructor','prototype'].includes(key)||
    (template.data[key]!==undefined && (typeof template.data[key]!=='object'||Array.isArray(template.data[key])||!template.data[key])))
  throw new Error('Invalid caller response key');
 const fixed=template.data[key]||{};
 if(['decision','feedback','comments','previewId','requestId','idempotencyKey'].some(k=>Object.prototype.hasOwnProperty.call(fixed,k)))
  throw new Error('Review data cannot be prefilled');
 return {type:template.type,source:template.source,data:{...template.data,[key]:{
  ...fixed,previewId:review.previewId,requestId:review.requestId,decision:review.decision,
  feedback:review.feedback||review.comments.map(c=>c.text).join('\\n'),
  comments:review.comments,idempotencyKey:review.idempotencyKey
 }}};
}
async function sendReviewEvent(result){
 if(!activeReview.eventTemplate)throw new Error('Review event template unavailable');
 const event=eventEnvelope(activeReview.eventTemplate,result);
 // MCP Apps tools/call is host-mediated; an unavailable or unauthorized Events
 // provider MUST fail, never be substituted with ui/message.
 const response=await request('tools/call',{name:'events',arguments:{command:'publish',args:event}});
 if(response?.isError)throw new Error(response.content?.[0]?.text||'Events MCP rejected review');
 let receipt=response?.structuredContent||response;
 if(!receipt?.published && response?.content?.[0]?.text){
  try{receipt=JSON.parse(response.content[0].text);}catch{}
 }
 if(!receipt?.published && receipt?.result?.published)receipt=receipt.result;
 if(receipt?.published!==true)throw new Error('Events MCP did not acknowledge publish');
 return true;
}
async function sendDecisionMessage(result){
 for(let attempt=0;attempt<3;attempt++){
  try{await request('ui/message',{role:'user',content:[{type:'text',text:JSON.stringify(result)}]});return true;}catch(e){if(attempt===2){status.textContent='Could not send review to this conversation: '+String(e.message||e);return false;}await new Promise(resolve=>setTimeout(resolve,250*(attempt+1)));}
 }return false;
}
async function trackOperation(data){
 const generation=++operationGeneration;
 ++fallbackGeneration; // Prevent an old published revision from replacing in-progress UI.
 let url;
 try{url=new URL(data.operationUrl);}catch{status.textContent='Invalid operation URL';return;}
 if(url.origin!==__MARKCUT_ORIGIN__||!url.pathname.startsWith('/files/markcut/operations/')||!(/^[a-f0-9-]{36}[.]json$/.test(url.pathname.split('/').pop()))){
  status.textContent='Invalid operation URL';return;
 }
 document.getElementById('interactive-ui').hidden=true;
 reviewReadonly(true,'Compiling…');
 for(let attempt=0;attempt<1800&&generation===operationGeneration;attempt++){
  try{
   const response=await fetch(url.href+'?t='+Date.now(),{cache:'no-store'});
   if(!response.ok)throw new Error('HTTP '+response.status);
   const progress=await response.json();
   if(generation!==operationGeneration)return;
   if(progress.state==='ready'&&progress.result){
    await renderRevision({...progress.result,requestedPath:data.requestedPath||data.path,
     requestId:progress.result.requestId||data.requestId,review:progress.result.review||data.review});
    return;
   }
   if(progress.state==='failed'){reviewReadonly(true,'Compilation failed: '+progress.error);return;}
   const elapsed=Math.round((Date.now()-(progress.startedAt||Date.now()))/1000);
   status.textContent='Compiling · '+(progress.stage||'working')+' · '+elapsed+'s';
  }catch(e){status.textContent='Waiting for compile status… '+String(e);}
  await new Promise(resolve=>setTimeout(resolve,1000));
 }
 if(generation===operationGeneration)status.textContent='Compilation status timed out';
}
function applyToolResult(params){
 const result=params?.result||params||{};
 const data=result.structuredContent||result.structured_content||result._meta?.ui?.props||{};
 if(typeof data.path==='string')resultsByPath.set(data.path,data);
 if(typeof data.requestedPath==='string')resultsByPath.set(data.requestedPath,data);
 if(expectedPath&&data.path!==expectedPath&&data.requestedPath!==expectedPath)return;
 if(data.operationUrl){trackOperation(data);return;}
 renderRevision(data);
}
let renderGeneration=0;
async function currentRevisionMatches(path,hash){
 if(!path||!hash)return false;
 const digest=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(path));
 const key=Array.from(new Uint8Array(digest),x=>x.toString(16).padStart(2,'0')).join('');
 const response=await fetch(__MARKCUT_ORIGIN__+'/files/markcut/revisions/'+key+'.json?t='+Date.now(),{cache:'no-store'});
 if(!response.ok)throw new Error('Latest preview status unavailable');
 const latest=await response.json();
 return latest.contentHash===hash && (!latest.requestId || !identity?.requestId || latest.requestId===identity.requestId);
}
let informationalView=false, revisionReadonly=true;
function reviewReadonly(readonly,message){
 revisionReadonly=readonly;
 const viewOnly=isViewOnly()||informationalView;
 for(const id of ['approve','changes']){
  const button=document.getElementById(id);
  button.disabled=viewOnly||readonly;
  button.style.display=viewOnly||isQuestionMode()?'none':'';
 }
 document.getElementById('comment-entry').style.display=viewOnly||isQuestionMode()?'none':'';
 const actions=document.querySelector('.review-actions');
 actions.style.display=isQuestionMode()?'flex':'';
 actions.style.justifyContent=isQuestionMode()?'center':'';
 actions.style.flexWrap=isQuestionMode()?'wrap':'';
 const submitButton=document.getElementById('questions-submit');
 submitButton.hidden=!isQuestionMode();
 submitButton.disabled=!isQuestionMode()||viewOnly||readonly;
 if(readonly&&message)status.textContent=message;
}
async function renderRevision(data){
 const generation=++renderGeneration;
 if(!standaloneDesign&&identity?.revisionId&&identity.revisionId!==data.revisionId)clearComments();
 if(data.path){pathLabel.textContent=data.path;showVideoName(data.path,data.title||data.videoTitle);}
 if(!data.compiled&&!data.compiledUrl){status.textContent='Compiled scenes unavailable';return;}
 identity={requestId:data.requestId||data.operationId||data.revisionId,previewId:data.id,revisionId:data.revisionId,contentHash:data.contentHash};
 activeReview=data.review||{delivery:'text'};
 updateDeliveryMode();
 activePath=data.requestedPath||data.path||expectedPath||null;
 if(submittedRevision!==data.revisionId){busy=false;submittedRevision=null;submission=null;}
 reviewReadonly(true,'Loading static compiled scenes…');
 try{
  let compiled=data.compiled;
  if(data.compiledUrl){
   const url=new URL(data.compiledUrl);
   if(url.origin!==__MARKCUT_ORIGIN__||!url.pathname.startsWith('/files/markcut/cache/')||!(/^[a-f0-9]{64}(?:-[a-f0-9]{16})?[.]json$/.test(url.pathname.split('/').pop())))
    throw new Error('Invalid immutable preview URL');
   const response=await fetch(url.href,{cache:'force-cache'});
   if(!response.ok)throw new Error('Static compiled scenes unavailable: HTTP '+response.status);
   compiled=await response.json();
  }
  if(generation!==renderGeneration)return;
  document.getElementById('interactive-ui').hidden=false;
  window.__markcutRevision={...data,compiled};
  questions=(compiled.root?.children||compiled.children||[]).filter(scene=>scene.type==='scene').map((scene,index)=>({name:String(scene.name||'Q'+(index+1)),id:scene.id}));
  questionAnswers={};
  window.dispatchEvent(new CustomEvent('markcut:revision',{detail:window.__markcutRevision}));
  status.textContent='';
  if(!data.compiledUrl){
   reviewReadonly(expectedDelivery==='event' && activeReview.delivery!=='event',
     'Event review configuration unavailable; await an authenticated Provider result.');
   return;
  }
  const same=await currentRevisionMatches(activePath,identity.contentHash);
  if(generation!==renderGeneration)return;
  const unboundEvent=expectedDelivery==='event' && activeReview.delivery!=='event';
  reviewReadonly(!same||unboundEvent,unboundEvent?
   'Event review configuration unavailable; cannot submit from shared media cache.':
   (same?'':'Historical Preview · Read-only'));
 }catch(e){
  if(generation!==renderGeneration)return;
  reviewReadonly(true,'Preview unavailable or review state unverified: '+String(e));
 }
}
// Collected documents are informational subviews.
window.addEventListener('markcut:document-view',event=>{
 informationalView=Boolean(event.detail?.active);
 reviewReadonly(revisionReadonly);
});
window.addEventListener('message',event=>{
 if(event.source!==window.parent)return;
 const message=event.data;
 if(!message||message.jsonrpc!=='2.0')return;
 if(Object.prototype.hasOwnProperty.call(message,'id')&&pending.has(message.id)){
  const item=pending.get(message.id);pending.delete(message.id);clearTimeout(item.timer);
  if(message.error)item.reject(new Error(message.error.message||'MCP request failed'));
  else item.resolve(message.result);
 }else if(message.method==='ui/notifications/tool-input')applyToolInput(message.params);
 else if(message.method==='ui/notifications/tool-result')applyToolResult(message.params);
});
async function initialize(){
 try {await request('ui/initialize',{appInfo:{name:'Markcut Preview',version:'2.0.0'},appCapabilities:{},protocolVersion:'2026-01-26'});send({jsonrpc:'2.0',method:'ui/notifications/initialized'});}
 catch(e){status.textContent=e.message||'MCP initialization failed';}
}
async function submit(decision){
 if(standaloneDesign||busy||isViewOnly()||informationalView)return;
 if(document.getElementById(isQuestionMode()?'questions-submit':(decision==='approved'?'approve':'changes')).disabled){
  status.textContent='Review disabled for this revision or delivery configuration.';return;
 }
 // The submission button must save a draft, not silently require a second '+' action.
 if(!isQuestionMode()&&feedback.value.trim()){
  if(decision==='approved'){
   status.textContent='You have draft feedback. Submit feedback or clear it before approving.';
   return;
  }
  if(!saveDraft({fallbackOverall:true}))return;
 }
 const preparedComments=isQuestionMode()?questions.map(q=>({scope:'scene',text:questionAnswers[q.name]||'',playbackContext:{sceneId:q.id||null,sceneName:q.name,sceneStart:0,timeSeconds:0}})):allComments();
 if(!isQuestionMode()&&decision==='changes_requested'&&!preparedComments.length){status.textContent='Feedback is required.';return;}
 if(!isQuestionMode()&&decision==='approved'&&preparedComments.length){status.textContent='Submit or remove draft comments before approval.';return;}
 if(!identity){status.textContent='Preview identity unavailable.';return;}
 if(window.__markcutRevision?.compiledUrl){
  try{if(!await currentRevisionMatches(activePath,identity.contentHash)){reviewReadonly(true,'Historical Preview · Read-only');return;}}
  catch(e){reviewReadonly(true,'Cannot verify latest preview: '+String(e));return;}
 }
 const result={...identity,decision,comments:preparedComments.map(item=>({
  sceneId:item.playbackContext?.sceneId||null,timeSeconds:Number(item.playbackContext?.timeSeconds)||0,
  text:item.text,scope:item.scope,playbackContext:item.playbackContext
 }))};
 if(isQuestionMode()){result.status='submitted';result.answers=questions.map(q=>({questionId:q.name,answer:questionAnswers[q.name]||''}));}
 // Retain the same submission key across retries, including lost ACKs.
 const signature=JSON.stringify({result,delivery:activeReview.delivery});
 if(!submission || submission.signature!==signature)submission={signature,key:crypto.randomUUID()};
 result.idempotencyKey=submission.key;
 if(activePath)result.path=activePath;
 if(decision==='changes_requested'){
  result.feedback=preparedComments.length===1?preparedComments[0].text:preparedComments.map((item,index)=>String(index+1)+'. ['+sceneKey(item.playbackContext)+' @ '+(item.playbackContext.timeSeconds??0)+'s] '+item.text).join('\\n');
  if(window.__markcutPlaybackContext)result.playbackContext=window.__markcutPlaybackContext;
 }
 busy=true;status.textContent=activeReview.delivery==='event'?'Publishing review event…':'Sending review to this conversation…';
 const submittedId=result.revisionId;
 try{
  const delivered=activeReview.delivery==='event' ? await sendReviewEvent(result) : await sendDecisionMessage(result);
  if(!delivered){busy=false;return;}
  if(identity?.revisionId===submittedId){submittedRevision=submittedId;status.textContent=activeReview.delivery==='event'
    ? 'Review event submitted (transport accepted; awaiting consumer).'
    : (isQuestionMode()?'Answers submitted.':(decision==='approved'?'Review sent.':'Feedback sent. Waiting for the updated preview.'));}
 }
 catch(e){busy=false;status.textContent='Review not submitted: '+(e.message||'Unable to submit review');}
}
document.getElementById('questions-submit').onclick=()=>submit('approved');
document.getElementById('approve').onclick=()=>submit('approved');
document.getElementById('changes').onclick=()=>submit('changes_requested');
redrawComments();
updateDeliveryMode();
if(standaloneDesign){
 // Readonly design draft notes, never submitted as Review.
 window.__markcutDesignNotes=()=>allComments();
 const query=new URLSearchParams(location.search);
 const rawPath=query.get('path'),source=query.get('source');
 const mountedValid=Boolean(rawPath && /^\\/files\\/(?!markcut\\/)[A-Za-z0-9_-]+\\/(?:[^/?#]+\\/)*[^/?#]+\\.md$/i.test(rawPath) &&
    !rawPath.split('/').some(part=>part==='.'||part==='..'||part.startsWith('.')));
 const sourceValid=Boolean(source && /^[a-f0-9]{64}$/.test(source));
 // Exactly one mounted path or previously published source identity.
 if((mountedValid?1:0)+(sourceValid?1:0)!==1 || (rawPath && !mountedValid) || (source && !sourceValid)){
   status.textContent='Invalid mounted or published design source.';
 } else {
  expectedPath=mountedValid?rawPath:null;
  if(mountedValid)showVideoName(rawPath);
  else showVideoName(null,'Published Markcut Preview');
  status.textContent='Waiting for Markcut compilation…';
  const digestPromise=sourceValid?Promise.resolve(source):crypto.subtle.digest('SHA-256',new TextEncoder().encode(rawPath))
   .then(bytes=>Array.from(new Uint8Array(bytes),x=>x.toString(16).padStart(2,'0')).join(''));
  async function matchesIdentity(value){
   if(typeof value!=='string' || !value)return false;
   if(mountedValid)return value===rawPath;
   const bytes=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(value));
   const key=Array.from(new Uint8Array(bytes),x=>x.toString(16).padStart(2,'0')).join('');
   return key===source;
  }
  const compileStatus=document.getElementById('design-compile-status');
  async function refreshCompileStatus(hash){
   const base=__MARKCUT_ORIGIN__+'/files/markcut/';
   const latest=await fetch(base+'design-operations/'+hash+'.json',{cache:'no-store'});
   if(!latest.ok){if(latest.status===404)compileStatus.textContent='';return;}
   const pointer=await latest.json();
   if(!await matchesIdentity(pointer.requestedPath) || !/^[a-f0-9-]{36}$/.test(pointer.operationId))return;
   const response=await fetch(base+'operations/'+pointer.operationId+'.json',{cache:'no-store'});
   if(!response.ok)return;
   const operation=await response.json();
   if(operation.id!==pointer.operationId)return;
   const previous=identity?' · Previous preview shown':'';
   if(operation.state==='failed')compileStatus.textContent='Compilation failed: '+operation.error+previous;
   else if(operation.state==='compiling')compileStatus.textContent='Compiling latest version: '+operation.stage+previous;
   else if(operation.state==='ready')compileStatus.textContent=identity?.contentHash===operation.result?.contentHash?'':'Loading latest compiled version'+previous;
  }
  let loading=false;
  async function refreshDesign(){
   if(loading)return;
   loading=true;
   try{
    const hash=await digestPromise;
    const url=__MARKCUT_ORIGIN__+'/files/markcut/revisions/'+hash+'.json?time='+Date.now();
    const response=await fetch(url,{cache:'no-store'});
    if(!response.ok){if(!identity)status.textContent='Waiting for Markcut compilation…';return;}
    const data=await response.json();
    if(!await matchesIdentity(data.requestedPath) || !data.compiledUrl || typeof data.contentHash!=='string')return;
    const changed=!identity || identity.contentHash!==data.contentHash;
    if(changed){
      window.__markcutDesignRestoreTime=Number(window.__markcutPlaybackContext?.timeSeconds)||0;
      await renderRevision({...data,review:{delivery:'text',readonly:true}});
    }
   }catch(error){status.textContent='Preview refresh failed: '+String(error?.message||error);}
   finally{
    try{await refreshCompileStatus(await digestPromise);}
    catch(error){compileStatus.textContent='Compile status unavailable: '+String(error?.message||error);}
    loading=false;
   }
  }
  refreshDesign();
  window.setInterval(refreshDesign,2500);
 }
} else initialize();
`;
}
