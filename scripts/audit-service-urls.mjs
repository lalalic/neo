#!/usr/bin/env node
// Deliberately narrow, fail-closed checks of active production-facing URL
// consumers. Negative tests and immutable historical release evidence are not
// subject to automatic source rewrites. Run from Neo checkout on Neo Master.
import fs from "node:fs";
import path from "node:path";
import {homedir} from "node:os";
const root=path.resolve(process.env.NEO_WORKSPACE_ROOT||path.join(homedir(),"Workspace"));
const rules=[
 ["neo","wrangler.neo-homepage.json",["neo.qili2.com","\"workers_dev\": false"],["neo-origin.qili2.com","my.neo.qili2.com","NEO_TUNNEL_ORIGIN"]],
 ["neo","website-worker.mjs",["neo.qili2.com"],["neo-origin.qili2.com","my.neo.qili2.com","NEO_TUNNEL_ORIGIN"]],
 ["neo","crates/neo-cli/src/mcp_token.rs",["https://my.neo.qili2.com"],["https://neo.qili2.com/mcp"]],
 ["neox","Neox/App/RemoteMCPClient.swift",["https://my.neo.qili2.com/mcp"],[]],
 ["neox","Neox/App/NeoxApp.swift",["Neo Master now uses my.neo.qili2.com"],["Neo Master now uses neo.qili2.com"]],
 ["neox","mac/NeoY/Sources/NeoY/DeploymentSettings.swift",["my.neo.qili2.com"],[]],
 ["neox","mac/NeoY/Sources/NeoY/SetupView.swift",["Hostname, e.g. my.neo.qili2.com"],["Hostname, e.g. neo.qili2.com"]],
 ["family-tutor","cloudflare/discord-setup-worker/wrangler.toml",["https://my.neo.qili2.com/mcp"],["https://neo.qili2.com/mcp"]],
 ["family-tutor","services/discord-gateway-relay/relay.mjs",["https://my.neo.qili2.com/mcp"],["https://neo.qili2.com/mcp"]],
 ["toyalive","ToyAlive/Features/Toys/ToyModelLibraryService.swift",["https://my.neo.qili2.com/files/"],["https://neo.qili2.com/files/"]],
 ["markcut","examples/mcp-preview-review/video-a-v4.md",["https://my.neo.qili2.com/files/"],["https://neo.qili2.com/files/"]],
 ["webhelm-actions","platforms/muse/manifest.yaml",["https://my.neo.qili2.com/mcp"],["https://neo.qili2.com/mcp"]],
 ["webhelm-actions","scripts/test-neo-helpers-local.mjs",["isControllingNeoDeployment"],["deployment.publicHostname==='neo.qili2.com'"]],
 ["webhelm","runtime/extension/commerce-config.mjs",["https://api.qili2.com/commerce"],["https://webhelm-commerce-production."]],
 ["webhelm","runtime/extension/idle-external.mjs",["STATS_PATH","ADS_ASSIGN_PATH"],["path === \"/api/v3/apps/webhelm/stats\""]],
 ["webhelm","runtime/installation-stats.mjs",["https://api.qili2.com/commerce/v3/apps/webhelm/stats"],[]],
 ["qili-cloud","services/commerce/wrangler.production.jsonc",["api.qili2.com/commerce/*","https://api.qili2.com/commerce","\"workers_dev\": false"],["webhelm-commerce-production.lalalic-48f.workers.dev"]],
 ["qili-cloud","services/commerce/wrangler.jsonc",["staging.api.qili2.com","https://staging.api.qili2.com/commerce","\"workers_dev\": false"],["webhelm-commerce-v2-staging.lalalic-48f.workers.dev"]],
 ["team-mate","webpack.config.js",["https://api.qili2.com/entitlement"],["https://stripe.qili2.com"]]
];
let failures=0,checked=0;
for(const [repo,relative,expected,forbidden] of rules){
 const file=path.join(root,repo,relative);
 if(!fs.existsSync(file)){failures++;console.error("FAIL missing source",repo+"/"+relative);continue}
 const source=fs.readFileSync(file,"utf8");checked++;
 const problems=[...expected.filter(x=>!source.includes(x)).map(x=>"missing "+x),
                 ...forbidden.filter(x=>source.includes(x)).map(x=>"retired "+x)];
 if(problems.length){failures++;console.error("FAIL",repo+"/"+relative,problems.join("; "))}
}
console.log(JSON.stringify({status:failures?"failed":"pass",checked,failures,repositories:new Set(rules.map(r=>r[0])).size}));
if(failures)process.exitCode=1;
