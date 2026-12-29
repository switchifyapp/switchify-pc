import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";

const workflows = new URL("../.github/workflows/", import.meta.url);
const sha = "75c49b6ed30ce59336e9252425796cfcfac155f8";
// A tag or branch can be moved to other code. A full commit SHA cannot, and
// the trailing comment says which version it is.
const pinned = /^[\w.-]+\/[\w./-]+@[0-9a-f]{40} # \S+$/;
// Where a mapping key can stand: after the indent and a list dash, or inside
// braces or brackets that open there or straight after another key, as in
// `steps: [{ uses: … }]`. Text further along a line, as in a script or a
// value, is not a key.
const keyStart = String.raw`^\s*(?:-\s+)*(?:(?:[\w-]+\s*:\s*)?[[{](?:.*[{,])?\s*)?`;
// The key however YAML lets it be written: quoted, or with a space before the colon.
const usesKey = new RegExp(`${keyStart}["']?uses["']?\\s*:`);
// Keys that cannot be read as text: one after a question mark, with its value
// on the next line, and a quoted one with an escape in it, such as "u\u0073es".
const unreadableKey = new RegExp(`${keyStart}(?:\\?\\s|"[^"]*\\\\[^"]*"\\s*:)`);
// The one spelling that is checked. Any other is reported, so a new one cannot slip past unread.
const plainUses = /^\s*(?:-\s+)?uses:\s*(\S.*?)\s*$/;

/** Every action a workflow uses that is not pinned to a commit, as "line: reference". */
function unpinnedActions(text) {
  return text.split(/\r?\n/).flatMap((line, index) => {
    if (/^\s*#/.test(line) || !(usesKey.test(line) || unreadableKey.test(line)))
      return [];
    const reference = plainUses.exec(line)?.[1];
    // An action in this repository is reviewed with the workflow that uses it.
    return reference && (reference.startsWith("./") || pinned.test(reference))
      ? []
      : [`${index + 1}: ${reference ?? line.trim()}`];
  });
}

describe("workflow actions", () => {
  it("accepts an action pinned to a commit with its version beside it", () => {
    assert.deepEqual(
      unpinnedActions(
        `steps:\n  - uses: owner/action@${sha} # v1.8.3\n  - name: Scan\n    uses: owner/repo/path@${sha} # v4\n  - uses: ./.github/actions/local\n  # uses: owner/action@v1\n`,
      ),
      [],
    );
  });

  it("leaves alone text that only mentions the key", () => {
    assert.deepEqual(
      unpinnedActions(
        `steps:\n  - run: |\n      echo "This uses: owner/action@v1"\n  - run: echo ok # uses: owner/action@v1\n    with:\n      text: "This uses: owner/action@v1"\n      note: { text: "uses: owner/action@v1" }\n`,
      ),
      [],
    );
  });

  it("reports an action written any other way, because it is not checked", () => {
    assert.deepEqual(
      unpinnedActions(
        `steps:\n  - { uses: owner/action@v1 }\n  - "uses": owner/action@v2\n  - 'uses': owner/action@v3\n  - uses : owner/action@v4\n  - uses:\n      owner/action@v5\n  - { name: Build, uses: owner/action@${sha} }\n  - uses: "owner/action@${sha}" # v1.8.3\n  - "u\\u0073es": owner/action@v6\n  - ? uses\n    : owner/action@v7\nsteps: [{ uses: owner/action@v8 }]\nsteps: [{ run: ok }, { uses: owner/action@v9 }]\n`,
      ),
      [
        "2: - { uses: owner/action@v1 }",
        '3: - "uses": owner/action@v2',
        "4: - 'uses': owner/action@v3",
        "5: - uses : owner/action@v4",
        "6: - uses:",
        `8: - { name: Build, uses: owner/action@${sha} }`,
        `9: "owner/action@${sha}" # v1.8.3`,
        '10: - "u\\u0073es": owner/action@v6',
        "11: - ? uses",
        "13: steps: [{ uses: owner/action@v8 }]",
        "14: steps: [{ run: ok }, { uses: owner/action@v9 }]",
      ],
    );
  });

  it("reports a tag, a branch, a short SHA and a commit with no version", () => {
    assert.deepEqual(
      unpinnedActions(
        `steps:\n  - uses: owner/action@v1 # v7.0.1\n  - name: Build\n    uses: owner/action@main\n  - uses: owner/action@75c49b6 # v1.8.3\n  - uses: owner/action@${sha}\njobs:\n  reuse:\n    uses: owner/repo/.github/workflows/build.yml@main\n`,
      ),
      [
        "2: owner/action@v1 # v7.0.1",
        "4: owner/action@main",
        "5: owner/action@75c49b6 # v1.8.3",
        `6: owner/action@${sha}`,
        "9: owner/repo/.github/workflows/build.yml@main",
      ],
    );
  });

  it("pins every action in every workflow to a commit", () => {
    const files = readdirSync(workflows).filter((name) =>
      /\.ya?ml$/.test(name),
    );
    assert.notEqual(files.length, 0);
    const found = files.flatMap((name) =>
      unpinnedActions(readFileSync(new URL(name, workflows), "utf8")).map(
        (entry) => `${name}:${entry}`,
      ),
    );
    assert.deepEqual(found, []);
  });
});
