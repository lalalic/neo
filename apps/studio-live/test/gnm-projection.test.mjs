import test from 'node:test';
import assert from 'node:assert/strict';
import {fitPinhole,anchors} from '../web/owner/gnm-projection.mjs';
test('recovers camera translation of full GNM head anchors across resolutions',()=>{
  const points=anchors.map(([id],i)=>({id,point:[(i%3-1)*.3,(i%4-1.5)*.18,.1+i*.06]}));
  for(const [w,h] of [[640,480],[1280,720],[390,844]]){
    const focal=h/(2*Math.tan(50*Math.PI/360)), x=.31,y=-.18,depth=4.6;
    const observations=[];
    for(const {id,point:[X,Y,Z]} of points)observations[id]={x:.5+focal*(X+x)/(depth-Z)/w,y:.5-focal*(Y+y)/(depth-Z)/h};
    const fit=fitPinhole(points,observations,w,h,focal);
    for(const k of ['x','y','depth'])assert.ok(Math.abs(fit[k]-({x,y,depth})[k])<1e-10);
    assert.ok(fit.error<1e-10);
  }
  assert.equal(fitPinhole(points,[],640,480,500),null);
});
