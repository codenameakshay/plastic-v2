// Run after the release build and the reference editor reference have been prepared.
// node tools/gui-proof/layout-evidence.mjs <proof directory> [GUI layout-preview directory]
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const [out, preview] = process.argv.slice(2).map(path => resolve(path));
assert(out, 'Pass a proof directory with sequence.bundle and reference/');
const plastic = fileURLToPath(new URL('../../target/release/plastic', import.meta.url));
const artifact = (...parts) => join(out, ...parts);
const projects = mkdtempSync(artifact('projects-'));
const times = [[0, '0.000'], [60, '2.000'], [120, '4.000'], [138, '4.600']];
const run = (command, args, input) => {
    const result = spawnSync(command, args, {
        input, encoding: 'utf8', env: { ...process.env, PLASTIC_CODE_CACHE: artifact('code-cache') },
    });
    if (result.error) throw result.error;
    assert.equal(result.status, 0, `${command} ${args.join(' ')}\n${result.stderr}`);
    return result;
};
const ffmpeg = (...args) => run('ffmpeg', ['-nostdin', '-hide_banner', '-y', ...args]);
const ffprobe = (path, fields) => JSON.parse(run('ffprobe', [
    '-v', 'error', '-select_streams', 'v:0', '-show_entries', `stream=${fields}`, '-of', 'json', path,
]).stdout).streams[0];
const bundle = artifact('sequence.bundle');
const project = join(projects, 'evidence.plastic');
const movie = artifact('sequence.mp4');
const look = artifact('look');
const decoded = artifact('export-frames');
mkdirSync(decoded, { recursive: true });
if (preview) mkdirSync(artifact('editor-frames'), { recursive: true });
const imported = JSON.parse(run(plastic, ['import', bundle, '--out', project]).stdout);
assert.deepEqual(imported.warnings, []);
assert.equal(imported.unsupported, 0);
run(plastic, ['look', project, '--at', times.map(([, t]) => t).join(','), '--width', '640', '--out', look]);
run(plastic, ['render', project, '--from', '0', '--to', '6', '--codec', 'h264', '--out', movie]);
const exportStream = ffprobe(movie, 'codec_name,duration,nb_frames');
assert.equal(exportStream.codec_name, 'h264');
assert.equal(Number(exportStream.duration), 6);
assert.equal(Number(exportStream.nb_frames), 180);

const paths = [];
const metrics = [];
const png = ['-frames:v', '1', '-update', '1'];
for (const [frame, time] of times) {
    const tag = time.replace('.', '_');
    const reference = artifact('reference', `frame-${tag}.png`);
    const still = join(look, `frame-${time}.png`);
    const exported = join(decoded, `frame-${time}.png`);
    ffmpeg('-v', 'error', '-i', movie, '-vf', `select=eq(n\\,${frame}),scale=640:360:flags=area`, ...png, exported);
    const row = { reference, look: still, export: exported };
    if (preview) {
        const screenshot = join(preview, `frame-${tag}.png`);
        const geometry = JSON.parse(readFileSync(join(preview, `frame-${tag}.json`)));
        const { width, height } = ffprobe(screenshot, 'width,height');
        const [vw, vh] = geometry.viewport;
        const [x, bottom, w, h] = geometry.picture;
        const crop = [w * width / vw, h * height / vh, x * width / vw, (vh - (bottom + h)) * height / vh].map(Math.round);
        row.editor = artifact('editor-frames', `frame-${time}.png`);
        // macOS captures in the display profile. Compare sRGB samples, not raw Display P3 samples.
        const srgb = join(projects, `screenshot-${tag}.png`);
        run('/usr/bin/sips', ['--matchTo', '/System/Library/ColorSync/Profiles/sRGB Profile.icc', screenshot, '--out', srgb]);
        ffmpeg('-v', 'error', '-i', srgb, '-vf', `crop=${crop.join(':')}:exact=1,scale=640:360:flags=area`, ...png, row.editor);
    }
    const match = { time: Number(time), frame };
    for (const [label, path] of Object.entries(row).slice(1)) {
        const { stderr } = ffmpeg('-i', reference, '-i', path, '-lavfi',
            '[0:v]format=gbrp[a];[1:v]format=gbrp[b];[a][b]ssim', '-frames:v', '1', '-f', 'null', '-');
        match[label] = Number(stderr.match(/\bAll:([\d.]+)/)?.[1]);
        assert(Number.isFinite(match[label]), stderr);
    }
    metrics.push(match);
    paths.push(...Object.values(row));
}
const columns = preview ? 4 : 3;
const inputs = paths.flatMap(path => ['-i', path]);
const layout = paths.map((_, i) => `${(i % columns) * 640}_${Math.floor(i / columns) * 360}`).join('|');
const layers = paths.map((_, i) => `[${i}:v]`).join('');
ffmpeg('-v', 'error', ...inputs, '-filter_complex', `${layers}xstack=inputs=${paths.length}:layout=${layout}`, ...png, artifact('comparison.png'));

// Keep the movie and frame comparisons at the original edit. Exercise both agent routes on a separate import.
const edit = join(projects, 'agent-edit.plastic');
run(plastic, ['import', bundle, '--out', edit]);
const print = () => run(plastic, ['source', 'print', edit, '--tsx']).stdout;
const rev = source => source.match(/^\/\/ plastic:rev (\S+)/m)[1];
const source = print();
const edited = source.replace('pip-bottom-right', 'pip-top-left');
assert.notEqual(edited, source);
const editFile = artifact('agent-edit.tsx');
writeFileSync(editFile, edited);
const cliCheck = JSON.parse(run(plastic, ['source', 'check', edit, editFile]).stdout);
assert.equal(print(), source);
const cliApply = JSON.parse(run(plastic, ['source', 'apply', edit, editFile, '--expect-rev', rev(source)]).stdout);
assert.match(print(), /layoutPresetId="pip-top-left"/);
const mcp = name => {
    const source = print();
    const request = { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: {
        project: edit, rev: rev(source), edits: [{ oldText: 'zoomScale={1.4}', newText: 'zoomScale={1.7}' }],
    } } };
    const response = JSON.parse(run(plastic, ['mcp'], `${JSON.stringify(request)}\n`).stdout);
    assert(!response.error && !response.result.isError, JSON.stringify(response));
    return JSON.parse(response.result.content[0].text);
};
const mcpCheck = mcp('check_timeline');
assert.match(print(), /zoomScale=\{1\.4\}/);
const mcpApply = mcp('apply_timeline');
assert.match(print(), /zoomScale=\{1\.7\}/);
run(plastic, ['undo', edit]);
assert.match(print(), /zoomScale=\{1\.4\}/);
const report = { imported, exportStream, columns: preview ? ['the reference editor', 'look', 'H.264', 'editor'] : ['the reference editor', 'look', 'H.264'], metrics, cliCheck, cliApply, mcpCheck, mcpApply };
writeFileSync(artifact('comparison.json'), `${JSON.stringify(report, null, 2)}\n`);
process.stdout.write(`${JSON.stringify({ exportStream, metrics }, null, 2)}\n`);
