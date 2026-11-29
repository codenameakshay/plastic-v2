import assert from "node:assert/strict";
import test from "node:test";
import { APP_NAME } from "../../tools/format-ids.mjs";
import { isGenericCopy } from "./editor-copy.mjs";

test("the reference editor brand is excluded without suppressing a Bundle control", () => {
  assert.equal(isGenericCopy(APP_NAME), true);
  assert.equal(isGenericCopy(APP_NAME.toLowerCase()), true);
  assert.equal(isGenericCopy("Bundle"), false);
  assert.equal(isGenericCopy("Export"), false);
});
