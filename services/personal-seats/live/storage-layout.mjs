// Move only typed stored attachment paths; never rewrite owner or worker message text.
import path from 'node:path';
import {fileURLToPath} from 'node:url';
const generated=/^[a-f0-9]{48}\.upload$/;
export const attachmentDir=stateDir=>path.join(stateDir,'uploads');
export function rebaseStoredUploads(data,from,to,reverse=false){
 const old=reverse?attachmentDir(from):path.join(from,'owner-uploads');
 const next=reverse?path.join(to,'owner-uploads'):attachmentDir(to);
 let count=0;
 function visit(row){
  if(!row||typeof row!=='object')return;
  if(Array.isArray(row)){for(const part of row)visit(part);return;}
  if(Object.hasOwn(row,'localPath')&&typeof row.localPath==='string'&&path.dirname(row.localPath)===old&&
     generated.test(path.basename(row.localPath))&&typeof row.name==='string'&&Number.isInteger(row.size)&&
     Number.isInteger(row.expiresAt)&&typeof row.sha256==='string'&&/^[a-f0-9]{64}$/.test(row.sha256)){
   row.localPath=path.join(next,path.basename(row.localPath));count++;
  }
  for(const value of Object.values(row))if(value&&typeof value==='object')visit(value);
 }
 visit(data);return count;
}
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 const [from,to,...rest]=process.argv.slice(2);
 if(!path.isAbsolute(from??'')||!path.isAbsolute(to??'')||from===to||rest.length>1||rest.length&&rest[0]!=='--reverse')throw Error('Expected two absolute state roots and optional --reverse');
 const chunks=[];let n=0;
 for await(const data of process.stdin){n+=data.length;if(n>16*1024*1024)throw Error('State file exceeds storage limit');chunks.push(data);}
 const data=JSON.parse(Buffer.concat(chunks).toString('utf8'));
 if(!Array.isArray(data.seats))throw Error('Not a Neos history ledger');
 rebaseStoredUploads(data,from,to,rest[0]==='--reverse');
 process.stdout.write(JSON.stringify(data));
}
