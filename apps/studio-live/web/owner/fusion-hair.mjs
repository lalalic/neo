// Optional local 2D hair transfer. The hair layer is derived from the selected
// portrait, never from an external service. Landmarks refer to the exact frame
// being swapped (not the latest camera frame).
export function hairAnchor(lm,w,h){
  if(!lm?.[33]||!lm?.[263]||!lm?.[1])return null;
  const p=i=>({x:lm[i].x*w,y:lm[i].y*h});
  const a=p(33),b=p(263),n=p(1);
  const dx=b.x-a.x,dy=b.y-a.y,d=Math.hypot(dx,dy);
  if(!Number.isFinite(d)||d<12)return null;
  const x=(a.x+b.x)/2,y=(a.y+b.y)/2;
  const yaw=((n.x-x)*dx+(n.y-y)*dy)/(d*d);
  if(!Number.isFinite(yaw)||Math.abs(yaw)>.34)return null;
  return {x,y,d,angle:Math.atan2(dy,dx),yaw};
}
export function hairTransform(source,target){
  if(!source||!target)return null;
  const scale=target.d/source.d;
  if(!Number.isFinite(scale)||scale<.2||scale>5||Math.abs(target.yaw-source.yaw)>.30)return null;
  const angle=target.angle-source.angle,a=Math.cos(angle)*scale,b=Math.sin(angle)*scale;
  return [a,b,-b,a,target.x-a*source.x+b*source.y,target.y-b*source.x-a*source.y];
}
export function hairAlpha(labels,w,h,anchor,imageW,imageH){
  const mask=new Uint8ClampedArray(w*h*4);let count=0;
  const unit=v=>Math.max(0,Math.min(1,v));
  for(let y=0;y<h;y++)for(let x=0;x<w;x++){
    const ix=(x+.5)*imageW/w,iy=(y+.5)*imageH/h;
    const px=ix-anchor.x,py=iy-anchor.y;
    // Restrict hair to the selected face's neighborhood rather than any
    // unrelated person or hair-like object elsewhere in the photograph.
    if(labels[y*w+x]!==1||Math.abs(px)>anchor.d*1.95||py< -anchor.d*2.2||py>anchor.d*3.2)continue;
    // Fade at photo/ROI boundaries rather than creating a straight, visibly
    // cropped edge when the portrait cuts off long hair.
    const a=Math.min(unit((anchor.d*1.95-Math.abs(px))/(anchor.d*.30)),
      unit((anchor.d*3.2-py)/(anchor.d*.65)),unit((py+anchor.d*2.2)/(anchor.d*.25)),
      unit(Math.min(ix,imageW-ix,iy)/(anchor.d*.18)),unit((imageH-iy)/(anchor.d*.65)));
    mask[(y*w+x)*4+3]=Math.round(255*a);if(a>.2)count++;
  }
  return {mask,count};
}
function canvas(w,h){const c=document.createElement('canvas');c.width=w;c.height=h;return c;}
export async function createHairTransfer(source){
  const {FaceLandmarker,ImageSegmenter,FilesetResolver}=await import('./vision.mjs');
  const files=await FilesetResolver.forVisionTasks(new URL('.',import.meta.url).href.replace(/\/$/,''));
  let tracker,segmenter;
  try{
    tracker=await FaceLandmarker.createFromOptions(files,{baseOptions:{modelAssetPath:new URL('face.task',import.meta.url).href,delegate:'CPU'},runningMode:'IMAGE',numFaces:2,minFaceDetectionConfidence:.52});
    const locate=im=>{const faces=tracker.detect(im).faceLandmarks;return faces?.length===1?hairAnchor(faces[0],im.width,im.height):null;};
    const anchor=locate(source);
    if(!anchor)throw Error('发型模式需要一张清晰的正面单人照片。');
    segmenter=await ImageSegmenter.createFromOptions(files,{baseOptions:{modelAssetPath:new URL('selfie.task',import.meta.url).href,delegate:'CPU'},runningMode:'IMAGE',outputCategoryMask:true,outputConfidenceMasks:false});
    let layer=null;
    segmenter.segment(source,result=>{
      const m=result.categoryMask;if(!m)return;
      const {mask,count}=hairAlpha(m.getAsUint8Array(),m.width,m.height,anchor,source.width,source.height);
      if(count<Math.max(16,m.width*m.height*.001))return;
      const small=canvas(m.width,m.height);small.getContext('2d').putImageData(new ImageData(mask,m.width,m.height),0,0);
      layer=canvas(source.width,source.height);const c=layer.getContext('2d');c.drawImage(source,0,0);
      c.globalCompositeOperation='destination-in';c.imageSmoothingEnabled=true;c.drawImage(small,0,0,source.width,source.height);
    });
    segmenter.close();segmenter=null;
    if(!layer)throw Error('源照片中未识别到清晰头发，请更换照片，或关闭发型叠加。');
    return {locate,draw(ctx,target){
      const t=hairTransform(anchor,target);if(!t)return false;
      ctx.save();ctx.transform(...t);ctx.drawImage(layer,0,0);ctx.restore();return true;
    },close(){tracker.close();layer.width=layer.height=1;}};
  }catch(e){segmenter?.close();tracker?.close();throw e;}
}
