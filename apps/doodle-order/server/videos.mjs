// Review of the videos made from an order.
// Video: todo -> review -> approved -> uploading -> uploaded | unverified.
import { day, episodeIn, text, videoIn } from './db.mjs';
import { fail } from './errors.mjs';
import { importVideo } from './media.mjs';

const editable = v => { if (!['todo', 'review', 'approved'].includes(v.status)) fail('这条视频已经开始上传，不能再改'); };
/** Art may appear in public only once it is accepted and the artist said yes. */
export function mustBePublishable(e) {
  if (e.status !== 'accepted') fail('先验收她的画');
  if (e.mayPublish !== true) fail('她还没有同意公开这张画');
}
export async function setVideo(db, id, video, source) {
  editable(videoIn(db.state, id, video));
  const file = await importVideo(db, id, String(source ?? ''));
  editable(videoIn(db.state, id, video));
  db.commit(s => { Object.assign(videoIn(s, id, video), { file, status: 'review', note: null }); });
}
export function updateVideo(db, id, video, { title, desc, publish_on }) {
  editable(videoIn(db.state, id, video));
  const next = { title: text(title, 100, '视频标题', true), desc: text(desc, 4000, '视频描述'), publishOn: day(publish_on) };
  db.commit(s => {
    const v = videoIn(s, id, video);
    // Approval covers the exact words, so an edit needs a new look.
    if (v.status === 'approved' && (v.title !== next.title || v.desc !== next.desc)) v.status = 'review';
    Object.assign(v, next);
  });
}
export function approveVideo(db, id, video) {
  mustBePublishable(episodeIn(db.state, id));
  if (videoIn(db.state, id, video).status !== 'review') fail('没有等待审核的视频');
  db.commit(s => { Object.assign(videoIn(s, id, video), { status: 'approved', note: null }); });
}
export function returnVideo(db, id, video, reason) {
  if (!['review', 'approved'].includes(videoIn(db.state, id, video).status)) fail('没有可退回的视频');
  const note = text(reason, 300, '退回原因', true);
  db.commit(s => { Object.assign(videoIn(s, id, video), { status: 'todo', note }); });
}
/** The owner looked in YouTube Studio after an uncertain upload. */
export function resolveUpload(db, id, video, postURL) {
  if (videoIn(db.state, id, video).status !== 'unverified') fail('这条视频不需要核实');
  if (postURL && !/^https:\/\/(youtu\.be|([a-z0-9-]+\.)*youtube\.com)\//.test(postURL)) fail('请填 YouTube 链接');
  db.commit(s => { Object.assign(videoIn(s, id, video), postURL ? { status: 'uploaded', postURL, note: null } : { status: 'review', postURL: null, note: '已核实没有传上去，请重新审核' }); });
}
