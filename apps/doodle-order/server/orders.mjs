// Series, orders and the artist's own choices.
// Order: draft -> sent -> handed_in -> accepted (or back to sent, once).
import { day, episodeIn, newID, text } from './db.mjs';
import { fail } from './errors.mjs';

function build(draft, seriesID, number, oldItems = []) {
  const reward = draft.reward ?? 10, items = draft.items ?? [];
  if (typeof reward !== 'number' || !(reward >= 0 && reward <= 500)) fail('报酬要在 0 到 500 之间');
  if (!Array.isArray(items) || items.length > 12) fail('步骤最多 12 条');
  const title = text(draft.title, 80, '标题', true);
  const video = (kind, usesAI) => ({ id: newID('v'), kind, title: usesAI ? `${title}，动起来了` : title, desc: '', usesAI, file: null, status: 'todo', publishOn: null, postURL: null, attempt: null, note: null });
  return {
    id: newID('e'), seriesID, number, title, brief: text(draft.brief, 1200, '说明'), ownerNote: text(draft.owner_note, 600, '备注'),
    items: items.map(i => text(i, 160, '步骤')).filter(Boolean).map(t => oldItems.find(o => o.text === t) ?? { id: newID('i'), text: t, done: false }),
    reward, due: day(draft.due), status: 'draft', redoNote: null, mayPublish: null, paid: false, art: [],
    videos: [video('process', false), video('animation', true)],
  };
}

export function createSeries(db, { title, logline, episodes = [] }) {
  if (!Array.isArray(episodes) || episodes.length > 52) fail('一个系列最多 52 集');
  const series = { id: newID('s'), title: text(title, 80, '系列名', true), logline: text(logline, 400, '简介') };
  const built = episodes.map((e, i) => build(e, series.id, i + 1));
  db.commit(s => { s.series.push(series); s.episodes.push(...built); });
  return series.id;
}
export function addEpisode(db, seriesID, draft) {
  if (!db.state.series.some(s => s.id === seriesID)) fail('找不到这个系列');
  const last = Math.max(0, ...db.state.episodes.filter(e => e.seriesID === seriesID).map(e => e.number));
  const episode = build(draft, seriesID, last + 1);
  db.commit(s => { s.episodes.push(episode); });
  return episode.id;
}
export function updateEpisode(db, id, draft) {
  const old = episodeIn(db.state, id);
  if (!['draft', 'sent'].includes(old.status)) fail('已经交稿，不能再改要求');
  const { title, brief, ownerNote, items, reward, due } = build(draft, old.seriesID, old.number, old.items);
  if (old.status === 'sent' && reward < old.reward) fail('已经发给她的订单，报酬不能调低');
  db.commit(s => { Object.assign(episodeIn(s, id), { title, brief, ownerNote, items, reward, due }); });
}
export function deleteEpisode(db, id) {
  if (episodeIn(db.state, id).status !== 'draft') fail('只能删除还没发出的订单');
  db.commit(s => { s.episodes = s.episodes.filter(e => e.id !== id); });
}
export function sendOrder(db, id) {
  if (episodeIn(db.state, id).status !== 'draft') fail('这张订单已经发出');
  if (db.state.episodes.filter(e => e.status === 'sent').length >= 2) fail('她手上已有 2 张订单，等交稿后再发');
  db.commit(s => { episodeIn(s, id).status = 'sent'; });
}
const needsHandIn = e => { if (e.status !== 'handed_in') fail('还没有交稿'); };
export function acceptArt(db, id) {
  needsHandIn(episodeIn(db.state, id));
  db.commit(s => { episodeIn(s, id).status = 'accepted'; });
}
export function askChange(db, id, note) {
  const e = episodeIn(db.state, id);
  needsHandIn(e);
  if (e.redoNote) fail('每张订单最多请她改一次');
  const redoNote = text(note, 300, '修改意见', true);
  db.commit(s => { Object.assign(episodeIn(s, id), { status: 'sent', redoNote }); });
}
/** Records a payment the owner already made. Moves no money. */
export function markPaid(db, id) {
  if (!['handed_in', 'accepted'].includes(episodeIn(db.state, id).status)) fail('交稿后才能标记已付');
  db.commit(s => { episodeIn(s, id).paid = true; });
}

// The artist sees only orders that were sent, and edits only open ones.
export const artistOrders = state => state.episodes.filter(e => e.status !== 'draft');
export function artistOrder(state, id, open = true) {
  const e = artistOrders(state).find(x => x.id === id) ?? fail('找不到这张订单');
  if (open && e.status !== 'sent') fail('这张订单已经交了');
  return e;
}
export function setItem(db, id, item, done) {
  if (!artistOrder(db.state, id).items.some(i => i.id === item)) fail('找不到这一步');
  db.commit(s => { episodeIn(s, id).items.find(i => i.id === item).done = done === true; });
}
/** Her decision, changeable at any time. A no also pulls back approvals. */
export function setMayPublish(db, id, value) {
  if (typeof value !== 'boolean') fail('请选可以或不可以');
  artistOrder(db.state, id, false);
  db.commit(s => {
    const e = episodeIn(s, id);
    e.mayPublish = value;
    if (value) return;
    for (const v of e.videos) {
      if (v.status === 'approved') Object.assign(v, { status: 'review', note: '她改成了不公开' });
      else if (['uploading', 'uploaded', 'unverified'].includes(v.status)) v.note = TAKE_DOWN;
    }
  });
}
export const TAKE_DOWN = '她改成了不公开，请到 YouTube Studio 下架';
export function handIn(db, id) {
  const e = artistOrder(db.state, id);
  if (!e.art.some(a => a.kind === 'image')) fail('先上传你的画');
  if (e.mayPublish === null) fail('先选可不可以公开');
  db.commit(s => { episodeIn(s, id).status = 'handed_in'; });
}
