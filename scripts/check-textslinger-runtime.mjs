// Runs the bundled TextSlinger runtime and bridge once, with fixed text, to
// check that they work where they are packaged. No desktop input is involved.
//
// Usage: node scripts/check-textslinger-runtime.mjs <folder containing textslinger/runtime>
import { spawn } from 'node:child_process';
import { readdir, readFile, stat } from 'node:fs/promises';
import { release, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const LIMIT = 16384;

// Finds the folder holding textslinger/runtime/manifest.json and textslinger/bridge.py.
export async function locate(start, depth = 8) {
  const candidate = join(start, 'textslinger');
  try {
    await stat(join(candidate, 'runtime', 'manifest.json'));
    await stat(join(candidate, 'bridge.py'));
    return candidate;
  } catch { /* keep looking */ }
  if (depth === 0) return undefined;
  let children = [];
  try { children = await readdir(start, { withFileTypes: true }); } catch { return undefined; }
  for (const child of children) {
    if (child.isDirectory() && !child.isSymbolicLink()) {
      const found = await locate(join(start, child.name), depth - 1);
      if (found) return found;
    }
  }
  return undefined;
}

export function frame(value) {
  const payload = Buffer.from(JSON.stringify(value), 'utf8');
  const header = Buffer.alloc(4);
  header.writeUInt32LE(payload.length);
  return Buffer.concat([header, payload]);
}

// Yields decoded frames from a stream of chunks.
export function frames() {
  let buffer = Buffer.alloc(0);
  return chunk => {
    buffer = Buffer.concat([buffer, chunk]);
    const out = [];
    while (buffer.length >= 4) {
      const size = buffer.readUInt32LE(0);
      if (size === 0 || size > LIMIT) throw new Error('Invalid frame from bridge');
      if (buffer.length < 4 + size) break;
      out.push(JSON.parse(buffer.subarray(4, 4 + size).toString('utf8')));
      buffer = buffer.subarray(4 + size);
    }
    return out;
  };
}

// The neural model's status once it has finished loading: the bridge answers
// from the n-gram model while it loads.
async function neuralStatus(child, next, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    child.stdin.write(frame({ neural: true }));
    const { neural } = await next('neural model status');
    if (neural !== 'loading') return neural;
    if (Date.now() > deadline) throw new Error('Timed out waiting for the neural model');
    await new Promise(done => setTimeout(done, 500));
  }
}

export async function check(textslinger, { timeoutMs = 180000 } = {}) {
  const runtime = join(textslinger, 'runtime');
  const description = JSON.parse(await readFile(join(runtime, 'manifest.json'), 'utf8'));
  const python = join(runtime, description.python);
  const started = Date.now();
  const child = spawn(python, ['-I', '-B', join(textslinger, 'bridge.py'), '--runtime', runtime],
    // stderr is shown: the input is fixed text, and the bridge prints only
    // start-up errors, so a failing packaged runtime can say why.
    // Its own too-slow marker, so a slow check never turns the neural model
    // off for the app on this machine, and high limits on its speed, loading
    // and answers: the check is that the model works, not how fast. The
    // helper accepts budgets up to 5 s.
    { stdio: ['pipe', 'pipe', 'inherit'], windowsHide: true,
      env: { ...process.env, SWITCHIFY_NEURAL_SPEED_SECONDS: '10', SWITCHIFY_NEURAL_LOAD_SECONDS: '170',
        SWITCHIFY_NEURAL_BUDGET_SECONDS: '4.5',
        SWITCHIFY_NEURAL_SLOW_MARKER: join(tmpdir(), `switchify-check-neural-too-slow-${process.pid}`) } });
  const decode = frames();
  const replies = [];
  let waiting;
  child.stdout.on('data', chunk => { replies.push(...decode(chunk)); waiting?.(); });
  const exited = new Promise(done => child.on('exit', code => { waiting?.(); done(code); }));
  const next = async (label) => {
    const deadline = Date.now() + timeoutMs;
    while (!replies.length) {
      if (child.exitCode !== null) throw new Error(`Bridge exited (${child.exitCode}) waiting for ${label}`);
      if (Date.now() > deadline) throw new Error(`Timed out waiting for ${label}`);
      await new Promise(done => { waiting = done; setTimeout(done, 250); });
    }
    return replies.shift();
  };
  try {
    const ready = await next('ready');
    if (ready?.ready !== true) throw new Error('Bridge did not report ready');
    const readyMs = Date.now() - started;
    const neural = await neuralStatus(child, next, timeoutMs);
    // The bridge must leave the neural model off on Windows on Arm, where the
    // x64 runtime runs emulated, and before macOS 14 (Darwin 23), which
    // PyTorch needs: the n-gram model answers there.
    const onArm = process.platform === 'win32' && process.arch === 'arm64';
    const oldMacos = process.platform === 'darwin' && Number.parseInt(release(), 10) < 23;
    const expected = !description.neural ? ['absent'] : onArm || oldMacos ? ['unsupported'] : ['ready'];
    if (!expected.includes(neural)) {
      throw new Error(`Unexpected neural model status: ${neural}`);
    }
    const ask = async (id, before, expected) => {
      child.stdin.write(frame({ id, before, prefix: '' }));
      const reply = await next('suggestions');
      if (reply?.id !== id || !Array.isArray(reply.words) || !reply.words.includes(expected)) {
        throw new Error(`Unexpected suggestions: ${JSON.stringify(reply)}`);
      }
      return reply.words;
    };
    // Only a model that reads the earlier sentence knows what the second one
    // is about; the n-gram model alone does not offer these.
    const words = neural === 'ready'
      ? [...await ask(1, "I'm hungry. Can I have something to ", 'eat'),
        ...await ask(2, 'My tooth hurts. I need to go to the ', 'dentist')]
      : await ask(1, 'please open the ', 'door');
    child.stdin.write(frame({ shutdown: true }));
    const stopped = await next('shutdown');
    if (stopped?.stopped !== true) throw new Error('Bridge did not stop cleanly');
    child.stdin.end();
    if ((await exited) !== 0) throw new Error('Bridge exited with an error after shutdown');
    return { target: description.target, readyMs, neural, words };
  } finally {
    if (child.exitCode === null) child.kill();
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const start = resolve(process.argv[2] ?? join(fileURLToPath(new URL('../', import.meta.url)), 'src-tauri/resources'));
  const textslinger = await locate(start);
  if (!textslinger) {
    console.error(`No textslinger/runtime with bridge.py under ${start}`);
    process.exit(1);
  }
  try {
    const result = await check(textslinger);
    console.log(`TextSlinger ${result.target} ready in ${result.readyMs} ms; neural model ${result.neural}; suggestions: ${result.words.join(', ')}`);
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
