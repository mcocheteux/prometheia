import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const target = 'x86_64-pc-windows-msvc';
const signatureCommand = Buffer.from(`
  $ErrorActionPreference = 'Stop'
  $signature = Get-AuthenticodeSignature -LiteralPath $env:PROMETHEIA_VERIFY_FILE
  @{
    status = $signature.Status.ToString()
    type = $signature.SignatureType.ToString()
    thumbprint = $signature.SignerCertificate.Thumbprint
    timestamped = ($null -ne $signature.TimeStamperCertificate)
  } | ConvertTo-Json -Compress
`, 'utf16le').toString('base64');

function readSignature(file) {
  const json = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', signatureCommand], {
    encoding: 'utf8',
    env: { ...process.env, PROMETHEIA_VERIFY_FILE: file },
  });
  return JSON.parse(json);
}

export function stageWindowsDistribution(installer, output, thumbprint, sourceCommit,
  inspect = readSignature, signingConfigSha256) {
  const parent = dirname(output);
  mkdirSync(parent, { recursive: true });
  const scratch = mkdtempSync(join(parent, '.nsis-'));
  try {
    const name = basename(installer);
    const file = join(scratch, name);
    copyFileSync(installer, file);
    const signature = inspect(file);
    if (signature.status !== 'Valid' || signature.type !== 'Authenticode') {
      throw new Error(`The installer needs a valid embedded Authenticode signature (status: ${signature.status}).`);
    }
    if (signature.thumbprint?.toUpperCase() !== thumbprint) {
      throw new Error('The installer signer does not match the expected certificate thumbprint.');
    }
    if (!signature.timestamped) {
      throw new Error('The installer signature is missing a timestamp.');
    }
    const hash = createHash('sha256').update(readFileSync(file)).digest('hex');
    writeFileSync(`${file}.sha256`, `${hash}  ${name}\n`);
    writeFileSync(join(scratch, 'source-commit.txt'), `${sourceCommit}\n`);
    writeFileSync(join(scratch, 'verification.json'), JSON.stringify({
      platform: 'windows-x64', kind: 'windows-authenticode', source_commit: sourceCommit, sha256: hash,
      signer_thumbprint: thumbprint, timestamped: true, signing_config_sha256: signingConfigSha256,
    }, null, 2) + '\n');
    renameSync(scratch, output);
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

function cleanSourceCommit() {
  const options = { cwd: root, encoding: 'utf8' };
  if (execFileSync('git', ['status', '--porcelain', '--untracked-files=normal'], options).trim()) {
    throw new Error('Build distribution artifacts from a clean source commit.');
  }
  return execFileSync('git', ['rev-parse', 'HEAD'], options).trim();
}

function build() {
  if (process.platform !== 'win32' || process.arch !== 'x64') {
    throw new Error('Build the Windows installer with x64 Node on Windows.');
  }
  const [config, expectedSigner] = process.argv.slice(2);
  const thumbprint = expectedSigner?.replace(/\s/g, '').toUpperCase();
  if (process.argv.length !== 4 || !config || !/^[A-F0-9]{40}$/.test(thumbprint ?? '')) {
    throw new Error('Usage: npm run package:windows:distribution -- <signing-config.json> <certificate-thumbprint>');
  }
  const windows = JSON.parse(readFileSync(resolve(config), 'utf8')).bundle?.windows;
  if (!windows?.signCommand && !windows?.certificateThumbprint) {
    throw new Error('Set bundle.windows.signCommand or bundle.windows.certificateThumbprint in the signing configuration.');
  }
  const { version } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
  const buildDir = join(root, 'src-tauri', 'target', 'windows-distribution');
  const output = join(root, 'src-tauri', 'target', 'release', 'bundle', 'nsis-distribution', version);
  if (existsSync(output)) {
    throw new Error(`Distribution output already exists: ${output}`);
  }
  const sourceCommit = cleanSourceCommit();
  const signingOverlay = JSON.stringify({ bundle: { windows } });
  const signingConfigSha256 = createHash('sha256').update(signingOverlay).digest('hex');
  const options = { cwd: root, stdio: 'inherit', env: { ...process.env, CARGO_TARGET_DIR: buildDir } };
  execFileSync(process.execPath, ['tooling/prepare-rclone.mjs'], options);
  execFileSync(process.execPath, [
    'node_modules/@tauri-apps/cli/tauri.js', 'build', '--target', target, '--bundles', 'nsis',
    '--config', 'src-tauri/tauri.cloud.conf.json', '--config', signingOverlay,
    '--', '--locked',
  ], options);
  const installer = join(buildDir, target, 'release', 'bundle', 'nsis', `Prometheia_${version}_x64-setup.exe`);
  if (cleanSourceCommit() !== sourceCommit) throw new Error('The source changed during the distribution build.');
  stageWindowsDistribution(installer, output, thumbprint, sourceCommit, readSignature, signingConfigSha256);
  console.log(`Verified Windows installer and SHA-256 checksum in ${output}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    build();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
