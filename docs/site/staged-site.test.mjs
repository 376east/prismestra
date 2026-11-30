import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { renderWindowsDownloads } from './setup-download.mjs';

const publishedSite = 'https://376east.github.io/prismestra/';
const tag = 'v1.2.3';
const name = 'Prismestra-Setup-1.2.3.0-x64.exe';
const download = `https://github.com/376east/prismestra/releases/download/${tag}/${name}`;
const release = { tag_name: tag, assets: [{ name, browser_download_url: download }] };

function stagedSite(t) {
  const site = mkdtempSync(join(tmpdir(), 'prismestra-staged-site-'));
  t.after(() => rmSync(site, { recursive: true, force: true }));
  cpSync(process.env.PAGES_STAGE_DIR ?? '_site', site, { recursive: true });
  return site;
}

// Read IDs, links and module URLs from the staged HTML so the harness detects
// changes to the markup as well as to the modules.
function page(t, url, html) {
  const element = (tagName) => ({
    tagName, childNodes: [], dataset: {}, listeners: new Map(), textContent: '',
    append(...children) { this.childNodes.push(...children); },
    replaceChildren(...children) { this.childNodes = children; },
    setAttribute() {},
    addEventListener(event, listener) { this.listeners.set(event, listener); },
  });
  const ids = new Map();
  for (const [, tagName, attributes, id] of html.matchAll(/<(\w+)([^>]*\bid="([^"]+)"[^>]*)>/g)) {
    const el = element(tagName);
    const href = /\bhref="([^"]+)"/.exec(attributes)?.[1];
    if (href) el.href = new URL(href, url).href;
    if (tagName === 'select') el.options = [element('option')];
    ids.set(id, el);
  }
  const template = /<template id="openrgb-catalog">([^<]*)<\/template>/.exec(html);
  if (template) ids.get('openrgb-catalog').content = { textContent: template[1] };
  const address = new URL(url);
  const assigned = t.mock.fn();
  const replaced = t.mock.fn();
  const history = t.mock.fn();
  const browser = {
    document: { baseURI: url, documentElement: {}, getElementById: (id) => ids.get(id), createElement: element },
    location: Object.assign(address, { assign: assigned, replace: replaced }),
    window: { location: address },
    history: { replaceState: history },
  };
  Object.assign(globalThis, browser);
  t.after(() => {
    for (const key of Object.keys(browser)) delete globalThis[key];
  });
  return { ids, assigned, replaced, history };
}

function moduleURL(directory, html, basename) {
  const modules = [...html.matchAll(/<script(?=\s|>)([^>]*)>/g)]
    .filter(([, attributes]) => /(?:^|\s)type="module"(?=\s|$)/.test(attributes))
    .map(([, attributes]) => /(?:^|\s)src="([^"]+)"(?=\s|$)/.exec(attributes)?.[1]);
  const source = modules.find((src) => src?.split('?')[0] === basename);
  assert.ok(source, `${basename} script is linked by the page`);
  return new URL(source, pathToFileURL(`${directory}/`));
}

async function lookup(t, parameters) {
  const devices = join(stagedSite(t), 'devices');
  const html = readFileSync(join(devices, 'index.html'), 'utf8');
  const browser = page(t, new URL(`devices/${parameters}`, publishedSite).href, html);
  t.mock.method(globalThis, 'fetch', async (path) => new Response(readFileSync(join(devices, path))));
  await import(moduleURL(devices, html, 'lookup.mjs').href);
  await new Promise((resolve) => setImmediate(resolve));
  return browser;
}

function rowNodes(ids, model) {
  const row = ids.get('results').childNodes.find((result) => result.childNodes[0].textContent === model);
  assert.ok(row, model);
  function* children(node) {
    if (typeof node === 'string') return;
    yield node;
    for (const child of node.childNodes) yield* children(child);
  }
  return [...children(row)];
}

test('the staged README download works when the optional preview module fails to load', async (t) => {
  const site = stagedSite(t);
  const html = renderWindowsDownloads(readFileSync(join(site, 'index.html'), 'utf8'), release);
  const preview = moduleURL(site, html, 'scene-preview.mjs');
  rmSync(preview);
  const url = new URL('?download=1#scene', publishedSite);
  const { assigned, history } = page(t, url.href, html);

  await import(moduleURL(site, html, 'home.mjs').href);
  assert.deepEqual(assigned.mock.calls.map(({ arguments: args }) => args), [[download]]);
  assert.deepEqual(history.mock.calls.map(({ arguments: args }) => args), [[null, '', '/prismestra/#scene']]);
});

test('the staged home forwards a lookup and the devices page searches the release-bound catalog', async (t) => {
  const site = stagedSite(t);
  const devices = join(site, 'devices');
  const parameters = '?q=Fixture+Keyboard&category=peripherals';
  const home = readFileSync(join(site, 'index.html'), 'utf8');
  const start = page(t, new URL(`${parameters}#results`, publishedSite).href, home);
  await import(moduleURL(site, home, 'home.mjs').href);
  assert.equal(start.replaced.mock.calls.length, 1);
  const [redirect] = start.replaced.mock.calls[0].arguments;
  assert.equal(redirect.href, new URL(`devices/${parameters}#results`, publishedSite).href);

  const openrgb = join(devices, 'openrgb.json');
  const trackedCatalog = readFileSync(openrgb);
  const revision = 'b'.repeat(40);
  const source = `https://github.com/example/openrgb-headless/tree/${revision}`;
  writeFileSync(openrgb, JSON.stringify({ revision, source, devices: [{ name: 'Fixture Keyboard', type: 'Keyboard' }] }));
  const tool = fileURLToPath(new URL('./setup-download.mjs', import.meta.url));
  execFileSync(process.execPath, [tool, 'bind-catalog', site]);
  writeFileSync(openrgb, trackedCatalog);

  const html = renderWindowsDownloads(readFileSync(join(devices, 'index.html'), 'utf8'), release);
  const { ids } = page(t, redirect.href, html);
  const requests = [];
  t.mock.method(globalThis, 'fetch', async (path) => {
    requests.push(path);
    return new Response(readFileSync(join(devices, path)));
  });
  await import(moduleURL(devices, html, 'lookup.mjs').href);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(ids.get('download').href, download);
  assert.equal(ids.get('count').textContent, 'Matches: 1');
  const results = ids.get('results').childNodes.map((row) => row.childNodes[0].textContent);
  assert.deepEqual(results, ['Fixture Keyboard']);
  assert.deepEqual(requests, ['prismestra.json']);
});

test('source selection filters visible features, hints and evidence while retaining shared model aliases', async (t) => {
  const { ids, history } = await lookup(t, '?q=VK-99&route=openrgb');
  const filter = ids.get('filter');
  const keyboard = 'Valkyrie VK99';
  const row = () => rowNodes(ids, keyboard);
  const status = () => row().find((node) => node.className === 'feature-status').textContent;
  const hints = () => row().filter((node) => node.className === 'connection-hint').map((node) => node.textContent).join(' ');
  const links = () => row().filter((node) => node.tagName === 'a').map((node) => node.textContent);
  assert.equal(filter.value, 'route:openrgb');
  assert.equal(status(), 'Listed in OpenRGB');
  assert.match(hints(), /Direct/);
  assert.deepEqual(links(), ['OpenRGB source']);

  filter.value = 'route:native';
  filter.listeners.get('change')();
  assert.equal(history.mock.calls.at(-1).arguments[2].searchParams.get('route'), 'native');
  assert.equal(status(), 'Supported');
  assert.match(hints(), /Open Devices/);
  assert.deepEqual(links(), ['Prismestra source']);

  filter.value = '';
  filter.listeners.get('change')();
  assert.equal(history.mock.calls.at(-1).arguments[2].searchParams.get('route'), null);
  assert.equal(status(), 'Supported');
  assert.deepEqual(links(), ['OpenRGB source', 'Prismestra source']);

  const query = ids.get('query');
  query.value = 'Kraken 2024 Elite RGB';
  filter.value = 'route:research';
  filter.listeners.get('change')();
  const kraken = rowNodes(ids, 'NZXT Kraken Elite RGB 2024');
  assert.deepEqual(kraken.filter((node) => node.tagName === 'strong').map((node) => node.textContent), ['LCD']);
  assert.ok(kraken.some((node) => node.textContent === 'Technical reference'));
  assert.ok(!kraken.some((node) => node.textContent === 'OpenRGB source'));
});

for (const [lang, notice] of [
  ['en', /Prismestra 0\.2\.3.*scene.*either a native Skydimo serial connection or the OpenRGB backend included with Setup/],
  ['ru', /Prismestra 0\.2\.3.*в одной сцене.*либо прямое подключение Skydimo по USB Serial, либо OpenRGB из установщика/],
]) {
  test(`native Skydimo serial cards disclose the 0.2.3 coexistence restriction in ${lang}`, async (t) => {
    const { ids } = await lookup(t, `?q=Skydimo&lang=${lang}`);
    for (const model of ['Skydimo SK0121', 'Skydimo SK0402']) {
      assert.ok(rowNodes(ids, model).some((node) => node.className === 'connection-hint' && notice.test(node.textContent)), model);
    }
    const query = ids.get('query');
    query.value = '1A86:E316';
    query.listeners.get('input')();
    assert.ok(!rowNodes(ids, 'Skydimo SK0902').some((node) => notice.test(node.textContent)));
  });
}
