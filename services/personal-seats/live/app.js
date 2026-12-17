'use strict';
const by=id=>document.getElementById(id);
const label={starting:'Starting',working:'Working',resuming:'Reconnecting worker',waiting:'Waiting for your answer',disconnected:'Worker disconnected',closing:'Closing · waiting for Dot',replacing:'Replacing worker','timed-out':'Timed out',stopped:'Stopped',archived:'Archived · read-only'};
let steerDraft=null;
let session=sessionStorage.getItem('neo-live-session')||'',snapshot=null,active=null,followSlot=null,busy=false,last='',latest=0;
const sel=()=>snapshot&&[...snapshot.seats,...snapshot.archive].find(s=>s.id===active);
function clear(){
 ++latest;session='';sessionStorage.removeItem('neo-live-session');active=null;followSlot=null;snapshot=null;last='';
 by('workspace').hidden=true;by('login').hidden=false;by('lock').hidden=true;by('refresh').hidden=true;
 for(const id of ['seats','archived-seats','transcript','steer-list'])by(id).replaceChildren();
 by('prompt').value='';by('steer-prompt').value='';steerDraft=null;
}
async function request(route,body){
 const headers=session?{Authorization:'Seat '+session}:{};
 if(body!==undefined)headers['Content-Type']='application/json';
 const f=await fetch('/owner/'+route,{method:body===undefined?'GET':'POST',headers,
  body:body===undefined?undefined:JSON.stringify(body),signal:AbortSignal.timeout(5000)});
 const value=await f.json();
 if(f.status===401&&route!=='login')clear();
 if(!f.ok)throw Error(value.error);
 return value;
}
const make=(name,text)=>{const e=document.createElement(name);if(text!==undefined)e.textContent=text;return e;};
function render(){
 if(!snapshot)return;
 if(followSlot){const next=snapshot.seats.find(s=>s.slot===followSlot);if(next)active=next.id;}
 if(!sel()){active=snapshot.seats[0]?.id??null;followSlot=snapshot.seats[0]?.slot??null;}
 const s=sel(),hash=JSON.stringify([active,snapshot]);
 by('workspace').hidden=false;by('login').hidden=true;by('lock').hidden=false;by('refresh').hidden=false;
 if(hash===last)return;last=hash;
 by('count').textContent=snapshot.seats.length+' / '+snapshot.capacity;
 by('archive').hidden=!snapshot.archive.length;
 const seatButtons=rows=>rows.map(row=>{
  const li=make('li'),b=make('button',row.label);b.className='seat';b.dataset.seat=row.id;
  b.setAttribute('aria-current',String(row.id===active));b.append(make('small',label[row.state]));
  b.onclick=()=>{active=row.id;followSlot=row.state==='archived'?null:row.slot;by('confirm-close').hidden=true;by('prompt').value='';by('steer-prompt').value='';steerDraft=null;render();};li.append(b);return li;
 });
 by('seats').replaceChildren(...seatButtons(snapshot.seats));
 by('archived-seats').replaceChildren(...seatButtons(snapshot.archive));
 by('empty').hidden=!!s;by('chat').hidden=!s;
 if(!s){by('transcript').replaceChildren();return;}
 by('chat-title').textContent=s.label;by('chat-status').textContent=label[s.state];
 by('transcript').replaceChildren(...s.messages.map(m=>{
  const item=make('li'),who=make('span',m.role==='user'?'You':s.label);
  who.className='message-role';item.className=m.role==='user'?'owner':'agent';
  item.dataset.role=m.role;item.dataset.kind=m.kind;if(m.kind==='steer')who.textContent='You · Direction';item.append(who,document.createTextNode(m.text));return item;
 }));
 by('send').hidden=!s.pending;
 by('pending-steers').hidden=!s.steerQueue?.length||['archived','closing','replacing'].includes(s.state);
 by('steer-list').replaceChildren(...(s.steerQueue??[]).map(row=>{
  const li=make('li'),remove=make('button',row.inFlight?'Delivered':'Delete');
  remove.type='button';remove.className='secondary';remove.disabled=row.inFlight;
  remove.setAttribute('aria-label',row.inFlight?'Already delivered':'Delete pending direction');
  remove.onclick=()=>perform(()=>request('delete-steer',{seatId:s.id,slot:s.slot,generation:s.generation,steerId:row.id}));
  li.append(make('span',row.text),remove);return li;
 }));
 by('steer-form').hidden=['archived','closing','replacing'].includes(s.state);
 by('prompt').placeholder=s.state==='waiting'?'Answer this question':'Save your answer (worker is not connected)';by('close').hidden=['archived','closing','replacing'].includes(s.state);
}
async function refresh(){
 const n=++latest,view=await request('state');
 if(n===latest){snapshot=view;render();}
}
function perform(fn){
 if(busy)return;
 busy=true;by('notice').textContent='';
 document.body.setAttribute('aria-busy','true');
 fn().then(refresh).catch(e=>{by('notice').textContent=e.message;}).finally(()=>{busy=false;document.body.setAttribute('aria-busy','false');});
}
by('login-form').onsubmit=e=>{e.preventDefault();perform(async()=>{const v=await request('login',{key:by('key').value});session=v.session;sessionStorage.setItem('neo-live-session',session);by('key').value='';});};
by('send').onsubmit=e=>{e.preventDefault();const s=sel();if(s?.pending)perform(async()=>{await request('answer',{seatId:s.id,questionId:s.pending.id,answer:by('prompt').value});by('prompt').value='';});};
by('steer-form').onsubmit=e=>{
 e.preventDefault();const s=sel(),text=by('steer-prompt').value.trim();
 if(!s||!text||by('steer-form').hidden)return;
 if(!steerDraft||steerDraft.seatId!==s.id||steerDraft.text!==text)
  steerDraft={seatId:s.id,slot:s.slot,generation:s.generation,requestId:crypto.randomUUID(),text};
 const draft=steerDraft;
 perform(async()=>{await request('steer',draft);if(steerDraft===draft){by('steer-prompt').value='';steerDraft=null;}});
};
for(const [id,formId] of [['prompt','send'],['steer-prompt','steer-form']]){
 const box=by(id),form=by(formId);
 let composing=false,keepBreak=false;
 const isEnter=e=>e.key==='Enter'||e.key==='Return'||e.code==='NumpadEnter'||e.keyCode===13;
 const submit=()=>{if(!busy&&!form.hidden&&box.value.trim())form.requestSubmit();};
 box.addEventListener('compositionstart',()=>{composing=true;});
 box.addEventListener('compositionend',()=>{composing=false;});
 box.addEventListener('blur',()=>{composing=false;keepBreak=false;});
 box.addEventListener('keydown',e=>{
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
  e.preventDefault();submit();
 });
}
by('close').onclick=()=>{by('confirm-close').hidden=false;};
by('cancel-close').onclick=()=>{by('confirm-close').hidden=true;};
by('confirm').onclick=()=>{const s=sel();if(s)perform(async()=>{await request('close',{seatId:s.id,slot:s.slot,generation:s.generation,confirmed:true});by('confirm-close').hidden=true;});};
by('refresh').onclick=()=>perform(async()=>{});
by('lock').onclick=()=>{if(!busy)clear();};
if(session)refresh().catch(()=>{});
setInterval(()=>{if(session&&!busy)refresh().catch(()=>{});},1000);
