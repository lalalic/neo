import { FileReply, serve } from '#service';
import { catalog, picture } from './atlas.mjs';
import { drawing } from './drawing.mjs';

const draw = action => ({ body }) => drawing(action, body);
serve({
  'GET api/catalog': () => catalog(),
  'GET media': ({ id }) => { const file = picture(id); return file && new FileReply(file); },
  'POST api/generate': draw('generate'), 'POST api/status': draw('status'), 'POST api/result': draw('result'),
}, { limit: 1_410_000 });
