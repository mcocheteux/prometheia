import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { delimiter, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const upstream = '1.76.1';
const goVersion = '1.27.5';
const sourceDigest = '5fc4291ed3323bf39ea073b030b02afecf0b016d9e465b66d59f03781877cdaf';
const hosts = {
  'linux-x64': ['linux-amd64', 'x86_64-unknown-linux-gnu', '174b28eaedab04ef98bf14ee72d24122d14f66fcde618c76028b61d9f88fff91', '020570e6bba0b1aa6277cab1872ed106c083f88bc248bcfd5f6198b9e4e46f52'],
  'linux-arm64': ['linux-arm64', 'aarch64-unknown-linux-gnu', '6646f0fca41f88090aef3ebbfc2b93a80b33c329f16f8a140302809eea0ebbdb'],
  'darwin-x64': ['darwin-amd64', 'x86_64-apple-darwin', '830cfc7aa9cac957f03908131bee2a0e0e5d5b22f1596e2b5dcdd8740e1ee597'],
  'darwin-arm64': ['darwin-arm64', 'aarch64-apple-darwin', 'fc3e42ad253316ca380b8c79650e5949a2070035240bcba14020400eef19d2b0'],
  'win32-x64': ['windows-amd64', 'x86_64-pc-windows-msvc', 'd32fac0b088b92c35df5c230fd5e8a71f3b68c5196c5c53dd349cbcb989e1847', 'c0a188cb877427a4729f4e386e01dd3a1c6fb7b0ac3142d338e550b87ff3d714'],
};
const host = hosts[`${process.platform}-${process.arch}`];
if (!host) throw new Error('No bundled rclone for this platform and architecture.');

const [platform, triple, goDigest, helperDigest] = host;
const windows = process.platform === 'win32';
const suffix = windows ? '.exe' : '';
const toolchainTar = windows ? join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'tar.exe') : 'tar';
// Windows' system tar rejects the UTF-8 paths in the rclone source archive.
// Git for Windows includes GNU tar, while the system tar can extract the Go ZIP.
const sourceTar = windows
  ? join(execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim(), '../../..', 'usr', 'bin', 'tar.exe')
  : toolchainTar;
const sourceTarFlags = windows ? ['--force-local'] : [];
const sourceTarOptions = windows
  ? { env: { ...process.env, LC_ALL: 'C.UTF-8', PATH: [dirname(sourceTar), process.env.PATH].join(delimiter) } }
  : undefined;
const output = fileURLToPath(new URL('../src-tauri/target/cloud-tools/', import.meta.url));
mkdirSync(output, { recursive: true });

function verifies(path, expected) {
  try {
    return createHash('sha256').update(readFileSync(path)).digest('hex') === expected;
  } catch (error) {
    if (error.code === 'ENOENT') return false;
    throw error;
  }
}

function download(name, url, expected) {
  const cached = join(output, name);
  if (verifies(cached, expected)) return cached;
  const scratch = mkdtempSync(join(output, 'fetch-'));
  const partial = join(scratch, name);
  try {
    execFileSync(windows ? 'curl.exe' : 'curl', [
      '--fail', '--silent', '--show-error', '--location', '--retry', '3', url, '-o', partial,
    ], { stdio: 'inherit' });
    if (!verifies(partial, expected)) throw new Error(`Invalid checksum for ${name}.`);
    renameSync(partial, cached);
    return cached;
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

const archive = download(
  `rclone-${upstream}-source.tar.gz`,
  `https://codeload.github.com/rclone/rclone/tar.gz/refs/tags/v${upstream}`,
  sourceDigest,
);
const sourceArchive = windows ? archive.replaceAll('\\', '/') : archive;
const notice = execFileSync(sourceTar, [...sourceTarFlags, '-xOf', sourceArchive, `rclone-${upstream}/COPYING`], sourceTarOptions);
writeFileSync(join(output, 'rclone-README.txt'), notice);

const helper = join(output, `prometheia-rclone-${triple}${suffix}`);
if (helperDigest && verifies(helper, helperDigest)) process.exit(0);

const scratch = mkdtempSync(join(output, 'rclone-build-'));
try {
  const source = join(scratch, 'source');
  mkdirSync(source);
  execFileSync(sourceTar, [...sourceTarFlags, '-xf', sourceArchive, '--strip-components', '1'], {
    ...sourceTarOptions,
    cwd: source,
  });
  const patch = fileURLToPath(new URL('./rclone-go-security.patch', import.meta.url));
  execFileSync('git', ['apply', '--unidiff-zero', patch], { cwd: source, env: { ...process.env, GIT_CEILING_DIRECTORIES: scratch }, stdio: 'inherit' });

  const goArchive = `go${goVersion}.${platform}.${windows ? 'zip' : 'tar.gz'}`;
  const goPackage = download(goArchive, `https://go.dev/dl/${goArchive}`, goDigest);
  execFileSync(toolchainTar, ['-xf', goPackage, '-C', scratch]);
  const go = join(scratch, 'go', 'bin', `go${suffix}`);
  const built = join(scratch, `rclone${suffix}`);
  const [os, arch] = platform.split('-');
  execFileSync(go, [
    'build', '-mod=readonly', '-trimpath', '-buildvcs=false', '-tags', 'cmount',
    '-ldflags', '-s -w', '-o', built, '.',
  ], {
    cwd: source,
    env: { ...process.env, GOOS: os, GOARCH: arch, CGO_ENABLED: '0',
      GOENV: 'off', GOTOOLCHAIN: 'local', GOWORK: 'off', GOFLAGS: '',
      GOMAXPROCS: process.env.GOMAXPROCS || '6' },
    stdio: 'inherit',
  });
  if (helperDigest && !verifies(built, helperDigest)) {
    throw new Error(`The built helper digest differs for ${platform}.`);
  }
  copyFileSync(built, helper);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
