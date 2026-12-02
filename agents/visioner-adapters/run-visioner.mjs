/** Shared executable Visioner. Projects own input scope, transfer authorization,
 * domain context, review and project-specific output contracts. Markcut owns
 * perception, segmentation, normalization and source preparation. No provider fallback on failure.
 */
import { existsSync, readdirSync, statSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { IMAGE_EXTS, VIDEO_EXTS } from './media-types.mjs';

const quote = s => "'" + String(s).replaceAll("'", "'\\''") + "'";
const modulePath = name => fileURLToPath(new URL(name, import.meta.url));
export function resolveMarkcutProfile(name) {
  if (!['prototype','product','product-bailian','product-elevenlabs'].includes(name)) throw Error('Unknown Neo Markcut profile: '+name);
  return modulePath('./profiles/'+name+'.json');
}

// Explicit caller adapters are compatibility overrides, not a second default.
function customInferenceArgs({adapterCommand, agentCommand}) {
  const args=[];
  if(adapterCommand!==undefined){
    if (!Array.isArray(adapterCommand) || !adapterCommand.length || adapterCommand.some(s=>typeof s!=='string'||!s.trim())) throw Error('Invalid Visioner adapterCommand');
    const command=adapterCommand.map(quote).join(' ');
    args.push('--itt',command+' --input {input} --prompt {prompt_quoted}',
      '--vtt',command+' --input {input} --prompt {prompt_quoted} --sample-interval {sample_interval}');
  }
  if(agentCommand!==undefined){
    if(typeof agentCommand!=='string'||!agentCommand.trim())throw Error('Invalid Visioner agentCommand');
    args.push('--agent',agentCommand);
  }
  return args;
}

export async function runVisioner({folder, execute, cli=['markcut'], contextText='', customInstructions={}, allowInference=true,
  adapterCommand, agentCommand, profile, inputQuality}) {
  // Explicit local adapters remain a deliberate offline route, not a cloud fallback.
  const implicitProfile = profile === undefined;
  if (implicitProfile) profile = adapterCommand!==undefined && agentCommand!==undefined ? 'product' : 'product-bailian';
  if(!['product','product-bailian'].includes(profile))throw Error('Visioner requires the product or product-bailian Markcut profile');
  if(profile==='product-bailian' && (adapterCommand!==undefined || agentCommand!==undefined))
    throw Error('Bailian requires unmodified adapters; select product for custom adapters');
  if(inputQuality!==undefined&&!['low','medium','high','original'].includes(inputQuality))throw Error('Invalid Visioner inputQuality');
  const qualityArgs=inputQuality===undefined?[]:['--input-quality',inputQuality];
  const profileArgs=['--profile',resolveMarkcutProfile(profile)];
  const files = readdirSync(folder).filter(file=>
    [...IMAGE_EXTS,...VIDEO_EXTS].includes(extname(file).toLowerCase()) && statSync(join(folder,file)).isFile()).sort();
  if (!files.length) throw Error('Media folder has no images or videos');
  const path = join(folder,'metadata.json');
  const read = async () => {try{return JSON.parse(await readFile(path,'utf8'))}catch{return {}}};
  const validSpeech = (perception, evidenceProfile) => {
    if (evidenceProfile!=='product-bailian') return true;
    if (perception.speechStatus==='no-audio') return perception.subtitle===null;
    if (!['supplied','transcribed'].includes(perception.speechStatus) || typeof perception.subtitle!=='string') return false;
    return /^(?:\.normalized\/)?[^/]+\.vtt$/.test(perception.subtitle) && existsSync(join(folder,perception.subtitle));
  };
  const complete = (metadata, allowExistingProfile=implicitProfile) => files.every(file=>{
    const item=metadata[file];
    const evidenceProfile = item?._visionProfile === 'product-bailian' ? 'product-bailian' : 'product';
    return (inputQuality===undefined||item?._visionInputQuality===inputQuality) && (allowExistingProfile || evidenceProfile===profile) && typeof item?.perception?.desc==='string' && !!item.perception.desc.trim() &&
      (!VIDEO_EXTS.has(extname(file).toLowerCase()) || (item.perception.segments &&
        typeof item.perception.segments==='object'&&!Array.isArray(item.perception.segments)&& validSpeech(item.perception,evidenceProfile)));
  });
  // A legacy perception cache without the full Vision preparation receipt
  // must go through Markcut once; never reimplement preparation here.
  const prepared = metadata => files.every(file=>
    ['upright','corrected','uncertain'].includes(metadata[file]?.orientation?.status));
  const normalized = metadata => files.every(file=>{
    const item=metadata[file];
    return item && (inputQuality===undefined||item._normalizedQuality===inputQuality) && Object.hasOwn(item,'normalized') && (item.normalized===null ||
      (typeof item.normalized==='string' && item.normalized.startsWith('.normalized/') &&
        !item.normalized.slice('.normalized/'.length).includes('/') && existsSync(join(folder,item.normalized))));
  });
  if(!Array.isArray(cli)||!cli.length||cli.some(s=>typeof s!=='string'))throw Error('Invalid Markcut CLI');
  if(typeof execute!=='function')throw Error('Visioner requires Markcut command runner');
  let metadata=await read(), invoked=false, inferred=false;
  if(!complete(metadata)||!prepared(metadata)){
    if(!allowInference)throw Error('Vision metadata requires perception and inference was disabled');
    const args=[...cli,'vision',folder];
    // Legacy contextText is segmentation-only, never shared perception context.
    const scoped={...customInstructions};
    if(contextText){if(scoped.segment)throw Error('Duplicate segmentation instructions');scoped.segment=contextText;}
    for(const [scope,value] of Object.entries(scoped)){
      if(!['itt','vtt','segment'].includes(scope)||typeof value!=='string'||!value.trim()||Array.from(value).length>500)throw Error('Invalid scoped Vision instruction (max 500 characters per capability)');
      args.push('--'+scope+'-instruct',value);
    }
    await execute([...args,...qualityArgs,...profileArgs,...customInferenceArgs({adapterCommand,agentCommand})]);
    invoked=true;inferred=true;metadata=await read();
  }
  if(!normalized(metadata)){
    await execute([...cli,'vision',folder,'--normalize-only',...qualityArgs,...profileArgs]);
    invoked=true;metadata=await read();
  }
  if(!complete(metadata, implicitProfile && !inferred))throw Error('Markcut Vision metadata incomplete: missing source descriptions or segments');
  if(!prepared(metadata))throw Error('Markcut Vision source preparation incomplete');
  if(inputQuality!==undefined&&!normalized(metadata))throw Error('Markcut Vision requested quality proxy incomplete');
  return {path,metadata,markcut:{invoked,reused:!invoked}};
}
