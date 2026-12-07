#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createEventsBusCore } from '../core/events-core.mjs';
import { resolveRuntimeConfig, writeRuntimeConfig } from '../core/config.mjs';
import { ensureNatsServer } from '../scripts/install-nats-server.mjs';

const [,,command,...rest]=process.argv;
const config=resolveRuntimeConfig();
const core=createEventsBusCore({config,name:'events-bus-cli'});
const arg=(name, fallback=null)=>{const i=rest.indexOf(name); return i>=0 ? rest[i+1] : fallback;};
const num=(name,fallback)=>Number(arg(name,fallback));
const print=v=>process.stdout.write(`${JSON.stringify(v,null,2)}\n`);
try {
  if (!command || command==='help' || command==='--help') {
    process.stdout.write('events-bus config|health|publish|history|setup\n');
  } else if (command==='config') print(config);
  else if (command==='health') print(await core.health());
  else if(command==='history'){
    const allowed=new Set(['--source','--source-prefix','--type','--subject','--filter','--after','--limit','--order']);
    for(let i=0;i<rest.length;i+=2)if(!allowed.has(rest[i])||rest[i+1]===undefined)throw Error('invalid history option: '+rest[i]);
    print(core.query({source:arg('--source')??undefined,sourcePrefix:arg('--source-prefix')??undefined,type:arg('--type')??undefined,subject:arg('--subject')??undefined,filter:arg('--filter')?JSON.parse(arg('--filter')):undefined,after:num('--after',0),limit:num('--limit',100),order:arg('--order','asc')}));
  }
  else if (command==='publish') {
    const file=arg('--file'); const raw=file ? fs.readFileSync(file,'utf8') : rest.filter(x=>!x.startsWith('--') && x!==file)[0];
    if (!raw) throw new Error('publish requires --file PATH or JSON argument with type/source/data'); print(await core.publish(JSON.parse(raw),{agent:'cli'}));
  } else if (command==='setup') {
    writeRuntimeConfig(config);
    const here=path.dirname(fileURLToPath(import.meta.url)); const api=path.resolve(here,'../api/server.mjs');
    const natsOverride = arg('--nats-bin');
    const natsBin = ensureNatsServer({env: {...process.env, ...(natsOverride ? {NATS_SERVER_BIN: natsOverride} : {})}});
    const serviceManager = process.env.SERVICEMAN_BIN || 'serviceman';
    const define = (service, executable, args) => {
      const result = spawnSync(serviceManager, ['define','--skill','events-bus','--service',service,'--apply','--',executable,...args], {stdio:'inherit'});
      if (result.error) throw result.error;
      if (result.status !== 0) throw new Error(`failed to register events-bus/${service}`);
    };
    define('nats', natsBin, ['-a','127.0.0.1','-p',new URL(config.natsUrl).port || '4222']);
    define('history', process.execPath, [api]);
    const status = await core.health();
    if (!status) throw new Error('events-bus health check returned no result');
    print({ok:true,configPath:writeRuntimeConfig(config),config});
  } else throw new Error(`unknown command: ${command}`);
} finally { await core.close(); }
