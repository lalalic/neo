import MarkdownIt from 'markdown-it';

const md=new MarkdownIt({html:false,linkify:false,typographer:false,maxNesting:14});
const doc=document;
const tag=(t,s)=>{const e=doc.createElement(t);if(s!==undefined)e.textContent=s;return e;};
const safeTags=new Set('p h1 h2 h3 h4 h5 h6 blockquote ul ol li table thead tbody tr th td em strong s'.split(' '));
const control=/^\[( |x|X)\]\s+/;
const mediaTypes={mp3:'audio',wav:'audio',m4a:'audio',aac:'audio',ogg:'audio',opus:'audio',flac:'audio',mp4:'video',webm:'video',mov:'video',m4v:'video',png:'img',jpg:'img',jpeg:'img',gif:'img',webp:'img',avif:'img'};
function media(token,limited){
 const src=token.attrGet('src');let u;
 try{u=new URL(src,doc.baseURI);}catch{return null;}
 if(!['https:','http:'].includes(u.protocol)||u.username||u.password)return null;
 const kind=mediaTypes[u.pathname.split('.').at(-1)?.toLowerCase()];
 if(!kind||limited.media++>=8)return null;
 const e=tag(kind);
 e.className='dots-media';e.src=u.href;e.referrerPolicy='no-referrer';
 if(kind==='img'){e.alt=token.content||'';e.loading='lazy';e.decoding='async';}
 else{e.controls=true;e.preload='metadata';if(kind==='video')e.playsInline=true;
  e.setAttribute('aria-label',token.content||(kind==='audio'?'Audio':'Video'));}
 return e;
}
const svgTags=new Set('svg g defs style title desc path rect circle ellipse line polyline polygon text tspan marker clipPath mask pattern linearGradient radialGradient stop filter feDropShadow symbol use'.split(' '));
const diagTypes=/^(?:flowchart|graph|sequenceDiagram|classDiagram|stateDiagram(?:-v2)?|erDiagram|gantt|pie|xychart(?:-beta)?)(?:\s|$)/i;
const blocked=/(?:^|\n)\s*(?:click|links?|callback|classDef|style|linkStyle|accTitle|accDescr)\b|%%\{|^\s*---|https?:\/\/|data:|javascript:|@import|url\s*\(|<\/?[a-z!]/i;
let running=false,cancelRender=null;
const jobs=[],cache=new Map(),watch=new IntersectionObserver(entries=>{
 for(const entry of entries)if(entry.isIntersecting){watch.unobserve(entry.target);enqueue(entry.target);}
},{rootMargin:'100px'});
const sources=new WeakMap();
globalThis.stopDotsMessage=node=>{for(const host of node.querySelectorAll('.dots-diagram'))watch.unobserve(host);};
globalThis.clearDotsRich=()=>{jobs.length=0;cache.clear();cancelRender?.();};
function isNearBottom(node){return node&&node.scrollHeight-node.clientHeight-node.scrollTop<=48;}
function preservedReplace(host,children){
 const list=host.closest('#transcript'), bottom=isNearBottom(list);
 host.replaceChildren(...children);
 if(bottom)list.scrollTop=list.scrollHeight;
}
function fallback(host,source,message){
 const pre=tag('pre'),code=tag('code',source);pre.append(code);
 preservedReplace(host,[tag('p',message),pre]);
}
function safeSvg(svg){
 if(typeof svg!=='string'||svg.length>90000||/<!DOCTYPE|<!ENTITY/i.test(svg))return null;
 const xml=new DOMParser().parseFromString(svg,'image/svg+xml'),root=xml.documentElement;
 if(root.localName!=='svg'||root.namespaceURI!=='http://www.w3.org/2000/svg')return null;
 const box=root.getAttribute('viewBox')?.trim().split(/\s+/).map(Number);
 if(!box||box.length!==4||box.some((n,i)=>!Number.isFinite(n)||Math.abs(n)>8192||(i>1&&n<=0)))return null;
 let count=0;
 for(const e of [root,...root.querySelectorAll('*')]){
  if(++count>2000||e.namespaceURI!==root.namespaceURI||!svgTags.has(e.localName))return null;
  for(const a of e.attributes){
   if(/^on/i.test(a.localName)||a.localName==='src'||a.localName==='base')return null;
   if(a.localName==='href'&&!/^#[a-z0-9_-]+$/i.test(a.value))return null;
   if(!safeCss(a.value))return null;
  }
  if(e.localName==='style'&&!safeCss(e.textContent))return null;
 }
 return {svg,width:Math.ceil(box[2]),height:Math.ceil(box[3])};
}
function safeCss(text){
 if(/@import|\/\*|\\|image-set\s*\(|(?:https?|data|javascript)\s*:/i.test(text)&&
  !/^http:\/\/www\.w3\.org\/(?:2000\/svg|1999\/xlink)$/.test(text))return false;
 return !/url\s*\(/i.test(text.replace(/url\(\s*['"]?#[a-z0-9_-]+['"]?\s*\)/gi,''));
}
function show(host,source,image){
 if(!host.isConnected)return;
 if(!image){fallback(host,source,'Diagram unavailable. Mermaid source:');return;}
 const img=tag('img');img.alt='Mermaid diagram; source follows';img.width=image.width;img.height=image.height;img.decoding='async';
 const url=URL.createObjectURL(new Blob([image.svg],{type:'image/svg+xml'}));
 const release=()=>URL.revokeObjectURL(url);
 img.onload=release;img.onerror=()=>{release();fallback(host,source,'Diagram unavailable. Mermaid source:');};
 const details=tag('details'),summary=tag('summary','Mermaid source'),pre=tag('pre');
 pre.append(tag('code',source));details.append(summary,pre);
 preservedReplace(host,[img,details]);img.src=url;
 setTimeout(release,10000);
}
function enqueue(host){
 const source=sources.get(host);if(!source||!host.isConnected)return;
 if(cache.has(source)){show(host,source,cache.get(source));return;}
 if(jobs.length>=12){fallback(host,source,'Diagram queue full. Mermaid source:');return;}
 jobs.push({host,source});run();
}
function run(){
 if(running)return;
 let job;
 do{job=jobs.shift();if(!job)return;}while(!job.host.isConnected);
 const {host,source}=job;
 if(cache.has(source)){show(host,source,cache.get(source));run();return;}
 running=true;
 let worker,timer,url,done=false;
 const finish=(result,cancelled=false)=>{
  if(done)return;done=true;
  clearTimeout(timer);worker?.terminate();if(url)URL.revokeObjectURL(url);
  if(!cancelled&&host.isConnected){
   const image=safeSvg(result);
   if(cache.size>=24)cache.delete(cache.keys().next().value);cache.set(source,image);
   show(host,source,image);
  }
  cancelRender=null;running=false;run();
 };
 cancelRender=()=>finish(null,true);
 try{
  url=URL.createObjectURL(new Blob([__DOTS_WORKER__],{type:'text/javascript'}));
  worker=new Worker(url);worker.onmessage=e=>finish(e.data);worker.onerror=e=>{e.preventDefault();finish(null);};
  timer=setTimeout(()=>finish(null),1800);worker.postMessage(source);
 }catch{finish(null);}
}
function diagram(source){
 const host=tag('figure');host.className='dots-diagram';host.setAttribute('aria-label','Mermaid diagram');
 if(source.length>3072||source.split('\n').length>76||!diagTypes.test(source.trimStart())||blocked.test(source)){
  fallback(host,source,'Unsupported or unsafe diagram. Mermaid source:');return host;
 }
 sources.set(host,source);fallback(host,source,'Mermaid source (diagram loads when visible):');watch.observe(host);
 return host;
}
function append(tokens,root,limited){
 const stack=[root];
 for(const token of tokens){
  if(--limited.count<0)throw Error('too many tokens');
  const parent=stack.at(-1);
  if(token.type==='inline'){append(token.children??[],parent,limited);continue;}
  if(token.type==='text'){
   const task=limited.task?control.exec(token.content):null;limited.task=false;
   if(task){
    const checkbox=tag('input');checkbox.type='checkbox';checkbox.disabled=true;checkbox.checked=task[1]!==' ';
    checkbox.setAttribute('aria-label',checkbox.checked?'Completed task':'Incomplete task');
    parent.append(checkbox,doc.createTextNode(token.content.slice(task[0].length)));
   }else parent.append(doc.createTextNode(token.content));
   continue;
  }
  if(token.type==='softbreak'||token.type==='hardbreak'){parent.append(tag('br'));continue;}
  if(token.type==='hr'){parent.append(tag('hr'));continue;}
  if(token.type==='code_inline'){parent.append(tag('code',token.content));continue;}
  if(token.type==='image'){
   const e=media(token,limited);
   parent.append(e??doc.createTextNode(token.content?'[Media: '+token.content+']':'[Media omitted]'));
   continue;
  }
  if(token.type==='code_block'||token.type==='fence'){
   if(token.type==='fence'&&token.info.trim().toLowerCase()==='mermaid'&&limited.diagrams++<4){parent.append(diagram(token.content));continue;}
   const pre=tag('pre');pre.append(tag('code',token.content));parent.append(pre);continue;
  }
  if(token.nesting===1){
   if(token.type==='link_open'){
    const href=token.attrGet('href');let u;
    try{u=new URL(href);}catch{}
    const e=tag(u&&['https:','http:','mailto:'].includes(u.protocol)&&!u.username&&!u.password?'a':'span');
    if(e.tagName==='A'){e.href=u.href;e.target='_blank';e.rel='noopener noreferrer';e.referrerPolicy='no-referrer';}
    parent.append(e);stack.push(e);
   }else if(safeTags.has(token.tag)){
    const e=tag(token.tag);
    if(token.tag==='ol'&&/^\d{1,9}$/.test(token.attrGet('start')??''))e.start=Number(token.attrGet('start'));
    parent.append(e);stack.push(e);
    if(token.tag==='li')limited.task=true;
   }
  }else if(token.nesting===-1&&(token.type==='link_close'||safeTags.has(token.tag))&&stack.length>1)stack.pop();
 }
}
globalThis.renderDotsMessage=text=>{
 const body=tag('div');body.className='dots-message';
 try{
  if(text.length>24000)throw Error('message too long');
  append(md.parse(text,{}),body,{count:3500,diagrams:0,media:0,task:false});
 }catch{body.textContent=text;}
 return body;
};
