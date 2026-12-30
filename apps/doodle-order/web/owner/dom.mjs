// Small DOM helpers.
export const $ = id => document.getElementById(id);
export function h(tag, attrs = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) { if (v === undefined || v === null || v === false) continue; if (k.startsWith('on')) el.addEventListener(k.slice(2), v); else if (k === 'value') el.value = v; else el.setAttribute(k, v === true ? '' : v); }
  for (const c of kids.flat(Infinity)) if (c !== null && c !== undefined && c !== false) el.append(c);
  return el;
}
export function toast(text) { const e = $('toast'); e.textContent = text; e.hidden = false; clearTimeout(toast.id); toast.id = setTimeout(() => (e.hidden = true), 4000); }
export const btn = (text, run, primary, disabled) => h('button', { type: 'button', class: primary ? 'primary' : null, disabled, onclick: run }, text);
export const money = n => `$${Number.isInteger(n) ? n : n.toFixed(2)}`;
