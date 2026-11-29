import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { test } from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { command, removeFullExportStaging, waitForIdle } from './commands.mjs';

const startKey = 'PLASTIC_LIBRARY_START_FREE_GIB';
const stopKey = 'PLASTIC_LIBRARY_STOP_FREE_GIB';

function withFreeSpace(space, script, overrides = {}) {
  const env = { ...process.env };
  delete env[startKey];
  delete env[stopKey];
  return spawnSync(process.execPath, ['--input-type=module', '-e', `
    import fs from 'node:fs';
    import { syncBuiltinESMExports } from 'node:module';
    const space = ${JSON.stringify(space)};
    fs.statfsSync = () => ({ bavail: space.length > 1 ? space.shift() : space[0], bsize: 1024 ** 3 });
    syncBuiltinESMExports();
    const { command, requireSpace } = await import(${JSON.stringify(new URL('./commands.mjs', import.meta.url).href)});
    ${script}
  `], { env: { ...env, ...overrides }, encoding: 'utf8', timeout: 12_000 });
}

test('the project gate accepts the start floor and rejects slightly less free space', () => {
  for (const [floor, overrides] of [[33, {}], [51.5, { [startKey]: '51.5' }]]) {
    const script = 'requireSpace(); console.log("project can start");';
    const allowed = withFreeSpace([floor], script, overrides);
    assert.equal(allowed.status, 0, allowed.stderr);
    assert.equal(allowed.stdout.trim(), 'project can start');
    const denied = withFreeSpace([floor - 0.25], script, overrides);
    assert.equal(denied.status, 1, denied.stderr);
    assert(denied.stderr.includes(`Disk safety stop: ${(floor - 0.25).toFixed(2)} GiB free (<${floor})`), denied.stderr);
    assert.equal(denied.stdout, '');
  }
});

test('both disk limits reject invalid environment values before starting work', () => {
  for (const key of [startKey, stopKey]) {
    for (const value of ['', '  ', '28GiB', 'NaN', 'Infinity', '1e400', '0', '-1']) {
      const result = withFreeSpace([100], 'requireSpace(); console.log("project can start");', { [key]: value });
      assert.equal(result.status, 1, `${key}=${JSON.stringify(value)}\n${result.stderr}`);
      assert(result.stderr.includes(`${key} must be a finite positive number`), result.stderr);
      assert.equal(result.stdout, '');
    }
  }
});

test('a running export continues below the start floor and stops only below the stop floor',
  { skip: process.platform !== 'darwin' }, (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'plastic-disk-test-'));
    t.after(() => rmSync(dir, { recursive: true, force: true }));
    for (const [floor, overrides] of [[28, {}], [36.5, { [startKey]: '45', [stopKey]: '36.5' }]]) {
      const result = withFreeSpace([floor + 2, floor, floor - 0.25], `
        const render = await command(${JSON.stringify(dir)}, 'export-${floor}', process.execPath,
          ['-e', 'console.log(42); setInterval(() => {}, 1000);'], { timeout: 9000 });
        console.log(JSON.stringify([render.ok, render.json, render.signal, render.reason]));
      `, overrides);
      assert.equal(result.status, 0, result.stderr);
      assert.deepEqual(JSON.parse(result.stdout), [false, 42, 'SIGTERM',
        `Disk safety stop: ${(floor - 0.25).toFixed(2)} GiB free (<${floor})`]);
    }
  });

test('cleans an interrupted full export without removing proof files', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'plastic-cleanup-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const staging = join(dir, 'full.mp4.plastic-123-0.tmp');
  mkdirSync(staging);
  writeFileSync(join(staging, 'audio.wav'), 'temporary audio');
  writeFileSync(join(dir, 'full.mp4.123.1795121264391974000.0.partial'), 'partial video');
  writeFileSync(join(dir, 'other.mp4.123.1795121264391974000.0.partial'), 'unrelated video');
  writeFileSync(join(dir, 'render.stderr'), 'export interrupted');

  removeFullExportStaging(dir);

  assert.deepEqual(readdirSync(dir).sort(), ['other.mp4.123.1795121264391974000.0.partial', 'render.stderr']);
  assert.equal(readFileSync(join(dir, 'render.stderr'), 'utf8'), 'export interrupted');
});

test('preserves command output and exit status with a runner lease', { skip: process.platform !== 'darwin' }, async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'plastic-lease-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const result = await command(dir, 'normal', '/bin/sh', ['-c', 'printf "42\\n"; printf "log\\n" >&2; exit 7'],
    { timed: true, timeout: 10_000, watchSpace: false });
  assert.equal(result.code, 7);
  assert.equal(result.json, 42);
  assert.match(result.stderr, /^log\n[\s\S]*\breal\b/);
});

test('stops a detached proof command when its runner dies', { skip: process.platform !== 'darwin' }, async () => {
  const dir = mkdtempSync(join(tmpdir(), 'plastic-lease-test-'));
  const ready = join(dir, 'ready');
  const stopped = join(dir, 'stopped');
  const worker = `const fs = require('node:fs');
    process.on('SIGTERM', () => { fs.writeFileSync(process.argv[2], 'TERM'); process.exit(0); });
    fs.writeFileSync(process.argv[1], String(process.pid));
    setInterval(() => {}, 1000);`;
  const runner = spawn(process.execPath, ['--input-type=module', '-e', `
    import { command } from ${JSON.stringify(new URL('./commands.mjs', import.meta.url).href)};
    await command(${JSON.stringify(dir)}, 'leased', process.execPath, ['-e', ${JSON.stringify(worker)},
      ${JSON.stringify(ready)}, ${JSON.stringify(stopped)}], { watchSpace: false });
  `], { stdio: 'ignore' });
  const exited = once(runner, 'exit');
  const waitForFile = async (path, limit) => {
    const until = Date.now() + limit;
    while (!existsSync(path) && Date.now() < until) await delay(25);
    assert(existsSync(path), 'Expected ' + path);
  };
  try {
    await waitForFile(ready, 10_000);
    assert(runner.kill('SIGKILL'));
    assert.deepEqual(await exited, [null, 'SIGKILL']);
    await waitForFile(stopped, 3000);
    assert.equal(readFileSync(stopped, 'utf8'), 'TERM');
  } finally {
    if (runner.exitCode === null && runner.signalCode === null) runner.kill('SIGKILL');
    await exited;
    try {
      if (existsSync(ready) && !existsSync(stopped)) {
        process.kill(Number(readFileSync(ready, 'utf8')), 'SIGKILL');
      }
    } catch (error) {
      if (error.code !== 'ESRCH') throw error;
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }
});

test('the lease reaps a proof worker that does not exit on TERM', { skip: process.platform !== 'darwin' }, async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'plastic-lease-escalation-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const ready = join(dir, 'ready');
  const worker = `process.on('SIGTERM', () => {});
    require('node:fs').writeFileSync(process.argv[1], String(process.pid));
    setInterval(() => {}, 1000);`;
  const runner = spawn(process.execPath, ['--input-type=module', '-e', `
    import { command } from ${JSON.stringify(new URL('./commands.mjs', import.meta.url).href)};
    await command(${JSON.stringify(dir)}, 'leased', process.execPath, ['-e', ${JSON.stringify(worker)},
      ${JSON.stringify(ready)}], { watchSpace: false });
  `], { stdio: 'ignore' });
  const exited = once(runner, 'exit');
  let pid;
  const workerAlive = () => {
    try { process.kill(pid, 0); return true; }
    catch (error) { if (error.code === 'ESRCH') return false; throw error; }
  };
  try {
    const started = Date.now() + 15_000;
    while (!existsSync(ready) && Date.now() < started) await delay(25);
    pid = Number(readFileSync(ready, 'utf8'));
    assert(pid > 0 && workerAlive(), 'The detached worker must be active');
    assert(runner.kill('SIGKILL'));
    assert.deepEqual(await exited, [null, 'SIGKILL']);
    const stopped = Date.now() + 5500;
    while (workerAlive() && Date.now() < stopped) await delay(25);
    assert.equal(workerAlive(), false, 'A worker that ignores TERM must still exit');
  } finally {
    if (runner.exitCode === null && runner.signalCode === null) runner.kill('SIGKILL');
    await exited;
    if (pid && workerAlive()) process.kill(pid, 'SIGKILL');
  }
});

test('a proof command rejects an unwritable log without replacing it', { skip: process.platform !== 'darwin' }, async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'plastic-log-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const log = join(dir, 'occupied.json');
  writeFileSync(log, 'keep log');
  await assert.rejects(command(dir, 'occupied', process.execPath, ['-e', 'setInterval(() => {}, 1000)'],
    { watchSpace: false, timeout: 5000 }), /occupied: EEXIST/);
  assert.equal(readFileSync(log, 'utf8'), 'keep log');
});

test('a stalled proof command returns a deadline failure', { skip: process.platform !== 'darwin' }, async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'plastic-deadline-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const result = await command(dir, 'stalled', process.execPath, ['-e', 'setInterval(() => {}, 1000)'],
    { watchSpace: false, timeout: 200 });
  assert.equal(result.ok, false);
  assert.equal(result.reason, 'command timed out');
  assert.equal(result.signal, 'SIGTERM');
});

test('the owner can turn the idle gate off for windowless library exports', async () => {
  const saved = process.env.PLASTIC_LIBRARY_IDLE_GATE;
  process.env.PLASTIC_LIBRARY_IDLE_GATE = 'off';
  try {
    // A directory that cannot exist proves no idle probe ran.
    assert.equal(await waitForIdle('/nonexistent/idle-gate-off', 'test', 0, 600), -1);
  } finally {
    if (saved === undefined) delete process.env.PLASTIC_LIBRARY_IDLE_GATE; else process.env.PLASTIC_LIBRARY_IDLE_GATE = saved;
  }
});
