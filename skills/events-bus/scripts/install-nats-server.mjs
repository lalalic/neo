#!/usr/bin/env node
/**
 * Events Bus-owned NATS Server provisioning for first-time Skill setup.
 * Do not rely on a system Homebrew prefix or install a privileged daemon.
 * The lifecycle itself remains owned by serviceman/PM2.
 */
import {createHash} from 'node:crypto';
import {execFileSync, spawnSync} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

// SHA256 from nats-io/nats-server's release SHA256SUMS, not a mutable latest tag.
// Go's modern Darwin build needs macOS >=13; Big Sur has been run with 2.10.26.
const pinned = Object.freeze({
  'v2.10.26': Object.freeze({
    'darwin-amd64': 'c90e94a1a9537304ab59f9056baca6a3138d17c13d7fe218ccbbd24ca08ee8e9',
    'darwin-arm64': 'b1e2fd61507703ee81b0b2c1c35894beeebf908ddc7a4a5b7928aca438f716e6',
    'linux-amd64': '6cbac67107e69c9e5a352d6f1555027f9da6a6b3fa81cceafefa9598b4451512',
    'linux-arm64': 'aba1b169f18d4441b4b5d760805c562dccc57b425a7a213a82753a2269a27235',
  }),
  'v2.15.3': Object.freeze({
    'darwin-amd64': 'd274cfb9d6e26ffbb04007bfe744d46a8b4f4e5d218741f8ee89aa687c658bc1',
    'darwin-arm64': 'a7e25e32247024449e32dcb7129ff416dca3a2cd569fe3c205603ecf8fe5f810',
    'linux-amd64': '32e18c1e78d7ef4f86e483070eef3abb2647c3d4d67e29668077c7ad81da0797',
    'linux-arm64': '4a2088b3ec7103bf79d6484f55e80ab5d10204811d9ae6f7a33e8544d98dd45d',
  }),
});

export function releaseFor(platform, arch, macVersion = '') {
  const archName = ({x64: 'amd64', arm64: 'arm64'})[arch];
  if (!['darwin', 'linux'].includes(platform) || !archName) {
    throw new Error(`unsupported NATS host ${platform}/${arch}; set NATS_SERVER_BIN to an installed binary`);
  }
  const major = platform === 'darwin' ? Number.parseInt(macVersion.split('.')[0], 10) : null;
  if (platform === 'darwin' && (!Number.isInteger(major) || major < 11)) {
    throw new Error(`unsupported macOS ${macVersion}; set NATS_SERVER_BIN to an installed binary`);
  }
  const version = platform === 'darwin' && major < 13 ? 'v2.10.26' : 'v2.15.3';
  const target = `${platform}-${archName}`;
  const archive = `nats-server-${version}-${target}.tar.gz`;
  return {version, target, archive, sha256: pinned[version][target]};
}

function validBinary(candidate) {
  if (!candidate || !fs.existsSync(candidate)) return false;
  try {
    if (!fs.statSync(candidate).isFile()) return false;
    const result = spawnSync(candidate, ['--version'], {encoding: 'utf8', timeout: 10_000});
    return result.status === 0 && /^nats-server: v\d+\.\d+\.\d+/.test(result.stdout.trim());
  } catch { return false; }
}

function hostMacVersion() {
  if (process.platform !== 'darwin') return '';
  return execFileSync('/usr/bin/sw_vers', ['-productVersion'], {encoding: 'utf8'}).trim();
}

export function verifyDigest(bytes, sha256) {
  return createHash('sha256').update(bytes).digest('hex') === sha256;
}

export function ensureNatsServer({
  env = process.env,
  home = os.homedir(),
  platform = process.platform,
  arch = process.arch,
  macVersion = hostMacVersion(),
} = {}) {
  if (env.NATS_SERVER_BIN) {
    if (!validBinary(env.NATS_SERVER_BIN)) throw new Error('NATS_SERVER_BIN is set but not executable as nats-server');
    return env.NATS_SERVER_BIN;
  }
  const external = [
    '/opt/homebrew/opt/nats-server/bin/nats-server',
    '/usr/local/opt/nats-server/bin/nats-server',
    '/usr/local/bin/nats-server',
    path.join(home, '.local/bin/nats-server'),
  ];
  for (const p of external) if (validBinary(p)) return p;

  const selected = releaseFor(platform, arch, macVersion);
  const destination = path.join(home, '.local/share/events-bus/bin', `nats-server-${selected.version}`);
  if (validBinary(destination)) return destination;
  const directory = path.dirname(destination);
  fs.mkdirSync(directory, {recursive: true, mode: 0o700});
  const stage = fs.mkdtempSync(path.join(directory, '.nats-stage-'));
  try {
    const asset = path.join(stage, selected.archive);
    const url = `https://github.com/nats-io/nats-server/releases/download/${selected.version}/${selected.archive}`;
    const download = spawnSync('/usr/bin/curl', ['--fail', '--location', '--silent', '--show-error', '--retry', '2', '--max-time', '90', url, '--output', asset],
      {encoding: 'utf8', timeout: 115_000});
    if (download.error || download.status !== 0) {
      throw new Error(`NATS download failed: ${(download.stderr || download.error?.message || 'unknown error').slice(0, 150)}`);
    }
    if (!verifyDigest(fs.readFileSync(asset), selected.sha256)) throw new Error('NATS SHA256 mismatch; refusing installation');
    const member = `nats-server-${selected.version}-${selected.target}/nats-server`;
    execFileSync('/usr/bin/tar', ['-xzf', asset, '-C', stage, member], {timeout: 20_000});
    const extracted = path.join(stage, member);
    if (!fs.lstatSync(extracted).isFile()) throw new Error('NATS release did not contain a regular executable');
    const ready = path.join(stage, 'nats-server');
    fs.copyFileSync(extracted, ready);
    fs.chmodSync(ready, 0o755);
    if (!validBinary(ready)) throw new Error(`NATS ${selected.version} cannot execute on this host`);
    fs.renameSync(ready, destination);
    return destination;
  } finally {
    fs.rmSync(stage, {recursive: true, force: true});
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname)) {
  try { process.stdout.write(`${ensureNatsServer()}\n`); }
  catch (error) { process.stderr.write(`${error.message}\n`); process.exitCode = 1; }
}
