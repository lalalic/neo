// Runs on the Neo Master owner's terminal only. Never echo or accept password argv.
import fs from 'node:fs';
import path from 'node:path';
import {randomBytes,scryptSync} from 'node:crypto';
const [dir,...rest]=process.argv.slice(2);
if(!path.isAbsolute(dir??'')||rest.length||!process.stdin.isTTY||!process.stdout.isTTY)throw Error('Run in a local terminal with only the private Dots directory');
const m=fs.lstatSync(dir);if(!m.isDirectory()||m.uid!==process.getuid()||(m.mode&0o077))throw Error('Unsafe private directory');
const read=label=>new Promise((resolve,reject)=>{
 process.stdout.write(label);const tty=process.stdin;let text='';
 const finish=(e)=>{tty.off('data',onData);tty.setRawMode(false);tty.pause();process.stdout.write('\n');if(e)reject(e);else resolve(text);};
 const onData=b=>{for(const ch of b.toString('utf8')){
  if(ch==='\x03'||ch==='\x04')return finish(Error('Cancelled'));
  if(ch==='\n'||ch==='\r')return finish();
  if(ch==='\x7f'||ch==='\b'){text=Array.from(text).slice(0,-1).join('');continue;}
  if(ch>=' '&&Buffer.byteLength(text+ch)<=512)text+=ch;
 }};
 tty.setRawMode(true);tty.resume();tty.on('data',onData);
});
let pass=await read('New Dots password (at least 24 characters; use a password manager): ');
if(pass.length<24||Buffer.byteLength(pass)>512)throw Error('Use at least 24 high-entropy characters');
if(pass!==await read('Confirm Dots password: '))throw Error('Passwords did not match');
const salt=randomBytes(32),hash=scryptSync(pass,salt,64,{N:32768,r:8,p:1,maxmem:67108864});
pass='';
const tmp=path.join(dir,'.dots-password-'+randomBytes(16).toString('hex'));
try{
 const fd=fs.openSync(tmp,'wx',0o600);
 try{fs.writeFileSync(fd,JSON.stringify({v:1,salt:salt.toString('hex'),hash:hash.toString('hex')}));fs.fsyncSync(fd);}
 finally{fs.closeSync(fd);}
 fs.renameSync(tmp,path.join(dir,'dots-password.json'));
 console.log('Dots password saved. All previous remote sessions are invalid.');
}finally{fs.rmSync(tmp,{force:true});}
