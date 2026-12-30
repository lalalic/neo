// One function per tab. Each returns what to show for the current data.
import { btn, h, money, toast } from './dom.mjs';
import { addEpisode, ask, editEpisode, firstSeason, form, newSeries } from './forms.mjs';
import { SEASON } from './season.mjs';
import { act, command, guestLink, store } from './store.mjs';

export const ui = { tab: 'today', link: null };
const ORDER = { draft: '未发出', sent: '她在画', handed_in: '等你验收', accepted: '已验收' };
const VIDEO = { todo: '待制作', review: '等你审片', approved: '可以上传', uploading: '正在上传', uploaded: '已不公开上传', unverified: '需要核实' };
const KIND = { process: '画画过程', animation: 'AI 动画' };
const seriesOf = e => store.state.series.find(s => s.id === e.series_id)?.title || '';
const name = e => `第 ${e.number} 集 · ${e.title}`;
export const allVideos = () => store.state.episodes.flatMap(e => e.videos.map(v => ({ e, v })));

const artRow = e => e.art.length > 0 && h('div', { class: 'art' }, e.art.map(a => a.kind === 'image' ? h('img', { src: a.url, alt: `${e.title}的画稿` }) : h('video', { src: a.url, controls: true, preload: 'metadata' })));
const publish = e => e.may_publish === true ? '她同意公开' : e.may_publish === false ? '她选择不公开' : '她还没选是否公开';
function row(e, buttons, extra) {
  return h('div', { class: 'row' }, h('div', { class: 'grow' }, h('h3', {}, name(e)), h('p', { class: 'muted' }, [seriesOf(e), e.due && `${e.due} 交稿`, money(e.reward) + (e.paid ? ' 已付' : '')].filter(Boolean).join(' · ')), extra), h('span', { class: 'state' + (e.status === 'handed_in' ? ' warn' : '') }, ORDER[e.status]), h('div', { class: 'actions' }, buttons));
}
function acceptance(e) {
  return row(e, [btn('验收', () => act('accept_art', { episode_id: e.id }, '已验收'), true), !e.redo_note && btn('请她改一处', () => ask('请她改一处', '只写一条，具体一点', '发给她', note => command('ask_change', { episode_id: e.id, note })))], [artRow(e), h('p', {}, publish(e))]);
}
function videoRow({ e, v }, player) {
  const ids = { episode_id: e.id, video_id: v.id }, ready = e.status === 'accepted' && e.may_publish === true;
  const why = e.status !== 'accepted' ? '等她的画验收后才能审核' : e.may_publish !== true ? publish(e) : '';
  const actions = [
    ['todo', 'review', 'approved'].includes(v.status) && btn(v.media_url ? '换文件' : '放入视频', () => form('放入视频', [['path', '这台 Mac 上的文件路径（mp4 或 mov）', '']], '放入', x => command('set_video', { ...ids, path: x.path }))),
    ['todo', 'review', 'approved'].includes(v.status) && btn('标题和日期', () => form('标题和日期', [['title', '标题', v.title], ['desc', '描述', v.desc, 'area'], ['publish_on', '计划公开日', v.publish_on, 'date']], '保存', x => command('update_video', { ...ids, ...x }))),
    v.status === 'review' && btn('通过', () => act('approve_video', ids, '已通过'), true, !ready),
    ['review', 'approved'].includes(v.status) && btn('退回', () => ask('退回这条视频', '要改什么', '退回', note => command('return_video', { ...ids, note }))),
    v.status === 'approved' && btn('不公开上传', () => { if (confirm(`把《${v.title}》以“不公开”方式上传到频道 ${store.state.channel_id || '（未填）'}？`)) act('upload_private', { ...ids, confirm: true }, '浏览器开始上传'); }, true, !ready || !store.state.channel_id || store.state.job?.running),
    v.status === 'unverified' && btn('我核实过了', () => form('核实上传结果', [['post_url', 'YouTube 链接（确认没传上去就留空）', v.post_url]], '保存', x => command('resolve_upload', { ...ids, ...x })), true),
  ];
  return h('div', { class: 'row' }, player && v.media_url && h('video', { class: 'review', src: v.media_url, controls: true, preload: 'metadata' }), h('div', { class: 'grow' }, h('h3', {}, v.title), h('p', { class: 'muted' }, [name(e), KIND[v.kind], v.publish_on && `计划 ${v.publish_on} 公开`].filter(Boolean).join(' · ')), v.note && h('p', { class: 'warn' }, v.note), v.media_url && why && h('p', { class: 'warn' }, why), v.status === 'approved' && !store.state.channel_id && h('p', { class: 'warn' }, '先在“浏览器”里填频道 ID'), v.post_url && h('a', { href: v.post_url, target: '_blank', rel: 'noreferrer' }, '在 YouTube 打开')), h('span', { class: 'state' + (['review', 'unverified'].includes(v.status) ? ' warn' : '') }, VIDEO[v.status]), h('div', { class: 'actions' }, actions));
}
const list = rows => h('div', { class: 'list' }, rows);
export const views = {
  today() {
    if (!store.state.series.length) return [h('div', { class: 'empty' }, h('h2', {}, '从第一季开始'), h('p', {}, '《它醒了》：一个主角，8 张订单，每周一集。创建后可以改，不会自动发给她。'), h('div', { class: 'actions' }, btn('创建第一季', firstSeason, true), btn('空白系列', newSeries)))];
    const accept = store.state.episodes.filter(e => e.status === 'handed_in'), pay = store.state.episodes.filter(e => ['handed_in', 'accepted'].includes(e.status) && !e.paid), vids = allVideos().filter(x => ['review', 'approved', 'unverified'].includes(x.v.status)), open = store.state.episodes.filter(e => e.status === 'sent');
    const next = store.state.episodes.find(e => e.status === 'draft');
    const out = [];
    if (accept.length) out.push(h('h2', {}, '验收她的画'), list(accept.map(acceptance)));
    if (pay.length) out.push(h('h2', {}, '付款'), list(pay.map(e => h('div', { class: 'row' }, h('div', { class: 'grow' }, h('h3', {}, `${name(e)} · ${money(e.reward)}`)), btn('我已付给她', () => act('mark_paid', { episode_id: e.id }, '已标记'))))));
    if (vids.length) out.push(h('h2', {}, '视频'), list(vids.map(x => videoRow(x, true))));
    out.push(h('h2', {}, '她手上的订单'));
    if (open.length) out.push(list(open.map(e => row(e, [btn('编辑', () => editEpisode(e))], h('p', {}, `完成 ${e.items.filter(i => i.done).length}/${e.items.length} 步，已传 ${e.art.length} 个文件`)))));
    else out.push(h('div', { class: 'empty' }, h('p', {}, next ? `现在没有订单。下一张是《${next.title}》。` : '所有订单都发出了。'), next && btn('发给她', () => act('send_order', { episode_id: next.id }, '已出现在她的页面'), true)));
    return out;
  },
  series() {
    return [h('div', { class: 'actions' }, btn('新系列', newSeries), !store.state.series.some(s => s.title === SEASON.title) && btn('用第一季模板', firstSeason, true)), ...state.series.flatMap(s => [h('h2', {}, s.title), s.logline && h('p', { class: 'muted' }, s.logline), list([...state.episodes.filter(e => e.series_id === s.id).sort((a, b) => a.number - b.number).map(e => row(e, [['draft', 'sent'].includes(e.status) && btn('编辑', () => editEpisode(e)), e.status === 'draft' && btn('发给她', () => act('send_order', { episode_id: e.id }, '已出现在她的页面'), true), e.status === 'draft' && btn('删除', () => { if (confirm(`删除《${e.title}》？`)) act('delete_episode', { episode_id: e.id }); })], [e.brief && h('p', {}, e.brief), e.owner_note && h('p', { class: 'muted' }, `备注：${e.owner_note}`), artRow(e)])), h('div', { class: 'row' }, btn('加一集', () => addEpisode(s)))])])];
  },
  videos() {
    const rows = allVideos().filter(x => x.e.status !== 'draft');
    return rows.length ? [h('p', { class: 'muted' }, '一张订单做两条视频：画画过程和 AI 动画。'), h('br'), list(rows.map(x => videoRow(x, true)))] : [h('div', { class: 'empty' }, '发出第一张订单后，对应的两条视频会出现在这里。')];
  },
  browser() {
    const j = store.state.job, off = j?.running;
    return [h('h2', {}, 'YouTube 频道'), list([h('div', { class: 'row' }, h('div', { class: 'grow' }, h('h3', {}, store.state.channel_id || '还没填频道 ID'), h('p', { class: 'muted' }, '上传前会核对登录的是不是这个频道。')), btn(store.state.channel_id ? '更换' : '填写', () => form('YouTube 频道 ID', [['channel_id', '以 UC 开头，共 24 位', store.state.channel_id]], '保存', v => command('set_channel', v)), !store.state.channel_id))]),
      h('h2', {}, '让浏览器去做'), list([['检查登录', '只看，不改任何东西', 'check_browser', {}, false], ['读视频数据', '最多显示最近 30 条 Shorts', 'read_channel', { mode: 'posts' }, !store.state.channel_id], ['读评论', '只读，不会自动回复', 'read_channel', { mode: 'comments' }, !store.state.channel_id]].map(([a, b, c, args, no]) => h('div', { class: 'row' }, h('div', { class: 'grow' }, h('h3', {}, a), h('p', { class: 'muted' }, b)), btn('开始', () => act(c, args), false, off || no)))),
      h('p', { class: 'muted' }, '上传在“视频”里逐条确认，只会传成不公开。公开时间和 AI 标注在 YouTube Studio 里设置。'),
      j && h('h2', {}, '最近一次'), j && h('p', { class: j.ok === false ? 'bad' : '' }, `${j.summary} · ${new Date(j.at).toLocaleString('zh-CN')}`), j?.result && h('details', {}, h('summary', {}, '查看返回内容'), h('pre', {}, j.result))];
  },
  guest() {
    const make = async () => { if (store.guest && !confirm('旧链接会立即失效，继续吗？')) return; try { ui.link = (await guestLink('new')).link; store.changed(); } catch (e) { toast(e.message); } };
    const close = () => { if (confirm('关闭后她会打不开订单，继续吗？')) { ui.link = null; guestLink('revoke').catch(e => toast(e.message)); } };
    return [h('h2', {}, '她的专属链接'), h('p', {}, '她用这个链接看订单、勾选步骤、交画，并决定每张画是否公开。她看不到你的备注、视频和数据，也进不了 Neo 的其他地方。'), h('p', { class: 'muted' }, '拿到链接的人都能打开她的订单，请只发给她。新链接生成后，旧的立即失效。'),
      h('p', {}, store.guest ? '链接已开启' : '链接未开启'), ui.link && h('p', { class: 'link' }, ui.link), ui.link && h('p', { class: 'warn' }, '只显示这一次，请现在复制。'),
      h('div', { class: 'actions' }, btn(store.guest ? '换一个新链接' : '生成链接', make, true), ui.link && btn('复制', () => navigator.clipboard.writeText(ui.link).then(() => toast('已复制')).catch(() => toast('请手动选中复制'))), store.guest && btn('关闭链接', close))];
  },
};
