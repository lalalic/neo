import test from 'node:test';
import assert from 'node:assert/strict';
import {headFill} from '../web/owner/head-mask.mjs';
test('removes tracked hair, face, and ears without replacing clothing or the rest of the frame',()=>{
 const w=20,h=20,labels=new Uint8Array(w*h),rgba=new Uint8ClampedArray(w*h*4);
 const set=(x,y,label)=>{labels[y*w+x]=label;};
 for(let y=0;y<h;y++)for(let x=0;x<w;x++)rgba.set([20,40,60,255],(y*w+x)*4);
 for(let y=5;y<=11;y++)for(let x=7;x<=12;x++)set(x,y,y<7?1:3);
 set(6,9,2);set(13,9,2);
 for(let x=5;x<=15;x++)set(x,12,4);
 set(2,3,3); // another face outside the active head region
 const f=headFill(rgba,labels,w,h,{x:.5,y:.425,width:.3,height:.35});
 assert.ok(f.count>40);
 for(const [x,y] of [[9,5],[10,10],[6,9],[13,9]])assert.equal(f.pixels[(y*w+x)*4+3],255);
 for(const [x,y] of [[2,3],[9,12],[0,0],[10,19]])assert.equal(f.pixels[(y*w+x)*4+3],0);
 assert.equal(headFill(rgba,new Uint8Array(w*h),w,h,{x:.5,y:.4,width:.3,height:.3}),null);
});
