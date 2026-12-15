import {mkdtempSync,rmSync} from 'node:fs';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
import {afterAll} from 'vitest';
import {initializeHost} from '../runtime.mjs';
export const markcutRoot=process.env.NEO_MARKCUT_TEST_ROOT;
if(!markcutRoot||!isAbsolute(markcutRoot))throw Error('Set NEO_MARKCUT_TEST_ROOT to installed Markcut checkout for host tests');
const fixture=mkdtempSync(join(tmpdir(),'neo-markcut-host-tests-'));
export function configureTestHost(root=fixture,rewrites={}){
 return initializeHost(markcutRoot,{origin:'https://publisher.example.test',exportRoot:join(root,'exports'),stateRoot:join(root,'preview-state'),mountsFile:join(root,'mounts.json'),rewrites});
}
await configureTestHost();
afterAll(()=>rmSync(fixture,{recursive:true,force:true}));
