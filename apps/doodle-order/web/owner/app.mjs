// 画画订单, the owner's page: tabs, drawing the current view, and refreshing.
import { $, money } from './dom.mjs';
import { getStatus, guestLink, store } from './store.mjs';
import './tools.mjs';
import { allVideos, ui, views } from './views.mjs';

let seen = '';
function render() {
  const { state } = store;
  if (!state) return;
  seen = JSON.stringify(state);
  const count = s => state.episodes.filter(e => e.status === s).length;
  const owed = state.episodes.filter(e => ['handed_in', 'accepted'].includes(e.status) && !e.paid).reduce((sum, e) => sum + e.reward, 0);
  $('summary').textContent = state.storage_error || [`她在画 ${count('sent')}`, `待验收 ${count('handed_in')}`, `待审视频 ${allVideos().filter(x => x.v.status === 'review').length}`, `待付 ${money(owed)}`, state.job?.running && state.job.summary].filter(Boolean).join(' · ');
  for (const b of $('tabs').children) b.setAttribute('aria-selected', String(b.dataset.tab === ui.tab));
  $('view').replaceChildren(...views[ui.tab]().filter(Boolean));
}
store.changed = render;
$('tabs').addEventListener('click', e => {
  const { tab } = e.target.dataset;
  if (!tab) return;
  ui.tab = tab;
  if (tab === 'guest') guestLink().catch(() => {}); else ui.link = null;
  render();
});
// Do not redraw under a form being filled in or a video being watched.
const busy = () => $('dialog').open || [...document.querySelectorAll('video')].some(v => !v.paused);
async function tick() {
  try {
    const next = await getStatus();
    if (!busy() && JSON.stringify(next) !== seen) { store.state = next; render(); }
  } catch (e) { if (!store.state) $('summary').textContent = e.message; }
  setTimeout(tick, document.hidden ? 30000 : store.state?.job?.running ? 3000 : 12000);
}
tick();
