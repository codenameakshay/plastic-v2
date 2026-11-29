import { run } from "node:test";

const [file, name] = process.argv.slice(2);
const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const events = run({ files: [file], testNamePatterns: [new RegExp(`^${escaped}$`)] });
let matched = 0;
let failed = 0;
let incomplete = false;
for await (const { type, data } of events) {
  if (type === "test:fail") {
    incomplete = true;
    if (data.nesting === 0 && data.name === name && data.name !== file && !data.skip && !data.todo
      && ["testCodeFailure", "subtestsFailed"].includes(data.details?.error?.failureType)) failed++;
  }
  if (type !== "test:pass") continue;
  if ([data.skip, data.todo].some((value) => value !== undefined && value !== false)) incomplete = true;
  // Node can emit a synthetic passing event for a file that ran zero tests.
  if (data.nesting === 0 && data.name === name && data.name !== file) matched++;
}
if (matched === 1 && !incomplete) console.log("Exact Node test passed");
else if (failed === 1 && matched === 0) console.log("Exact Node test failed");
