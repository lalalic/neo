// Creates only a new fixture directory and disposable secrets. Never points at a live state root.
import assert from 'node:assert/strict';
import {randomBytes} from 'node:crypto';
import {execFileSync,spawn} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';

export async function startNativeBackend({parent,port,children,skillCLI,gatewayPort,gatewayKey}) {
 const native=process.env.NEO_DOTS_RUST_NATIVE, importer=process.env.NEO_DOTS_RUST_STORE;
 assert.ok(path.isAbsolute(native??'')&&path.isAbsolute(importer??''),'absolute native and importer fixtures required');
 await fs.mkdir(parent,{mode:0o700});
 const state=await fs.realpath(parent);
 const source=path.join(state,'fixture-history.json'),db=path.join(state,'neos.db');
 await fs.mkdir(path.join(state,'uploads'),{mode:0o700});
 await fs.writeFile(source,JSON.stringify({version:2,seats:[]}),{mode:0o600,flag:'wx'});
 for(const name of ['bridge','owner'])await fs.writeFile(path.join(state,name+'.key'),randomBytes(24).toString('hex'),{mode:0o600,flag:'wx'});
 execFileSync(importer,['import',source,db],{stdio:'ignore'});
 const env={...process.env,...(skillCLI?{NEO_DOTS_SKILL_CLI:skillCLI}:{})};
 assert.equal(Boolean(gatewayPort),Boolean(gatewayKey));
 const child=spawn(native,[state,String(port),...(gatewayPort?[String(gatewayPort),gatewayKey]:[])],{detached:true,stdio:['ignore','ignore','inherit'],env});
 children.push(child);
 return {db};
}
