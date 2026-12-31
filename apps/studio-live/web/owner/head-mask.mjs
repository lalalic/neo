// Pure image-space compositor; no camera, network or DOM dependencies.
export function headFill(rgba,labels,w,h,face){
  const n=w*h,head=new Uint8Array(n),nearest=new Int32Array(n).fill(-1),queue=new Int32Array(n);
  let end=0,start=0,count=0;
  const chin=face.y+face.height*.54;
  for(let i=0;i<n;i++){
    const x=(i%w+.5)/w,y=(Math.floor(i/w)+.5)/h;
    const inHead=Math.abs(x-face.x)<face.width*1.05&&y>face.y-face.height*1.25&&y<chin+.015;
    // Hair and face skin; also ear pixels sometimes labeled body skin.
    head[i]=inHead&&(labels[i]===1||labels[i]===3||labels[i]===5||(labels[i]===2&&y<chin&&Math.abs(x-face.x)<face.width*.8))?1:0;
    if(head[i])count++;
    // Do not source pixels from the person's clothes, skin or accessories.

  }
  if(!count)return null;
  // Cover thin hair/ear edge errors in the small mask. Never deliberately
  // dilate into clothing or below the tracked chin.
  const initial=head.slice();
  for(let i=0;i<n;i++){
    if(head[i]||labels[i]===4||(Math.floor(i/w)+.5)/h>chin+.015)continue;
    const x=i%w,y=Math.floor(i/w);
    for(let dy=-1;dy<=1&&!head[i];dy++)for(let dx=-2;dx<=2;dx++){
      const xx=x+dx,yy=y+dy;
      if(xx>=0&&xx<w&&yy>=0&&yy<h&&initial[yy*w+xx]){head[i]=1;count++;break;}
    }
  }
  for(let i=0;i<n;i++)if(labels[i]===0&&!head[i]){nearest[i]=i;queue[end++]=i;}
  if(!end)return null;
  // Multi-source Manhattan distance transform. Copy only masked pixels, leave
  // the original image untouched everywhere else.
  while(start<end){
    const i=queue[start++],x=i%w;
    for(const j of [x>0?i-1:-1,x<w-1?i+1:-1,i-w,i+w]){
      if(j<0||j>=n||nearest[j]!==-1)continue;
      nearest[j]=nearest[i];queue[end++]=j;
    }
  }
  const pixels=new Uint8ClampedArray(n*4);
  for(let i=0;i<n;i++)if(head[i]){
    const at=nearest[i]*4;
    pixels.set([rgba[at],rgba[at+1],rgba[at+2],255],i*4);
  }
  // Relax colors inside the patch so nearest-neighbor fills do not create
  // hard seams between source pixels. This is approximate background repair.
  for(let pass=0;pass<5;pass++){
    const before=pixels.slice();
    for(let i=0;i<n;i++)if(head[i]){
      const x=i%w,adj=[x>0?i-1:-1,x<w-1?i+1:-1,i-w,i+w].filter(j=>j>=0&&j<n&&(head[j]||labels[j]===0));
      if(!adj.length)continue;
      for(let k=0;k<3;k++)pixels[i*4+k]=adj.reduce((a,j)=>a+(head[j]?before[j*4+k]:rgba[j*4+k]),0)/adj.length;
    }
  }
  return {pixels,count};
}
