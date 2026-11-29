import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync, statSync } from "node:fs";
import { basename, join } from "node:path";
import { entries, read, short } from "./inventory-lib.mjs";
import { normalizeEvidenceText, readSnapshot } from "./inventory-cli-evidence.mjs";
import { APP_CLI, APP_CLI_BUNDLE, APP_NAME, BUNDLE_EXT } from "../../tools/format-ids.mjs";

const [resources, asar, accounts, crawls, ledger, seed] = process.argv.slice(2);
if (!seed) throw new Error("Usage: node audit-evidence.mjs RESOURCES ASAR_DIR ACCOUNTS_DIR CRAWL_DIR LEDGER_DIR SEED");

const digest = (data) => createHash("sha256").update(data).digest("hex");
const bundles = new Map();
for (const account of entries(accounts).filter((item) => item.isDirectory())) {
  const folder = join(accounts, account.name);
  for (const bundle of entries(folder).filter((item) => item.isDirectory() && item.name.endsWith(BUNDLE_EXT))) {
    for (const rel of ["timeline.d.ts", "recipe/recipe.json"]) {
      const file = join(folder, bundle.name, rel);
      if (!statSync(file, { throwIfNoEntry: false })?.isFile()) continue;
      const data = readFileSync(file);
      bundles.set(`library:${rel}@sha256=${digest(data)}`, data);
    }
  }
}

const files = new Map();
function source(ref) {
  if (bundles.has(ref)) return bundles.get(ref);
  if (ref === "app:cli.mjs") ref = APP_CLI_BUNDLE;
  else if (ref.startsWith("app:")) ref = ref.slice(4);
  ref = ref.replace(/^Contents\/Resources\//, "")
    .replace(`cli/skills/bundle/`, `cli/skills/${APP_NAME.toLowerCase()}/`);
  if (!files.has(ref)) {
    const data = ref.startsWith("crawls/") ? readSnapshot(crawls, ref.slice(7))
      : readFileSync(join(ref.startsWith("dist/") ? asar : resources, ref));
    files.set(ref, data);
  }
  return files.get(ref);
}

// The ledger stores quotes with the source app's name replaced, the same way the repo's prose was;
// map the source text the same way before comparing.
const neutral = (text) => normalizeEvidenceText(text, APP_NAME, basename(APP_CLI), BUNDLE_EXT);
function matches(text, quote, allowCommandPrefix = false) {
  const compact = text.replace(/\s+/g, " ").trim();
  const normalized = neutral(text).replace(/\s+/g, " ").trim();
  if (compact.startsWith(quote) || normalized.startsWith(quote)) return true;
  if (!allowCommandPrefix) return false;
  if (normalized.startsWith("app " + quote)) return true;
  const delimiter = /^([`"'(])app /.exec(normalized)?.[1];
  const withoutDelimiter = delimiter && quote.startsWith(delimiter) ? quote.slice(1) : quote;
  return Boolean(delimiter && normalized.startsWith(delimiter + "app " + withoutDelimiter));
}

const help = new Map();
function present({ kind, ref, quote }) {
  if (kind === "asset") return quote === basename(ref) && statSync(join(resources, ref)).isFile();
  if (ref === "--help") ref = "app --help";
  else if (!ref.startsWith("app ") && /^[a-z][a-z0-9-]*(?: [a-z][a-z0-9-]*)* --help$/.test(ref)) ref = "app " + ref;
  if (/^app(?: [a-z][a-z0-9-]*)* --help$/.test(ref)) {
    if (!help.has(ref)) {
      const args = ref.split(" ").slice(1);
      help.set(ref, execFileSync(join(resources, APP_CLI), args, {
        encoding: "utf8", timeout: 15000, env: { ...process.env, NO_COLOR: "1", COLUMNS: "160" },
      }));
    }
    return help.get(ref).split(/\r?\n/).some((line) => matches(short(line), quote, true));
  }
  const match = /^(.*):(\d+)$/.exec(ref);
  if (!match) return false;
  const [, file, offsetText] = match;
  const offset = Number(offsetText);
  const data = source(file);
  const commandDocs = kind === "doc" && /(?:^|\/)cli\/(?:commands|skills)\//.test(file)
    || kind === "code" && file === "crawls/app-commands.txt";
  return offset < data.length && matches(data.subarray(offset, offset + 4096).toString("utf8"), quote, commandDocs);
}

const ids = new Set();
const rows = entries(ledger).filter(({ name }) => name.endsWith(".json")).flatMap(({ name }) =>
  JSON.parse(read(join(ledger, name))));
const results = new Map();
let references = 0;
let failures = 0;
for (const row of rows) {
  if (ids.has(row.id)) throw new Error("Duplicate obligation " + row.id);
  ids.add(row.id);
  let wrong = 0;
  for (const item of row.reference_evidence) {
    references++;
    if (present(item)) continue;
    if (++failures <= 20) console.error("Evidence mismatch:", row.id, item.ref);
    wrong++;
  }
  results.set(row.id, wrong);
}
const sample = [...ids].map((id) => [digest(seed + ":" + id), id])
  .sort(([a], [b]) => a.localeCompare(b, "en"))
  .slice(0, 30);
for (const [, id] of sample) console.log(results.get(id) ? "FAIL" : "OK", id);
const sampleFailures = sample.filter(([, id]) => results.get(id)).length;
console.log(`Seed ${seed}: ${sample.length - sampleFailures}/${sample.length} sampled obligations passed.`);
console.log(`${rows.length} unique obligations, ${references} evidence references, ${failures} mismatches.`);
if (failures) process.exitCode = 1;
