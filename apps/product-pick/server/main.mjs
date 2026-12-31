import { dataFolder, serve } from '#service';
import { store } from './store.mjs';

const picks = store(dataFolder());
serve({ 'GET api/status': () => picks.status(), 'POST api/command': ({ body }) => picks.command(body) }, { limit: 64_000 });
