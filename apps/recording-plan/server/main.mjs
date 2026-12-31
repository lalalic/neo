// The plan and the takes belong to the native recorder in Neo.app (screen,
// camera, microphone and the prompt panel). This service is the page's side,
// and it collects the plan files (.rp.json) kept in the Neo Projects folder.
import { fileRoutes } from '#files';
import { FileReply, native, serve } from '#service';

const plan = (operation, input, timeout) => native('recording-plan', operation, input, timeout);
/** What the list shows of one plan file. */
const summarize = data => ({
  title: typeof data.title === 'string' ? data.title : null,
  tour_id: typeof data.tour_id === 'string' ? data.tour_id : null,
  language: typeof data.language === 'string' ? data.language : null,
  shots: Array.isArray(data.shots) ? data.shots.length : 0,
});
serve({
  'GET api/status': () => plan('status'),
  'POST api/command': ({ body }) => plan('command', body, 120_000),
  // Only footage and takes of the open plan have an id.
  'GET media': async ({ id }) => new FileReply((await plan('media', { id }, 120_000)).path),
  ...fileRoutes({ summarize }),
}, { limit: 256_000 });
