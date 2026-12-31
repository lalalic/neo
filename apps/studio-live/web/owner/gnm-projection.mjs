// GNM Head v4 sparse-68 barycentric definitions, Apache-2.0, Google LLC.
// Source: google/GNM 786bc242b0c37c40009c585baf5de4a3ee1c4539,
// gnm/shape/data/landmarks/head_sparse_68.txt. Only the rigid alignment anchors are used.
export const anchors=[[168,[12319,9970,9971],[0.995,0.005,0.0]],[1,[12287,12296,10055],[0.0,0.997,0.003]],[33,[7426,7425,6708],[0.992,0.002,0.006]],[133,[11028,11027,6758],[0.008,0.974,0.017]],[362,[630,4899,4900],[0.017,0.974,0.008]],[263,[580,1297,1298],[0.006,0.002,0.992]],[2,[12297,12298,10219],[0.0,0.998,0.002]]];
export const isGnmHead=(root,source)=>root.asset?.generator==='Neo Studio Live / Google GNM v4'&&
  source.trees.length===1&&source.trees[0].primitives.length===1&&
  !source.trees[0].children.length&&source.trees[0].primitives[0].attr.position.count===17821&&
  source.trees[0].primitives[0].index?.count===105972;

export const chinAnchor=[152,[9975,12257,12258],[0.156,0.138,0.706]];
export function anchorPositions(position,definitions=anchors){
  return definitions.map(([id,indices,weights])=>({
    id,point:[0,1,2].map(axis=>indices.reduce((sum,index,i)=>sum+position[index*3+axis]*weights[i],0))
  }));
}

// Solve camera-space translation and depth for known rotated mesh points, using the
// pinhole model u=(X+tx)/(d-Z), v=(Y+ty)/(d-Z). Coordinates are in Three.js (+Y up).
// A single uniform scale is equivalent to changing distance; no bounding-box scaling.
export function fitPinhole(points,observations,width,height,focal){
  const pairs=points.flatMap(({id,point:[x,y,z]})=>{
    const p=observations?.[id];
    if(!p||![p.x,p.y,x,y,z].every(Number.isFinite))return [];
    const u=(p.x*width-width/2)/focal,v=(height/2-p.y*height)/focal;
    return [{u,v,a:x+u*z,b:y+v*z,z}];
  });
  if(pairs.length<5)return null;
  const mean=k=>pairs.reduce((s,p)=>s+p[k],0)/pairs.length;
  const U=mean('u'),V=mean('v'),A=mean('a'),B=mean('b');
  let covariance=0,variance=0;
  for(const p of pairs){covariance+=(p.u-U)*(p.a-A)+(p.v-V)*(p.b-B);variance+=(p.u-U)**2+(p.v-V)**2;}
  const depth=covariance/variance;
  if(!Number.isFinite(depth)||depth<=Math.max(...pairs.map(p=>p.z))+.1||depth>1000)return null;
  const x=U*depth-A,y=V*depth-B;
  const error=Math.sqrt(pairs.reduce((sum,p)=>sum+(((p.a+x-p.u*depth)/(depth-p.z))**2+((p.b+y-p.v*depth)/(depth-p.z))**2),0)/pairs.length)*focal;
  return Number.isFinite(error)?{x,y,depth,error}:null;
}
