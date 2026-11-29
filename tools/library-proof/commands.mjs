import { spawn } from 'node:child_process';
import { createWriteStream, lstatSync, mkdirSync, readdirSync, readFileSync, rmSync, statfsSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { pipeline } from 'node:stream/promises';
import { setTimeout as delay } from 'node:timers/promises';

export const root = fileURLToPath(new URL('../../', import.meta.url));
export const proof = join(root, '.local/proofs/library');
export const plastic = resolve(process.env.PLASTIC_LIBRARY_PROOF_BIN ?? join(root, 'target/release/plastic'));
export const read = (file) => JSON.parse(readFileSync(file, 'utf8'));
export const flicks = 705_600_000;
const chrome = process.env.PLASTIC_CHROME ?? join(homedir(),
  'Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell');
const gib = 1024 ** 3;
function diskLimit(key, fallback) {
  const limit = Number(process.env[key] ?? fallback);
  if (!Number.isFinite(limit) || limit <= 0) throw new Error(key + ' must be a finite positive number');
  return limit;
}
const startFreeGiB = diskLimit('PLASTIC_LIBRARY_START_FREE_GIB', 33);
const stopFreeGiB = diskLimit('PLASTIC_LIBRARY_STOP_FREE_GIB', 28);
let interrupted = false;
// The detached command must not outlive the runner that owns its report.
const withLease = `
  set -euo pipefail
  trap 'printf "FAILED: line %s, exit %s\\n" "$LINENO" "$?" >&2' ERR
  (
    trap '' TERM
    if ! IFS= read -r lease <&3; then
      kill -TERM -- "-$$"
      /bin/sleep 3
      kill -KILL -- "-$$"
    fi
  ) </dev/null >/dev/null 2>&1 &
  exec "$@" 3<&-
`;

export function privateDirectory(directory) {
  const local = join(root, '.local');
  mkdirSync(local, { recursive: true });
  for (const path of [local, dirname(proof), proof, directory]) {
    mkdirSync(path, { recursive: true });
    if (!lstatSync(path).isDirectory()) throw new Error('Not a private directory: ' + path);
  }
  return directory;
}

export function freeBytes() {
  const disk = statfsSync(root);
  return disk.bavail * disk.bsize;
}

export function takeLibraryLock() {
  const lock = join(privateDirectory(proof), '.running');
  try {
    writeFileSync(lock, process.pid + '\n', { flag: 'wx' });
  } catch (error) {
    if (error.code === 'EEXIST') throw new Error('Library proof is already running; use parity --jobs 1');
    throw error;
  }
  return () => rmSync(lock);
}

function diskStop(minimumGiB) {
  const freeGiB = freeBytes() / gib;
  if (freeGiB < minimumGiB) {
    return `Disk safety stop: ${freeGiB.toFixed(2)} GiB free (<${minimumGiB})`;
  }
}

export function requireSpace(minimumGiB = startFreeGiB) {
  if (interrupted) throw new Error('Proof interrupted');
  const reason = diskStop(minimumGiB);
  if (reason) throw new Error(reason);
}

export async function command(dir, label, program, args, { timed = false, timeout = 30 * 60_000, watchSpace = true } = {}) {
  if (watchSpace) requireSpace(stopFreeGiB);
  const stdout = join(dir, label + '.json');
  const stderr = join(dir, label + '.stderr');
  const home = join(dir, 'home');
  const tmp = join(dir, 'tmp');
  for (const path of [home, tmp]) mkdirSync(path, { recursive: true });
  const options = {
    cwd: root, detached: true, stdio: ['ignore', 'pipe', 'pipe', 'pipe'],
    env: { ...process.env, HOME: home, TMPDIR: tmp, PLASTIC_HOME: root, PLASTIC_CHROME: chrome,
      PLASTIC_LIBRARY: join(dir, 'projects'), PLASTIC_CODE_CACHE: join(home, 'code') },
  };
  const argv = ['-b', 'nice', '-n', '10', '/bin/bash', '-c', withLease, 'library-proof',
    ...(timed ? ['/usr/bin/time', '-l'] : []), program, ...args];
  const child = spawn('/usr/sbin/taskpolicy', argv, options);
  child.once('exit', () => child.stdio[3].destroy());
  let reason;
  let escalation;
  const signalGroup = (signal) => {
    if (!child.pid) return;
    try { process.kill(-child.pid, signal); } catch (error) { if (error.code !== 'ESRCH') throw error; }
  };
  const stop = (why) => {
    if (reason) return;
    reason = why;
    signalGroup('SIGTERM');
    escalation = setTimeout(() => signalGroup('SIGKILL'), 3000).unref();
  };
  const interrupt = () => { interrupted = true; stop('interrupted'); };
  process.once('SIGINT', interrupt);
  process.once('SIGTERM', interrupt);
  const diskCheck = watchSpace ? setInterval(() => {
    const reason = diskStop(stopFreeGiB);
    if (reason) stop(reason);
  }, 2000) : undefined;
  const deadline = setTimeout(() => stop('command timed out'), timeout);
  const closed = new Promise((finish, reject) => {
    child.once('error', reject);
    child.once('close', (code, signal) => finish({ code, signal }));
  });
  const pending = [closed, pipeline(child.stdout, createWriteStream(stdout, { flags: 'wx' })),
    pipeline(child.stderr, createWriteStream(stderr, { flags: 'wx' }))];
  try {
    const [{ code, signal }] = await Promise.all(pending);
    let json;
    try { json = read(stdout); } catch (error) { if (!(error instanceof SyntaxError)) throw error; }
    return { ok: code === 0 && !reason, code, signal, reason, json, stderr: readFileSync(stderr, 'utf8') };
  } catch (error) {
    stop('command or log failed');
    await Promise.allSettled(pending);
    throw new Error(label + ': ' + error.message, { cause: error });
  } finally {
    clearInterval(diskCheck);
    clearTimeout(deadline);
    clearTimeout(escalation);
    process.removeListener('SIGINT', interrupt);
    process.removeListener('SIGTERM', interrupt);
  }
}

export const cli = (dir, label, args, options) => command(dir, label, plastic, [...args, '--json'], options);

export function copiedBundle(slug, name) {
  return join(proof, slug, name + '.bundle');
}

export function removeFullExportStaging(dir) {
  for (const entry of readdirSync(dir)) {
    if (/^(full|range|empty)\.mp4\.plastic-\d+-\d+\.tmp$/.test(entry)) {
      rmSync(join(dir, entry), { recursive: true, force: true });
    } else if (/^(full|range|empty)\.mp4\.\d+\.\d+\.\d+\.partial$/.test(entry)) {
      rmSync(join(dir, entry), { force: true });
    }
  }
}

let mustWait = false;
let idleChecks = 0;
export async function waitForIdle(dir, phase, maxWait = Infinity, minIdle = 60) {
  // Library proofs are exports with no windows; the owner may run them while active.
  if (process.env.PLASTIC_LIBRARY_IDLE_GATE === 'off') return -1;
  const start = Date.now();
  for (;;) {
    const label = 'idle-' + phase + '-' + (++idleChecks);
    const check = await command(dir, label, '/bin/bash', ['-c', `
      set -euo pipefail
      trap 'printf "FAILED: line %s, exit %s\\n" "$LINENO" "$?" >&2' ERR
      /usr/sbin/ioreg -c IOHIDSystem | /usr/bin/awk '/HIDIdleTime/ && !seen {s=int($NF/1e9); seen=1} END {if (!seen) exit 1; print s}'
    `], { timeout: 20_000 });
    const idle = check.json;
    if (!check.ok || !Number.isInteger(idle)) throw new Error('Cannot read HIDIdleTime: ' + (check.reason ?? check.stderr));
    if (idle < 60) mustWait = true;
    if (idle >= (mustWait ? 600 : minIdle)) {
      mustWait = false;
      return idle;
    }
    if (Date.now() >= start + maxWait) throw new Error('HID idle gate: waiting for 600 seconds');
    console.log(phase + ': HID idle ' + idle + 's; waiting for 600s');
    await delay(15_000);
  }
}

export async function probe(dir, label, file, count = false, options) {
  return command(dir, label, 'ffprobe', ['-v', 'error', ...(count ? ['-count_frames'] : []),
    '-show_entries', 'stream=codec_type,width,height,r_frame_rate,start_time,duration,nb_frames,nb_read_frames:format=duration',
    '-of', 'json', file], options);
}
