import fs from 'node:fs';
import path from 'node:path';

const [node,portText,out]=process.argv.slice(2);
const port=Number(portText);
if(!/^[a-z0-9][a-z0-9-]{0,39}$/.test(node??'')||!Number.isInteger(port)||port<1024||port>65535||!path.isAbsolute(out??''))
  throw new Error('Usage: node launcher/render.mjs NODE_ID PORT ABSOLUTE_HTML_PATH');
const document=`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="referrer" content="no-referrer"><title>Open Dots · ${node}</title></head>
<body><main><h1>Dots · ${node}</h1><p>Open this launcher in a browser running on the named Neo node. Agent chats and controls are not served by this File Server.</p><p><a href="http://127.0.0.1:${port}/?node=${node}" rel="noreferrer">Open on ${node}</a></p></main></body></html>
`;
fs.writeFileSync(out,document,{flag:'wx'});
