#!/usr/bin/env python3
"""MANDATORY real Codex CLI MVP gate for Neo Model Gateway releases.

This script NEVER invokes publish, chat_report or writes response state. It only
sends user prompts through Codex CLI and reads the Gateway's recorded receipts.
Pass requires actual model tool calls and Codex turn completion.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import uuid
import urllib.request


def response_evidence():
    # Authenticated, run-scoped, read-only view of process-local test responses.
    request = urllib.request.Request(EVIDENCE_URL, headers=EVIDENCE_HEADERS)
    with urllib.request.urlopen(request, timeout=5) as response:
        return json.load(response)['data']


def sessions(state):
    for r in response_evidence():
        try:
            s = json.loads((state / 'sessions' / (r['sessionId'] + '.json')).read_text())
            yield r.get('inputPreview') or '', s, r
        except (OSError, ValueError, KeyError):
            continue


def find_response(state, marker, started_ms):
    matching = [(s, r) for text, s, r in sessions(state)
                if text.startswith(marker) and r.get('created_at', 0) * 1000 >= started_ms - 1000]
    return matching[-1] if matching else None


def validate_response(state, marker, started_ms, answer, expected_reports):
    pair = find_response(state, marker, started_ms)
    if pair is None:
        raise RuntimeError('No Model Gateway response found for ' + marker)
    session, response = pair
    if response.get('status') != 'completed':
        raise RuntimeError(f'{marker} not completed: {response.get("status")}: {response.get("error")}')
    if response.get('reports') != expected_reports:
        raise RuntimeError(f'{marker} unexpected streamed reports: {response.get("reports")}')
    if (response.get('output') or [{}])[0].get('content', [{}])[0].get('text') != answer:
        raise RuntimeError(f'{marker} output text did not match expected answer')
    if not session.get('threadId'):
        raise RuntimeError(f'{marker} did not produce a durable ChatGPT Thread')
    if not session.get('codexThreadId'):
        raise RuntimeError(f'{marker} did not persist a Codex Thread ID mapping')
    return session, response


def codex_exec(label, prompt, expected, config, state, cwd, folder, started_ms, expected_reports,
               resume_id=None):
    # All turns are real non-interactive CLI processes. Pass sandbox/profile
    # options to the parent exec command, and resume only the exact first UUID.
    cmd = ['codex', 'exec', '-p', 'neo', '-c', config, '-c', HEADER_CONFIG, '--json',
           '--sandbox', 'read-only', '--skip-git-repo-check', '-C', str(cwd)]
    if resume_id is not None:
        cmd += ['resume', resume_id]
    cmd.append(prompt)
    # Write evidence directly so even a timed-out process leaves its JSONL.
    stdout = folder / (label + '.jsonl')
    stderr = folder / (label + '.stderr')
    with stdout.open('w') as out, stderr.open('w') as err:
        result = subprocess.run(cmd, stdin=subprocess.DEVNULL, stdout=out, stderr=err,
                                cwd=str(cwd), timeout=210)
    if result.returncode != 0:
        raise RuntimeError(f'{label} Codex CLI failed exit={result.returncode}: {stderr.read_text()[-300:]}')
    events = [json.loads(x) for x in stdout.read_text().splitlines() if x.strip().startswith('{')]
    answer_events = [x['item']['text'] for x in events if x.get('type') == 'item.completed'
                     and x.get('item', {}).get('type') == 'agent_message']
    if sum(x.get('type') == 'turn.completed' for x in events) != 1 or expected not in answer_events:
        raise RuntimeError(f'{label} Codex did not report final exact answer and one turn.completed')
    codex_ids = [x.get('thread_id') for x in events if x.get('type') == 'thread.started']
    if len(codex_ids) != 1 or not codex_ids[0]:
        raise RuntimeError(f'{label} missing exact Codex CLI Thread ID')
    codex_id = str(uuid.UUID(codex_ids[0]))
    if resume_id is not None and codex_id != resume_id:
        raise RuntimeError(f'{label} resumed a different Codex Thread')
    session, response = validate_response(state, label, started_ms, expected, expected_reports)
    if codex_id != session['codexThreadId']:
        raise RuntimeError(f'{label} Codex CLI Thread ID does not match persisted Gateway mapping')
    return {'codex_completed': True, 'model_status': response['status'],
            'reports': len(expected_reports), 'session': session['id'], 'thread': session['threadId'],
            'codex_thread': codex_id, 'response_id': response['id']}


def validate_turns(session_id, expected_ids):
    # Count by the explicit Session ID, not prompt content. The endpoint is
    # already isolated to this release run; every response must be accounted for.
    responses = [r['id'] for r in response_evidence() if r.get('sessionId') == session_id]
    if sorted(responses) != sorted(expected_ids):
        raise RuntimeError(f'CLI session {session_id} response IDs {responses}; expected {expected_ids}')


def source_fingerprint(native_binary=None):
    folder = Path(__file__).parent
    files = sorted(p for p in folder.iterdir() if p.is_file() and p.suffix in ('.mjs', '.md', '.py'))
    if native_binary is not None:
        root = folder.parent.parent
        files += sorted(p for p in (folder / 'src').rglob('*') if p.is_file())
        files += [folder / 'Cargo.toml', root / 'Cargo.toml', root / 'Cargo.lock']
    h = hashlib.sha256()
    for file in files:
        h.update(str(file.relative_to(folder.parent.parent)).encode() + b'\0')
        h.update(file.read_bytes())
    # The WebHelm ChatGPT Actions are independently installed and directly
    # control the Send/Stop UI. Their bytes are part of this release contract.
    actions = Path.home() / '.local' / 'webhelm' / 'platforms' / 'chatgpt'
    for name in ('actions/_action-common.mjs', 'actions/_new_thread.mjs',
                 'actions/_new_turn.mjs', 'actions/_validate_new_turn_ready.mjs',
                 'actions/_validate_last_turn_completed.mjs', 'queues/new-turn.mjs',
                 'manifest.yaml', 'runtime/lifecycle-common.mjs'):
        path = actions / name
        if not path.is_file():
            raise RuntimeError('Missing installed WebHelm action: ' + str(path))
        h.update(name.encode() + b'\0')
        h.update(path.read_bytes())
    if native_binary is not None:
        h.update(b'native-executable\0')
        with native_binary.open('rb') as f:
            for block in iter(lambda: f.read(1024 * 1024), b''):
                h.update(block)
    return h.hexdigest()


def resumed_two_turns(config, state, cwd, folder, started_ms, nonce):
    m1 = f'MVP2_NATIVE_{nonce}_T1'
    m2 = f'MVP2_NATIVE_{nonce}_T2'
    a1 = f'EVENT_NATIVE_FIRST_PASS_{nonce}'
    a2 = f'EVENT_NATIVE_SECOND_PASS_{nonce}'
    p1 = (m1 + f'. Answer exactly the words EVENT, NATIVE, FIRST, PASS, {nonce} joined by underscores. '
          'Use the connected Events Bus publish tool with reply.text seq 1 then separate reply.completed. No chat_report.')
    p2 = (m2 + f'. Second turn in the SAME Codex session. Answer exactly the words EVENT, NATIVE, SECOND, PASS, {nonce} joined by underscores. '
          'Publish reply.text and separate reply.completed. Do not edit files.')
    first = codex_exec(m1, p1, a1, config, state, cwd, folder, started_ms, [a1])
    validate_turns(first['session'], [first['response_id']])
    second = codex_exec(m2, p2, a2, config, state, cwd, folder, int(time.time()*1000), [a2],
                        resume_id=first['codex_thread'])
    if any(first[key] != second[key] for key in ('session', 'thread', 'codex_thread')):
        raise RuntimeError('Codex exec resume did not reuse Gateway Session / Codex Thread / ChatGPT Thread')
    if first['response_id'] == second['response_id']:
        raise RuntimeError('Codex exec resume did not create a distinct second Response')
    validate_turns(first['session'], [first['response_id'], second['response_id']])
    return {'codex_completed': True, 'same_session': True, 'same_thread': True,
            'session': first['session'], 'thread': first['thread'], 'codex_thread': first['codex_thread'],
            'first_response_id': first['response_id'], 'second_response_id': second['response_id']}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--base-url', required=True, help='Staged or live Neo responses API, e.g. http://127.0.0.1:8786/v1')
    parser.add_argument('--state-dir', required=True, type=Path, help='Read-only ModelStore path used by target Gateway')
    parser.add_argument('--output-dir', required=True, type=Path)
    parser.add_argument('--phase', choices=['candidate', 'live'], required=True,
                        help='Candidate must pass before merge; live must pass after activation')
    parser.add_argument('--candidate-evidence', type=Path,
                        help='Required for live: the verified candidate result file')
    parser.add_argument('--native-binary', type=Path, help='Exact Rust Gateway executable being tested; required for native candidate/live release evidence')
    args = parser.parse_args()
    if not args.state_dir.joinpath('sessions').is_dir():
        raise RuntimeError('state-dir has no Gateway sessions directory')
    fingerprint = source_fingerprint(args.native_binary)
    if args.phase == 'live':
        if not args.candidate_evidence or not args.candidate_evidence.is_file():
            raise RuntimeError('live gate requires a prior ALL_3_MVPS_PASS candidate evidence file')
        candidate = json.loads(args.candidate_evidence.read_text())
        if candidate.get('phase') != 'candidate' or candidate.get('gate') != 'ALL_3_MVPS_PASS':
            raise RuntimeError('candidate evidence does not contain all three MVP passes')
        if candidate.get('source_fingerprint') != fingerprint:
            raise RuntimeError('candidate source differs from live source; rerun candidate gate')
    elif args.candidate_evidence:
        raise RuntimeError('candidate-evidence applies only to live gate')
    folder = args.output_dir.resolve()
    folder.mkdir(parents=True, exist_ok=True, mode=0o700)
    if args.phase == 'live' and args.candidate_evidence.resolve() == (folder / 'all-3-mvps-pass.json'):
        raise RuntimeError('candidate evidence must not be overwritten by live gate')
    # A failed retry must not leave an earlier success as false current proof.
    (folder / 'all-3-mvps-pass.json').unlink(missing_ok=True)
    cwd = folder / 'codex'
    cwd.mkdir(parents=True, exist_ok=True)
    global EVIDENCE_URL, EVIDENCE_HEADERS, HEADER_CONFIG
    run_id = uuid.uuid4().hex
    nonce = run_id[:8].upper()
    EVIDENCE_URL = args.base_url.removesuffix('/v1') + '/internal/models/mvp-evidence'
    token_file = Path(os.environ.get('NEO_MODELS_TOKEN_FILE', str(Path.home() / '.config/neo/models/token')))
    EVIDENCE_HEADERS = {'Authorization': 'Bearer ' + token_file.read_text().strip(), 'x-neo-mvp-run': run_id}
    HEADER_CONFIG = 'model_providers.neo-local.http_headers={"x-neo-mvp-run"="' + run_id + '"}'
    if response_evidence():
        raise RuntimeError('Unexpected existing response evidence for unique release run')

    config = 'model_providers.neo-local.base_url="' + args.base_url + '"'
    print(json.dumps({'gate':'start','nonce':nonce,'phase':args.phase,'api':args.base_url}), flush=True)

    m1=f'MVP1_SINGLE_{nonce}'
    a1=f'EVENT_SINGLE_PASS_{nonce}'
    p1=m1+f'. Answer exactly the words EVENT, SINGLE, PASS, {nonce} joined by underscores. Publish reply.text with seq 1 then separate reply.completed. No chat_report.'
    started=int(time.time()*1000)
    r1=codex_exec(m1,p1,a1,config,args.state_dir,cwd,folder,started,[a1])
    print(json.dumps({'gate':'MVP1_PASS',**r1}),flush=True)

    started=int(time.time()*1000)
    r2=resumed_two_turns(config,args.state_dir,cwd,folder,started,nonce)
    print(json.dumps({'gate':'MVP2_PASS',**r2}),flush=True)

    m3=f'MVP3_STREAM_{nonce}'
    x1=f'EVENT_STREAM_FIRST_{nonce}'
    x2=f'EVENT_STREAM_SECOND_{nonce}'
    a3=x1+'\n'+x2
    p3=(m3+f'. Publish THREE separate Events Bus events, without combining text: '
        f'1) reply.text seq=1 text={x1}; 2) reply.text seq=2 text={x2}; '
        '3) reply.completed. Source must include response ID from top instructions. No chat_report.')
    started=int(time.time()*1000)
    r3=codex_exec(m3,p3,a3,config,args.state_dir,cwd,folder,started,[x1,x2])
    print(json.dumps({'gate':'MVP3_PASS',**r3}),flush=True)
    evidence = {'gate':'ALL_3_MVPS_PASS', 'phase':args.phase,
                'nonce':nonce, 'source_fingerprint':fingerprint,
                'api':args.base_url, 'mvp1':r1, 'mvp2':r2, 'mvp3':r3}
    (folder / 'all-3-mvps-pass.json').write_text(json.dumps(evidence, indent=2))
    print(json.dumps(evidence),flush=True)


if __name__=='__main__':
    try: main()
    except Exception as error:
        print(json.dumps({'gate':'FAIL','error':str(error)}),file=sys.stderr,flush=True)
        sys.exit(1)
