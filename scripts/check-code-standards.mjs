// Enforces the TypeScript rules in CODE_STANDARDS.md that the compiler cannot:
// no `any` type and no `@ts-ignore` / `@ts-nocheck` directives.
//
// typescript-eslint does not support TypeScript 7 yet, so this parses with the
// Oxc parser that Vite already ships (through rolldown). Parsing finds `any`
// only where it is a type, so UI text such as "press any switch" never matches.
import { readdirSync, readFileSync, realpathSync } from "node:fs";
import { extname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { parseAst } from "rolldown/parseAst";

const typeScriptExtensions = new Set([".ts", ".tsx", ".mts", ".cts"]);
// Matches string literals and comments in one pass, so a `//` or `/*` inside a string is
// never read as a comment. Only comment tokens are searched for directives.
const stringOrComment = /"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\[\s\S]|[^`\\])*`|\/\*[\s\S]*?\*\/|\/\/[^\n]*/g;
const bannedDirective = /@ts-(?:ignore|nocheck)\b/g;
const byteOrderMark = String.fromCharCode(0xfeff);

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
export function findViolations(text, fileName) {
  const source = text.startsWith(byteOrderMark) ? text.slice(1) : text;
  const lang = fileName.endsWith(".tsx") ? "tsx" : "ts";
  const violations = [];
  const anyOffsets = [];
  collectAnyKeywords(parseAst(source, { lang }, fileName), anyOffsets);
  for (const offset of anyOffsets) {
    violations.push({ ...lineAndColumn(source, offset), message: "Use a specific type or `unknown` instead of `any`." });
  }
  for (const token of source.matchAll(stringOrComment)) {
    if (!token[0].startsWith("/")) continue;
    for (const directive of token[0].matchAll(bannedDirective)) {
      const offset = token.index + directive.index;
      violations.push({ ...lineAndColumn(source, offset), message: `Fix the type error instead of using \`${directive[0]}\`.` });
    }
  }
  return violations.sort((a, b) => a.line - b.line || a.column - b.column);
}

/** Lists TypeScript files, including declarations, under a directory, skipping dependencies and build output. */
export function typeScriptFiles(directory) {
  const files = [];
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name === "dist") continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...typeScriptFiles(path));
    else if (typeScriptExtensions.has(extname(entry.name))) files.push(path);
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

// Resolve symlinks so a linked checkout still runs the check instead of exiting silently.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) main();
