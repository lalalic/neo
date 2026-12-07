import test from 'node:test';
import assert from 'node:assert/strict';
import {releaseFor, verifyDigest} from './install-nats-server.mjs';

test('Big Sur Intel and Monterey Apple Silicon choose compatible NATS release', () => {
  assert.equal(releaseFor('darwin', 'x64', '11.7.9').version, 'v2.10.26');
  assert.equal(releaseFor('darwin', 'arm64', '12.6.4').version, 'v2.10.26');
  assert.equal(releaseFor('darwin', 'x64', '11.7.9').sha256,
    'c90e94a1a9537304ab59f9056baca6a3138d17c13d7fe218ccbbd24ca08ee8e9');
});
test('modern Darwin and Linux choose pinned modern archive per architecture', () => {
  assert.equal(releaseFor('darwin', 'arm64', '15.4').version, 'v2.15.3');
  assert.equal(releaseFor('linux', 'x64').archive, 'nats-server-v2.15.3-linux-amd64.tar.gz');
  assert.equal(releaseFor('linux', 'arm64').sha256.length, 64);
});
test('unsupported hosts fail closed', () => {
  assert.throws(() => releaseFor('win32', 'x64'));
  assert.throws(() => releaseFor('darwin', 'ia32', '11.7.9'));
  assert.throws(() => releaseFor('darwin', 'x64', '10.15.7'));
});
test('SHA256 validation rejects modified artifacts', () => {
  assert.ok(verifyDigest(Buffer.from('abc'),
    'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'));
  assert.equal(verifyDigest(Buffer.from('abd'),
    'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'), false);
});
