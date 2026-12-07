import { parseAst } from "rolldown/parseAst";
import { describe, expect, it } from "vitest";
import { noteSummaryWordLimit } from "./controls";

// Reads every note summary in the app from source, so the limit covers each
// branch of a conditional summary, not only the ones a rendered test reaches.
// A summary is the `summary` of an object holding only summary, about and
// detail (NoteProps), or the `summary` attribute of a SettingNote element.

type Node = { readonly type: string; readonly start: number; readonly [key: string]: unknown };
type Module = { readonly path: string; readonly source: string; readonly constants: ReadonlyMap<string, readonly Node[]>; readonly imports: ReadonlyMap<string, { readonly from: string; readonly name: string }> };
type Problem = { readonly path: string; readonly line: number; readonly message: string };

const noteKeys = new Set(["summary", "about", "detail"]);

const isNode = (value: unknown): value is Node => typeof value === "object" && value !== null && "type" in value && typeof value.type === "string";
const child = (node: Node, key: string) => { const value = node[key]; return isNode(value) ? value : undefined; };
const children = (node: Node, key: string) => { const value = node[key]; return Array.isArray(value) ? value.filter(isNode) : []; };
const name = (node: Node | undefined) => typeof node?.name === "string" ? node.name : undefined;
const stringValue = (node: Node | undefined) => node?.type === "Literal" && typeof node.value === "string" ? node.value : undefined;
const cooked = (quasi: Node) => { const value = quasi.value; return typeof value === "object" && value !== null && "cooked" in value && typeof value.cooked === "string" ? value.cooked : ""; };

const wordCount = (text: string) => text.split(/\s+/).filter((word) => /[\p{L}\p{N}]/u.test(word)).length;

function walk(node: unknown, visit: (node: Node) => void) {
  if (Array.isArray(node)) { for (const item of node) walk(item, visit); return; }
  if (!isNode(node)) return;
  visit(node);
  for (const [key, value] of Object.entries(node)) if (key !== "parent") walk(value, visit);
}

function parseModule(path: string, source: string) {
  const program = parseAst(source, { lang: path.endsWith(".tsx") ? "tsx" : "ts" }, path);
  const constants = new Map<string, Node[]>();
  const imports = new Map<string, { from: string; name: string }>();
  const summaries: Node[] = [];
  walk(program, (node) => {
    const init = child(node, "init");
    const declared = name(child(node, "id"));
    if (node.type === "VariableDeclarator" && declared && init) constants.set(declared, [...(constants.get(declared) ?? []), init]);
    const from = stringValue(child(node, "source"));
    if (node.type === "ImportDeclaration" && from?.startsWith(".")) {
      for (const specifier of children(node, "specifiers")) {
        const local = name(child(specifier, "local"));
        const imported = name(child(specifier, "imported"));
        if (local && imported) imports.set(local, { from: resolve(path, from), name: imported });
      }
    }
    if (node.type === "ObjectExpression") {
      const properties = children(node, "properties");
      const keys = properties.map((property) => property.type === "Property" ? name(child(property, "key")) : undefined);
      const summary = properties.find((property) => name(child(property, "key")) === "summary");
      if (summary && keys.every((key) => key !== undefined && noteKeys.has(key))) summaries.push(child(summary, "value") ?? summary);
    }
    if (node.type === "JSXOpeningElement" && name(child(node, "name")) === "SettingNote") {
      const attribute = children(node, "attributes").find((item) => name(child(item, "name")) === "summary");
      const value = attribute && child(attribute, "value");
      if (value) summaries.push(value.type === "JSXExpressionContainer" ? child(value, "expression") ?? value : value);
    }
  });
  return { module: { path, source, constants, imports }, summaries };
}

/** Resolves a relative import to a source path, without its extension. */
function resolve(path: string, from: string) {
  const parts = path.split("/").slice(0, -1);
  for (const part of from.split("/")) {
    if (part === "..") parts.pop();
    else if (part !== ".") parts.push(part);
  }
  return parts.join("/");
}

/**
 * The most words each branch of a summary expression can show. A value
 * interpolated into a template counts as one word.
 */
function lengths(node: Node, module: Module, modules: ReadonlyMap<string, Module>): number[] {
  const text = stringValue(node);
  if (text !== undefined) return [wordCount(text)];
  const left = child(node, "left");
  const right = child(node, "right");
  switch (node.type) {
    case "TemplateLiteral":
      return [wordCount(children(node, "quasis").map(cooked).join(" ")) + children(node, "expressions").length];
    case "ConditionalExpression":
      return [child(node, "consequent"), child(node, "alternate")].flatMap((branch) => branch ? lengths(branch, module, modules) : []);
    case "LogicalExpression":
      return [left, right].flatMap((branch) => branch ? lengths(branch, module, modules) : []);
    case "BinaryExpression":
      return left && right && node.operator === "+" ? [Math.max(...lengths(left, module, modules)) + Math.max(...lengths(right, module, modules))] : [];
    case "ParenthesizedExpression":
    case "TSAsExpression": {
      const expression = child(node, "expression");
      return expression ? lengths(expression, module, modules) : [];
    }
    case "Identifier": {
      const identifier = name(node) ?? "";
      const local = module.constants.get(identifier);
      if (local) return local.flatMap((value) => lengths(value, module, modules));
      const imported = module.imports.get(identifier);
      const target = imported && (modules.get(`${imported.from}.ts`) ?? modules.get(`${imported.from}.tsx`));
      const values = imported && target?.constants.get(imported.name);
      if (target && values) return values.flatMap((value) => lengths(value, target, modules));
      throw new Error(`cannot read the summary \`${identifier}\`; keep it a string or a constant in src`);
    }
    default:
      throw new Error(`cannot read a summary built with ${node.type}; keep it a string, template or conditional`);
  }
}

function longSummaries(sources: Readonly<Record<string, string>>): Problem[] {
  const parsed = Object.entries(sources).map(([path, source]) => parseModule(path, source));
  const modules = new Map(parsed.map(({ module }) => [module.path, module]));
  return parsed.flatMap(({ module, summaries }) => summaries.flatMap((summary) => {
    const line = module.source.slice(0, summary.start).split("\n").length;
    try {
      const longest = Math.max(...lengths(summary, module, modules));
      return longest > noteSummaryWordLimit ? [{ path: module.path, line, message: `${longest} words` }] : [];
    } catch (error) {
      return [{ path: module.path, line, message: error instanceof Error ? error.message : String(error) }];
    }
  }));
}

describe("setting note summaries", () => {
  it(`keeps every summary in the app to ${noteSummaryWordLimit} words`, () => {
    const sources = import.meta.glob<string>(["/src/**/*.{ts,tsx}", "!/src/**/*.test.{ts,tsx}", "!/src/**/*.d.ts"], { query: "?raw", import: "default", eager: true });
    expect(Object.keys(sources).length).toBeGreaterThan(50);
    expect(longSummaries(sources).map(({ path, line, message }) => `${path}:${line} ${message}`)).toEqual([]);
  });

  it("flags a long summary in any branch, constant or SettingNote", () => {
    const long = "one two three four five six seven eight nine ten eleven twelve thirteen";
    const problems = longSummaries({
      "/src/text.ts": `export const advice = "${long}";`,
      "/src/screen.tsx": [
        `import { advice } from "./text";`,
        `const short = "Short enough.";`,
        `<Toggle note={{ summary: on ? short : "${long}" }} />;`,
        `<SettingNote summary={advice} />;`,
        `<OptionGroup note={{ about: "rate", summary: \`Every \${rate} seconds.\`, detail: "${long} ${long}" }} />;`,
        `const row = { summary: "${long}", title: "Not a note" };`,
      ].join("\n"),
    });
    expect(problems).toEqual([
      { path: "/src/screen.tsx", line: 3, message: "13 words" },
      { path: "/src/screen.tsx", line: 4, message: "13 words" },
    ]);
  });
});
