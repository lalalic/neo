// Local semantic mask. Model: MediaPipe Selfie Multiclass (Google, Apache-2.0).
// Keep only the tracked head, and synthesize a low-resolution background patch
// from adjacent visible background pixels. This is not recovered hidden scenery.
import {ImageSegmenter,FilesetResolver} from './vision.mjs';
import {headFill} from './head-mask.mjs';
const LIMIT=160;
const MASK_INTERVAL=420;
export async function createHeadCompositor(){
  const engine=await ImageSegmenter.createFromOptions(
    await FilesetResolver.forVisionTasks(new URL('.',import.meta.url).href.replace(/\/$/,'')),
    {baseOptions:{modelAssetPath:new URL('selfie.task',import.meta.url).href,delegate:'CPU'},
      runningMode:'VIDEO',outputCategoryMask:true,outputConfidenceMasks:false});
  const canvas=document.createElement('canvas'),context=canvas.getContext('2d',{willReadFrequently:true});
  const patch=document.createElement('canvas'),pc=patch.getContext('2d');
  let stamp=0,last=-Infinity,cached=null,reference=null;
  return {draw(video,ctx,w,h,face,now){
    const s=LIMIT/Math.max(w,h),mw=Math.max(1,Math.round(w*s)),mh=Math.max(1,Math.round(h*s));
    if(canvas.width!==mw||canvas.height!==mh){canvas.width=patch.width=mw;canvas.height=patch.height=mh;cached=null;}
    context.drawImage(video,0,0,mw,mh);
    const original=context.getImageData(0,0,mw,mh);
    const moved=reference&&(
      Math.abs(face.x-reference.x)>face.width*.24||Math.abs(face.y-reference.y)>face.height*.24||
      Math.abs(face.width/reference.width-1)>.24||Math.abs(face.height/reference.height-1)>.24);
    if(!cached||now-last>=MASK_INTERVAL||moved){
      cached=null;
      engine.segmentForVideo(canvas,stamp=Math.max(stamp+.01,now),result=>{
        const m=result.categoryMask;if(!m)return;
        const data=m.getAsUint8Array(),labels=new Uint8Array(mw*mh);
        for(let y=0;y<mh;y++)for(let x=0;x<mw;x++)
          labels[y*mw+x]=data[Math.min(m.height-1,Math.floor((y+.5)*m.height/mh))*m.width+Math.min(m.width-1,Math.floor((x+.5)*m.width/mw))];
        cached=labels;reference={x:face.x,y:face.y,width:face.width,height:face.height};last=now;
      });
    }
    if(!cached)return false;
    // Reproject the most recent semantic mask with the current tracked head
    // motion. Recompute the patch colors from this frame, not a frozen image.
    const labels=cached.slice();
    for(let y=0;y<mh;y++)for(let x=0;x<mw;x++){
      const nx=(x+.5)/mw,ny=(y+.5)/mh;
      if(Math.abs(nx-face.x)>face.width*1.15||ny<face.y-face.height*1.35||ny>face.y+face.height*.6)continue;
      const px=Math.floor((reference.x+(nx-face.x)*reference.width/face.width)*mw);
      const py=Math.floor((reference.y+(ny-face.y)*reference.height/face.height)*mh);
      if(px>=0&&px<mw&&py>=0&&py<mh)labels[y*mw+x]=cached[py*mw+px];
    }
    const fill=headFill(original.data,labels,mw,mh,face);
    if(!fill)return false;
    pc.putImageData(new ImageData(fill.pixels,mw,mh),0,0);
    ctx.drawImage(patch,0,0,w,h);
    return true;
  },close(){engine.close();}};
}
