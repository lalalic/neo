import { neoHome, serve } from '#service';
import { desk } from './desk.mjs';
import { Lab } from './lab.mjs';
import { loadMethods } from './methods.mjs';
import { Runs } from './runs.mjs';

// The lab keeps the folder it always had, with the owner's models and results.
const folder = process.env.NEO_DIGITAL_HUMAN_LAB || `${neoHome()}/data/app/digital-human`;
const lab = new Lab(folder), runs = new Runs(lab, loadMethods(folder)), page = desk(lab, runs);
runs.recover();
serve({ 'GET api/status': () => page.status(), 'POST api/command': ({ body }) => page.command(body), 'GET media': ({ id }) => page.media(id) }, { limit: 64_000 });
