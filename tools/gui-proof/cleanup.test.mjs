import { execFileSync } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";

test("GUI proof deletes only successful temporary runs by default", () => {
  execFileSync("python3", [
    "-B", fileURLToPath(new URL("test_run.py", import.meta.url)),
    "GuiProofSafetyTests.test_only_step_cleans_pass_and_keeps_failure_or_opt_out",
    "GuiProofSafetyTests.test_setup_error_keeps_temp_and_prints_path",
  ], { stdio: "pipe" });
});
