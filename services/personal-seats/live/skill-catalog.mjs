import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';

const cli=promisify(execFile);
const validName=/^[a-z][a-z0-9_-]{0,63}$/i;
export function slashSkill(text){
 if(typeof text!=='string'||Buffer.byteLength(text)>16000)return null;
 const match=/^\/([a-z][a-z0-9_-]{0,63})(?=$|\s)/i.exec(text);
 return match?{name:match[1].toLowerCase(),task:text.slice(match[0].length).replace(/^[ \t]+/,'').replace(/^\r?\n/,'')}:null;
}
const fullSkillPath=p=>typeof p==='string'&&p.length<=2048&&path.isAbsolute(p)&&path.basename(p)==='SKILL.md'&&
 !/[()【】\x00-\x1f\x7f]/.test(p);
const isFile=p=>{try{return fs.statSync(p).isFile();}catch{return false;}};
async function installed(){
 // This service runs on Neo Master; no client-controlled executable, cwd, project or args.
 const fromPath=(process.env.PATH??'').split(path.delimiter).filter(p=>path.isAbsolute(p)).map(p=>path.join(p,'neo'));
 const candidates=[process.env.NEO_DOTS_SKILL_CLI,'/opt/homebrew/bin/neo','/usr/local/bin/neo',...fromPath];
 const bin=candidates.find(p=>{
  if(!p||!path.isAbsolute(p))return false;
  try{fs.accessSync(p,fs.constants.X_OK);return isFile(p);}catch{return false;}
 });
 if(!bin)throw Error('Neo catalog unavailable');
 const env={...process.env,PATH:[path.dirname(bin),'/opt/homebrew/bin','/usr/local/bin','/usr/bin','/bin',process.env.PATH??''].join(path.delimiter)};
 const {stdout}=await cli(bin,['skill','list'],{cwd:os.homedir(),env,timeout:2200,maxBuffer:512*1024});
 return JSON.parse(stdout);
}
export function makeSkillCatalog({load=installed,now=Date.now,exists=isFile}={}){
 let cached={at:-Infinity,rows:[]},pending;
 async function rows(){
  const t=now();
  if(t-cached.at<45_000)return cached.rows;
  if(!pending)pending=Promise.resolve().then(load).then(value=>{
   if(!Array.isArray(value)||value.length>1024)throw Error('Malformed skill catalog');
   const rows=value.filter(v=>typeof v?.name==='string'&&validName.test(v.name)&&fullSkillPath(v.path))
    .map(v=>({name:v.name.toLowerCase(),path:v.path}));
   cached={at:t,rows};return rows;
  }).catch(()=>{cached={at:t-37_000,rows:[]};return [];}).finally(()=>{pending=null;});
  return pending;
 }
 const index=async()=>{
  const map=new Map();
  for(const row of await rows()){
   const values=map.get(row.name)??new Set();values.add(row.path);map.set(row.name,values);
  }
  return map;
 };
 return {
  async list(){return [...await index()].filter(([,paths])=>paths.size===1&&exists([...paths][0])).map(([n])=>n).sort().slice(0,256);},
  async expand(text){
   const command=slashSkill(text);if(!command)return null;
   const paths=(await index()).get(command.name);
   if(paths?.size!==1)return null;
   const [skillPath]=paths;
   if(!exists(skillPath))return null;
   return `【user require use skill (${skillPath})】${command.task?'\n'+command.task:''}`;
  },
 };
}
