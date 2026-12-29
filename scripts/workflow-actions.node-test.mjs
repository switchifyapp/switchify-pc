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
// `steps: [{ uses: … }]`. Text further along a line, as in a script, a value
// or a comment, is not a key.
const keyStart = String.raw`^\s*(?:-\s+)*(?:(?:[\w-]+\s*:\s*)?[[{](?:.*[{,])?\s*)?`;
// The key however YAML lets it be written: quoted, or with a space before the colon.
const usesKey = new RegExp(`${keyStart}["']?uses["']?\\s*:`);
// Keys that cannot be read as text: one after a question mark, with its value
// on the next line, and a quoted one with an escape in it, such as "u\u0073es".
// After the question mark the key may be on the next line, with a comment or a
// `|` or `>` left on this one. Any other question mark, as in a script, is left
// alone.
const unreadableKey = new RegExp(
  `${keyStart}(?:\\?(?:\\s*$|\\s+(?:[#|>]|["']?uses\\b|"[^"]*\\\\))|"[^"]*\\\\[^"]*"\\s*:)`,
);
// The one spelling that is checked. Any other is reported, so a new one cannot slip past unread.
const plainUses = /^\s*(?:-\s+)?uses:\s*(\S.*?)\s*$/;

/** Every action a workflow uses that is not pinned to a commit, as "line: reference". */
function unpinnedActions(text) {
  return text.split(/\r?\n/).flatMap((line, index) => {
    if (!(usesKey.test(line) || unreadableKey.test(line))) return [];
    const reference = plainUses.exec(line)?.[1];
    // An action in this repository is reviewed with the workflow that uses it.
    return reference && (reference.startsWith("./") || pinned.test(reference))
      ? []
      : [`${index + 1}: ${reference ?? line.trim()}`];
  });
}

/** What `unpinnedActions` reports for a workflow with these lines. */
const reported = (...lines) => unpinnedActions(lines.join("\n"));

describe("workflow actions", () => {
  it("accepts an action pinned to a commit with its version beside it", () => {
    assert.deepEqual(
      reported(
        "steps:",
        `  - uses: owner/action@${sha} # v1.8.3`,
        "  - name: Scan",
        `    uses: owner/repo/path@${sha} # v4`,
        "  - uses: ./.github/actions/local",
        "  # uses: owner/action@v1",
      ),
      [],
    );
  });

  it("leaves alone text that only mentions the key", () => {
    assert.deepEqual(
      reported(
        "steps:",
        "  - run: |",
        '      echo "This uses: owner/action@v1"',
        "  - run: echo ok # uses: owner/action@v1",
        "    with:",
        '      text: "This uses: owner/action@v1"',
        '      note: { text: "uses: owner/action@v1" }',
        "      script: |",
        "        const label = ok",
        '          ? "good"',
        '          : "bad";',
        "        Get-ChildItem |",
        "          ? { $_.Name }",
        "        ?>",
        "        ?uses=1",
      ),
      [],
    );
  });

  it("reports an action written any other way, because it is not checked", () => {
    assert.deepEqual(
      reported(
        "steps:",
        "  - { uses: owner/action@v1 }",
        '  - "uses": owner/action@v2',
        "  - 'uses': owner/action@v3",
        "  - uses : owner/action@v4",
        "  - uses:",
        "      owner/action@v5",
        `  - { name: Build, uses: owner/action@${sha} }`,
        `  - uses: "owner/action@${sha}" # v1.8.3`,
        '  - "u\\u0073es": owner/action@v6',
        "  - ? uses",
        "    : owner/action@v7",
        "  - ?",
        "      uses",
        "    : owner/action@v8",
        "steps: [{ uses: owner/action@v9 }]",
        "steps: [{ run: ok }, { uses: owner/action@v10 }]",
        "steps:",
        "  - ? # checkout",
        "      uses",
        "    : owner/action@v11",
        "  - ? |-",
        "      uses",
        "    : owner/action@v12",
        "  - ? >-",
        "      uses",
        "    : owner/action@v13",
        '  - ? "u\\u0073es"',
        "    : owner/action@v14",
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
        "13: - ?",
        "16: steps: [{ uses: owner/action@v9 }]",
        "17: steps: [{ run: ok }, { uses: owner/action@v10 }]",
        "19: - ? # checkout",
        "22: - ? |-",
        "25: - ? >-",
        '28: - ? "u\\u0073es"',
      ],
    );
  });

  it("reports anything but a full commit with its version, one space before the comment", () => {
    assert.deepEqual(
      reported(
        "steps:",
        "  - uses: owner/action@v1 # v7.0.1",
        "  - name: Build",
        "    uses: owner/action@main",
        "  - uses: owner/action@75c49b6 # v1.8.3",
        `  - uses: owner/action@${sha}`,
        `  - uses: owner/action@${sha.toUpperCase()} # v1.8.3`,
        `  - uses: owner/action@${sha}  # v1.8.3`,
        "  - uses: docker://alpine:3.8",
        "jobs:",
        "  reuse:",
        "    uses: owner/repo/.github/workflows/build.yml@main",
      ),
      [
        "2: owner/action@v1 # v7.0.1",
        "4: owner/action@main",
        "5: owner/action@75c49b6 # v1.8.3",
        `6: owner/action@${sha}`,
        `7: owner/action@${sha.toUpperCase()} # v1.8.3`,
        `8: owner/action@${sha}  # v1.8.3`,
        "9: docker://alpine:3.8",
        "12: owner/repo/.github/workflows/build.yml@main",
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
    assert.deepEqual(
      found,
      [],
      "Write each action on one line as `uses: owner/action@<40-character commit> # <version>`.",
    );
  });
});
