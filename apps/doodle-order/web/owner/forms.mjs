// Dialog forms.
import { $, btn, h } from './dom.mjs';
import { SEASON, withDates } from './season.mjs';
import { command } from './store.mjs';

export function form(title, fields, submit, run) {
  const d = $('dialog'), inputs = {};
  const error = h('p', { class: 'bad', role: 'alert' });
  const f = h('form', { method: 'dialog', onsubmit: async ev => {
    ev.preventDefault(); error.textContent = '';
    const values = Object.fromEntries(Object.entries(inputs).map(([k, i]) => [k, i.value]));
    try { await run(values); d.close(); } catch (e) { error.textContent = e.message; }
  } }, h('h3', {}, title), fields.map(([key, label, value, type]) => {
    const input = type === 'area' ? h('textarea', { id: 'f-' + key }) : h('input', { id: 'f-' + key, type: type || 'text', step: type === 'number' ? '0.5' : null, min: type === 'number' ? '0' : null });
    input.value = value ?? ''; inputs[key] = input;
    return h('label', { for: 'f-' + key }, label, input);
  }), error, h('div', { class: 'actions' }, btn('取消', () => d.close()), h('button', { class: 'primary' }, submit)));
  d.replaceChildren(f); d.showModal();
}
const episodeFields = e => [['title', '标题', e?.title], ['brief', '给她的说明', e?.brief, 'area'], ['items', '要完成什么（每行一步）', e?.items.map(i => i.text).join('\n'), 'area'], ['due', '交稿日', e?.due, 'date'], ['reward', '报酬（加元）', e?.reward ?? 10, 'number'], ['owner_note', '只给你看的备注', e?.owner_note]];
const episodeArgs = v => ({ title: v.title, brief: v.brief, items: v.items.split('\n'), due: v.due || null, reward: Number(v.reward), owner_note: v.owner_note });
export const editEpisode = e => form('编辑订单', episodeFields(e), '保存', v => command('update_episode', { episode_id: e.id, ...episodeArgs(v) }));
export const addEpisode = s => form(`给《${s.title}》加一集`, episodeFields(null), '加入', v => command('add_episode', { series_id: s.id, ...episodeArgs(v) }));
export const newSeries = () => form('新系列', [['title', '系列名'], ['logline', '一句话故事', '', 'area']], '创建', v => command('create_series', { ...v, episodes: [] }));
export const firstSeason = () => form('创建第一季（8 集，每周一集）', [['due', '第一集交稿日', '', 'date']], '创建', v => command('create_series', withDates(SEASON, v.due)));
export const ask = (title, label, submit, run) => form(title, [['note', label, '', 'area']], submit, v => run(v.note));
