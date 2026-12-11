// Owner-authorized one-time device enrollment. Only the Cloudflare Worker
// invokes these Durable Object operations; no public registry routes exist.
const hex64 = value => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);
const labelPattern = /^[a-z][a-z0-9-]{0,23}$/;
const now = () => Date.now();
const reply = (value, status=200) => Response.json(value, {status, headers:{'cache-control':'no-store'}});
const reject = (status, error) => reply({error}, status);
const randomHex = () => [...crypto.getRandomValues(new Uint8Array(32))].map(v=>v.toString(16).padStart(2,'0')).join('');
export const sha256 = async value => [...new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(value)))].map(v=>v.toString(16).padStart(2,'0')).join('');

export function enrollmentAdmins(env) {
 const value = JSON.parse(env.DECISION_ENROLL_ADMINS ?? '{}');
 if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error('bad_enrollment_admin_config');
 for (const [digest, record] of Object.entries(value)) {
  if (!hex64(digest) || !record || !labelPattern.test(record.owner ?? '') ||
      !Number.isSafeInteger(record.maxDevices) || record.maxDevices < 1 || record.maxDevices > 32)
   throw Error('bad_enrollment_admin_config');
 }
 return value;
}

// Durable Object internal operations. The outer Worker authenticates admin
// requests before invoking /invite, /revoke, or /list.
export async function registryStorageFetch(storage, req) {
 const pathname = req.headers.get('X-Neo-Registry-Op') ?? new URL(req.url).pathname;
 if (pathname === '/registry/get' && req.method === 'POST') {
  const {hash} = await req.json();
  if (!hex64(hash)) return reject(400,'bad_hash');
  return reply({client:await storage.get('client:'+hash) ?? null});
 }
 if (pathname === '/registry/invite' && req.method === 'POST') {
  const {owner,label,maxDevices} = await req.json();
  if (!labelPattern.test(owner)||!labelPattern.test(label)||
      !Number.isSafeInteger(maxDevices)||maxDevices<1||maxDevices>32)
   return reject(400,'bad_invitation');
  const id = owner+'-'+label;
  if (id.length>64) return reject(400,'bad_label');
  const ticket = randomHex(), ticketHash = await sha256(ticket);
  const result = await storage.transaction(async tx => {
   const day = new Date().toISOString().slice(0,10);
   const limitKey='invite-limit:'+owner;
   let limit=await tx.get(limitKey);
   if (limit?.day!==day) limit={day,count:0};
   if(limit.count>=24) return {error:'daily_invite_limit',status:429};
   const labels=await tx.get('labels:'+owner) ?? {};
   if (Object.keys(labels).length>=maxDevices) return {error:'device_limit',status:429};
   if (labels[label]) return {error:'already_enrolled',status:409};
   limit.count++;
   await tx.put(limitKey,limit);
   await tx.put('ticket:'+ticketHash,{owner,label,id,maxDevices,expires:now()+600000,usedHash:null});
   return {ok:true};
  });
  if(result.error) return reject(result.status,result.error);
  return reply({invite:ticket,expires_in:600,label});
 }
 if (pathname === '/registry/claim' && req.method === 'POST') {
  const {invite,keyHash} = await req.json();
  if(!hex64(invite)||!hex64(keyHash)) return reject(400,'invalid_claim');
  const ticketHash = await sha256(invite);
  const result=await storage.transaction(async tx=>{
   const record=await tx.get('ticket:'+ticketHash);
   if (!record || record.expires<=now()) return {error:'invalid_or_expired_invite',status:401};
   if(record.usedHash) {
    const current=await tx.get('client:'+keyHash);
    return record.usedHash===keyHash && current?.id===record.id
     ? {id:record.id,label:record.label}
     : {error:'already_claimed_or_revoked',status:409};
   }
   const labels=await tx.get('labels:'+record.owner) ?? {};
   if(labels[record.label]) return {error:'already_enrolled',status:409};
   if(Object.keys(labels).length>=record.maxDevices) return {error:'device_limit',status:429};
   if(await tx.get('client:'+keyHash)) return {error:'duplicate_identity',status:409};
   const client={id:record.id,owner:record.owner,label:record.label,scopes:['sprite','relay']};
   labels[record.label]=keyHash;
   record.usedHash=keyHash;
   await tx.put('client:'+keyHash,client);
   await tx.put('labels:'+record.owner,labels);
   await tx.put('ticket:'+ticketHash,record);
   return {id:record.id,label:record.label};
  });
  return result.error?reject(result.status,result.error):reply({enrolled:true,id:result.id,label:result.label});
 }
 if (pathname === '/registry/list' && req.method === 'POST') {
  const {owner}=await req.json();
  if(!labelPattern.test(owner)) return reject(400,'invalid_owner');
  const labels=await storage.get('labels:'+owner) ?? {};
  return reply({devices:Object.keys(labels).sort()});
 }
 if (pathname === '/registry/revoke' && req.method === 'POST') {
  const {owner,label}=await req.json();
  if(!labelPattern.test(owner)||!labelPattern.test(label))return reject(400,'invalid_target');
  const result=await storage.transaction(async tx=>{
   const labels=await tx.get('labels:'+owner) ?? {};
   const hash=labels[label];
   if(!hash)return {error:'not_found',status:404};
   await tx.delete('client:'+hash);
   delete labels[label];
   await tx.put('labels:'+owner,labels);
   return {revoked:true,label};
  });
  return result.error?reject(result.status,result.error):reply(result);
 }
 return reject(404,'not_found');
}

export async function registeredClient(env,hash,staticClients) {
 if(!hex64(hash))return null;
 if(staticClients[hash])return staticClients[hash];
 if(!env.QUOTA)return null;
 const store=env.QUOTA.get(env.QUOTA.idFromName('global'));
 const response=await store.fetch('https://quota.internal/registry/get',{method:'POST',headers:{'X-Neo-Registry-Op':'/registry/get'},body:JSON.stringify({hash})});
 if(!response.ok)return null;
 return (await response.json()).client;
}
