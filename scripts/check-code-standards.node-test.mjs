import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { findNoteViolations, findViolations, noteSummaryWordLimit, parseSource, typeScriptFiles } from "./check-code-standards.mjs";

const byteOrderMark = String.fromCharCode(0xfeff);
const lines = (source, fileName = "example.ts") => findViolations(source, fileName).map(({ line }) => line);

describe("code standards check", () => {
  it("reports `any` in every type position", () => {
    const source = [
      "const a: any = 1;",
      "const b = a as any;",
      "const c: any[] = [];",
      "const d: Array<any> = [];",
      "const e: Record<string, any> = {};",
      "function f(value: any): any { return value; }",
      "type G = Promise<any>;",
    ].join("\n");
    assert.deepEqual(lines(source), [1, 2, 3, 4, 5, 6, 6, 7]);
  });

  it("accepts `unknown`, generics and the word any in text and comments", () => {
    const source = [
      "// any switch works here",
      "const note = \"Tip: any switch\";",
      "const template = `press any key`;",
      "function parse(value: unknown): string { return String(value); }",
      "function first<T>(items: T[]): T | undefined { return items[0]; }",
      "expect(listen).toHaveBeenCalledWith(\"event\", expect.any(Function));",
    ].join("\n");
    assert.deepEqual(lines(source), []);
  });

  it("ignores the word any in JSX text", () => {
    const source = "export const Hint = () => <p>Note: any switch can stop scanning.</p>;";
    assert.deepEqual(lines(source, "Hint.tsx"), []);
  });

  it("reports `any` inside TSX", () => {
    const source = "export const View = (props: any) => <p>{props.label}</p>;";
    assert.deepEqual(lines(source, "View.tsx"), [1]);
  });

  it("reports compiler suppression directives", () => {
    const source = ["// @ts-ignore", "const a: number = \"x\";", "/* @ts-nocheck */"].join("\n");
    const violations = findViolations(source, "example.ts");
    assert.deepEqual(violations.map(({ line, column }) => [line, column]), [[1, 4], [3, 4]]);
    assert.match(violations[0].message, /@ts-ignore/);
  });

  it("reports a directive on a later line of a block comment", () => {
    assert.deepEqual(lines(["/*", " @ts-ignore */", "const a: number = 1;"].join("\n")), [2]);
  });

  it("ignores directive names inside strings, even after comment markers", () => {
    const source = [
      "const help = \"@ts-ignore hides errors\";",
      "const url = \"http://x.example/@ts-ignore\";",
      "const block = '/* @ts-nocheck */';",
      "const template = `// @ts-ignore`;",
    ].join("\n");
    assert.deepEqual(lines(source), []);
  });

  it("stays in step after regex literals, JSX apostrophes and template expressions", () => {
    const regex = ["const r = /[`]/;", "// @ts-ignore", "const t = `x`;"].join("\n");
    assert.deepEqual(lines(regex), [2]);
    const jsx = ["export const A = () => <p>Don't {`it's`}</p>;", "// @ts-ignore", "const t = `x`;"].join("\n");
    assert.deepEqual(lines(jsx, "A.tsx"), [2]);
    const template = ["const t = `a ${", "  // @ts-ignore", "  1", "} b`;"].join("\n");
    assert.deepEqual(lines(template), [2]);
  });

  it("reports columns from the first character after a byte order mark", () => {
    assert.deepEqual(findViolations(`${byteOrderMark}const a: any = 1;`, "example.ts").map(({ column }) => column), [10]);
  });

  it("finds TypeScript sources and declarations and skips dependencies", () => {
    const root = mkdtempSync(join(tmpdir(), "code-standards-"));
    try {
      mkdirSync(join(root, "feature"));
      mkdirSync(join(root, "node_modules"));
      for (const file of ["a.ts", "feature/b.tsx", "types.d.ts", "c.js", "node_modules/d.ts"]) {
        writeFileSync(join(root, file), "");
      }
      const found = typeScriptFiles(root).map((file) => file.slice(root.length + 1).replaceAll("\\", "/")).sort();
      assert.deepEqual(found, ["a.ts", "feature/b.tsx", "types.d.ts"]);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

const long = "one two three four five six seven eight nine ten eleven twelve thirteen";
const noteViolations = (files) => findNoteViolations(Object.entries(files).map(([path, lines]) => parseSource(lines.join("\n"), path)))
  .map(({ path, line, message }) => `${path}:${line} ${message.split(";")[0]}`);

describe("settings note summary check", () => {
  it(`keeps every branch of a summary to ${noteSummaryWordLimit} words and never empty, through constants and imports`, () => {
    assert.deepEqual(noteViolations({
      "src/text.ts": [`export const advice = "${long}";`, `export const names = { slow: "one two three four five six seven eight nine ten" } as const;`],
      "src/screen.tsx": [
        `import { advice, names } from "./text";`,
        `const short = "Short enough.";`,
        `<Toggle note={{ summary: on ? short : "${long}" }} />;`,
        `<SettingNote summary={advice} />;`,
        `<OptionGroup note={{ about: "rate", summary: \`Every \${items.length} seconds.\`, detail: "${long} ${long}" }} />;`,
        `const row = { summary: "${long}", title: "Not a note", ...state };`,
        `<SettingNote summary={\`Uses \${names.slow} for now.\`} />;`,
        `<SettingNote summary={on ? short : null} />;`,
        `<SettingNote summary={on ? short : ""} />;`,
        `<SettingNote summary={(on ? short : null) ?? "Fallback."} />;`,
      ],
    }), [
      "src/screen.tsx:3 A note summary can be 13 words",
      "src/screen.tsx:4 A note summary can be 13 words",
      "src/screen.tsx:7 A note summary can be 13 words",
      "src/screen.tsx:8 Cannot measure this note summary: it can be empty.",
      "src/screen.tsx:9 Cannot measure this note summary: it can be empty.",
    ]);
  });

  it("resolves names by scope and refuses parameters, lets, loop and catch variables, classes and calls", () => {
    assert.deepEqual(noteViolations({
      "src/screen.tsx": [
        `const label = "Short.";`,
        `function View({ label: shadow }, count) {`,
        `  let changing = "Short.";`,
        `  const local = "Short too.";`,
        `  for (const item of items) <SettingNote summary={item} />;`,
        `  try {} catch (problem) { <SettingNote summary={problem} />; }`,
        `  class Copy {}`,
        `  switch (count) { case 1: { const inCase = "Short."; } case 2: const shared = "Short."; break; default: <SettingNote summary={shared} />; }`,
        `  return <>`,
        `    <SettingNote summary={local} />`,
        `    <SettingNote summary={changing} />`,
        `    <SettingNote summary={count} />`,
        `    <SettingNote summary={format(count)} />`,
        `    <SettingNote summary={Copy} />`,
        `  </>;`,
        `}`,
        `function Other(label) { return <SettingNote summary={label} />; }`,
        `function Top() { return <SettingNote summary={label} />; }`,
      ],
    }), [
      "src/screen.tsx:5 Cannot measure this note summary: `item` is a loop variable.",
      "src/screen.tsx:6 Cannot measure this note summary: `problem` is a catch parameter.",
      "src/screen.tsx:11 Cannot measure this note summary: `changing` is a let or destructured binding.",
      "src/screen.tsx:12 Cannot measure this note summary: `count` is a parameter of View.",
      "src/screen.tsx:13 Cannot measure this note summary: it uses a CallExpression that cannot be measured",
      "src/screen.tsx:14 Cannot measure this note summary: `Copy` is a class.",
      "src/screen.tsx:17 Cannot measure this note summary: `label` is a parameter of Other.",
    ]);
  });

  it("follows imports to a file with its extension or a folder's index, and refuses default imports", () => {
    assert.deepEqual(noteViolations({
      "src/notes/index.ts": [`export const fromIndex = "${long}";`],
      "src/text.ts": [`export const withExtension = "${long}";`, `export default "Short.";`],
      "src/screen.tsx": [
        `import { fromIndex } from "./notes";`,
        `import { withExtension } from "./text.ts";`,
        `import text from "./text";`,
        `<SettingNote summary={fromIndex} />;`,
        `<SettingNote summary={withExtension} />;`,
        `<SettingNote summary={text} />;`,
      ],
    }), [
      "src/screen.tsx:4 A note summary can be 13 words",
      "src/screen.tsx:5 A note summary can be 13 words",
      "src/screen.tsx:6 Cannot measure this note summary: `text` is a default import, which the check cannot follow",
    ]);
  });

  it("follows notes through variables, spreads and returned objects, and only trusts known pass-through props", () => {
    assert.deepEqual(noteViolations({
      "src/screen.tsx": [
        `const noteFor = (on) => on ? { summary: "Short." } : { about: "x", summary: "${long}", detail: "More." };`,
        `export function Toggle({ note }) { return <SettingNote {...note} />; }`,
        `function Row({ note }, on) {`,
        `  const chosen = noteFor(on);`,
        `  return <>`,
        `    <SettingNote {...chosen} />`,
        `    <Toggle note={note} />`,
        `    <SettingNote {...props.note} />`,
        `    <Toggle note={{ about: "rate", ...more }} />`,
        `    <NavTile note={account.email} />`,
        `  </>;`,
        `}`,
      ],
    }), [
      "src/screen.tsx:1 A note summary can be 13 words",
      "src/screen.tsx:7 Cannot check this note: `note` is a parameter of Row.",
      "src/screen.tsx:8 Cannot check this note: a note comes from a MemberExpression that cannot be followed",
      "src/screen.tsx:9 A note object has a spread",
    ]);
  });
});
