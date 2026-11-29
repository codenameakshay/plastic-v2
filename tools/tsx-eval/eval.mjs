import { createRequire } from 'node:module';
import { readFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const require = createRequire(new URL('../code-render/package.json', import.meta.url));
const { transform } = require('esbuild');
const input = process.argv[2];
const literal = (value, seen = new Set()) => {
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return;
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) throw new Error('Attributes must contain finite JSON numbers');
    if (Number.isInteger(value) && !Number.isSafeInteger(value)) {
      throw new Error('Attributes cannot contain unsafe integer numbers; JavaScript may have rounded the literal');
    }
    return;
  }
  if (typeof value !== 'object' || seen.has(value)
      || (!Array.isArray(value) && ![Object.prototype, null].includes(Object.getPrototypeOf(value)))) {
    throw new Error('Attributes must contain JSON literal values (finite numbers, strings, booleans, null, arrays or plain objects)');
  }
  if (Reflect.ownKeys(value).some(key => typeof key !== 'string'
      || (Array.isArray(value)
        ? key !== 'length' && !(String(Number(key)) === key && Number.isInteger(Number(key)) && Number(key) >= 0 && Number(key) < value.length)
        : !Object.getOwnPropertyDescriptor(value, key).enumerable))) {
    throw new Error('JSON literal attributes cannot contain properties that JSON would discard');
  }
  seen.add(value);
  for (const entry of Array.isArray(value) ? value : Object.values(value)) literal(entry, seen);
  seen.delete(value);
};
try {
  const source = input && input !== '-' ? await readFile(resolve(input), 'utf8') : readFileSync(0, 'utf8');
  const { code } = await transform(source, {
    loader: 'tsx', format: 'cjs', target: 'node20',
    jsxFactory: '__plasticJSX', jsxFragment: '__plasticFragment',
    sourcefile: input || 'stdin.tsx',
  });
  const factory = (type, props, ...children) => {
    if (typeof type !== 'string') throw new Error('Only intrinsic timeline elements are supported');
    const { key, children: propChildren, ...rest } = props || {};
    literal(rest);
    return { type, props: rest, children: [...children, propChildren].flat(Infinity).filter(x => x != null && x !== false) };
  };
  const mod = { exports: {} };
  const localRequire = createRequire(input && input !== '-' ? pathToFileURL(resolve(input)) : import.meta.url);
  // Eval is deliberately the caller's trust domain, not a sandbox.
  new Function('module', 'exports', 'require', '__plasticJSX', '__plasticFragment', 'console', code)(
    mod, mod.exports, localRequire, factory, 'fragment',
    { ...console, log: (...args) => console.error(...args) },
  );
  const tree = mod.exports.default;
  if (!tree || typeof tree !== 'object') throw new Error('Expected a default-exported timeline');
  literal(tree);
  process.stdout.write(JSON.stringify(tree) + '\n');
} catch (error) {
  console.error(error.stack || String(error));
  process.exitCode = 1;
}
