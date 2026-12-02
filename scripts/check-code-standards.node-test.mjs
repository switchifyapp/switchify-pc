import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { findViolations, typeScriptFiles } from "./check-code-standards.mjs";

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
