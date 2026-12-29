#!/usr/bin/env node
// Smoke test: builds the CLI, the API and the web UI, starts them the way a
// deployment does, exercises them, and stops them. Exits non-zero on any failure.
//
//   node scripts/smoke.mjs
//
// Every credential is generated for the run, and only requests that the API
// answers without calling GitHub are made. Needs Rust, Node 24 and pnpm, and
// `pnpm --dir frontend install --frozen-lockfile`.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHmac, generateKeyPairSync, randomBytes } from 'node:crypto';
import { createServer } from 'node:net';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const START_TIMEOUT_MS = 30_000;
const STOP_TIMEOUT_MS = 10_000;
const REQUEST_TIMEOUT_MS = 10_000;

const services = [];

function step(name) {
  console.log(`- ${name}`);
}

// ---- build ------------------------------------------------------------------

/** Builds the two binaries and returns their paths by package name. */
function buildBinaries() {
  const output = execFileSync(
    'cargo',
    ['build', '--locked', '-p', 'repo_roller_api', '-p', 'repo_roller_cli', '--message-format=json-render-diagnostics'],
    { cwd: ROOT, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024, stdio: ['ignore', 'pipe', 'inherit'] },
  );
  const paths = {};
  for (const line of output.split('\n')) {
    if (!line.startsWith('{')) continue;
    const message = JSON.parse(line);
    if (message.reason === 'compiler-artifact' && message.executable) {
      paths[message.target.name] = message.executable;
    }
  }
  assert.ok(paths.repo_roller_api && paths.repo_roller_cli, 'cargo did not report both binaries');
  return paths;
}

function buildFrontend() {
  // pnpm is a .cmd file on Windows, which needs a shell.
  execFileSync('pnpm', ['--dir', 'frontend', 'run', 'build'], {
    cwd: ROOT,
    stdio: ['ignore', 'ignore', 'inherit'],
    shell: process.platform === 'win32',
  });
}

// ---- processes --------------------------------------------------------------

function freePort() {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

/** The caller's environment without settings that would change the outcome. */
function cleanEnv() {
  const keep = ['PATH', 'HOME', 'SystemRoot', 'TEMP', 'TMP', 'TMPDIR', 'USERPROFILE'];
  return Object.fromEntries(keep.filter((k) => process.env[k]).map((k) => [k, process.env[k]]));
}

function start(name, command, args, env) {
  const child = spawn(command, args, { cwd: ROOT, env: { ...cleanEnv(), ...env } });
  const service = { name, child, log: '', exit: null };
  const append = (chunk) => (service.log += chunk);
  child.stdout.on('data', append);
  child.stderr.on('data', append);
  service.exited = new Promise((resolve) => {
    child.once('error', (error) => {
      append(`${error}\n`);
      service.exit = { code: null, signal: null };
      resolve();
    });
    child.once('exit', (code, signal) => {
      service.exit = { code, signal };
      resolve();
    });
  });
  services.push(service);
  return service;
}

async function waitUntilUp(service, url) {
  const deadline = Date.now() + START_TIMEOUT_MS;
  while (Date.now() < deadline) {
    if (service.exit) throw new Error(`${service.name} stopped while starting`);
    try {
      await request(url);
      return;
    } catch {
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
  }
  throw new Error(`${service.name} did not answer on ${url} within ${START_TIMEOUT_MS / 1000}s`);
}

/** Asks a service to stop; returns false if it had to be killed. */
async function stop(service) {
  if (service.exit) return true;
  service.child.kill('SIGTERM');
  let timer;
  const timeout = new Promise((resolve) => (timer = setTimeout(resolve, STOP_TIMEOUT_MS, 'timeout')));
  const outcome = await Promise.race([service.exited, timeout]);
  clearTimeout(timer);
  if (outcome !== 'timeout') return true;
  service.child.kill('SIGKILL');
  await service.exited;
  return false;
}

// ---- requests ---------------------------------------------------------------

function request(url, options = {}) {
  return fetch(url, {
    redirect: 'manual',
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    ...options,
  });
}

function postJson(url, body, headers = {}) {
  return request(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', ...headers },
    body: JSON.stringify(body),
  });
}

const base64url = (value) => Buffer.from(JSON.stringify(value)).toString('base64url');

/** A token like the ones the API issues (HS256; see middleware.rs). */
function backendToken(secret) {
  const now = Math.floor(Date.now() / 1000);
  const data = `${base64url({ alg: 'HS256', typ: 'JWT' })}.${base64url({ sub: 'smoke-test', iat: now, exp: now + 300 })}`;
  return `${data}.${createHmac('sha256', secret).update(data).digest('base64url')}`;
}

/** A session cookie like the ones the web UI sets (see session.server.ts). */
function sessionCookie(secret, token) {
  const data = base64url({ userLogin: 'smoke-test', userAvatarUrl: '', backendToken: token });
  return `session=${data}.${createHmac('sha256', secret).update(data).digest('hex')}`;
}

// ---- the test ---------------------------------------------------------------

function testCli(cli) {
  step('CLI: prints its version and the built-in variables');
  const run = (...args) => execFileSync(cli, args, { encoding: 'utf8', env: cleanEnv() });
  assert.match(run('version'), /^repo-roller version \d+\.\d+\.\d+/m);
  assert.match(run('list-variables'), /\brepo_name\b/);
}

// The API rejects this name before it would need GitHub.
const INVALID_NAME = { name: 'Not A Valid Name', organization: 'smoke-test-org' };

async function assertNameRejected(response) {
  assert.equal(response.status, 200);
  const body = await response.json();
  assert.equal(body.valid, false);
  assert.ok(body.messages.length > 0, 'no reason given for the invalid name');
}

async function testApi(api, token) {
  step('API: is healthy');
  const health = await request(`${api}/api/v1/health`);
  assert.equal(health.status, 200);
  assert.equal((await health.json()).status, 'healthy');

  step('API: refuses requests without a valid token');
  const url = `${api}/api/v1/repositories/validate-name`;
  assert.equal((await postJson(url, INVALID_NAME)).status, 401);
  const forged = backendToken(randomBytes(32).toString('hex'));
  assert.equal((await postJson(url, INVALID_NAME, { Authorization: `Bearer ${forged}` })).status, 401);

  step('API: validates a repository name');
  await assertNameRejected(await postJson(url, INVALID_NAME, { Authorization: `Bearer ${token}` }));

  step('API: reports the requests in its metrics');
  const metrics = await request(`${api}/metrics`);
  assert.equal(metrics.status, 200);
  assert.match(await metrics.text(), /^http_requests_total\{[^}]*validate-name[^}]*\} [1-9]/m);
}

async function testWebUi(web, cookie) {
  step('Web UI: shows the sign-in page');
  const signIn = await request(`${web}/sign-in`);
  assert.equal(signIn.status, 200);
  assert.match(await signIn.text(), /<title>[^<]*Sign in/);

  step('Web UI: requires a session');
  const create = await request(`${web}/create`);
  assert.equal(create.status, 302);
  assert.equal(create.headers.get('location'), '/sign-in');
  const url = `${web}/api/v1/repositories/validate-name`;
  assert.equal((await postJson(url, INVALID_NAME)).status, 401);

  step('Web UI: passes a signed-in request on to the API');
  await assertNameRejected(await postJson(url, INVALID_NAME, { Cookie: cookie }));
}

async function main() {
  step('Building the CLI, the API and the web UI');
  const binaries = buildBinaries();
  buildFrontend();

  testCli(binaries.repo_roller_cli);

  const jwtSecret = randomBytes(32).toString('hex');
  const sessionSecret = randomBytes(32).toString('hex');
  const { privateKey } = generateKeyPairSync('rsa', {
    modulusLength: 2048,
    publicKeyEncoding: { type: 'spki', format: 'pem' },
    privateKeyEncoding: { type: 'pkcs1', format: 'pem' },
  });
  const api = `http://127.0.0.1:${await freePort()}`;
  const web = `http://127.0.0.1:${await freePort()}`;

  step('Starting the API');
  const apiService = start('API', binaries.repo_roller_api, [], {
    API_HOST: '127.0.0.1',
    API_PORT: new URL(api).port,
    GITHUB_APP_ID: '1',
    GITHUB_APP_PRIVATE_KEY: privateKey,
    JWT_SECRET: jwtSecret,
    FRONTEND_ORIGIN: web,
  });
  await waitUntilUp(apiService, `${api}/api/v1/health`);

  step('Starting the web UI');
  const webService = start('Web UI', process.execPath, ['frontend/build'], {
    NODE_ENV: 'production',
    HOST: '127.0.0.1',
    PORT: new URL(web).port,
    ORIGIN: web,
    BACKEND_API_URL: api,
    SESSION_SECRET: sessionSecret,
    GITHUB_CLIENT_ID: 'smoke-test',
    GITHUB_CLIENT_SECRET: 'smoke-test',
    GITHUB_ORG: 'smoke-test-org',
  });
  await waitUntilUp(webService, `${web}/sign-in`);

  const token = backendToken(jwtSecret);
  await testApi(api, token);
  await testWebUi(web, sessionCookie(sessionSecret, token));

  step('Stopping both');
  for (const service of [webService, apiService]) {
    assert.ok(!service.exit, `${service.name} stopped during the test`);
    assert.ok(await stop(service), `${service.name} did not stop within ${STOP_TIMEOUT_MS / 1000}s`);
  }
  // Windows has no SIGTERM: the process is ended without a chance to clean up.
  if (process.platform !== 'win32') {
    assert.equal(apiService.exit.code, 0, 'the API did not shut down cleanly');
  }
}

// The engine stops a smoke test that takes too long; don't leave servers behind.
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.once(signal, () => {
    for (const { child } of services) child.kill('SIGKILL');
    process.exit(1);
  });
}

try {
  await main();
  console.log('Smoke test passed');
} catch (error) {
  console.error(`\nSmoke test FAILED: ${error.stack}`);
  for (const { name, log } of services) {
    console.error(`\n--- ${name} log (end) ---\n${log.split('\n').slice(-40).join('\n')}`);
  }
  process.exitCode = 1;
} finally {
  await Promise.all(services.map(stop));
}
