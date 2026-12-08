// Display-only Neo.app handoff. No native credentials, endpoint or local
// machine controls reach the public website. Without a scoped Neo.app session,
// the page intentionally has no hardcoded or guessed platform list.
const list=document.getElementById('platforms');
const feedback=document.getElementById('setup-feedback');
const description=document.getElementById('setup-description');
const note=document.getElementById('setup-note');
const cleanId=id=>typeof id==='string'&&/^[a-z][a-z0-9_-]{0,62}$/.test(id);
function renderFeedback(phase,title,detail){
  feedback.replaceChildren();
  feedback.hidden=false;
  feedback.dataset.phase=phase;
  const strong=document.createElement('strong');
  strong.textContent=title;
  const body=document.createElement('p');
  body.textContent=detail;
  feedback.append(strong,body);
}
function displayCatalog(data){
  if(!data||data.protocol!=='neo.setup.catalog.v1'||!Array.isArray(data.platforms)||
      data.platforms.length>30)return false;
  const ids=new Set();
  const platforms=[];
  for(const item of data.platforms){
    if(!item||!cleanId(item.id)||typeof item.title!=='string'||
      !item.title.trim()||item.title.length>64||typeof item.connected!=='boolean'||
      ids.has(item.id))return false;
    ids.add(item.id);platforms.push(item);
  }
  list.replaceChildren();
  for(const item of platforms){
    const link=document.createElement('a');
    link.dataset.platform=item.id;
    link.dataset.connected=String(item.connected);
    link.href='/setup/?platform='+encodeURIComponent(item.id);
    const symbol=document.createElement('span');
    symbol.className='platform-symbol';
    symbol.textContent=item.title.slice(0,2).toUpperCase();
    const title=document.createElement('strong');
    title.textContent=item.title;
    const state=document.createElement('span');
    state.className='setup-platform-state';
    state.textContent=item.connected?'Connected':'Not verified';
    const icon=document.createElement('span');
    icon.className='setup-platform-icon';
    icon.setAttribute('aria-label',item.connected?'Verified':'Not verified');
    icon.textContent=item.connected?'✓':'○';
    link.append(symbol,title,state,icon);
    list.append(link);
  }
  if(!platforms.length){
    const p=document.createElement('p');
    p.className='setup-loading';
    p.textContent='No supported Neo connection actions are installed. Update WebHelm Actions in Neo.app.';
    list.append(p);
  }
  description.textContent='Connect or verify an AI platform. Neo.app checks your existing connection first.';
  note.textContent='Existing connections are preserved. Neo.app checks your connection before updating the status; sign-in and OAuth approval stay with you.';
  if(data.phase==='connecting'){
    renderFeedback('loading','Connecting…','Neo.app is running the provider setup and verifying MCP access.');
  }else if(data.phase==='ready'&&cleanId(data.selected)){
    renderFeedback('ready','Connection verified','Neo is connected to '+(platforms.find(p=>p.id===data.selected)?.title||data.selected)+'.');
  }else if(data.phase==='attention'){
    renderFeedback('attention','Setup needs attention',
      typeof data.message==='string'&&data.message.length<=350
        ?data.message:'Your connection was not fully verified. Review Neo.app and try again.');
  }
  return true;
}
window.addEventListener('neo:setup-catalog',event=>{
  displayCatalog(event.detail);
});
// The local Neo.app coordinator waits for this marker before sending data.
document.documentElement.dataset.neoSetupReady='1';
window.setTimeout(()=>{
  if(!list.querySelector('a[data-platform]')&&
     document.getElementById('platform-loading')){
    const loading=document.getElementById('platform-loading');
    loading.textContent='Open or update Neo.app → Connect Neo to… to load available platforms and verified connections.';
  }
},4500);
