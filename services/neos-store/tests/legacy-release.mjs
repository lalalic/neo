// Optional migration/rollback comparison against a separately retained release.
import assert from 'node:assert/strict';
import path from 'node:path';
import {pathToFileURL} from 'node:url';

export function legacyServer(explicit) {
 const server=explicit??process.env.NEO_DOTS_LEGACY_SERVER;
 assert.ok(server&&path.isAbsolute(server)&&path.basename(server)==='server.mjs',
  'pass an absolute archived server.mjs path or set NEO_DOTS_LEGACY_SERVER');
 return server;
}
export function legacyModule(name, server) {
 return import(pathToFileURL(path.join(path.dirname(legacyServer(server)),name)).href);
}
