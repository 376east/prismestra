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
    focus() {},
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
  const history = t.mock.fn((state, title, destination) => {
    address.href = new URL(destination, address).href;
  });
  const browser = {
    document: { baseURI: url, documentElement: {}, getElementById: (id) => ids.get(id), createElement: element, querySelectorAll: () => [] },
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

test('the staged Russian home links the installer guide and release notes', async (t) => {
  const site = stagedSite(t);
  const html = readFileSync(join(site, 'index.html'), 'utf8');
  assert.match(html, /Windows 10 \/ 11 \(x64\)/);
  assert.match(html, />Release notes<\/a>/);
  const { ids } = page(t, new URL('?lang=ru', publishedSite).href, html);
  await import(moduleURL(site, html, 'home.mjs').href);
  assert.equal(ids.get('platform').textContent, 'Windows 10 / 11 (x64)');
  assert.equal(ids.get('manual-download').textContent, 'Описание релиза');
  assert.equal(ids.get('guide').textContent, 'Помощь с установкой');
  assert.match(ids.get('guide').href, /windows-installer\.md$/);
  assert.match(html, /src="shots\/editor\.webp"/);
  assert.equal(ids.get('editor-caption').textContent, 'Редактор Prismestra с демонстрационной сценой');
  assert.equal(readFileSync(join(site, 'shots', 'editor.webp')).toString('ascii', 8, 12), 'WEBP');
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
  assert.equal(rowNodes(ids, 'Fixture Keyboard').find((node) => node.className === 'feature-status').textContent, 'Listed in OpenRGB');
  assert.deepEqual(requests, ['prismestra.json']);
});

test('the catalog offers real categories on first visit', async (t) => {
  const { ids, history } = await lookup(t, '');
  const browse = ids.get('browse');
  const filter = ids.get('filter');
  assert.equal(filter.options[0].textContent, 'Any category');
  assert.equal(browse.hidden, false);
  const strips = browse.childNodes.find((node) => node.tagName === 'button' && node.textContent === 'Strips and controllers');
  assert.ok(strips);
  strips.listeners.get('click')();
  assert.equal(filter.value, 'strips');
  assert.equal(new URL(history.mock.calls.at(-1).arguments[2]).searchParams.get('category'), 'strips');
  assert.equal(browse.hidden, true);
  const count = ids.get('count').textContent;
  assert.match(count, /^Matches: [1-9]/);

  filter.value = '';
  ids.get('query').value = 'LED strips';
  ids.get('query').listeners.get('input')();
  assert.equal(ids.get('count').textContent, count);
});

test('device type is the only dropdown filter and legacy source links remain scoped', async (t) => {
  const { ids, history } = await lookup(t, '?q=VK-99&category=route%3Aopenrgb');
  const filter = ids.get('filter');
  const keyboard = 'Valkyrie VK99';
  const row = () => rowNodes(ids, keyboard);
  const status = () => row().find((node) => node.className === 'feature-status').textContent;
  const hints = () => row().filter((node) => node.className === 'connection-hint').map((node) => node.textContent).join(' ');
  const links = () => row().filter((node) => node.tagName === 'a').map((node) => node.textContent);
  const url = () => new URL(history.mock.calls.at(-1).arguments[2]);
  assert.deepEqual(filter.childNodes.map(({ value }) => value), ['peripherals', 'pc', 'strips', 'displays', 'home', 'other']);
  assert.equal(filter.value, '');
  assert.equal(url().searchParams.get('category'), null);
  assert.equal(url().searchParams.get('route'), 'openrgb');
  assert.equal(ids.get('source-label').textContent, 'OpenRGB listings');
  assert.equal(status(), 'Supported');
  assert.doesNotMatch(hints(), /Direct/);
  assert.deepEqual(links(), ['OpenRGB source']);

  filter.value = 'peripherals';
  filter.listeners.get('change')();
  assert.equal(url().searchParams.get('route'), 'openrgb');
  assert.equal(url().searchParams.get('category'), 'peripherals');
  assert.deepEqual(links(), ['OpenRGB source']);

  ids.get('clear-source').listeners.get('click')();
  assert.equal(url().searchParams.get('route'), null);
  assert.equal(url().searchParams.get('category'), 'peripherals');
  assert.equal(ids.get('source-filter').hidden, true);
  assert.deepEqual(links(), ['OpenRGB source', 'Prismestra source']);
  assert.equal(new URL(ids.get('research').href).searchParams.get('route'), 'research');
});

test('source links keep their own hints and capabilities', async (t) => {
  const { ids } = await lookup(t, '?q=VK-99&route=native');
  const keyboard = rowNodes(ids, 'Valkyrie VK99');
  assert.ok(keyboard.some((node) => node.textContent.includes('Open Devices')));
  assert.deepEqual(keyboard.filter((node) => node.tagName === 'a').map((node) => node.textContent), ['Prismestra source']);
});

test('Research can be opened directly and filters mixed cards to the research capability', async (t) => {
  const { ids } = await lookup(t, '?q=Kraken+2024+Elite+RGB&route=research');
  const kraken = rowNodes(ids, 'NZXT Kraken Elite RGB 2024');
  assert.deepEqual(kraken.filter((node) => node.tagName === 'strong').map((node) => node.textContent), ['LCD']);
  assert.ok(kraken.some((node) => node.textContent === 'Technical reference'));
  assert.ok(!kraken.some((node) => node.textContent === 'OpenRGB source'));
});

for (const [lang, releaseNotes, supported, alias, unsupported, separateServer, protocol, pilot, family, research] of [
  ['en', 'Release notes', 'Supported', 'May appear in OpenRGB as “Valkyrie VK99”.',
    'Scenes unavailable', 'Requires a separate OpenRGB server', 'Protocol support', 'Pilot', 'Compatible models', 'Not supported yet'],
  ['ru', 'Описание релиза', 'Поддерживается', 'В OpenRGB может отображаться как «Valkyrie VK99».',
    'Сцены недоступны', 'Нужен отдельный сервер OpenRGB', 'Поддержка протокола', 'Пилот', 'Совместимые модели', 'Пока не поддерживается'],
]) {
  test(`the staged catalog preserves compatibility distinctions in ${lang}`, async (t) => {
    const { ids } = await lookup(t, `?lang=${lang}`);
    const query = ids.get('query');
    function search(value, model = value) {
      query.value = value;
      query.listeners.get('input')();
      return rowNodes(ids, model);
    }
    const status = (nodes) => nodes.find((node) => node.className === 'feature-status').textContent;
    assert.equal(ids.get('manual-download').textContent, releaseNotes);
    for (const model of ['AULA F98', 'Dark Project KD98A']) {
      const nodes = search(model);
      assert.equal(nodes[2].className, 'device-alias');
      assert.ok(nodes[2].textContent.startsWith(alias));
      assert.equal(status(nodes), supported);
      assert.ok(!nodes.some((node) => node.className === 'connection-hint' && node.textContent.includes('Direct')));
      assert.equal(nodes.filter((node) => node.tagName === 'a' && node.href.includes('ValkyrieKeyboardControllerDetect')).length, 1);
    }
    assert.deepEqual(search('Kraken 2024 Elite RGB', 'NZXT Kraken Elite RGB 2024')
      .filter((node) => node.className === 'feature-status').map((node) => node.textContent), [supported, research]);
    assert.equal(status(search('Acer Nitro keyboard controller')), family);
    const legion = search('Lenovo Legion K510 Mini Pro');
    assert.equal(status(legion), unsupported);
    assert.ok(legion.some((node) => node.className === 'connection-hint' && node.textContent.includes('Direct')));
    const govee = search('Govee');
    assert.equal(status(govee), separateServer);
    assert.ok(govee.some((node) => node.className === 'connection-hint' && node.textContent.includes('LAN Control')));
    assert.equal(status(search('WLED')), protocol);
    assert.equal(status(search('Yandex Alice', 'Alice (Yandex Smart Home)')), pilot);
  });
}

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
