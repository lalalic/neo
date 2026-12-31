import * as T from './three.mjs';

// Original, stylized busts. The torso stays independent from the facial rig.
const styles={
  hoodie:{skin:0xeab18e,cloth:0xbf6852,accent:0xf5c682,inner:0x883e3f,detail:0xf1e3cf},
  pilot:{skin:0x8cd0b7,cloth:0x365d72,accent:0xd7aa57,inner:0x193848,detail:0xd9f3e9},
  host:{skin:0xc49bdb,cloth:0x51457f,accent:0xffd6b0,inner:0x28243e,detail:0xe9d9ff}
};
export function createBust(kind){
  const p=styles[kind],body=new T.Group(),resources=new Set();
  if(!p)throw Error('Unknown bust');
  const mat=color=>{const m=new T.MeshStandardMaterial({color,roughness:.72});resources.add(m);return m;};
  const skin=mat(p.skin),cloth=mat(p.cloth),accent=mat(p.accent),inner=mat(p.inner),detail=mat(p.detail);
  const sphere=new T.SphereGeometry(1,32,20);resources.add(sphere);
  function ball(material,x,y,z,sx,sy,sz,tilt=0){
    const m=new T.Mesh(sphere,material);m.position.set(x,y,z);m.scale.set(sx,sy,sz);m.rotation.z=tilt;body.add(m);return m;
  }
  function cylinder(material,x,y,z,top,bottom,len){
    const g=new T.CylinderGeometry(top,bottom,len,32);resources.add(g);
    const m=new T.Mesh(g,material);m.position.set(x,y,z);body.add(m);return m;
  }
  // Rounded shoulders, torso and sleeves create a continuous upper-body silhouette.
  ball(cloth,0,-2.54,-.13,1.31,1.48,.62);
  for(const side of [-1,1]){
    ball(cloth,side*1.1,-1.96,-.15,.62,.58,.57,side*.16);
    ball(cloth,side*1.44,-2.68,-.10,.46,1.02,.49,side*.15);
    ball(inner,side*1.49,-3.37,-.03,.43,.22,.43,side*.15);
    ball(skin,side*1.52,-3.55,0,.31,.40,.32,side*.15);
  }
  cylinder(skin,0,-1.19,0,.33,.41,.72);
  ball(inner,0,-1.53,.02,.72,.28,.57);
  if(kind==='hoodie'){
    ball(cloth,0,-1.62,-.30,.85,.48,.61);
    for(const side of [-1,1]){
      const cord=cylinder(detail,side*.24,-1.94,.53,.029,.029,.68);cord.rotation.z=side*.12;
      ball(accent,side*.28,-2.30,.55,.049,.095,.044);
    }
    ball(inner,0,-2.91,.54,.62,.29,.10);
  }else if(kind==='pilot'){
    for(const side of [-1,1])ball(accent,side*1.08,-1.86,.34,.31,.09,.10,side*.28);
    cylinder(accent,0,-2.36,.49,.031,.031,1.64);
    ball(detail,.58,-2.18,.54,.22,.15,.08);
    ball(inner,.58,-2.18,.62,.14,.075,.025);
  }else{
    for(const side of [-1,1]){
      ball(detail,side*.38,-1.82,.50,.20,.52,.09,-side*.46);
      ball(inner,side*.59,-1.91,.48,.20,.49,.09,-side*.33);
    }
    ball(accent,0,-1.82,.63,.11,.15,.075);
    for(const y of [-2.35,-2.70,-3.04])ball(accent,0,y,.57,.055,.055,.035);
  }
  return {body,dispose(){for(const item of resources)item.dispose();}};
}
