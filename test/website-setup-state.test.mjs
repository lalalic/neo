import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';
const code=await readFile(new URL('../website/setup/setup.js',import.meta.url),'utf8');
function element(tag){
 return {tag,children:[],dataset:{},attributes:{},textContent:'',hidden:true,
  append(...items){this.children.push(...items)},replaceChildren(...items){this.children=items},
  setAttribute(k,v){this.attributes[k]=v},querySelector(sel){return this.children.find(x=>x.tag==='a'&&sel==='a[data-platform]')??null}};
}
function page(){
 const ids=['platforms','setup-feedback','setup-description','setup-note','platform-loading'];
 const nodes=Object.fromEntries(ids.map(id=>[id,element('section')]));
 nodes.platforms.children=[nodes['platform-loading']];
 let dispatch;
 const sandbox={document:{documentElement:{dataset:{}},getElementById:id=>nodes[id],createElement:element},
  window:{addEventListener:(event,handler)=>{dispatch=handler},setTimeout:()=>{}},Set,Object,Array};
 vm.runInNewContext(code,sandbox,{timeout:1000});
 return {nodes,receive:data=>dispatch({detail:data})};
}
test('public setup shows native authorization and preserves default unknown state',()=>{
 const {nodes,receive}=page();
 const data={protocol:'neo.setup.catalog.v1',selected:'chatgpt',phase:'attention',
  message:'Complete authorization',platforms:[
   {id:'chatgpt',title:'ChatGPT',connected:false,state:'authorization_required'},
   {id:'claude',title:'Claude',connected:false},
   {id:'grok',title:'Grok',connected:true,state:'connected'}]};
 receive(data);
 assert.deepEqual(nodes.platforms.children.map(x=>x.children[2].textContent),
  ['Authorize','Not verified','Connected']);
 assert.equal(nodes['setup-feedback'].children[0].textContent,'Authorization required');
 assert.equal(nodes.platforms.children[0].children[3].attributes['aria-hidden'],'true');
});
test('public setup rejects a forged Connected label and keeps existing catalog',()=>{
 const {nodes,receive}=page();
 receive({protocol:'neo.setup.catalog.v1',phase:'select',
  platforms:[{id:'chatgpt',title:'ChatGPT',connected:false,state:'not_verified'}]});
 const links=nodes.platforms.children;
 receive({protocol:'neo.setup.catalog.v1',phase:'select',
  platforms:[{id:'chatgpt',title:'ChatGPT',connected:false,state:'connected'}]});
 assert.equal(nodes.platforms.children,links);
});
