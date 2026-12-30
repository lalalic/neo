// Started by `neo app`. NEO_APP_RUN has the port and token, NEO_APP_DATA is ours.
import fs from 'node:fs';
import { recover } from './browser.mjs';
import { openDB } from './db.mjs';
import { createServer } from './http.mjs';

const { port, token } = JSON.parse(fs.readFileSync(process.env.NEO_APP_RUN, 'utf8'));
const db = openDB(process.env.NEO_APP_DATA);
recover(db);
createServer(db, { id: process.env.NEO_APP_ID, token }).listen(port, '127.0.0.1');
