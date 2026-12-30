// The plan and the takes belong to the native recorder in Neo.app (screen,
// camera, microphone and the prompt panel). This service is the page's side.
import { FileReply, native, serve } from '#service';

const plan = (operation, input, timeout) => native('recording-plan', operation, input, timeout);
serve({
  'GET api/status': () => plan('status'),
  'POST api/command': ({ body }) => plan('command', body, 120_000),
  // Only footage and takes of the open plan have an id.
  'GET media': async ({ id }) => new FileReply((await plan('media', { id }, 120_000)).path),
}, { limit: 256_000 });
