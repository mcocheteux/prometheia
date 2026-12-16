import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { stageWindowsDistribution } from './package-windows-distribution.mjs';

const name = 'Prometheia_0.5.0_x64-setup.exe';
const thumbprint = 'AB'.repeat(20);
const source = '17'.repeat(20);
const trusted = { status: 'Valid', type: 'Authenticode', thumbprint, timestamped: true };

function fixture(t) {
  const directory = mkdtempSync(join(tmpdir(), 'prometheia-windows-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const installer = join(directory, name);
  const output = join(directory, 'distribution', '0.5.0');
  const bytes = Buffer.from('synthetic signed installer');
  writeFileSync(installer, bytes);
  return { installer, output, bytes };
}

test('stages the exact verified Windows installer and a checksum without replacing an earlier candidate', t => {
  const { installer, output, bytes } = fixture(t);
  const signingConfigSha256 = '07'.repeat(32);
  stageWindowsDistribution(installer, output, thumbprint, source, file => {
    assert.notEqual(file, installer);
    assert.deepEqual(readFileSync(file), bytes);
    return trusted;
  }, signingConfigSha256);
  assert.deepEqual(readFileSync(join(output, name)), bytes);
  const hash = createHash('sha256').update(bytes).digest('hex');
  assert.equal(readFileSync(join(output, `${name}.sha256`), 'utf8'), `${hash}  ${name}\n`);
  assert.equal(readFileSync(join(output, 'source-commit.txt'), 'utf8'), `${source}\n`);
  assert.deepEqual(JSON.parse(readFileSync(join(output, 'verification.json'), 'utf8')), {
    platform: 'windows-x64', kind: 'windows-authenticode', source_commit: source, sha256: hash,
    signer_thumbprint: thumbprint, timestamped: true, signing_config_sha256: signingConfigSha256,
  });

  writeFileSync(installer, 'another signed installer');
  assert.throws(() => stageWindowsDistribution(installer, output, thumbprint, source, () => trusted));
  assert.deepEqual(readFileSync(join(output, name)), bytes);
});

test('rejects untrusted, catalog-only, wrong-publisher and untimestamped Windows signatures', t => {
  const { installer, output } = fixture(t);
  const invalid = [
    [{ status: 'NotSigned' }, /valid embedded/],
    [{ status: 'NotTrusted' }, /valid embedded/],
    [{ type: 'Catalog' }, /valid embedded/],
    [{ thumbprint: 'CD'.repeat(20) }, /expected certificate/],
    [{ timestamped: false }, /missing a timestamp/],
  ];
  for (const [properties, error] of invalid) {
    assert.throws(() => stageWindowsDistribution(installer, output, thumbprint, source, () => ({
      ...trusted, ...properties,
    })), error);
    assert.equal(existsSync(output), false);
    assert.deepEqual(readdirSync(join(output, '..')), []);
  }
});
