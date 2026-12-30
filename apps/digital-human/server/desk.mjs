// Everything the page can see and do.
import { execFile } from 'node:child_process';
import fs from 'node:fs';
import { fail, FileReply } from '#service';
import { newID, now } from './lab.mjs';
import { checkedMedia, duration, inspect } from './media.mjs';
import { runnable } from './methods.mjs';
import { normalizedInput } from './receipts.mjs';
import { active, tail } from './runs.mjs';

const RATINGS = ['lip_sync', 'realism', 'identity', 'background', 'overall'];
export function score({ overall, ...r }) {
  const parts = RATINGS.slice(0, 4).map(k => r[k]).filter(Number.isInteger);
  return Number.isInteger(overall) ? overall : parts.length ? parts.reduce((a, b) => a + b, 0) / parts.length : undefined;
}
const perMinute = r => r.cost_usd !== undefined && r.output_duration_s > 0 ? Math.round(r.cost_usd / r.output_duration_s * 60 * 1000) / 1000 : undefined;
export function summary(runs) {
  const done = runs.filter(r => r.status === 'done'), rated = done.filter(r => score(r.ratings) !== undefined).map(r => ({ id: r.id, score: score(r.ratings), price: perMinute(r) }));
  const best = [...rated].sort((a, b) => b.score - a.score || (a.price ?? 99) - (b.price ?? 99))[0];
  const value = rated.filter(r => r.score >= 3.5 && r.price !== undefined).sort((a, b) => a.price - b.price || b.score - a.score)[0];
  return { rated: rated.length, done: done.length, best_quality: best?.id, best_value: value?.id };
}

export function desk(lab, runs) {
  const view = r => ({
    ...r, method_name: r.method_name ?? runs.method(r.method)?.name ?? r.method, imported: r.imported ?? false,
    started_at: r.started_at ?? null, finished_at: r.finished_at ?? null, output: undefined, local_attempt: undefined, output_path: r.output ?? null,
    ratings: Object.fromEntries(RATINGS.map(k => [k, r.ratings[k] ?? null])), score: score(r.ratings), usd_per_minute: perMinute(r),
    elapsed_s: active(r) && r.started_at ? Math.trunc((Date.now() - Date.parse(r.started_at)) / 1000) : undefined,
    normalized_input: r.imported ? undefined : normalizedInput(lab.runFolder(r.id)), can_resume: runs.canResume(r) || undefined,
    media_url: r.status === 'done' ? `media/r/${r.id}` : undefined,
  });
  const status = () => ({
    page_url: 'https://my.neo.qili2.com/apps/digital-human/', folder: lab.folder,
    methods: runs.methods.map(({ argv, ...m }) => ({ ...m, runnable: Boolean(runnable({ ...m, argv })) })),
    sources: lab.sources.map(s => ({ ...s, media_url: `media/s/${s.id}` })), runs: lab.runs.map(view), summary: summary(lab.runs),
    running: lab.runs.filter(active).length, storage_error: lab.problem,
  });
  const text = value => typeof value === 'string' && value.trim() ? value.trim() : undefined;
  const number = value => value === undefined || value === null || value === '' ? undefined : Number(value);
  const need = (args, key) => text(args[key]) ?? fail(`${key} is required`);
  const theRun = args => lab.run(need(args, 'run_id')) ?? fail('没有这次运行');

  const commands = {
    async add_source(args) {
      lab.requireWritable();
      const { file, kind } = checkedMedia(need(args, 'path'), text(args.kind)), known = () => lab.sources.find(s => s.path === file);
      if (known()) return { source: known().id };
      const source = { id: newID({ voice: 'a', image: 'i', model: 'm', video: 'v' }[kind]), kind, label: text(args.label) ?? file.split('/').at(-1), path: file, note: text(args.note) };
      if (kind === 'video' || kind === 'voice') source.duration_s = await duration(file);
      if (known()) return { source: known().id };
      lab.change(record => record.sources.push(source));
      return { source: source.id };
    },
    remove_source(args) {
      const id = need(args, 'source_id');
      if (!lab.source(id)) fail('没有这个素材');
      if (lab.runs.some(r => runs.busy(r) && [r.video, r.voice].includes(id))) fail('有运行正在用这个素材');
      lab.change(record => { record.sources = record.sources.filter(s => s.id !== id); });
    },
    async start_run(args) {
      const run = await runs.start({ method: need(args, 'method'), video: text(args.video), voice: text(args.voice), prompt: text(args.prompt), confirmed: number(args.confirm_cost_usd), request: text(args.request_id) });
      return { run: run.id };
    },
    cancel_run: args => runs.cancel(need(args, 'run_id')),
    resume_run: args => runs.resume(need(args, 'run_id')),
    async import_result(args) {
      const { file } = checkedMedia(need(args, 'path'), 'video'), known = runs.method(text(args.method)), cost = number(args.cost_usd), wall = number(args.wall_s);
      if ([cost, wall].some(n => n !== undefined && !(Number.isFinite(n) && n >= 0))) fail('时长和费用必须是有效的非负数值');
      const run = { id: newID('r'), method: known?.id ?? 'external', method_name: text(args.label) ?? known?.name ?? '外部结果', video: lab.source(text(args.video))?.id, voice: lab.source(text(args.voice))?.id,
        status: 'done', created_at: now(), output: file, imported: true, output_duration_s: await inspect(file, { video: true }), wall_s: wall, cost_usd: cost, cost_note: cost === undefined ? undefined : '导入时填写', notes: text(args.notes), ratings: {} };
      lab.change(record => record.runs.unshift(run));
      return { run: run.id };
    },
    rate_run(args) {
      const { id } = theRun(args), given = RATINGS.filter(k => k in args);
      if (given.some(k => args[k] !== null && !(Number.isInteger(args[k]) && args[k] >= 1 && args[k] <= 5))) fail('分数是 1 到 5');
      lab.change(record => {
        const run = record.runs.find(r => r.id === id);
        for (const k of given) if (args[k] === null) delete run.ratings[k]; else run.ratings[k] = args[k];
        if ('notes' in args) { if (text(args.notes)) run.notes = args.notes; else delete run.notes; }
      });
    },
    delete_run(args) {
      const run = theRun(args); if (runs.busy(run)) fail('先停下这次运行');
      lab.change(record => {
        if (run.request_id) (record.deleted_request_ids ??= []).push(run.request_id);
        record.runs = record.runs.filter(r => r.id !== run.id);
      });
      // Only the folder made for this run; an imported file stays where it is.
      const folder = lab.runFolder(run.id);
      if (fs.existsSync(folder)) execFile('/usr/bin/trash', [folder], error => { if (error) console.error(`kept ${folder}: ${error.message}`); });
    },
    read_log(args) {
      const { id } = theRun(args), log = tail(`${lab.runFolder(id)}/run.log`) ?? fail('No log for that run');
      return { run_id: id, log: log.slice(-4000), quiet: true };
    },
    reveal(args) {
      const file = lab.run(text(args.run_id))?.output ?? lab.source(text(args.source_id))?.path;
      execFile('/usr/bin/open', file && fs.existsSync(file) ? ['-R', file] : [lab.folder], () => {});
    },
  };
  return {
    status,
    async command({ command, args = {} }) {
      if (!Object.hasOwn(commands, command)) fail(`Unknown command ${command}`);
      const { quiet, ...extra } = await commands[command](args) ?? {};
      return quiet ? { ok: true, ...extra } : { ok: true, status: status(), ...extra };
    },
    media(id) {
      const [kind, name, more] = id.split('/'), run = kind === 'r' ? lab.run(name) : null;
      const file = more !== undefined ? null : kind === 's' ? lab.source(name)?.path : run?.status === 'done' ? run.output : null;
      return file && fs.existsSync(file) ? new FileReply(file) : null;
    },
  };
}
