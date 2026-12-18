import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import {rebaseStoredUploads,attachmentDir} from './storage-layout.mjs';
import {makeUploads,publicFiles} from './attachments.mjs';
const state=await fs.mkdtemp(path.join(os.tmpdir(),'dots-storage-test-'));
try{
 const old=path.join(state,'preview'),next=path.join(state,'dots');
 await fs.mkdir(old,{mode:0o700});
 await fs.mkdir(path.join(old,'owner-uploads'),{mode:0o700});
 const name='0'.repeat(48)+'.upload',legacy=path.join(old,'owner-uploads',name),detail={
  name:'portrait.png',size:3,localPath:legacy,sha256:'a'.repeat(64),expiresAt:Date.now()+60_000};
 await fs.writeFile(legacy,Buffer.from([4,8,9]),{mode:0o600});
 const raw={seats:[{pending:{result:{files:[{...detail}]}},messages:[{text:legacy,files:[{...detail}]},
  {files:[{...detail,localPath:'/different/'+name}]}],api:{input:legacy}}]};
 await fs.rename(old,next);
 await fs.rename(path.join(next,'owner-uploads'),attachmentDir(next));
 await fs.symlink('uploads',path.join(next,'owner-uploads'),'dir');
 await fs.symlink('dots',old,'dir');
 assert.equal(rebaseStoredUploads(raw,old,next),2);
 assert.equal(rebaseStoredUploads(raw,old,next),0);
 const [seat]=raw.seats,file=seat.messages[0].files[0];
 assert.equal(seat.messages[0].text,legacy);
 assert.equal(seat.api.input,legacy);
 assert.equal(seat.messages[1].files[0].localPath,'/different/'+name);
 assert.equal(seat.pending.result.files[0].localPath,file.localPath);
 const rollback=structuredClone(raw);assert.equal(rebaseStoredUploads(rollback,next,old,true),2);
 assert.equal(rollback.seats[0].messages[0].files[0].localPath,legacy);
 assert.deepEqual(await fs.readFile(file.localPath),await fs.readFile(legacy));
 assert.equal(Object.hasOwn(publicFiles([file])[0],'localPath'),false);
 const store=makeUploads(next);assert.equal(store.sweep(),3);
 const uploaded=store.save([{name:'new.txt',data:'dGVzdA=='}])[0];
 assert.equal(path.dirname(uploaded.localPath),attachmentDir(next));
 store.remove([file,uploaded]);assert.deepEqual(await fs.readdir(attachmentDir(next)),[]);
 console.log('PASS: new uploads path, persisted attachment tuples, unchanged message text, legacy read continuity and private purge');
}finally{await fs.rm(state,{recursive:true,force:true});}
