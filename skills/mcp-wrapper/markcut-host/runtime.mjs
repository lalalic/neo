// The installed Markcut package is a local compiler/player dependency of Neo.
import {realpathSync,existsSync} from 'node:fs';
import {join,dirname,isAbsolute} from 'node:path';
import {pathToFileURL} from 'node:url';
import {createRequire} from 'node:module';
import * as review from './review-config.mjs';
import {markcutPublisher} from '../markcut-publisher.mjs';

let runtime, publisher;
export let EXPORT_ROOT;
export function markcutRoot(entry) {
 if(!isAbsolute(entry))throw Error('Markcut entry must be absolute');
 // Older federation records used the removed script as an installation locator.
 const real=existsSync(entry)?realpathSync(entry):entry.endsWith("/scripts/launch-mcp.sh")?join(realpathSync(dirname(dirname(entry))),"bin","markcut"):realpathSync(entry);
 const root=existsSync(join(real,'src/player/pipeline.mjs'))?real:dirname(dirname(real));
 if(!existsSync(join(root,'src/mcp/player-html.mjs')))throw Error('Markcut local compiler/player installation unavailable');
 return root;
}
export async function initializeHost(entry,config=markcutPublisher()){
 const root=markcutRoot(entry);
 const load=path=>import(pathToFileURL(join(root,path)).href);
 const [compiler,player,fingerprint,profile,settings,maps,normalizedMedia]=await Promise.all([
  load('src/player/pipeline.mjs'),load('src/mcp/player-html.mjs'),
  load('src/player/source-fingerprint.mjs'),load('src/cli-profile.mjs'),load('src/config.mjs'),load('src/mcp/map-footage.mjs'),load('src/vision/normalized-media.mjs'),
 ]);
 publisher=config;EXPORT_ROOT=config.exportRoot;
 runtime={root,compiler,player,fingerprint,review,profile,settings,maps,normalizedMedia,require:createRequire(join(root,'package.json'))};
 return runtime;
}
export function hostRuntime(){if(!runtime)throw Error('Initialize Neo Markcut host first');return runtime;}
export function hostPublisher(){if(!publisher)throw Error('Initialize Neo Markcut host first');return publisher;}
