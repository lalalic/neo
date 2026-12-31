// Silent, bounded browser -> owner Neo node face-swap loop.
import {createHairTransfer} from "./fusion-hair.mjs";
const $=id=>document.getElementById(id);
const headers={'x-neo-app':'1','content-type':'application/json'};
async function api(name,body){
  const res=await fetch('./api/facefusion/'+name,body===undefined?{headers}:{method:'POST',headers,body:JSON.stringify(body)});
  const data=await res.json();
  if(!res.ok)throw Error(data.error||'FaceFusion 服务不可用');
  return data;
}
const jpeg=c=>c.toDataURL('image/jpeg',.78).split(',')[1];
function sized(canvas,w,h,max=640){
  const scale=Math.min(1,max/Math.max(w,h));
  const W=Math.round(w*scale),H=Math.round(h*scale);if(canvas.width!==W||canvas.height!==H){canvas.width=W;canvas.height=H;}
}
export function createFaceFusion({frame,backdrop,canvasContext,set,fps}){
  const video=$('fusion-input'),file=$('fusion-file'),consent=$('fusion-consent'),message=$('fusion-message'),portrait=$('fusion-preview'),node=$('fusion-node'),hair=$('fusion-hair'),engine=$('fusion-engine');
  const scratch=document.createElement('canvas'),sc=scratch.getContext('2d');
  let source=null,sourceCanvas=null,state=null,session=null,generation=0,sourceGeneration=0,statusGeneration=0,enabled=false;
  function say(text,error=false){message.textContent=text;message.dataset.error=String(error);}
  const native=()=>engine.value==='portrait';
  const ready=()=>state?.available&&(!native()||state.portraitAvailable);
  const name=()=>native()?'CoreML 肖像驱动':'FaceFusion';
  function controls(disabled){file.disabled=consent.disabled=node.disabled=engine.disabled=disabled;hair.disabled=disabled||native();}
  async function status(selectAvailable=false){
    const seq=++statusGeneration,selectedEngine=engine.value;
    try{
      const result=await api('status');if(seq!==statusGeneration||selectedEngine!==engine.value)return;
      const nodes=result.nodes??{};
      for(const option of node.options)option.disabled=native()&&(!nodes[option.value]?.available||!nodes[option.value]?.portraitAvailable);
      let switched=false;
      if(native()&&selectAvailable&&node.selectedOptions[0]?.disabled){
        const available=[...node.options].find(o=>!o.disabled);
        if(available){node.value=available.value;consent.checked=false;switched=true;}
      }
      state=nodes[node.value];
      if(native()){
        if(ready())say((switched?'原节点尚未部署 CoreML，已选择 '+(node.value==='master'?'Neo Master':'Worknode')+'。':'CoreML 模型已就绪。')+' 请确认授权后点击开启摄像头。');
        else say('所选节点尚未部署 CoreML，请选择可用节点。',true);
        return;
      }
      say(state?.available?'FaceFusion '+state.version+' · 本地推理':state?.reason==='offline'?'Worknode 离线，请选择 Neo Master':state?.reason==='disk'?'推理节点磁盘空间不足（至少需要 8 GiB）':state?.reason==='verification'?'模型已下载，等待推理验证':'FaceFusion 模型尚未就绪');
    }catch{if(seq===statusGeneration){state=null;say('推理服务暂不可用，请重试。',true);}}
  }
  engine.addEventListener('change',()=>{consent.checked=false;hair.disabled=native();$('fusion-hair-label').hidden=native();$('fusion-hair-description').hidden=native();$('fusion-description').textContent=native()?'使用源照片的头部、发型和背景，跟随摄像头表情和头部姿态。输出为肖像画面，暂不合成到摄像头身体和背景。':'更换面部身份，保留原摄像头的身体和背景；可选叠加源照片发型。';state=null;say('正在检查推理节点…');set('idle','请选择模型和授权照片');void status(true);});
  node.addEventListener('change',()=>{consent.checked=false;state=null;say('正在检查推理节点…');void status();});
  file.addEventListener('change',async()=>{
    const chosen=file.files?.[0],token=++sourceGeneration;source=null;sourceCanvas=null;consent.checked=false;portrait.hidden=true;
    if(!chosen)return;
    if(chosen.size>10*1024*1024||!['image/jpeg','image/png','image/webp'].includes(chosen.type)){say('请选择 10 MB 以内的 JPEG、PNG 或 WebP 照片。',true);return;}
    try{
      const bitmap=await createImageBitmap(chosen);
      const c=document.createElement('canvas');sized(c,bitmap.width,bitmap.height);c.getContext('2d').drawImage(bitmap,0,0,c.width,c.height);bitmap.close();
      if(token!==sourceGeneration)return;sourceCanvas=c;source=jpeg(c);portrait.src='data:image/jpeg;base64,'+source;portrait.hidden=false;say('源照片已选定 · 尚未发送');
    }catch{say('无法读取这张照片',true);}
  });
  function stop(){
    ++generation;const s=session;session=null;
    try{s?.hair?.close();}catch{}
    s?.stream?.getTracks().forEach(t=>t.stop());video.pause();video.srcObject=null;
    if(s?.id)void api('stop',{id:s.id,node:s.node}).catch(()=>{});
    frame.dataset.show='false';frame.style.removeProperty('aspect-ratio');fps.textContent='';
  }
  function mode(value){enabled=value;file.disabled=false;if(value)void status(true);else {++statusGeneration;stop();}}
  async function start(){
    if(session||!enabled)return;
    if(!ready()){say('正在检查推理节点…');await status(true);if(session||!enabled)return;if(!ready()){set('error','推理节点未就绪，请检查右侧设置');return;}}
    if(session||!enabled)return;
    if(!source||!consent.checked){say('选择授权照片，并确认实时处理后再开启。',true);set('error','请先选择照片并勾选授权');return;}
    const gen=++generation,s={stream:null,id:crypto.randomUUID(),node:node.value,engine:engine.value};session=s;controls(true);
    set('loading','正在初始化 '+name());
    try{
      if(s.engine==='facefusion'&&hair.checked){
        set('loading','正在本地提取源照片发型');
        const transfer=await createHairTransfer(sourceCanvas);
        if(gen!==generation){transfer.close();return;}
        s.hair=transfer;
      }
      set('loading','正在初始化 '+name());
      const opened=await api('start',{id:s.id,jpeg:source,consent:true,node:s.node,engine:s.engine});
      if(gen!==generation){void api('stop',{id:opened.id,node:s.node}).catch(()=>{});return;}
      s.id=opened.id;
      if((opened.engine??'facefusion')!==s.engine)throw Error('节点推理引擎与所选模式不一致');
      say((s.node==='work'?'Worknode':'Neo Master')+' · 模型已就绪 · '+opened.providers.join(' / '));
      const stream=await navigator.mediaDevices.getUserMedia({audio:false,video:{facingMode:{ideal:'user'},width:{ideal:640,max:640},height:{ideal:480,max:640},frameRate:{ideal:15,max:30}}});
      if(gen!==generation){stream.getTracks().forEach(t=>t.stop());return;}
      s.stream=stream;video.srcObject=stream;
      stream.getVideoTracks()[0].addEventListener('ended',()=>{if(session===s){stop();set('error','摄像头已断开');}},{once:true});
      await video.play();let last=performance.now();
      while(gen===generation&&enabled){
        if(!video.videoWidth||video.readyState<2){await new Promise(r=>setTimeout(r,50));continue;}
        sized(scratch,video.videoWidth,video.videoHeight);sc.drawImage(video,0,0,scratch.width,scratch.height);
        const began=performance.now();
        const pending=api('frame',{id:s.id,jpeg:jpeg(scratch),node:s.node});
        // Overlap browser-local landmark detection with the network/model work.
        let hairPose=null;
        try{hairPose=s.hair?.locate(scratch);}catch{}
        const out=await pending;
        if(gen!==generation)break;
        if(!out.found){frame.dataset.show='false';set('looking','请确保画面中只有一张清晰人脸');}
        else{
          const image=new Image();image.src='data:image/jpeg;base64,'+out.jpeg;await image.decode();if(gen!==generation)break;
          if(backdrop.width!==image.naturalWidth||backdrop.height!==image.naturalHeight){backdrop.width=image.naturalWidth;backdrop.height=image.naturalHeight;}
          frame.style.aspectRatio=backdrop.width+'/'+backdrop.height;
          canvasContext.drawImage(image,0,0);
          const hairDrawn=s.hair?.draw(canvasContext,hairPose);
          frame.dataset.show='true';frame.dataset.avatar='facefusion';frame.dataset.projection='facefusion';
          set('live',s.engine==='portrait'?'CoreML · 肖像驱动':hairDrawn?'FaceFusion · 换脸 + 发型':s.hair?'FaceFusion · 请保持正脸以叠加发型':'FaceFusion · 实时换脸');
          const now=performance.now();fps.textContent=(1000/Math.max(1,now-last)).toFixed(1)+' fps · '+Math.round(now-began)+' ms';last=now;
        }
        // No extra fixed inter-frame delay; there is still only one outstanding request.
      }
    }catch(error){if(gen===generation){stop();set('error',name()+' 已停止');say(error.message||'本地推理失败',true);}}
    finally{if(!session||session===s){controls(false);}}
  }
  return {start,stop(){stop();controls(false);},mode,status};
}
