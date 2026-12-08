// Enforces the TypeScript rules in CODE_STANDARDS.md that the compiler cannot:
// no `any` type, no `@ts-ignore` / `@ts-nocheck` directives, and settings
// note summaries short enough to read as one line.
//
// typescript-eslint does not support TypeScript 7 yet, so this parses with the
// Oxc parser that Vite already ships (through rolldown). Parsing finds `any`
// only where it is a type, so UI text such as "press any switch" never matches.
import { readdirSync, readFileSync, realpathSync } from "node:fs";
import { extname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { parseAst } from "rolldown/parseAst";

const typeScriptExtensions = new Set([".ts", ".tsx", ".mts", ".cts"]);
// Literal text that can contain `//` or `/*` without starting a comment. Template text is
// TemplateElement only, so comments inside `${}` expressions stay visible.
const textNodeTypes = new Set(["Literal", "TemplateElement", "JSXText"]);
const comment = /\/\*[\s\S]*?\*\/|\/\/[^\n]*/g;
const bannedDirective = /@ts-(?:ignore|nocheck)\b/g;
const byteOrderMark = String.fromCharCode(0xfeff);

function lineAndColumn(source, offset) {
  const before = source.slice(0, offset);
  const line = before.split("\n").length;
  return { line, column: offset - before.lastIndexOf("\n") };
}

/**
 * Calls `visit(node, ancestors)` for every syntax node. `ancestors` is one
 * shared stack, outermost first: copy it to keep it beyond the call.
 */
function walk(node, visit, ancestors = []) {
  if (Array.isArray(node)) {
    for (const child of node) walk(child, visit, ancestors);
    return;
  }
  if (!node || typeof node !== "object") return;
  const typed = typeof node.type === "string";
  if (typed) {
    visit(node, ancestors);
    ancestors.push(node);
  }
  for (const [key, value] of Object.entries(node)) {
    if (key !== "parent") walk(value, visit, ancestors);
  }
  if (typed) ancestors.pop();
}

/** Collects `any` keyword offsets and the ranges of literal text from the syntax tree. */
function collectNodes(program, found) {
  walk(program, (node) => {
    if (node.type === "TSAnyKeyword") found.anyOffsets.push(node.start);
    if (textNodeTypes.has(node.type)) found.textRanges.push([node.start, node.end]);
  });
}

/** Blanks literal text, keeping offsets and line breaks, so only real comments remain. */
function maskText(source, ranges) {
  const characters = source.split("");
  for (const [start, end] of ranges) {
    for (let index = start; index < end; index += 1) {
      if (characters[index] !== "\n") characters[index] = " ";
    }
  }
  return characters.join("");
}

/** Parses one TypeScript source file, without its byte order mark so offsets match the text. */
export function parseSource(text, path) {
  const source = text.startsWith(byteOrderMark) ? text.slice(1) : text;
  return { path, source, program: parseAst(source, { lang: path.endsWith(".tsx") ? "tsx" : "ts" }, path) };
}

/** Returns every `any` and compiler suppression directive in one parsed file. */
function violationsIn({ source, program }) {
  const violations = [];
  const found = { anyOffsets: [], textRanges: [] };
  collectNodes(program, found);
  for (const offset of found.anyOffsets) {
    violations.push({ ...lineAndColumn(source, offset), message: "Use a specific type or `unknown` instead of `any`." });
  }
  for (const match of maskText(source, found.textRanges).matchAll(comment)) {
    for (const directive of match[0].matchAll(bannedDirective)) {
      const offset = match.index + directive.index;
      violations.push({ ...lineAndColumn(source, offset), message: `Fix the type error instead of using \`${directive[0]}\`.` });
    }
  }
  return violations.sort((a, b) => a.line - b.line || a.column - b.column);
}

/** Returns every code standards violation in one TypeScript source file. */
export function findViolations(text, fileName) {
  return violationsIn(parseSource(text, fileName));
}

// Settings notes (SettingNote, and the `note` of the controls below) show a
// one-line summary, with anything longer behind a "More about" disclosure. The
// rule reads every summary from source, so it covers each branch of a
// conditional, not only the ones a rendered test reaches.
export const noteSummaryWordLimit = 12;
// Components in src/settings/controls.tsx that take a `note` prop and pass it
// to SettingNote. Their own `note` parameter is checked where it is passed in;
// a new wrapper that passes a note on must be added here.
const notePassThroughs = new Set(["Toggle", "OptionGroup", "TimeStepper"]);
const functionTypes = new Set(["FunctionDeclaration", "FunctionExpression", "ArrowFunctionExpression"]);
const loopTypes = new Set(["ForStatement", "ForInStatement", "ForOfStatement"]);
const blockTypes = new Set(["Program", "BlockStatement", "SwitchStatement"]);
const wrapperTypes = new Set(["ParenthesizedExpression", "TSAsExpression", "TSSatisfiesExpression", "TSNonNullExpression"]);
const isScope = (node) => functionTypes.has(node.type) || loopTypes.has(node.type) || blockTypes.has(node.type) || node.type === "CatchClause";
const unwrap = (node) => (wrapperTypes.has(node.type) ? unwrap(node.expression) : node);
const keyName = (key) => (key.type === "Identifier" ? key.name : typeof key.value === "string" ? key.value : undefined);
const wordCount = (text) => text.split(/\s+/).filter((word) => /[\p{L}\p{N}]/u.test(word)).length;

class NoteError extends Error {}

/** The names a declaration or parameter pattern binds. */
function boundNames(pattern) {
  switch (pattern?.type) {
    case "Identifier": return [pattern.name];
    case "ObjectPattern": return pattern.properties.flatMap((property) => boundNames(property.type === "RestElement" ? property.argument : property.value));
    case "ArrayPattern": return pattern.elements.flatMap(boundNames);
    case "AssignmentPattern": return boundNames(pattern.left);
    case "RestElement": return boundNames(pattern.argument);
    case "TSParameterProperty": return boundNames(pattern.parameter);
    case "VariableDeclaration": return pattern.declarations.flatMap((declarator) => boundNames(declarator.id));
    default: return [];
  }
}

/** What an import binds, if it binds `name`. */
function importBinding(statement, name) {
  const specifier = statement.specifiers.find((item) => item.local.name === name);
  if (!specifier) return undefined;
  if (!statement.source.value.startsWith(".")) return { kind: "import from a package" };
  if (specifier.type === "ImportDefaultSpecifier") return { kind: "default import, which the check cannot follow; use a named import" };
  if (specifier.type === "ImportNamespaceSpecifier") return { kind: "namespace import, which the check cannot follow; use a named import" };
  return { kind: "import", from: statement.source.value, name: keyName(specifier.imported) };
}

/** What a statement in a block binds, if it binds `name`. */
function statementBinding(written, name) {
  const statement = (written.type === "ExportNamedDeclaration" || written.type === "ExportDefaultDeclaration") && written.declaration ? written.declaration : written;
  switch (statement.type) {
    case "VariableDeclaration": {
      const declarator = statement.declarations.find((item) => boundNames(item.id).includes(name));
      if (!declarator) return undefined;
      const readable = statement.kind === "const" && declarator.id.type === "Identifier" && declarator.init;
      return readable ? { kind: "const", value: declarator.init, declarator } : { kind: `${statement.kind} or destructured binding` };
    }
    case "FunctionDeclaration": return statement.id?.name === name ? { kind: "function", value: statement } : undefined;
    case "ClassDeclaration": return statement.id?.name === name ? { kind: "class" } : undefined;
    case "ImportDeclaration": return importBinding(statement, name);
    default: return undefined;
  }
}

/** What `name` is bound to by one scope, if that scope binds it. */
function bindingIn(scope, name) {
  if (functionTypes.has(scope.type)) {
    if (scope.params.some((param) => boundNames(param).includes(name))) return { kind: "parameter", owner: scope.id?.name };
    return scope.type === "FunctionExpression" && scope.id?.name === name ? { kind: "function expression name" } : undefined;
  }
  if (loopTypes.has(scope.type)) return boundNames(scope.init ?? scope.left).includes(name) ? { kind: "loop variable" } : undefined;
  if (scope.type === "CatchClause") return boundNames(scope.param).includes(name) ? { kind: "catch parameter" } : undefined;
  // A switch's cases share one block, so a const in one case is visible in the others.
  const statements = scope.type === "SwitchStatement" ? scope.cases.flatMap((item) => item.consequent) : scope.body;
  for (const statement of statements) {
    const binding = statementBinding(statement, name);
    if (binding) return binding;
  }
  return undefined;
}

/** Resolves a relative import to the module it names: a file, with or without its extension, or a folder's index. */
function importedModule(path, from, modules) {
  const parts = path.split("/").slice(0, -1);
  for (const part of from.split("/")) {
    if (part === "..") parts.pop();
    else if (part !== ".") parts.push(part);
  }
  const base = parts.join("/");
  return [base, `${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`].map((candidate) => modules.get(candidate)).find(Boolean);
}

/**
 * What `name` refers to where `context` stands, by lexical scope: the
 * innermost binding wins, and an import is followed to its module's top level.
 * A found binding carries the context to read its value in.
 */
function resolve(name, context) {
  for (let index = context.scopes.length - 1; index >= 0; index -= 1) {
    const binding = bindingIn(context.scopes[index], name);
    if (!binding) continue;
    if (binding.kind !== "import") return { ...binding, context: { ...context, scopes: context.scopes.slice(0, index + 1) } };
    const target = importedModule(context.module.path, binding.from, context.modules);
    if (!target) return { kind: "import from outside src" };
    return resolve(binding.name, { ...context, module: target, scopes: [target.program] });
  }
  return undefined;
}

const describeBinding = (name, binding) => `\`${name}\` is ${binding ? `a ${binding.kind}${binding.owner ? ` of ${binding.owner}` : ""}` : "not a constant in scope"}`;

function constant(name, context) {
  const binding = resolve(name, context);
  if (binding?.kind === "const") return binding;
  throw new NoteError(describeBinding(name, binding));
}

/** Whether a value is a pass-through component's own note prop, or a part of it. */
function passedThrough(expression, context) {
  const node = unwrap(expression);
  const root = node.type === "MemberExpression" && !node.computed ? node.object : node;
  if (root.type !== "Identifier") return false;
  const binding = resolve(root.name, context);
  return binding?.kind === "parameter" && notePassThroughs.has(binding.owner);
}

function longest(lengths) {
  if (lengths.length === 0) throw new NoteError("it can be empty");
  return Math.max(...lengths);
}

/**
 * The most words each branch of a summary can show; 0 for a branch that shows
 * nothing. An interpolated value counts at its longest, so a summary can only
 * use what this reads: strings, constants (and properties of constant
 * objects), conditionals and counts. Live values such as a formatted time
 * belong in a status line, not a summary.
 */
function summaryLengths(expression, context) {
  const node = unwrap(expression);
  const read = (part) => summaryLengths(part, context);
  switch (node.type) {
    case "Literal":
      if (typeof node.value === "string") return [wordCount(node.value)];
      if (node.value === null) return [0];
      break;
    case "TemplateLiteral":
      return [node.expressions.reduce((total, part) => total + longest(read(part)), wordCount(node.quasis.map((quasi) => quasi.value.cooked ?? "").join(" ")))];
    case "ConditionalExpression":
      return [...read(node.consequent), ...read(node.alternate)];
    case "LogicalExpression":
      // `a && b` shows nothing or b; `a || b` and `a ?? b` show a, or b in its place when a is empty.
      return node.operator === "&&" ? [0, ...read(node.right)] : [...read(node.left).filter((words) => words > 0), ...read(node.right)];
    case "BinaryExpression":
      if (node.operator === "+") return [longest(read(node.left)) + longest(read(node.right))];
      break;
    case "Identifier": {
      if (node.name === "undefined") return [0];
      const binding = constant(node.name, context);
      return summaryLengths(binding.value, binding.context);
    }
    case "MemberExpression": {
      if (node.computed) break;
      if (node.property.name === "length") return [1];
      if (node.object.type !== "Identifier") break;
      const binding = constant(node.object.name, context);
      const object = unwrap(binding.value);
      const property = object.type === "ObjectExpression" && object.properties.find((item) => item.type === "Property" && !item.computed && keyName(item.key) === node.property.name);
      if (property) return summaryLengths(property.value, binding.context);
      break;
    }
  }
  throw new NoteError(`it uses a ${node.type} that cannot be measured; use strings, constants, conditionals and counts`);
}

/** The values a function can return, each with the context to read it in. */
function returnedValues(fn, context) {
  const inner = { ...context, scopes: [...context.scopes, fn] };
  if (fn.body.type !== "BlockStatement") return [{ value: fn.body, context: inner }];
  const values = [];
  walk(fn.body, (node, ancestors) => {
    if (node.type !== "ReturnStatement" || !node.argument || ancestors.some((ancestor) => functionTypes.has(ancestor.type))) return;
    values.push({ value: node.argument, context: { ...inner, scopes: [...inner.scopes, ...ancestors.filter(isScope)] } });
  });
  return values;
}

/**
 * The note objects an expression can hold. A pass-through component's own
 * note prop is checked where it is passed in, and a `never` constant (an
 * exhaustiveness check) holds none; anything else this cannot follow is an
 * error, so no note goes unchecked.
 */
function noteObjects(expression, context) {
  const node = unwrap(expression);
  const read = (part) => noteObjects(part, context);
  switch (node.type) {
    case "ObjectExpression":
      return [{ object: node, context }];
    case "ConditionalExpression":
      return [...read(node.consequent), ...read(node.alternate)];
    case "LogicalExpression":
      return node.operator === "&&" ? read(node.right) : [...read(node.left), ...read(node.right)];
    case "Literal":
      if (node.value === null) return [];
      break;
    case "Identifier": {
      if (node.name === "undefined" || passedThrough(node, context)) return [];
      const binding = resolve(node.name, context);
      if (binding?.kind !== "const") throw new NoteError(describeBinding(node.name, binding));
      return binding.declarator.id.typeAnnotation?.typeAnnotation?.type === "TSNeverKeyword" ? [] : noteObjects(binding.value, binding.context);
    }
    case "CallExpression": {
      const binding = node.callee.type === "Identifier" ? resolve(node.callee.name, context) : undefined;
      const fn = binding?.kind === "function" ? binding.value : binding?.kind === "const" ? unwrap(binding.value) : undefined;
      if (fn && functionTypes.has(fn.type)) return returnedValues(fn, binding.context).flatMap(({ value, context: inner }) => noteObjects(value, inner));
      break;
    }
  }
  throw new NoteError(`a note comes from a ${node.type} that cannot be followed; pass a note object, a constant or a function that returns one`);
}

/** Why a note object breaks the rule, if it does. */
function noteProblem(object, context) {
  if (object.properties.some((property) => property.type !== "Property")) return "A note object has a spread; list summary, about and detail in it directly.";
  const summary = object.properties.find((property) => keyName(property.key) === "summary");
  if (!summary) return "A note has no summary.";
  return summaryProblem(summary.value, context);
}

function summaryProblem(expression, context) {
  if (passedThrough(expression, context)) return undefined;
  try {
    const lengths = summaryLengths(expression, context);
    if (lengths.includes(0)) throw new NoteError("it can be empty");
    const words = longest(lengths);
    return words > noteSummaryWordLimit ? `A note summary can be ${words} words; keep it to ${noteSummaryWordLimit} and put the rest in its detail.` : undefined;
  } catch (error) {
    if (error instanceof NoteError) return `Cannot measure this note summary: ${error.message}.`;
    throw error;
  }
}

/** Where a module gives a note: the `note` prop of a pass-through component, and SettingNote's summary and spread props. */
function noteSources(program) {
  const sources = [];
  walk(program, (node, ancestors) => {
    if (node.type !== "JSXOpeningElement" || node.name.type !== "JSXIdentifier") return;
    const add = (kind, value) => sources.push({ kind, node: value, scopes: ancestors.filter(isScope) });
    for (const attribute of node.attributes) {
      if (attribute.type === "JSXSpreadAttribute") {
        if (node.name.name === "SettingNote") add("note", attribute.argument);
        continue;
      }
      if (!attribute.value) continue;
      const value = attribute.value.type === "JSXExpressionContainer" ? attribute.value.expression : attribute.value;
      if (attribute.name.name === "note" && notePassThroughs.has(node.name.name)) add("note", value);
      if (attribute.name.name === "summary" && node.name.name === "SettingNote") add("summary", value);
    }
  });
  return sources;
}

/**
 * Checks every settings note summary across a set of parsed modules (from
 * `parseSource`), following constants and imports between them. Paths are
 * written the same way as the relative imports between them.
 */
export function findNoteViolations(parsed) {
  const modules = new Map(parsed.map((module) => [module.path, module]));
  const violations = [];
  const reported = new Set();
  const report = (module, offset, message) => {
    const key = `${module.path}:${offset}:${message}`;
    if (!reported.has(key)) violations.push({ path: module.path, ...lineAndColumn(module.source, offset), message });
    reported.add(key);
  };
  for (const module of modules.values()) {
    for (const { kind, node, scopes } of noteSources(module.program)) {
      const context = { module, modules, scopes };
      if (kind === "summary") {
        const problem = summaryProblem(node, context);
        if (problem) report(module, node.start, problem);
        continue;
      }
      let objects;
      try {
        objects = noteObjects(node, context);
      } catch (error) {
        if (!(error instanceof NoteError)) throw error;
        report(module, node.start, `Cannot check this note: ${error.message}.`);
        continue;
      }
      for (const { object, context: objectContext } of objects) {
        const problem = noteProblem(object, objectContext);
        if (problem) report(objectContext.module, object.start, problem);
      }
    }
  }
  return violations.sort((a, b) => a.path.localeCompare(b.path) || a.line - b.line || a.column - b.column);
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
  const parsed = files.map((file) => parseSource(readFileSync(file, "utf8"), relative(root, file).replaceAll("\\", "/")));
  const violations = [
    ...parsed.flatMap((module) => violationsIn(module).map((violation) => ({ path: module.path, ...violation }))),
    // Tests build notes as fixtures; the app's own notes are the ones people read.
    ...findNoteViolations(parsed.filter(({ path }) => path.startsWith("src/") && !/\.test\.tsx?$|\.d\.ts$/.test(path))),
  ];
  for (const { path, line, column, message } of violations) console.error(`${path}:${line}:${column} ${message}`);
  if (violations.length > 0) {
    console.error(`\n${violations.length} code standards violation${violations.length === 1 ? "" : "s"}. See CODE_STANDARDS.md.`);
    process.exitCode = 1;
  }
}

// Resolve symlinks so a linked checkout still runs the check instead of exiting silently.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) main();
