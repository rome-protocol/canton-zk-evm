import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";

const path = new URL("../scripts/test-snap.sh", import.meta.url);
const text = readFileSync(path, "utf8");

// CI runs it in the pinned Node image, which has no bash (exit 127, 'env: can't execute bash').
test("the sandbox test script is POSIX sh: no bash in the shebang, no bash-only words", () => {
  expect(text.split("\n")[0]).toBe("#!/bin/sh");
  for (const word of ["BASH_SOURCE", "pipefail", "[[", "bash"]) expect(text.replace(/^#!.*\n/, "")).not.toContain(word);
  execFileSync("/bin/sh", ["-n", path.pathname]);
});
