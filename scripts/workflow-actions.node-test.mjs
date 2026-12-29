import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";

const workflows = new URL("../.github/workflows/", import.meta.url);
// A tag or branch can be moved to other code. A full commit SHA cannot, and
// the trailing comment says which version it is.
const pinned = /^[\w.-]+\/[\w./-]+@[0-9a-f]{40} # \S+$/;

/** Every action a workflow uses that is not pinned to a commit, as "line: reference". */
function unpinnedActions(text) {
  return text.split(/\r?\n/).flatMap((line, index) => {
    const reference = /^\s*(?:-\s+)?uses:\s*(.+?)\s*$/.exec(line)?.[1];
    // An action in this repository is reviewed with the workflow that uses it.
    return !reference || reference.startsWith("./") || pinned.test(reference) ? [] : [`${index + 1}: ${reference}`];
  });
}

describe("workflow actions", () => {
  it("accepts an action pinned to a commit with its version beside it", () => {
    const sha = "75c49b6ed30ce59336e9252425796cfcfac155f8";
    assert.deepEqual(unpinnedActions(`steps:\n  - uses: owner/action@${sha} # v1.8.3\n  - name: Scan\n    uses: owner/repo/path@${sha} # v4\n  - uses: ./.github/actions/local\n`), []);
  });

  it("reports a tag, a branch, a short SHA and a commit with no version", () => {
    const sha = "75c49b6ed30ce59336e9252425796cfcfac155f8";
    assert.deepEqual(
      unpinnedActions(`steps:\n  - uses: owner/action@v1 # v7.0.1\n  - name: Build\n    uses: owner/action@main\n  - uses: owner/action@75c49b6 # v1.8.3\n  - uses: owner/action@${sha}\n`),
      ["2: owner/action@v1 # v7.0.1", "4: owner/action@main", "5: owner/action@75c49b6 # v1.8.3", `6: owner/action@${sha}`],
    );
  });

  it("pins every action in every workflow to a commit", () => {
    const files = readdirSync(workflows).filter((name) => /\.ya?ml$/.test(name));
    assert.notEqual(files.length, 0);
    const found = files.flatMap((name) => unpinnedActions(readFileSync(new URL(name, workflows), "utf8")).map((entry) => `${name}:${entry}`));
    assert.deepEqual(found, []);
  });
});
