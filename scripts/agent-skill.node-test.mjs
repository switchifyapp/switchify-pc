import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8").replaceAll("\r\n", "\n");

const skill = read("../site/public/skills/switchify-panels/SKILL.md");
const cli = read("../src-tauri/cli/src/main.rs");

/** The `switchify ...` commands listed under USAGE in the CLI's help text, without their arguments. */
function helpCommands() {
  const usage = cli.split("USAGE")[1].split("\n\n")[0];
  return [...usage.matchAll(/^ {2}switchify ((?:[a-z]+ ?)+)/gm)].map(([, words]) => `switchify ${words.trim()}`);
}

/** The exit codes listed under EXIT CODES in the CLI's help text. */
function helpExitCodes() {
  const codes = cli.split("EXIT CODES")[1].split('"#;')[0];
  return [...codes.matchAll(/\b(\d) [a-z]/g)].map(([, code]) => code);
}

describe("switchify-panels agent skill", () => {
  it("has the frontmatter agents need to load it", () => {
    const frontmatter = skill.match(/^---\n([\s\S]*?)\n---\n/);
    assert.ok(frontmatter, "SKILL.md starts with YAML frontmatter");
    assert.match(frontmatter[1], /^name: switchify-panels$/m);
    assert.match(frontmatter[1], /^description: \S.{19,1023}$/m);
  });

  it("covers every command in the CLI's help text", () => {
    const commands = helpCommands();
    assert.ok(commands.length >= 12, `found ${commands.length} commands in the help text`);
    for (const command of commands) {
      assert.ok(skill.includes(`\`${command}`), `SKILL.md is missing ${command}`);
    }
  });

  it("explains every exit code in the CLI's help text", () => {
    const codes = helpExitCodes();
    assert.equal(codes.length, 8);
    for (const code of codes) {
      assert.match(skill, new RegExp(`^\\| ${code} \\|`, "m"), `SKILL.md is missing exit code ${code}`);
    }
  });
});
