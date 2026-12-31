import {loadLocalAvatar,faceRenderer} from './avatar.mjs';

const $=id=>document.getElementById(id);
const POSES={neutral:'正脸',left:'左侧',right:'右侧',blink:'闭眼',jawOpen:'张嘴',smile:'微笑'};
const headers={'x-neo-app':'1'};
async function api(name,body){
  const response=await fetch('./api/'+name,body===undefined?{headers}:{method:'POST',headers:{...headers,'content-type':'application/json'},body:JSON.stringify(body)});
  const result=await response.json();
  if(!response.ok)throw Error(result.error||'本地服务不可用');
  return result;
}
const download=(blob,name)=>{
  const url=URL.createObjectURL(blob),a=document.createElement('a');
  a.href=url;a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(url),3000);
};
export function createScanner({video,request,halt,getMode,getAvatar,select,adopt,save}){
  const panel=$('scanner'),raw=$('scan-camera'),modelCanvas=$('scan-model-preview'),message=$('scan-status'),agent=$('scan-agent');
  const samples=[];
  let recorder=null,recordTimer=null,sampleTimer=null,clip=null,recordedChunks=[],server=null,submitting=false,visibleModel=null,previewId=null,previewRenderer=null,previewDescriptor=null,previewCanvas=null;
  const active=()=>video.readyState>=2&&video.videoWidth>0&&video.srcObject?.getVideoTracks().some(t=>t.readyState==='live');
  const gated=()=>{if(!agent.checked)throw Error('请先在本页勾选允许 Agent 控制。');};
  function say(text,error=false){message.textContent=text;message.dataset.error=String(error);}
  function releasePreview(){
    previewRenderer?.dispose();previewDescriptor?.dispose();
    previewRenderer=previewDescriptor=previewCanvas=null;visibleModel=false;
  }
  function drawPreview(){
    if(!previewRenderer)return;
    const yaw=Number($('scan-yaw').value)*Math.PI/180,c=Math.cos(yaw),s=Math.sin(yaw);
    const value=id=>Number($(id).value)/100,blink=value('scan-blink');
    previewRenderer.clear();
    previewRenderer.draw({x:.5,y:.55,height:.67,width:.57,blinkL:blink,blinkR:blink,smile:value('scan-smile'),jaw:value('scan-jaw'),matrix:[c,0,-s,0,0,1,0,0,s,0,c,0,0,0,0,1]},228,228,performance.now());
    const ctx=modelCanvas.getContext('2d');ctx.clearRect(0,0,228,228);ctx.drawImage(previewCanvas,0,0);
  }
  const playIds=['scan-yaw','scan-jaw','scan-smile','scan-blink'];
  for(const id of playIds)$(id).addEventListener('input',drawPreview);
  $('scan-reset').addEventListener('click',()=>{for(const id of playIds)$(id).value=0;drawPreview();});
  window.addEventListener('pagehide',releasePreview,{once:true});
  function show(){
    const on=active(),recording=!!recorder,job=server?.job;
    if(on && raw.srcObject!==video.srcObject){raw.srcObject=video.srcObject;raw.play().catch(()=>{});}
    if(!on && raw.srcObject){raw.pause();raw.srcObject=null;}
    raw.hidden=!on||!panel.open;modelCanvas.hidden=!(visibleModel&&!on);
    $('scan-placeholder').hidden=on||!!visibleModel;
    $('scan-play').hidden=on||!visibleModel;
    for(const id of playIds.slice(1))$(id).disabled=!job?.report?.rigged;
    $('scan-photo').disabled=!on||submitting;
    $('scan-save-photo').disabled=!samples.length;
    $('scan-record').disabled=!on||recording||submitting||!window.MediaRecorder;
    $('scan-stop-video').disabled=!recording;
    $('scan-save-video').disabled=!clip;
    $('scan-clear').disabled=recording||submitting;
    $('scan-generate').disabled=!samples.some(x=>['neutral','left','right'].includes(x.pose))||!server?.available||submitting||job?.status==='running'||recording;
    $('scan-cancel').disabled=job?.status!=='running';
    $('scan-download').disabled=job?.status!=='ready';
    $('scan-use').disabled=job?.status!=='ready'||!job.report.rigged;
    $('scan-forget').disabled=!job||job.status==='running';
    $('scan-samples').textContent=(samples.length?samples.length+' 张 · '+samples.map(s=>POSES[s.pose]).join('、'):'尚未采集')+(recording?' · 正在录制':clip?' · 视频已录制':'');
  }
  function status(){
    return {camera:getMode(),camera_ready:!!active(),capture_allowed:agent.checked,samples:samples.map(({pose})=>pose),recording:!!recorder,video_ready:!!clip,
      selected_avatar:getAvatar(),available:server?.available??false,job:server?.job??null,webmcp:!!(document.modelContext||navigator.modelContext)?.registerTool};
  }
  function photo(pose='neutral',append=false){
    if(!Object.hasOwn(POSES,pose))throw Error('未知拍摄动作');
    if(!active())throw Error('请先开启摄像头并等待画面');
    const canvas=document.createElement('canvas'),factor=Math.min(1,640/Math.max(video.videoWidth,video.videoHeight));
    canvas.width=Math.round(video.videoWidth*factor);canvas.height=Math.round(video.videoHeight*factor);
    canvas.getContext('2d').drawImage(video,0,0,canvas.width,canvas.height);
    const jpeg=canvas.toDataURL('image/jpeg',.84).split(',')[1];
    if(jpeg.length>400000)throw Error('照片过大');
    if(!append){const at=samples.findIndex(s=>s.pose===pose);if(at>=0)samples.splice(at,1);}
    if(samples.length>=8){
      const old=samples.findIndex(s=>s.pose==='neutral');
      if(old<0)throw Error('最多采集 8 张照片');
      samples.splice(old,1);
    }
    samples.push({pose,jpeg});show();say('已采集 '+POSES[pose]+'。');return status();
  }
  function stopVideo(){
    clearTimeout(recordTimer);clearInterval(sampleTimer);
    if(recorder?.state==='recording')recorder.stop();
    return status();
  }
  function record(seconds=10){
    if(!active()||recorder||!window.MediaRecorder)throw Error('摄像头尚未开启或正在录制');
    if(!Number.isInteger(seconds)||seconds<2||seconds>20)throw Error('录制时间仅限 2–20 秒');
    const mime=['video/webm;codecs=vp8','video/webm','video/mp4'].find(t=>MediaRecorder.isTypeSupported(t));
    const stream=new MediaStream(video.srcObject.getVideoTracks());
    recorder=new MediaRecorder(stream,mime?{mimeType:mime,videoBitsPerSecond:1500000}:{videoBitsPerSecond:1500000});
    const current=recorder;recordedChunks=[];clip=null;
    current.ondataavailable=e=>{if(e.data.size)recordedChunks.push(e.data);};
    current.onstop=()=>{clip=new Blob(recordedChunks,{type:current.mimeType||'video/webm'});recordedChunks=[];recorder=null;clearInterval(sampleTimer);clearTimeout(recordTimer);show();say('录制完成；视频仅在浏览器。');};
    current.onerror=()=>{recorder=null;recordedChunks=[];clearInterval(sampleTimer);clearTimeout(recordTimer);show();say('录制失败',true);};
    try{current.start(250);}catch(e){recorder=null;show();throw e;}
    // Capture up to three neutral identity frames while the owner turns their head.
    let count=0;
    const grab=()=>{if(count<3&&active()){try{photo('neutral',true);count++;}catch{}}};
    grab();sampleTimer=setInterval(grab,Math.max(900,Math.floor(seconds*1000/3)));
    recordTimer=setTimeout(stopVideo,seconds*1000);show();say('正在录制；缓慢左右转头。');
    return status();
  }
  function clear(){
    if(recorder)throw Error('先停止录制');
    samples.splice(0);clip=null;show();say('已清空浏览器采集。');return status();
  }
  async function refresh(){
    if(submitting)return status();
    const old=server?.job?.status;
    const answer=await api('status');if(submitting)return status();server=answer;
    const job=server.job;show();
    if(!server.available)say('未找到 Neo Master 本地 GNM 环境。',true);
    else if(job?.status==='running')say('正在使用 GNM 拟合个人模型…');
    else if(job?.status==='ready'){
      say((job.last_error?job.last_error+' 已保留上一个模型。':'')+'已生成 '+job.report.vertices+' 顶点、'+job.report.triangles+' 三角形 · '+(job.report.rigged?'可驱动表情':'静态模型；补拍闭眼、张嘴、微笑以生成实时表情。'));
      if(previewId!==job.id){
        previewId=job.id;
        try{
          const file=await modelFile();
          releasePreview();
          previewDescriptor=await loadLocalAvatar(file,{previewOnly:true});
          previewCanvas=document.createElement('canvas');
          previewRenderer=faceRenderer(previewCanvas,previewDescriptor,{preview:true});
          for(const id of playIds)$(id).value=0;
          drawPreview();visibleModel=true;
        }catch(e){releasePreview();previewId=null;say('模型已生成，但预览加载失败：'+e.message,true);}
        show();
      }
    }else if(job&&(old!==job.status||old===undefined))say(job.error||'生成未完成。',true);
    else if(!job&&old===undefined)say('本地 GNM 已就绪。');
    return status();
  }
  async function generate(){
    if(submitting||server?.job?.status==='running'||recorder)throw Error('已有任务进行中');
    if(!samples.length)throw Error('请先拍照或录制');
    // Only this owner-triggered action sends the selected stills to the owner's local Neo server.
    submitting=true;show();
    try{server=await api('generate',{samples:samples.slice()});say('已提交本地 GNM 拟合。');return status();}
    finally{submitting=false;show();}
  }
  async function modelFile(){
    const job=server?.job;if(job?.status!=='ready')throw Error('模型尚未生成');
    const result=await fetch('./media/'+job.id+'/head.glb',{headers});
    if(!result.ok)throw Error('模型下载失败（HTTP '+result.status+'）');
    return new File([await result.blob()],'我的 GNM 头部.glb',{type:'model/gltf-binary'});
  }
  async function use(){
    if(!server?.job?.report?.rigged)throw Error('请补拍三个表情并生成可驱动模型');
    const file=await modelFile();
    if(!await adopt(file,()=> '我的 GNM 模型已应用。'))throw Error('模型格式或表情不受支持');
    await save(file);return status();
  }
  const downloadModel=async()=>{download(await modelFile(),'my-gnm-head.glb');return status();};
  const downloadPhoto=(pose)=>{
    const sample=pose?samples.findLast(s=>s.pose===pose):samples.at(-1);
    if(!sample)throw Error('未采集该动作');
    download(new Blob([Uint8Array.from(atob(sample.jpeg),c=>c.charCodeAt(0))],{type:'image/jpeg'}),'webcam-'+sample.pose+'.jpg');
    return status();
  };
  const downloadVideo=()=>{if(!clip)throw Error('尚未录制视频');download(clip,'webcam-scan.'+(clip.type.includes('mp4')?'mp4':'webm'));return status();};
  async function forget(){
    server=await api('forget',{});releasePreview();previewId=null;show();say('已删除 Neo Master 上的生成模型；已保存的浏览器角色不变。');return status();
  }
  const cancel=async()=>{server=await api('cancel',{});return status();};
  const bind=(id,fn)=>$(id).addEventListener('click',()=>Promise.resolve().then(fn).catch(e=>say(e.message,true)));
  bind('scan-photo',()=>photo($('scan-pose').value));bind('scan-record',()=>record(10));bind('scan-stop-video',stopVideo);
  bind('scan-save-video',downloadVideo);bind('scan-save-photo',()=>downloadPhoto());bind('scan-clear',clear);bind('scan-generate',generate);bind('scan-download',downloadModel);
  bind('scan-use',use);bind('scan-cancel',cancel);bind('scan-forget',forget);
  panel.addEventListener('toggle',show);
  agent.addEventListener('change',()=>{if(!agent.checked)stopVideo();});
  const tick=async()=>{try{await refresh();}catch(e){say('本地 GNM 服务不可用：'+e.message,true);}show();setTimeout(tick,server?.job?.status==='running'?1500:5000);};
  tick();
  const actions={
    status,
    start_camera:()=>{gated();void request();show();return status();},
    stop_camera:()=>{halt();show();return status();},
    capture_photo:({pose='neutral'}={})=>{gated();return photo(pose);},
    record_video:({seconds=10}={})=>{gated();return record(seconds);},
    stop_video:stopVideo,
    save_video:()=>{gated();return downloadVideo();},
    save_photo:({pose}={})=>{gated();return downloadPhoto(pose);},
    clear_captures:()=>{gated();return clear();},
    generate_model:async({confirm_local_transfer}={})=>{gated();if(confirm_local_transfer!==true)throw Error('需要用户明确同意照片仅传到自己的 Neo Master。');return generate();},
    cancel_generation:cancel,
    download_model:()=>{gated();return downloadModel();},
    apply_model:()=>{gated();return use();},
    delete_model:()=>{gated();return forget();},
    select_avatar:({avatar})=>{select(avatar);return status();}
  };
  const tools=[
    ['status','Read camera, scan metadata, current model job and selected avatar; no image bytes.',{},[],true],
    ['start_camera','Request webcam after owner enabled Agent control; returns immediately with status. Browser camera permission still applies. Poll status for readiness.',{},[]],
    ['stop_camera','Stop webcam and recording.',{},[]],
    ['capture_photo','Capture one current webcam frame locally into the scan; no image is returned or uploaded.',{pose:{type:'string',enum:Object.keys(POSES)}},['pose']],
    ['record_video','Record 2–20 seconds without audio; sample up to three identity frames and keep the video locally.',{seconds:{type:'integer',minimum:2,maximum:20}},['seconds']],
    ['stop_video','Stop current video recording.',{},[]],
    ['save_video','Save recorded video to the browser download folder.',{},[]],
    ['save_photo','Save a captured photo to browser downloads; default is most recent.',{pose:{type:'string',enum:Object.keys(POSES)}},[]],
    ['clear_captures','Discard browser-only photos and video.',{},[]],
    ['generate_model','Fit GNM locally on the owner Neo Master from captured stills; a successful new model replaces the previous generated model. Requires explicit owner approval.',{confirm_local_transfer:{type:'boolean'}},['confirm_local_transfer']],
    ['cancel_generation','Cancel local GNM inference.',{},[]],
    ['download_model','Download generated GLB.',{},[]],
    ['apply_model','Apply calibrated, rigged GLB to Live Avatar and save it in this browser.',{},[]],
    ['delete_model','Delete latest generated model from owner Neo Master.',{},[]],
    ['select_avatar','Select a named existing avatar.',{avatar:{type:'string',enum:['pip','orbit','local']}},['avatar']]
  ];
  window.neoStudioLive=actions;
  function register(){
    const mc=document.modelContext||navigator.modelContext;if(!mc?.registerTool)return false;
    for(const [name,description,properties,required,read] of tools){
      try{
        const result=mc.registerTool({name:'studio_live_'+name,description,inputSchema:{type:'object',properties,required,additionalProperties:false},
          annotations:read?{readOnlyHint:true}:{consequentialHint:true},async execute(args){try{return {content:[{type:'text',text:JSON.stringify(await actions[name](args||{}))}]};}catch(e){return {isError:true,content:[{type:'text',text:e.message}]};}}});
        result?.catch?.(()=>{});
      }catch{}
    }return true;
  }
  if(!register()){let i=0;const timer=setInterval(()=>{if(register()||++i>=20)clearInterval(timer);},500);}
  return {onState:show,onHalt:()=>{stopVideo();show();}};
}
