// Enforces the TypeScript rules in CODE_STANDARDS.md that the compiler cannot:
// no `any` type and no `@ts-ignore` / `@ts-nocheck` directives.
//
// typescript-eslint does not support TypeScript 7 yet, so this parses with the
// Oxc parser that Vite already ships (through rolldown). Parsing finds `any`
// only where it is a type, so UI text such as "press any switch" never matches.
import { readdirSync, readFileSync } from "node:fs";
import { extname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { parseAst } from "rolldown/parseAst";

const typeScriptExtensions = new Set([".ts", ".tsx", ".mts", ".cts"]);
const bannedDirective = /@ts-(ignore|nocheck)\b/g;

function lineAndColumn(source, offset) {
  const before = source.slice(0, offset);
  const line = before.split("\n").length;
  return { line, column: offset - before.lastIndexOf("\n") };
}

function collectAnyKeywords(node, offsets) {
  if (Array.isArray(node)) {
    for (const child of node) collectAnyKeywords(child, offsets);
    return;
  }
  if (!node || typeof node !== "object") return;
  if (node.type === "TSAnyKeyword") offsets.push(node.start);
  for (const [key, value] of Object.entries(node)) {
    if (key !== "parent") collectAnyKeywords(value, offsets);
  }
}

/** Returns every code standards violation in one TypeScript source file. */
export function findViolations(source, fileName) {
  const lang = fileName.endsWith(".tsx") ? "tsx" : "ts";
  const violations = [];
  const anyOffsets = [];
  collectAnyKeywords(parseAst(source, { lang }, fileName), anyOffsets);
  for (const offset of anyOffsets) {
    violations.push({ ...lineAndColumn(source, offset), message: "Use a specific type or `unknown` instead of `any`." });
  }
  for (const match of source.matchAll(bannedDirective)) {
    violations.push({ ...lineAndColumn(source, match.index), message: `Fix the type error instead of using \`${match[0]}\`.` });
  }
  return violations.sort((a, b) => a.line - b.line || a.column - b.column);
}

/** Lists TypeScript files under a directory, skipping generated and vendored folders. */
export function typeScriptFiles(directory) {
  const files = [];
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name === "dist") continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...typeScriptFiles(path));
    else if (typeScriptExtensions.has(extname(entry.name)) && !entry.name.endsWith(".d.ts")) files.push(path);
  }
  return files;
}

function main() {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const files = [...typeScriptFiles(join(root, "src")), join(root, "vite.config.ts")];
  let count = 0;
  for (const file of files) {
    const name = relative(root, file).replaceAll("\\", "/");
    for (const { line, column, message } of findViolations(readFileSync(file, "utf8"), name)) {
      console.error(`${name}:${line}:${column} ${message}`);
      count += 1;
    }
  }
  if (count > 0) {
    console.error(`\n${count} code standards violation${count === 1 ? "" : "s"}. See CODE_STANDARDS.md.`);
    process.exitCode = 1;
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main();
