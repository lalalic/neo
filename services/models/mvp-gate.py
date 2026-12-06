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


def codex_exec(label, prompt, expected, config, state, cwd, folder, started_ms, expected_reports):
    cmd = ['codex', 'exec', '-p', 'neo', '-c', config, '-c', HEADER_CONFIG, '--json',
           '--sandbox', 'read-only', '--skip-git-repo-check', '-C', str(cwd), prompt]
    result = subprocess.run(cmd, stdin=subprocess.DEVNULL, text=True, capture_output=True, cwd=str(cwd), timeout=210)
    (folder / (label + '.jsonl')).write_text(result.stdout)
    (folder / (label + '.stderr')).write_text(result.stderr)
    if result.returncode != 0:
        raise RuntimeError(f'{label} Codex CLI failed exit={result.returncode}: {result.stderr[-300:]}')
    events = [json.loads(x) for x in result.stdout.splitlines() if x.strip().startswith('{')]
    answer_events = [x['item']['text'] for x in events if x.get('type') == 'item.completed'
                     and x.get('item', {}).get('type') == 'agent_message']
    if not any(x.get('type') == 'turn.completed' for x in events) or expected not in answer_events:
        raise RuntimeError(f'{label} Codex did not report final exact answer and turn.completed')
    session, response = validate_response(state, label, started_ms, expected, expected_reports)
    codex_ids = [x.get('thread_id') for x in events if x.get('type') == 'thread.started']
    if len(codex_ids) != 1 or codex_ids[0] != session['codexThreadId']:
        raise RuntimeError(f'{label} Codex CLI Thread ID does not match persisted Gateway mapping')
    return {'codex_completed': True, 'model_status': response['status'],
            'reports': len(expected_reports), 'session': session['id'], 'thread': session['threadId']}


def validate_native_turn_count(state, session_id, started_ms):
    # A native two-turn CLI run must issue exactly two Gateway Responses.
    # Matching is by the explicit Session ID, never message contents.
    responses = [r['id'] for r in response_evidence()
                 if r.get('sessionId') == session_id and r.get('created_at', 0) * 1000 >= started_ms - 1000]
    if len(responses) != 2:
        raise RuntimeError(f'Native two-turn CLI submitted {len(responses)} requests; expected exactly 2')


def source_fingerprint(native_binary=None, actions_dir=None):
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
    actions = actions_dir or Path.home() / '.local' / 'webhelm' / 'platforms' / 'chatgpt'
    if actions_dir or (actions / 'runtime').is_dir():
        # Historical source-form action pack, including isolated candidates.
        for directory in ('actions', 'runtime', 'queues'):
            if not (actions / directory).is_dir():
                raise RuntimeError('Missing ChatGPT action directory: ' + str(actions / directory))
        paths = sorted(p.relative_to(actions) for directory in ('actions', 'runtime', 'queues')
                       for p in (actions / directory).rglob('*.mjs'))
        for name in paths + [Path('manifest.yaml')]:
            data = (actions / name).read_bytes()
            if name == Path('manifest.yaml'):
                data = b'\n'.join(b'platform: chatgpt' if line == b'platform: chatgpt-resume-candidate'
                                   else line for line in data.split(b'\n'))
            h.update(('legacy-chatgpt/' + str(name)).encode() + b'\0')
            h.update(data)
    else:
        # Modern WebHelm's Official actions live in a signed, immutable,
        # versioned bundle. The local platform folder is only a small overlay.
        # Verify the actual runtime's registration (including signature) rather
        # than fingerprinting nonexistent legacy runtime/queue directories.
        profile = subprocess.run(['webhelm', 'platform', 'profile', 'chatgpt'],
                                 capture_output=True, text=True, timeout=15)
        if profile.returncode:
            raise RuntimeError('Installed ChatGPT Official action verification failed')
        manifest = json.loads(profile.stdout)
        resolved = {r.get('name'): r.get('source') for r in manifest.get('actions', [])}
        required = ('new-thread', 'new-turn', 'get-thread-state', 'stop-conversation')
        if any(resolved.get(name) != 'Official' for name in required):
            raise RuntimeError('Missing verified Official ChatGPT delivery/Resume actions')
        bundle_root = (Path.home() / '.local/webhelm/registry-packs/webhelm-actions/current')
        dev = bundle_root.parent / 'development.json'
        if dev.is_file():
            checkout = json.loads(dev.read_text()).get('checkout')
            if not checkout or Path(checkout).resolve() != bundle_root.resolve():
                raise RuntimeError('Official development checkout receipt mismatch')
            bundle_root = bundle_root / 'dist/current'
        bundle = bundle_root.resolve(strict=True)
        info = json.loads((bundle / 'manifest.json').read_text())
        if (bundle.name != info.get('version') or
            not isinstance(info.get('manifests', {}).get('chatgpt', {}).get('actions'), dict)):
            raise RuntimeError('Unexpected Official ChatGPT release manifest')
        bytecode = (bundle / 'official-actions.mjs').read_bytes()
        if hashlib.sha256(bytecode).hexdigest() != info.get('sha256'):
            raise RuntimeError('Official action bundle content digest mismatch')
        # The profile lookup above validates the signature against WebHelm's
        # embedded public key. Pin its exact signed bytes for live comparison.
        for name in ('manifest.json', 'manifest.sig', 'official-actions.mjs'):
            h.update(('official-bundle/' + name).encode() + b'\0')
            h.update((bundle / name).read_bytes())
        if not (actions / 'manifest.yaml').is_file():
            raise RuntimeError('Missing local ChatGPT overlay manifest')
        local = [Path('manifest.yaml')]
        for directory in ('actions', 'runtime', 'queues'):
            if (actions / directory).is_dir():
                local.extend(p.relative_to(actions) for p in (actions / directory).rglob('*.mjs'))
        for name in sorted(local):
            h.update(('local-chatgpt/' + str(name)).encode() + b'\0')
            h.update((actions / name).read_bytes())
    if native_binary is not None:
        h.update(b'native-executable\0')
        with native_binary.open('rb') as f:
            for block in iter(lambda: f.read(1024 * 1024), b''):
                h.update(block)
    return h.hexdigest()


def native_two_turns(config, state, cwd, folder, started_ms, nonce):
    """Two REAL native Codex CLI turns, resumed by exact UUID (no speculative Enter)."""
    m1, m2 = f'MVP2_NATIVE_{nonce}_T1', f'MVP2_NATIVE_{nonce}_T2'
    a1, a2 = f'EVENT_NATIVE_FIRST_PASS_{nonce}', f'EVENT_NATIVE_SECOND_PASS_{nonce}'
    p1 = (m1 + f'. Answer exactly the words EVENT, NATIVE, FIRST, PASS, {nonce} joined by underscores. '
          'Use the connected Events Bus publish tool with reply.text seq 1 then separate reply.completed. No chat_report.')
    p2 = (m2 + f'. Second turn in the SAME Codex session. Answer exactly the words EVENT, NATIVE, SECOND, PASS, {nonce} joined by underscores. '
          'Publish reply.text and separate reply.completed. Do not edit files.')
    codex_exec(m1, p1, a1, config, state, cwd, folder, started_ms, [a1])
    first_events = [json.loads(line) for line in (folder / (m1 + '.jsonl')).read_text().splitlines()
                    if line.strip().startswith('{')]
    ids = [e.get('thread_id') for e in first_events if e.get('type') == 'thread.started']
    if len(ids) != 1:
        raise RuntimeError('Native Codex exec returned no unique stable Thread UUID')
    thread_uuid = ids[0]
    second_started = int(time.time() * 1000)
    resume_header = HEADER_CONFIG[:-1] + ',"x-neo-resume-token"="' + thread_uuid + ':' + str(uuid.uuid4()) + '"}'
    cmd = ['codex', '-p', 'neo', 'exec', 'resume', '--json', '-c', config, '-c', resume_header,
           '--skip-git-repo-check', thread_uuid, p2]
    result = subprocess.run(cmd, stdin=subprocess.DEVNULL, capture_output=True, text=True,
                            cwd=str(cwd), timeout=210)
    (folder / (m2 + '.jsonl')).write_text(result.stdout)
    (folder / (m2 + '.stderr')).write_text(result.stderr)
    if result.returncode != 0:
        raise RuntimeError(f'Native Codex exec resume failed exit={result.returncode}: {result.stderr[-300:]}')
    events = [json.loads(line) for line in result.stdout.splitlines() if line.strip().startswith('{')]
    resumes = [e.get('thread_id') for e in events if e.get('type') == 'thread.started']
    messages = [e['item']['text'] for e in events if e.get('type') == 'item.completed'
                and e.get('item', {}).get('type') == 'agent_message']
    if resumes != [thread_uuid] or not any(e.get('type') == 'turn.completed' for e in events) or a2 not in messages:
        raise RuntimeError('Native Codex resume did not complete second real Turn in SAME UUID')
    s1,r1 = validate_response(state, m1, started_ms, a1, [a1])
    s2,r2 = validate_response(state, m2, second_started, a2, [a2])
    validate_native_turn_count(state, s1['id'], started_ms)
    if s1['id'] != s2['id'] or s1.get('threadId') != s2.get('threadId') or (
        s1.get('codexThreadId') != s2.get('codexThreadId') or s1.get('codexThreadId') != thread_uuid):
        raise RuntimeError('Resumed Codex exec did not reuse exact Gateway Session and ChatGPT Thread')
    return {'codex_completed': True, 'same_session': True, 'same_thread': True,
            'same_codex_uuid': True, 'transport': 'codex-exec-resume',
            'session': s1['id'], 'thread': s1['threadId']}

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
    parser.add_argument('--actions-dir', type=Path, help='Isolated candidate platform directory')
    args = parser.parse_args()
    if args.actions_dir:
        expected = Path.home() / '.local/webhelm/platforms/chatgpt-resume-candidate'
        if args.phase != 'candidate' or args.actions_dir.resolve() != expected.resolve():
            raise RuntimeError('--actions-dir requires the isolated registered candidate platform')
    if not args.state_dir.joinpath('sessions').is_dir():
        raise RuntimeError('state-dir has no Gateway sessions directory')
    fingerprint = source_fingerprint(args.native_binary, args.actions_dir)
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
    r2=native_two_turns(config,args.state_dir,cwd,folder,started,nonce)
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
