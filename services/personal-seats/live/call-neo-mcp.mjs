// Local proof through actual Master Neo MCP. This is not hosted connector tool discovery.
import http from 'node:http';
const [name]=process.argv.slice(2);
if(!['dot.ask-questions','dot.report','--list'].includes(name))throw Error('Expected dot.ask-questions, dot.report, or --list');
const input=[];
for await(const c of process.stdin)input.push(c);
const params=name==='--list'?{}:{name,arguments:JSON.parse(Buffer.concat(input).toString('utf8'))};
const request={jsonrpc:'2.0',id:'dot-master-'+Date.now(),method:name==='--list'?'tools/list':'tools/call',params};
// No client-side question deadline; Neo federation and the hosting tool still have their own limits.
const text=await new Promise((resolve,reject)=>{
 const payload=Buffer.from(JSON.stringify(request));
 const options={host:'127.0.0.1',port:6767,path:'/mcp',method:'POST',agent:false,
  headers:{'Content-Type':'application/json','Content-Length':payload.length,Accept:'application/json, text/event-stream'}};
 if(name!=='dot.ask-questions')options.signal=AbortSignal.timeout(8000);
 const req=http.request(options,res=>{
  if(res.statusCode!==200){res.resume();reject(Error('Neo MCP returned HTTP '+res.statusCode));return;}
  const chunks=[];let bytes=0;
  res.on('data',chunk=>{bytes+=chunk.length;if(bytes>1024*1024){res.destroy(Error('Large MCP reply'));return;}chunks.push(chunk);});
  res.on('end',()=>resolve(Buffer.concat(chunks).toString()));
  res.on('error',reject);
 });
 req.on('error',reject);req.end(payload);
});
const raw=text.trim().startsWith('{')?JSON.parse(text):text.split('\n').filter(x=>x.startsWith('data: ')).map(x=>JSON.parse(x.slice(6))).find(x=>x.id===request.id);
if(!raw||raw.error)throw Error(raw?.error?.message??'No matching Neo MCP response');
if(name==='--list'){console.log(JSON.stringify(raw.result.tools.map(t=>t.name).filter(t=>t.startsWith('dot.'))));}
else{
 const p=JSON.parse(raw.result.content.find(x=>x.type==='text').text);
 console.log(JSON.stringify(p));if(raw.result.isError)process.exitCode=1;
}
