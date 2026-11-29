import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import test from 'node:test';

const evaluate = source => spawnSync(process.execPath, [new URL('./eval.mjs', import.meta.url).pathname, '-'], {
  input: source, encoding: 'utf8',
});

test('rejects attributes that cannot round-trip as literal JSON', () => {
  for (const expression of [
    'undefined', 'NaN', 'Infinity', '() => 1', 'Symbol("lost")', 'new Date(0)',
    '({nested:undefined})', '({[Symbol("lost")]:1})',
    'Object.assign([], {lost:1})',
    '(() => {const x = {}; x.loop = x; return x;})()',
  ]) {
    const result = evaluate(`export default <timeline><track><text id="x" start={0} end={1} future={${expression}}/></track></timeline>;`);
    assert.notEqual(result.status, 0, `silently accepted ${expression}`);
    assert.match(result.stderr, /literal|JSON/i);
    assert.equal(result.stdout, '');
  }
});

test('keeps JSON attributes and flattens conditional generated children', () => {
  const result = evaluate('export default <timeline><track>{[false, null, undefined, [<text key="k" id="x" start={0} end={1} future={{nested:[true,null,2]}}/>]]}</track></timeline>;');
  assert.equal(result.status, 0, result.stderr);
  const child = JSON.parse(result.stdout).children[0].children[0];
  assert.equal(child.props.id, 'x');
  assert.deepEqual(child.props.future, { nested: [true, null, 2] });
  assert.equal('key' in child.props, false);
});

test('validates direct tree exports as well as JSX-created props', () => {
  const result = evaluate('export default {type:"timeline",props:{lost:undefined},children:[]};');
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /literal|JSON/i);
  assert.equal(result.stdout, '');
});

test('rejects unsafe integer literals that JavaScript cannot preserve exactly', () => {
  const rounded = evaluate('export default <timeline markers={[{id:"m",at:9007199254740992,name:"Intro"}]}/>;');
  assert.notEqual(rounded.status, 0);
  assert.match(rounded.stderr, /unsafe integer/i);
  assert.equal(rounded.stdout, '');

  const safe = evaluate('export default <timeline markers={[{id:"m",at:9007199254740991,name:"Intro"}]}/>;');
  assert.equal(safe.status, 0, safe.stderr);
  assert.equal(JSON.parse(safe.stdout).props.markers[0].at, Number.MAX_SAFE_INTEGER);
});
