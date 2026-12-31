import test from 'node:test';
import assert from 'node:assert/strict';
import {createFaceFusion} from '../web/owner/facefusion-live.mjs';

test('switching to CoreML selects a ready node but requires new consent and gives stage feedback',async t=>{
  const elements=new Map();
  const element=id=>{
    if(!elements.has(id)){
      const e={value:'',checked:false,hidden:false,disabled:false,textContent:'',dataset:{},listeners:{},style:{removeProperty(){}},addEventListener(n,f){this.listeners[n]=f;},getContext(){return {};},pause(){}};
      elements.set(id,e);
    }return elements.get(id);
  };
  const node=element('fusion-node'),engine=element('fusion-engine'),consent=element('fusion-consent');
  node.value='work';node.options=[{value:'work',disabled:false},{value:'master',disabled:false}];
  Object.defineProperty(node,'selectedOptions',{get(){return this.options.filter(o=>o.value===this.value);}});
  engine.value='facefusion';consent.checked=true;
  const prev={document:globalThis.document,fetch:globalThis.fetch};
  t.after(()=>{globalThis.document=prev.document;globalThis.fetch=prev.fetch;});
  globalThis.document={getElementById:element,createElement:()=>({getContext(){return {};}})};
  const calls=[];
  globalThis.fetch=async(url,options)=>{
    calls.push(url);return {ok:true,json:async()=>({nodes:{work:{available:true,version:'3.5.4'},master:{available:true,portraitAvailable:true}}})};
  };
  let stage;
  const fusion=createFaceFusion({frame:element('frame'),backdrop:element('backdrop'),canvasContext:{},set:(state,label)=>{stage=[state,label];},fps:element('fps')});
  fusion.mode(true);await new Promise(setImmediate);
  assert.equal(node.value,'work');assert.equal(node.options[0].disabled,false);
  engine.value='portrait';engine.listeners.change();await new Promise(setImmediate);
  assert.equal(node.value,'master');assert.equal(node.options[0].disabled,true);
  assert.equal(consent.checked,false);assert.match(element('fusion-message').textContent,/已选择 Neo Master/);
  await fusion.start();assert.deepEqual(stage,['error','请先选择照片并勾选授权']);
  assert.ok(calls.every(url=>url.endsWith('/status')),'no image starts without consent');
  engine.value='facefusion';engine.listeners.change();await new Promise(setImmediate);
  assert.equal(node.options[0].disabled,false);assert.equal(consent.checked,false);
});
