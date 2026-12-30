// Every action on the page as a WebMCP tool (doodle_order_*), and as
// window.neoDoodleOrder for WebHelm. Tools give no new authority.
import { command, getStatus, guestLink } from './store.mjs';

const S = { type: 'string' }, ep = { episode_id: S }, vid = { episode_id: S, video_id: S }, fields = { title: S, brief: S, items: { type: 'array', items: S }, reward: { type: 'number' }, due: { type: 'string', description: 'YYYY-MM-DD' }, owner_note: S };
const TOOLS = [
  ['create_series', 'Create a series with its episodes as unsent orders.', { title: S, logline: S, episodes: { type: 'array', items: { type: 'object', properties: fields } } }, ['title']],
  ['add_episode', 'Add one unsent order to a series.', { series_id: S, ...fields }, ['series_id', 'title']],
  ['update_episode', 'Replace the text, steps, due date and reward of an order not handed in yet.', { ...ep, ...fields }, ['episode_id', 'title']],
  ['delete_episode', 'Delete an unsent order.', ep, ['episode_id'], 1], ['send_order', 'Show an order to the artist. At most 2 open.', ep, ['episode_id'], 1],
  ['accept_art', 'Accept handed-in art. Only when the owner asked.', ep, ['episode_id'], 1], ['ask_change', 'Ask for the one allowed change.', { ...ep, note: S }, ['episode_id', 'note'], 1],
  ['mark_paid', 'Record that the owner already paid the artist. Moves no money.', ep, ['episode_id'], 1],
  ['set_video', 'Attach a finished mp4/mov from this Mac for review.', { ...vid, path: S }, ['episode_id', 'video_id', 'path']],
  ['update_video', 'Set the video title, description and planned day.', { ...vid, title: S, desc: S, publish_on: S }, ['episode_id', 'video_id', 'title']],
  ['approve_video', 'Record the owner\'s approval after they watched it. Never decide this for them.', vid, ['episode_id', 'video_id'], 1], ['return_video', 'Send a video back with a reason.', { ...vid, note: S }, ['episode_id', 'video_id', 'note']],
  ['upload_private', 'Upload an approved video as PRIVATE. Needs the owner\'s confirmation for this video. Never retried automatically.', { ...vid, confirm: { type: 'boolean' } }, ['episode_id', 'video_id', 'confirm'], 1],
  ['resolve_upload', 'Record what the owner found in Studio after an uncertain upload.', { ...vid, post_url: S }, ['episode_id', 'video_id'], 1],
  ['set_channel', 'Set the YouTube channel ID uploads must match.', { channel_id: S }, ['channel_id'], 1], ['check_browser', 'Read-only check of the signed-in YouTube Studio.', {}, []],
  ['read_channel', 'Read visible Shorts or comments. Never replies.', { mode: { type: 'string', enum: ['posts', 'comments'] } }, ['mode']],
  ['new_artist_link', 'Make the artist\'s private link; the former one stops working.', {}, [], 1], ['revoke_artist_link', 'Close the artist\'s link.', {}, [], 1],
];
const HOST = { new_artist_link: () => guestLink('new'), revoke_artist_link: () => guestLink('revoke') };
const api = { status: getStatus, ...Object.fromEntries(TOOLS.map(([n]) => [n, HOST[n] || (args => command(n, args || {}))])) };
window.neoDoodleOrder = api;
function register() {
  const mc = document.modelContext || navigator.modelContext;
  if (!mc?.registerTool) return false;
  for (const [n, description, properties, required, big] of [['status', 'Read series, orders, videos and browser state.', {}, [], 0], ...TOOLS]) {
    try {
      const done = mc.registerTool({ name: 'doodle_order_' + n, description, inputSchema: { type: 'object', properties, required, additionalProperties: false }, annotations: n === 'status' ? { readOnlyHint: true } : big ? { consequentialHint: true } : {}, async execute(args) { try { return { content: [{ type: 'text', text: JSON.stringify(await api[n](args)) }] }; } catch (e) { return { isError: true, content: [{ type: 'text', text: e.message }] }; } } });
      done?.catch?.(() => {});
    } catch {}
  }
  return true;
}
if (!register()) { let n = 0; const id = setInterval(() => { if (register() || ++n > 20) clearInterval(id); }, 500); }
