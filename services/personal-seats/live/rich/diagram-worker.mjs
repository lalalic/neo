import {createMermaid} from '@mermaid-js/mermaid-base';
import flow from '@mermaid-js/diagram-flowchart';
import sequence from '@mermaid-js/diagram-sequence';
import classDiagram from '@mermaid-js/diagram-class';
import state from '@mermaid-js/diagram-state';
import er from '@mermaid-js/diagram-er';
import gantt from '@mermaid-js/diagram-gantt';
import pie from '@mermaid-js/diagram-pie';
import xy from '@mermaid-js/diagram-xychart';

// This worker is made from the reviewed offline bundle, never from a message.
for(const name of ['fetch','XMLHttpRequest','WebSocket','WebTransport','EventSource','importScripts','Worker','SharedWorker','RTCPeerConnection']){
 Object.defineProperty(globalThis,name,{value:undefined,writable:false,configurable:false});
}
const m=createMermaid();
m.initialize({startOnLoad:false,securityLevel:'stricter',deterministic:true,maxTextSize:3072,maxEdges:48,
 suppressErrorRendering:true,output:{cssVariables:false},htmlLabels:false,imageLabels:false});
const ready=m.registerPlugins([flow,sequence,classDiagram,state,er,gantt,pie,xy]);
self.onmessage=async({data:source})=>{
 try{
  if(typeof source!=='string'||source.length>3072)throw Error();
  await ready;
  const {svg}=await m.render('dots-diagram',source);
  if(typeof svg!=='string'||svg.length>90000)throw Error();
  self.postMessage(svg);
 }catch{self.postMessage(null);}
};
