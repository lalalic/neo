import test from 'node:test';
import assert from 'node:assert/strict';
import {hairAnchor,hairTransform,hairAlpha} from '../web/owner/fusion-hair.mjs';
test('hair anchors track eyes, roll and scale, reject extreme views',()=>{
 const lm=[];lm[33]={x:.25,y:.5};lm[263]={x:.75,y:.5};lm[1]={x:.5,y:.6};
 const a=hairAnchor(lm,200,200);assert.equal(a.d,100);
 const t=hairTransform(a,{x:130,y:100,d:50,angle:Math.PI/2,yaw:0});
 const [A,B,C,D,E,F]=t;
 assert.ok(Math.abs(A*a.x+C*a.y+E-130)<1e-6);
 assert.ok(Math.abs(B*a.x+D*a.y+F-100)<1e-6);
 assert.equal(hairTransform(a,{...a,yaw:.4}),null);
});
test('only segmented hair pixels within face neighborhood are copied',()=>{
 const labels=new Uint8Array(100);labels[44]=1;labels[45]=3;labels[0]=1;
 const {mask,count}=hairAlpha(labels,10,10,{x:50,y:50,d:20},100,100);
 assert.equal(count,1);assert.equal(mask[44*4+3],255);assert.equal(mask[45*4+3],0);assert.equal(mask[3],0);
});
