import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { lstat, readdir, readlink } from 'node:fs/promises';
import { join } from 'node:path';

export async function sha256File(file) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

export async function hashBundle(bundle) {
  if (!(await lstat(bundle)).isDirectory()) throw new Error('Not a bundle directory: ' + bundle);
  const hash = createHash('sha256');
  const record = (...fields) => hash.update(JSON.stringify(fields) + '\n');
  async function walk(dir, prefix) {
    for (const name of (await readdir(dir)).sort()) {
      const path = join(dir, name);
      const entry = prefix + name;
      const info = await lstat(path);
      if (info.isDirectory()) {
        record('directory', entry);
        await walk(path, entry + '/');
      } else if (info.isSymbolicLink()) {
        record('link', entry, await readlink(path));
      } else if (info.isFile()) {
        record('file', entry, await sha256File(path));
      } else {
        throw new Error('Unexpected bundle entry: ' + entry);
      }
    }
  }
  await walk(bundle, '');
  return hash.digest('hex');
}
