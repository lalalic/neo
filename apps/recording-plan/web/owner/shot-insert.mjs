// Native recorder remains the owner of shot IDs, storage and takes.
export async function insertShot(command, plan, args = {}) {
  if (!plan?.shots || plan.state === 'idle') throw Error('No recording plan is open');
  if (plan.recording?.phase && !['idle', 'review', 'failed'].includes(plan.recording.phase)) throw Error('A take is in progress');
  const index = args.index ?? plan.shots.length;
  if (!Number.isInteger(index) || index < 0 || index > plan.shots.length) throw Error('Invalid insertion index');
  const fields = {};
  for (const k of ['title', 'kind', 'script', 'actions', 'setup', 'target_duration_s']) {
    if (k in args) fields[k] = args[k];
  }
  if ('title' in fields && (typeof fields.title !== 'string' || !fields.title.trim())) throw Error('title must not be empty');
  if ('kind' in fields && !['screen', 'screen_camera', 'camera', 'voice'].includes(fields.kind)) throw Error('Invalid shot kind');
  if ('target_duration_s' in fields && (!Number.isFinite(fields.target_duration_s) || fields.target_duration_s < 0 || fields.target_duration_s > 1800)) throw Error('Invalid target duration');
  for (const k of ['script', 'actions']) if (k in fields && typeof fields[k] !== 'string' && !(Array.isArray(fields[k]) && fields[k].every(x => typeof x === 'string'))) throw Error('Invalid ' + k);
  if ('setup' in fields && typeof fields.setup !== 'string') throw Error('Invalid setup');
  const oldIds = plan.shots.map(s => s.id);
  let added;
  try { added = await command('add_shot', index > 0 ? { shot_id: oldIds[index - 1] } : {}); }
  catch (e) { throw Error('Creation could not be confirmed: ' + e.message + '. Inspect plan before retrying.'); }
  const id = added.shot_id;
  const check = (reply, position) => {
    const ids = reply.status?.shots?.map(s => s.id);
    if (reply.status?.tour_id !== plan.tour_id || reply.status?.plan_path !== plan.plan_path || !ids || !id || oldIds.includes(id) ||
        ids.filter(x => x === id).length !== 1 || JSON.stringify(ids.filter(x => x !== id)) !== JSON.stringify(oldIds) ||
        (position !== undefined && ids[position] !== id)) throw Error('Could not verify inserted shot; inspect plan before retrying');
    return ids;
  };
  try {
    const ids = check(added);
    if (Object.keys(fields).length) check(await command('update_shot', { shot_id: id, ...fields }));
    if (ids[index] !== id) check(await command('move_shot', { shot_id: id, to: index }), index);
    return id;
  } catch (e) {
    throw Error('New shot may already exist (' + (id || 'unknown ID') + '): ' + e.message + '. Inspect plan before retrying.');
  }
}
