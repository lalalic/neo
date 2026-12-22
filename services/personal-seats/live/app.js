'use strict';
const by=id=>document.getElementById(id);
const label={starting:'Starting',working:'Working',resuming:'Reconnecting worker',waiting:'Waiting for your answer',disconnected:'Worker disconnected',closing:'Clearing · waiting for Dot',replacing:'Replacing worker','timed-out':'Timed out',stopped:'Stopped',archived:'Archived · read-only'};
const drafts=new Map(), sendFeedback=new Map();
let renderedSeat=null,jumpSeat=null,closeTarget=null,deleteTarget=null;
const historyChunk=20;
let historyKey=null,historyStart=null,historyCanGrow=false,historyExpanded=false,historyGrowing=false,reportedScroll=0;
const bubbleNodes=new Map();
function clearBubbles(){for(const node of bubbleNodes.values())stopDotsMessage(node);bubbleNodes.clear();}
let session=sessionStorage.getItem('neo-live-session')||'',snapshot=null,active=null,followSlot=pageFragment().slot,busy=false,last='',latest=0;
const sel=()=>snapshot&&[...snapshot.seats,...snapshot.archive].find(s=>s.id===active);
function clear(){
 clearBubbles();clearDotsRich();
 ++latest;session='';sessionStorage.removeItem('neo-live-session');active=null;followSlot=null;snapshot=null;last='';renderedSeat=null;jumpSeat=null;closeTarget=null;deleteTarget=null;by('confirm-close').hidden=true;by('confirm-delete').hidden=true;sendFeedback.clear();
 by('workspace').hidden=true;by('login').hidden=false;
 for(const id of ['seats','archived-seats','transcript','steer-list'])by(id).replaceChildren();
 by('prompt').value='';drafts.clear();by('attachment-list').replaceChildren();
}
async function request(route,body){
 const headers=session?{Authorization:'Seat '+session}:{};
 if(body!==undefined)headers['Content-Type']='application/json';
 const f=await fetch('/owner/'+route,{method:body===undefined?'GET':'POST',headers,
  body:body===undefined?undefined:JSON.stringify(body),signal:AbortSignal.timeout(['answer','steer'].includes(route)?90000:5000)});
 if(f.status===401&&route!=='login')clear();
 const value=f.ok?await f.json():await f.json().catch(()=>({}));
 if(!f.ok)throw Object.assign(Error(words(value?.error)),{status:f.status});
 return value;
}
const make=(name,text)=>{const e=document.createElement(name);if(text!==undefined)e.textContent=text;return e;};
const progressLabels={sending:'Sending…',saved:'Saved · waiting for the agent',queued:'Saved · waiting for the agent',
 delivered:'Delivered · waiting for the agent to start',working:'Agent is working',offline:'Saved · worker not connected',
 uncertain:'Couldn’t confirm delivery'};
const chatPhase=s=>!s||s.mode==='api'?'unavailable':
 s.state==='waiting'&&s.pending?'wait-answer':
 s.canSteer&&['working','waiting'].includes(s.state)?'working':'unavailable';
function paintProgress(s){
 const progress=s&&s.state!=='archived'?(sendFeedback.get(draftKey(s))||s.ownerProgress):null;
 const e=by('owner-progress'),value=words(progressLabels[progress]??(s&&s.state!=='archived'?label[s.state]??'':''));
 const phase=chatPhase(s);
 by('send').dataset.chatPhase=phase;
 by('send').classList.toggle('agent-running',phase==='working');
 by('send').classList.toggle('api-sending',s?.mode==='api'&&progress==='sending');
 if(e.textContent!==value)e.textContent=value;
 e.dataset.progress=progress??'';
}
const localDay=d=>Date.UTC(d.getFullYear(),d.getMonth(),d.getDate())/86400000;
function formatMessageTime(date,now=new Date()){
 const mins=Math.floor((now-date)/60000);
 if(mins>=0&&mins<1)return words('Just now');
 if(mins>=1&&mins<60)return new Intl.RelativeTimeFormat(document.documentElement.lang,{numeric:'always'}).format(-mins,'minute');
 const day=localDay(now)-localDay(date);
 const time=date.toLocaleTimeString(document.documentElement.lang,{hour:'numeric',minute:'2-digit'});
 if(day===0)return time;
 if(day===1)return words('Yesterday, {time}',{time});
 return date.toLocaleDateString(document.documentElement.lang,{month:'short',day:'numeric',...(now.getFullYear()!==date.getFullYear()?{year:'numeric'}:{})})+', '+time;
}
function refreshMessageTimes(){
 const now=new Date();
 for(const t of by('transcript').querySelectorAll('time.message-time')){
  const date=new Date(t.dateTime);
  if(!Number.isNaN(date.getTime()))t.textContent=formatMessageTime(date,now);
 }
}
function render(){
 if(!snapshot)return;
 if(followSlot){const next=snapshot.seats.find(s=>s.slot===followSlot);if(next)active=next.id;}
 if(!sel()){active=snapshot.seats[0]?.id??null;followSlot=snapshot.seats[0]?.slot??null;}
 const s=sel(),hash=JSON.stringify([active,snapshot]);
 by('workspace').hidden=false;by('login').hidden=true;paintProgress(s);
 const transcript=by('transcript'),jump=!!s&&(renderedSeat!==s.id||jumpSeat===s.id);
 const oldScroll=transcript.scrollTop,oldHeight=transcript.scrollHeight,nearEnd=oldHeight-oldScroll-transcript.clientHeight<=48;
 if(jumpSeat===s?.id)jumpSeat=null;
 if(hash===last){if(jump)transcript.scrollTop=transcript.scrollHeight;return;}last=hash;
 by('archive').hidden=!snapshot.archive.length;
 const seatButtons=rows=>rows.map(row=>{
  const title=row.title||row.label,li=make('li'),b=make('button');b.className='seat';b.dataset.seat=row.id;b.dataset.state=row.state;
  const dot=make('span');dot.className='seat-status-icon';dot.setAttribute('aria-hidden','true');
  b.setAttribute('aria-current',String(row.id===active));
  b.setAttribute('aria-label',title+' · '+words(label[row.state]??row.state));b.title=title+' · '+words(label[row.state]??row.state);
  const name=make('span',title);name.className='seat-name';b.append(dot,name);
  if(row.mode==='api')name.textContent+=' · API';
  b.onclick=()=>{active=row.id;followSlot=row.state==='archived'?null:row.slot;persistPageState();render();};
  li.className='seat-row';li.append(b);
  if(!['archived','closing','replacing'].includes(row.state)){
   const mode=make('button',words(row.draining?'Finishing':row.mode==='api'?'API':'Chat'));
   mode.className='seat-mode secondary';mode.type='button';
   mode.setAttribute('aria-label',words(row.mode==='api'?'Change {title} from API to Chat':'Change {title} from Chat to API',{title}));
   mode.title=words(row.mode==='api'?'Switch to Chat; current API work finishes first':'Switch to API; chat history stays here');
   mode.disabled=!!row.draining;
   mode.onclick=()=>perform(()=>request('mode',{seatId:row.id,slot:row.slot,generation:row.generation,mode:row.mode==='api'?'chat':'api'}));
   if(row.modelApi!==false) li.append(mode);
   const close=make('button');close.type='button';close.className='seat-close secondary';
   close.setAttribute('aria-label',words('Clear {title}',{title:row.label}));close.title=words('Clear {title}',{title});
   const ns='http://www.w3.org/2000/svg',icon=document.createElementNS(ns,'svg'),shape=document.createElementNS(ns,'path');
   for(const [key,value] of Object.entries({viewBox:'0 0 24 24',width:'17',height:'17',fill:'none',stroke:'currentColor','stroke-width':'1.8','stroke-linecap':'round','stroke-linejoin':'round','aria-hidden':'true',focusable:'false'}))icon.setAttribute(key,value);
   shape.setAttribute('d','M6 20h14M9 20l-5-5a2 2 0 0 1 0-3l8-8a2 2 0 0 1 3 0l5 5a2 2 0 0 1 0 3l-8 8M8 8l8 8');
   icon.append(shape);close.append(icon);
   close.onclick=()=>{closeTarget={seatId:row.id,slot:row.slot,generation:row.generation};
    by('confirm-copy').textContent=words('Clear {title}? The chat will be archived, not deleted, and the seat will be freed once the agent stops safely.',{title});
    by('confirm-close').hidden=false;by('confirm').focus();};
   li.append(close);
  }else if(row.state==='archived'){
   const remove=make('button');remove.type='button';remove.className='seat-close secondary archive-delete';
   remove.setAttribute('aria-label',words('Delete archived chat {title}',{title}));remove.title=words('Delete archived chat {title}',{title});
   const ns='http://www.w3.org/2000/svg',icon=document.createElementNS(ns,'svg'),shape=document.createElementNS(ns,'path');
   for(const [key,value] of Object.entries({viewBox:'0 0 24 24',width:'17',height:'17',fill:'none',stroke:'currentColor','stroke-width':'1.7','stroke-linecap':'round','stroke-linejoin':'round','aria-hidden':'true'}))icon.setAttribute(key,value);
   shape.setAttribute('d','M4 7h16M9 7V4h6v3m3 0-1 13H7L6 7m4 4v6m4-6v6');icon.append(shape);remove.append(icon);

   remove.onclick=()=>{
    deleteTarget={seatId:row.id,slot:row.slot,generation:row.generation};
    by('confirm-delete-copy').textContent=words('Permanently delete “{title}”? This removes the transcript and its stored attachments from Neos.',{title});
    by('confirm-delete').hidden=false;by('cancel-delete').focus();
   };
   li.append(remove);
  }
  return li;
 });
 by('seats').replaceChildren(...seatButtons(snapshot.seats));
 by('archived-seats').replaceChildren(...seatButtons(snapshot.archive));
 by('empty').hidden=!!s;by('chat').hidden=false;
 if(!s){clearBubbles();renderedSeat=null;historyKey=null;historyCanGrow=false;transcript.replaceChildren();by('pending-steers').hidden=true;drawComposer(null);return;}
 const api=s.mode==='api';
 if(renderedSeat!==s.id)clearBubbles();
 const seen=new Set();
 const browserJobs=(snapshot.apiPrompts??[]).filter(j=>j.model===s.apiModel).map(j=>({...j,browser:true}));
 const history=api?[...(s.apiHistory??[]),...browserJobs].sort((a,b)=>a.at-b.at).flatMap(j=>{
  const output=j.status==='failed'?words('API request failed'):j.status==='cancelled'?words('API request cancelled'):j.output;
  const stages={queued:'Queued for an API agent',in_progress:'API agent is working',completed:'API response complete',
    requires_action:'API response needs more information',failed:'API request failed',cancelled:'API request cancelled'};
  const actual=typeof j.servingSlot==='number'?words('Served by Agent {slot}',{slot:j.servingSlot}):'';
  const state=j.browser&&stages[j.status]?[{id:j.id+':state:'+j.status+':'+actual,role:'status',
   kind:'api-stage',text:[words(stages[j.status]),actual].filter(Boolean).join(' · ')}]:[];
  return [{id:j.id+':in',role:'user',kind:'api-request',text:j.input,at:j.at},...state,
   ...(typeof output==='string'&&!(j.browser&&['failed','cancelled'].includes(j.status))?
     [{id:j.id+':out',role:'assistant',kind:j.status==='requires_action'?'api-question':'api-response',text:output,at:j.finishedAt}]:[])];
 }):s.messages;
 const key=s.id+':'+(api?'api':'chat');
 const switched=key!==historyKey;
 if(switched){historyKey=key;historyStart=null;historyExpanded=false;historyGrowing=false;}
 const growing=historyGrowing;
 historyGrowing=false;
 let start=historyStart===null?-1:history.findIndex(m=>m.id===historyStart);
 if(start<0||(!growing&&!historyExpanded&&nearEnd))start=Math.max(0,history.length-historyChunk);
 if(growing){start=Math.max(0,start-historyChunk);historyExpanded=true;}
 historyStart=history[start]?.id??null;historyCanGrow=start>0;
 const rows=history.slice(start).map(m=>{
  seen.add(m.id);
  if(bubbleNodes.has(m.id))return bubbleNodes.get(m.id);
  const item=make('li');
  if(m.role==='status'){
   item.className='api-seat-status api-stage';item.dataset.kind=m.kind;item.setAttribute('role','status');
   item.textContent=m.text;bubbleNodes.set(m.id,item);return item;
  }
  const who=make('span',m.role==='user'?words('You'):s.label);
  who.className='message-role';item.className=m.role==='user'?'owner':'agent';
  item.dataset.role=m.role;item.dataset.kind=m.kind;if(m.kind==='steer')who.textContent=words('You · Direction');item.append(who,renderDotsMessage(m.text));
  if(m.files?.length)item.append(make('small',words('Attachments: {files}',{files:m.files.map(f=>f.name).join(', ')})));
  const date=new Date(m.at);
  if(m.at&&!Number.isNaN(date.getTime())){
   const time=make('time',formatMessageTime(date));time.className='message-time';
   time.dateTime=date.toISOString();time.title=date.toLocaleString(document.documentElement.lang);time.setAttribute('aria-label',date.toLocaleString(document.documentElement.lang));
   item.append(time);
  }
  bubbleNodes.set(m.id,item);return item;
 });
 for(const [id,node] of bubbleNodes)if(!seen.has(id)){stopDotsMessage(node);bubbleNodes.delete(id);}
 if(api){
  const status={offline:'Waiting for API worker',idle:'Ready for API requests',working:'Processing API request',stopping:'Stopping API request'}[s.apiStatus]||'API worker';
  const panel=make('li',words(status)+(s.draining?words(' · switching to Chat after the request'):''));
  panel.className='api-seat-status';panel.setAttribute('role','status');
  if(s.apiRequest)panel.append(make('small',s.apiRequest));
  rows.push(panel);
 }
 if(historyCanGrow){
  const item=make('li'),more=make('button',words('Show 20 earlier messages'));
  item.className='history-pages';more.className='secondary';more.type='button';
  more.onclick=loadEarlier;item.append(more);rows.unshift(item);
 }
 if(rows.length!==transcript.children.length||rows.some((node,i)=>node!==transcript.children[i]))transcript.replaceChildren(...rows);
 const restoreScroll=()=>{
  transcript.scrollTop=growing?oldScroll+transcript.scrollHeight-oldHeight:
   (switched||jump||nearEnd)?transcript.scrollHeight:oldScroll;
  reportedScroll=transcript.scrollTop;
 };
 if(api){
  by('pending-steers').hidden=true;drawComposer(s);
  renderedSeat=s.id;restoreScroll();return;
 }
 drawComposer(s);
 by('pending-steers').hidden=!s.steerQueue?.length||['archived','closing','replacing'].includes(s.state);
 by('steer-list').replaceChildren(...(s.steerQueue??[]).map(row=>{
  const li=make('li'),text=make('span',[row.text,...(row.files??[]).map(f=>f.name)].filter(Boolean).join(' · '));
  li.append(text);
  if(row.inFlight){
   const sent=make('small',words('Sent'));sent.title=words('Already committed or delivered');li.append(sent);return li;
  }
  const remove=make('button');remove.type='button';remove.className='secondary steer-delete';
  remove.setAttribute('aria-label',words('Delete pending direction'));remove.title=words('Delete pending direction');
  const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),shape=document.createElementNS(ns,'path');
  for(const [k,v] of Object.entries({viewBox:'0 0 24 24',width:'16',height:'16',fill:'none',stroke:'currentColor','stroke-width':'1.8','stroke-linecap':'round','stroke-linejoin':'round','aria-hidden':'true'}))svg.setAttribute(k,v);
  shape.setAttribute('d','M4 7h16M9 7V4h6v3m3 0-1 13H7L6 7m3 4v6m6-6v6');svg.append(shape);remove.append(svg);
  remove.onclick=()=>perform(()=>request('delete-steer',{seatId:s.id,slot:s.slot,generation:s.generation,steerId:row.id}));
  li.append(remove);return li;
 }));
 by('continue-directions').hidden=!(s.pending&&s.canContinueDirections&&s.steerQueue?.some(v=>!v.inFlight));
 renderedSeat=s.id;restoreScroll();
}
function loadEarlier(){
 if(!historyCanGrow||historyGrowing||!sel())return;
 historyGrowing=true;last='';render();
}
by('transcript').addEventListener('scroll',e=>{
 const current=e.currentTarget.scrollTop,up=current<reportedScroll;
 reportedScroll=current;
 if(up&&current<=48)loadEarlier();
},{passive:true});
by('transcript').addEventListener('wheel',e=>{
 const box=e.currentTarget;
 if(e.deltaY<0&&box.scrollTop<=1&&box.scrollHeight<=box.clientHeight)loadEarlier();
},{passive:true});
async function refresh(){
 const n=++latest,view=await request('state');
 if(n===latest){snapshot=view;for(const [key,v] of sendFeedback)if(v==='saved')sendFeedback.delete(key);render();}
}
function perform(fn){
 if(busy)return;
 busy=true;by('notice').textContent='';
 document.body.setAttribute('aria-busy','true');
 fn().then(refresh).catch(e=>{by('notice').textContent=e.message;}).finally(()=>{busy=false;document.body.setAttribute('aria-busy','false');});
}
by('login-form').onsubmit=e=>{e.preventDefault();perform(async()=>{const v=await request('login',{key:by('key').value});session=v.session;sessionStorage.setItem('neo-live-session',session);by('key').value='';});};
const modeOf=s=>!s||['archived','closing','replacing'].includes(s.state)?null:
 s.mode==='api'?(s.apiModel?'api:'+s.apiModel:null):
 ['starting','resuming'].includes(s.state)?null:
 s.pending?'answer:'+s.pending.id:s.canSteer?'steer':null;
const draftKey=s=>s.mode==='api'?'api:'+s.apiModel:s.id;
function draftOf(s){
 const k=draftKey(s);
 if(!drafts.has(k))drafts.set(k,{text:'',files:[],mode:modeOf(s),rid:crypto.randomUUID()});
 return drafts.get(k);
}
let skillMenuKey=null,skillClosedKey=null,skillChoice=0,skillOptions=[];
function drawSkillMenu(s,mode){
 const menu=by('skill-menu'),prompt=by('prompt'),prefix=mode&&!mode.startsWith('api:')&&/^\/([a-z0-9_-]*)$/i.exec(prompt.value)?.[1];
 const key=typeof prefix==='string'&&s?s.id+':'+prefix.toLowerCase():null;
 if(key!==skillMenuKey){skillMenuKey=key;skillClosedKey=null;skillChoice=0;}
 skillOptions=key&&skillClosedKey!==key?(snapshot.skills??[]).filter(n=>n.startsWith(prefix.toLowerCase())):[];
 skillChoice=Math.min(skillChoice,Math.max(0,skillOptions.length-1));
 menu.hidden=skillOptions.length===0;
 if(menu.hidden){prompt.removeAttribute('aria-activedescendant');menu.replaceChildren();return;}
 const descriptions=snapshot.skillDescriptions??{};
 const summary=name=>Object.hasOwn(descriptions,name)&&typeof descriptions[name]==='string'?descriptions[name]:'';
 if(menu.children.length!==skillOptions.length||skillOptions.some((name,i)=>menu.children[i]?.dataset.skillName!==name||
    (menu.children[i]?.querySelector('.skill-summary')?.textContent??'')!==summary(name))){
  menu.replaceChildren(...skillOptions.map((name,i)=>{
   const option=make('button');option.type='button';option.id='skill-choice-'+i;option.dataset.skillName=name;
   option.append(make('strong','/'+name));
   const description=summary(name);
   if(description){const text=make('small',description);text.className='skill-summary';option.append(text);}
   option.setAttribute('role','option');option.tabIndex=-1;
   option.addEventListener('mousedown',e=>e.preventDefault());
   option.onclick=()=>pickSkill(name);return option;
  }));
 }
 [...menu.children].forEach((option,i)=>option.setAttribute('aria-selected',String(i===skillChoice)));
 prompt.setAttribute('aria-activedescendant','skill-choice-'+skillChoice);
}
function pickSkill(name){
 const s=sel(),mode=modeOf(s);
 if(!s||!mode||!skillOptions.includes(name))return;
 const d=draftOf(s);d.text='/'+name+' ';d.mode=mode;d.rid=crypto.randomUUID();
 drawComposer(s);by('prompt').focus();
}
let composeFrame=0;
function sizeComposer(){
 cancelAnimationFrame(composeFrame);
 composeFrame=requestAnimationFrame(()=>{
  const prompt=by('prompt'),transcript=by('transcript');
  if(prompt.offsetWidth===0)return;
  const pinned=transcript.scrollHeight-transcript.scrollTop-transcript.clientHeight<=48;
  const editTop=prompt.scrollTop;
  prompt.style.height='auto';
  prompt.style.height=prompt.scrollHeight+'px';
  prompt.scrollTop=editTop;
  if(pinned)transcript.scrollTop=transcript.scrollHeight;
 });
}
addEventListener('resize',sizeComposer,{passive:true});
function drawComposer(s){
 const d=s?draftOf(s):{text:'',files:[]},mode=modeOf(s),api=s?.mode==='api',answer=mode?.startsWith('answer:'),content=d.text.trim()||d.files.length;
 if(!content)d.mode=mode;
 const mismatch=!!content&&d.mode!==mode;
 by('send').hidden=false;
 const hint=words(api?(mode?'Send a prompt to {model}':'API pool unavailable'):
  answer?'Answer neo':chatPhase(s)==='working'?'Working, steer neo':s?'Neo unavailable':'Choose an agent',
  {model:s?.apiModel});
 by('send').dataset.composeMode=api?'api':'chat';
 by('compose-mode').textContent=hint;
 by('prompt').placeholder=hint;
 by('prompt').disabled=!mode;
 if(by('prompt').value!==d.text)by('prompt').value=d.text;
 sizeComposer();
 by('compose-changed').hidden=!mode||!mismatch;
 const sendLabel=words(api?'Send API prompt':answer?'Send answer':'Send direction');
 by('send-button').setAttribute('aria-label',sendLabel);by('send-button').title=sendLabel;
 by('send-button').disabled=!mode||mismatch||!content;
 by('attach').disabled=!mode||api;
 by('attach').hidden=api;
 by('queue-direction').hidden=!(answer&&s?.canContinueDirections);
 by('queue-direction').disabled=!content||mismatch;
 drawSkillMenu(s,mode);
 by('attachment-list').replaceChildren(...d.files.map((f,i)=>{
  const row=make('li',f.name),remove=make('button',words('Remove'));
  remove.type='button';remove.className='secondary';remove.onclick=()=>{d.files.splice(i,1);d.rid=crypto.randomUUID();drawComposer(s);};
  row.append(remove);return row;
 }));
}
by('prompt').oninput=()=>{const s=sel();if(!s)return;const d=draftOf(s);d.text=by('prompt').value;d.rid=crypto.randomUUID();if(sendFeedback.get(draftKey(s))==='uncertain')sendFeedback.delete(draftKey(s));paintProgress(s);drawComposer(s);};
by('confirm-mode').onclick=()=>{const s=sel();if(!s)return;const d=draftOf(s);d.mode=modeOf(s);d.rid=crypto.randomUUID();drawComposer(s);};
by('attach').onclick=()=>{if(!busy)by('file-picker').click();};
by('file-picker').onchange=e=>{
 const s=sel(),files=[...e.target.files];e.target.value='';
 if(!s||s.mode==='api'||!modeOf(s)||busy||!files.length)return;
 const d=draftOf(s),batch=[...d.files,...files];
 if(batch.length>3||batch.some(f=>!f.size||f.size>5*1024*1024)||batch.reduce((n,f)=>n+f.size,0)>10*1024*1024){
  by('notice').textContent=words('Choose up to 3 non-empty files, 5 MiB each and 10 MiB total.');return;
 }
 d.files=batch;d.rid=crypto.randomUUID();drawComposer(s);
};
async function encodeFile(f){
 const bytes=new Uint8Array(await f.arrayBuffer());let raw='';
 for(let i=0;i<bytes.length;i+=8192)raw+=String.fromCharCode(...bytes.subarray(i,i+8192));
 return {name:f.name,data:btoa(raw)};
}
by('continue-directions').onclick=()=>{
 const s=sel(), pending=s?.pending, steerIds=s?.steerQueue?.filter(v=>!v.inFlight).map(v=>v.id);
 if(!s?.canContinueDirections||!pending||!steerIds?.length)return;
 perform(async()=>{try{await request('answer',{seatId:s.id,slot:s.slot,generation:s.generation,questionId:pending.id,steerIds});}
  catch(e){await refresh().catch(()=>{});throw e;}});
};
by('queue-direction').onclick=()=>submitDraft(true);
by('send').onsubmit=e=>{e.preventDefault();submitDraft(false);};
function submitApiDraft(s,d){
 const {text,rid}=d,k=draftKey(s);
 if(new TextEncoder().encode(text).length>16000){
  by('notice').textContent=words('Dots accepts 1–16000 bytes of user text');return;
 }
 sendFeedback.set(k,'sending');paintProgress(s);
 perform(async()=>{
  try{
   await request('prompt',{model:s.apiModel,input:text,requestId:rid});
  }catch(e){
   sendFeedback.delete(k);paintProgress(sel());throw e;
  }
  sendFeedback.delete(k);paintProgress(sel());
  const current=sel();
  if(current&&draftKey(current)===k)jumpSeat=current.id;
  if(d.rid===rid){
   drafts.delete(k);
   if(current&&draftKey(current)===k)drawComposer(current);
  }
 });
}
function submitDraft(queue){
 const s=sel(),mode=modeOf(s);
 if(queue&&(!s?.canContinueDirections||!mode?.startsWith('answer:')))return;
 if(!s||!mode||by('send-button').disabled||busy)return;
 const d=draftOf(s),{text,rid}=d,picked=[...d.files];
 if(d.mode!==mode)return;
 if(mode.startsWith('api:')){submitApiDraft(s,d);return;}
 sendFeedback.set(s.id,'sending');paintProgress(s);
 perform(async()=>{
  try{
  const attachments=await Promise.all(picked.map(encodeFile));
  if(sel()?.id!==s.id||modeOf(sel())!==mode||d.rid!==rid)throw Error(words('Draft changed. Review it before sending.'));
  const questionId=mode.startsWith('answer:')?mode.slice(7):null;
  const post=async generation=>{
   const common={composer:1,seatId:s.id,slot:s.slot,generation,attachments};
   if(mode==='steer'||queue)return request('steer',{...common,requestId:rid,text,...(queue?{forQuestionId:questionId}:{})});
   const result=await request('answer',{...common,questionId,answer:text});
   const current=sel();
   if(result.answered&&current?.id===s.id&&current.generation===generation&&current.pending?.id===questionId){
    current.pending=null;current.canSteer=result.canSteer===true;
   }
  };
  try{await post(s.generation);}
  catch(err){
   await refresh().catch(()=>{});
   const current=sel();
   // A confirmed conflict can be retried only for the same conversation and
   // composer mode. Clear changes the conversation ID; network errors never retry.
   if(err.status!==409||current?.id!==s.id||current.slot!==s.slot||
    current.generation<=s.generation||modeOf(current)!==mode||d.rid!==rid)throw err;
   await post(current.generation);
  }
  sendFeedback.set(s.id,'saved');paintProgress(sel());
  if(sel()?.id===s.id)jumpSeat=s.id;
  if(d.rid===rid){drafts.delete(s.id);if(sel()?.id===s.id)drawComposer(sel());}
  }catch(err){sendFeedback.set(s.id,'uncertain');paintProgress(sel());throw err;}
 });
}
{
 const box=by('prompt'),form=by('send');
 let composing=false,keepBreak=false;
 const isEnter=e=>e.key==='Enter'||e.key==='Return'||e.code==='NumpadEnter'||e.keyCode===13;
 const submit=()=>{if(!busy&&!form.hidden&&!by('send-button').disabled)form.requestSubmit();};
 box.addEventListener('compositionstart',()=>{composing=true;});
 box.addEventListener('compositionend',()=>{composing=false;});
 box.addEventListener('blur',()=>{composing=false;keepBreak=false;});
 box.addEventListener('keydown',e=>{
  if(skillOptions.length&&!composing&&!e.isComposing&&e.keyCode!==229&&!e.shiftKey&&!e.altKey&&!e.ctrlKey&&!e.metaKey){
   const menu=by('skill-menu');
   if(e.key==='Escape'){
    e.preventDefault();skillClosedKey=skillMenuKey;drawSkillMenu(sel(),modeOf(sel()));return;
   }
   if(e.key==='ArrowDown'||e.key==='ArrowUp'){
    e.preventDefault();
    skillChoice=(skillChoice+(e.key==='ArrowDown'?1:-1)+skillOptions.length)%skillOptions.length;
    drawSkillMenu(sel(),modeOf(sel()));menu.children[skillChoice]?.scrollIntoView({block:'nearest'});return;
   }
   if(isEnter(e)||e.key==='Tab'){
    e.preventDefault();if(!e.repeat)pickSkill(skillOptions[skillChoice]);return;
   }
  }
  if(!isEnter(e))return;
  keepBreak=e.shiftKey||e.altKey||e.ctrlKey||e.metaKey||composing||e.isComposing||e.keyCode===229;
  if(keepBreak)return;
  e.preventDefault();
  if(!e.repeat)submit();
 });
 box.addEventListener('keyup',e=>{if(isEnter(e))keepBreak=false;});
 box.addEventListener('beforeinput',e=>{
  // Some virtual/assistive keyboards insert the line break without a keydown.
  const newline=e.inputType==='insertLineBreak'||e.inputType==='insertParagraph'||
   (e.inputType==='insertText'&&['\n','\r','\r\n'].includes(e.data));
  if(!newline||!e.cancelable||keepBreak||composing||e.isComposing)return;
  e.preventDefault();if(skillOptions.length)pickSkill(skillOptions[skillChoice]);else submit();
 });
}
by('cancel-close').onclick=()=>{closeTarget=null;by('confirm-close').hidden=true;};
by('confirm').onclick=()=>{
 const target=closeTarget,row=snapshot?.seats.find(s=>s.id===target?.seatId&&s.slot===target.slot&&s.generation===target.generation);
 if(!row||['closing','replacing'].includes(row.state)){
  closeTarget=null;by('confirm-close').hidden=true;by('notice').textContent=words('This agent changed; choose its current row.');return;
 }
 perform(async()=>{await request('close',{...target,confirmed:true});if(closeTarget===target){closeTarget=null;by('confirm-close').hidden=true;}});
};
by('cancel-delete').onclick=()=>{deleteTarget=null;by('confirm-delete').hidden=true;};
by('delete-archived').onclick=()=>{
 const target=deleteTarget;
 if(!target||!snapshot?.archive.some(x=>x.id===target.seatId&&x.slot===target.slot&&x.generation===target.generation))return;
 perform(async()=>{
  await request('delete-archive',{...target,confirmed:true});
  drafts.delete(target.seatId);sendFeedback.delete(target.seatId);
  if(deleteTarget===target){deleteTarget=null;by('confirm-delete').hidden=true;}
 });
};
setInterval(refreshMessageTimes,30000);
by('lock').onclick=()=>{if(!busy)clear();};
if(session)refresh().catch(()=>{});
setInterval(()=>{if(session&&!busy)refresh().catch(()=>{});},1000);

function chooseLanguage(lang){
 if(lang===neoAgentsLang&&document.documentElement.lang===(lang==='zh'?'zh-CN':'en'))return;
 paintLocale(lang);last='';clearBubbles();render();
 if(closeTarget)by('confirm-copy').textContent=words('Clear this agent? The chat will be archived, not deleted, and the seat will be freed once the agent stops safely.');
 if(deleteTarget){
  const row=snapshot?.archive.find(x=>x.id===deleteTarget.seatId);
  if(row)by('confirm-delete-copy').textContent=words('Permanently delete “{title}”? This removes the transcript and its stored attachments from Neos.',{title:row.title||row.label});
 }
}
function persistPageState(){
 const url=new URLSearchParams({lang:neoAgentsLang});
 // Use only a public slot number, never an ID, credential or transcript in the URL.
 if(followSlot)url.set('seat',String(followSlot));
 if(location.hash.slice(1)!==url.toString())location.replace('#'+url.toString());
}
document.querySelectorAll('[data-language-toggle]').forEach(b=>b.onclick=()=>{
 chooseLanguage(neoAgentsLang==='zh'?'en':'zh');
 persistPageState();
});
addEventListener('hashchange',()=>{
 const {lang,slot}=pageFragment();
 if(lang)chooseLanguage(lang);
 if(slot&&slot!==followSlot){followSlot=slot;active=null;last='';render();}
});
paintLocale(neoAgentsLang);
