// What each page may see and do. The owner and the artist have separate
// views and commands; Neo.app has already checked who is asking.
import * as browser from './browser.mjs';
import { fail } from './errors.mjs';
import { receiveArt, removeArt } from './media.mjs';
import * as orders from './orders.mjs';
import * as videos from './videos.mjs';

const art = e => e.art.map(a => ({ id: a.id, kind: a.kind, url: `media/${e.id}/${a.id}` }));
export function ownerView({ state, problem }) {
  return {
    series: state.series, channel_id: state.channelID, job: state.job, storage_error: problem,
    episodes: state.episodes.map(e => ({
      id: e.id, series_id: e.seriesID, number: e.number, title: e.title, brief: e.brief, owner_note: e.ownerNote, items: e.items, reward: e.reward,
      due: e.due, status: e.status, redo_note: e.redoNote, may_publish: e.mayPublish, paid: e.paid, art: art(e),
      videos: e.videos.map(v => ({ id: v.id, kind: v.kind, title: v.title, desc: v.desc, uses_ai: v.usesAI, status: v.status, publish_on: v.publishOn, post_url: v.postURL, note: v.note, media_url: v.file ? `media/${e.id}/${v.id}` : null })),
    })),
  };
}
/** Only what the artist needs: no owner notes, drafts, videos or numbers. */
export const artistView = ({ state }) => ({
  orders: orders.artistOrders(state).map(e => ({
    id: e.id, series: state.series.find(s => s.id === e.seriesID)?.title ?? '', number: e.number, title: e.title, brief: e.brief, items: e.items, reward: e.reward,
    due: e.due, status: e.status, redo_note: e.redoNote, may_publish: e.mayPublish, paid: e.paid, art: art(e),
  })),
});

/** Browser jobs go on after the reply; a failed save there must not end the server. */
const later = job => { job.catch(e => console.error('browser job:', e.message)); };
const OWNER = {
  create_series: (db, a) => ({ series_id: orders.createSeries(db, a) }),
  add_episode: (db, a) => ({ episode_id: orders.addEpisode(db, a.series_id, a) }),
  update_episode: (db, a) => orders.updateEpisode(db, a.episode_id, a),
  delete_episode: (db, a) => orders.deleteEpisode(db, a.episode_id),
  send_order: (db, a) => orders.sendOrder(db, a.episode_id),
  accept_art: (db, a) => orders.acceptArt(db, a.episode_id),
  ask_change: (db, a) => orders.askChange(db, a.episode_id, a.note),
  mark_paid: (db, a) => orders.markPaid(db, a.episode_id),
  set_video: (db, a) => videos.setVideo(db, a.episode_id, a.video_id, a.path),
  update_video: (db, a) => videos.updateVideo(db, a.episode_id, a.video_id, a),
  approve_video: (db, a) => videos.approveVideo(db, a.episode_id, a.video_id),
  return_video: (db, a) => videos.returnVideo(db, a.episode_id, a.video_id, a.note),
  resolve_upload: (db, a) => videos.resolveUpload(db, a.episode_id, a.video_id, a.post_url),
  set_channel: (db, a) => browser.setChannel(db, a.channel_id),
  check_browser: (db, _a, run) => later(browser.checkBrowser(db, run)),
  read_channel: (db, a, run) => later(browser.readChannel(db, a.mode, run)),
  upload_private: (db, a, run) => later(browser.uploadPrivate(db, a.episode_id, a.video_id, a.confirm, run)),
};
const ARTIST = {
  set_item: (db, a) => orders.setItem(db, a.order_id, a.item_id, a.done),
  set_may_publish: (db, a) => orders.setMayPublish(db, a.order_id, a.value),
  remove_art: (db, a) => removeArt(db, a.order_id, a.art_id),
  hand_in: (db, a) => orders.handIn(db, a.order_id),
};
export async function command(db, who, { command: name, args = {} }, run) {
  const table = who === 'owner' ? OWNER : ARTIST;
  if (typeof name !== 'string' || !Object.hasOwn(table, name) || typeof args !== 'object' || !args) fail(`Unknown command ${name}`);
  const extra = await table[name](db, args, run);
  return { ok: true, ...extra, status: who === 'owner' ? ownerView(db) : artistView(db) };
}
export function upload(db, headers, data) {
  const h = n => headers[`x-app-${n}`] ?? '';
  const done = receiveArt(db, { order: h('order'), upload: h('upload'), type: h('type'), offset: Number(h('offset') || NaN), total: Number(h('total') || NaN) }, data);
  return done ? { ok: true, status: artistView(db) } : { ok: true };
}
