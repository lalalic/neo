import { serve } from '#service';
import * as concepts from './concepts.mjs';
import * as models from './models.mjs';

const routes = {};
const add = (area, source, names) => { for (const name of names) routes[`POST api/${area}/${name}`] = ({ body }) => source[name](body); };
add('concepts', concepts, ['generate', 'status', 'approve', 'cancel']);
add('gnm', models, ['start', 'status', 'mesh', 'cancel']);
add('appearance', models.appearance, ['status', 'apply', 'revert']);
serve(routes, { limit: 1_410_000 });
