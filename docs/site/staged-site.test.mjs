import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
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
  let focused;
  const base = /<base href="([^"]+)">/.exec(html)?.[1];
  const baseURI = new URL(base ?? url, url).href;
  const element = (tagName) => ({
    tagName, childNodes: [], dataset: {}, listeners: new Map(), attributes: new Map(), textContent: '',
    append(...children) { this.childNodes.push(...children); },
    replaceChildren(...children) { this.childNodes = children; },
    setAttribute(key, value) { this.attributes.set(key, value); },
    removeAttribute(key) { this.attributes.delete(key); },
    focus() { focused = this; },
    addEventListener(event, listener) { this.listeners.set(event, listener); },
  });
  const ids = new Map();
  for (const [, tagName, attributes, id] of html.matchAll(/<(\w+)([^>]*\bid="([^"]+)"[^>]*)>/g)) {
    const el = element(tagName);
    const href = /\bhref="([^"]+)"/.exec(attributes)?.[1];
    if (href) el.href = new URL(href, baseURI).href;
    if (attributes.includes('aria-current="page"')) el.setAttribute('aria-current', 'page');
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
    document: { baseURI, documentElement: { lang: /<html lang="([^"]+)">/.exec(html)?.[1] }, getElementById: (id) => ids.get(id), createElement: element, querySelectorAll: () => [] },
    location: Object.assign(address, { assign: assigned, replace: replaced }),
    window: { location: address },
    history: { replaceState: history },
  };
  Object.assign(globalThis, browser);
  t.after(() => {
    for (const key of Object.keys(browser)) delete globalThis[key];
  });
  return { ids, assigned, replaced, history, get focused() { return focused; } };
}

function moduleURL(directory, html, basename) {
  const modules = [...html.matchAll(/<script(?=\s|>)([^>]*)>/g)]
    .filter(([, attributes]) => /(?:^|\s)type="module"(?=\s|$)/.test(attributes))
    .map(([, attributes]) => /(?:^|\s)src="([^"]+)"(?=\s|$)/.exec(attributes)?.[1]);
  const source = modules.find((src) => src?.split('?')[0] === basename);
  assert.ok(source, `${basename} script is linked by the page`);
  return new URL(source, pathToFileURL(`${directory}/`));
}

async function lookup(t, parameters, lang = 'en', requestCatalog) {
  const site = stagedSite(t);
  const devices = join(site, 'devices');
  const route = lang === 'ru' ? 'ru/devices/' : 'devices/';
  const html = readFileSync(join(site, route, 'index.html'), 'utf8');
  const browser = page(t, new URL(route + parameters, publishedSite).href, html);
  t.mock.method(globalThis, 'fetch', requestCatalog ?? (async (path) => new Response(readFileSync(join(devices, path)))));
  await import(moduleURL(devices, html, 'lookup.mjs').href);
  await new Promise((resolve) => setImmediate(resolve));
  return browser;
}

for (const lang of ['en', 'ru']) {
  test('retry restores only the failed source and keeps the search in ' + lang, async (t) => {
    const calls = [];
    let attempts = 0;
    const { ids, history } = await lookup(t, '?q=X741', lang, async (path, options) => {
      calls.push([path, options?.cache]);
      if (path === 'openrgb.json') return Response.json({ devices: [] });
      if (++attempts < 3) return new Response(null, { status: 503 });
      return Response.json({ devices: [{ name: 'Fixture X741 Keyboard', type: 'Keyboard', status: 'implemented' }] });
    });
    const retry = ids.get('retry-catalog');
    const count = ids.get('count');
    const partial = lang === 'ru' ? /Часть каталога не загрузилась/ : /Part of the catalog could not be loaded/;
    assert.equal(retry.hidden, false);
    assert.match(count.textContent, partial);
    assert.equal(ids.get('report-missing').hidden, false);
    assert.equal(ids.get('report-missing-info').hidden, false);
    assert.match(ids.get('report-missing-info').textContent, lang === 'ru' ? /публичным.*GitHub.*английской форме/ : /public.*GitHub account/);
    await ids.get('filters').listeners.get('submit')({ preventDefault() {} });
    assert.equal(retry.hidden, false, 'another failure remains retryable');
    assert.match(count.textContent, partial);
    await retry.listeners.get('click')();
    assert.equal(retry.hidden, true);
    assert.doesNotMatch(count.textContent, partial);
    assert.equal(ids.get('report-missing').hidden, true);
    assert.equal(ids.get('report-missing-info').hidden, true);
    assert.equal(ids.get('results').childNodes[0].childNodes[0].textContent, 'Fixture X741 Keyboard');
    assert.equal(ids.get('query').value, 'X741');
    assert.equal(history.mock.calls.at(-1).arguments.at(-1).search, '?q=X741');
    assert.deepEqual(calls.filter(([path]) => path === 'prismestra.json'),
      [['prismestra.json', undefined], ['prismestra.json', 'reload'], ['prismestra.json', 'reload']]);
    assert.ok(calls.filter(([path]) => path === 'openrgb.json').length <= 1, 'working OpenRGB is not retried');
  });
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

test('the staged homepage includes both sizes of all twelve room and mask pairs', (t) => {
  const site = stagedSite(t);
  const html = readFileSync(join(site, 'index.html'), 'utf8');
  assert.match(html, /srcset="shots\/rooms\/room-01-wide\.webp"/);
  assert.match(html, /src="shots\/rooms\/room-01-phone\.webp"/);

  const expected = [];
  for (let room = 1; room <= 12; room++) {
    const number = String(room).padStart(2, '0');
    for (const tier of ['phone', 'wide']) {
      expected.push(`room-${number}-${tier}.webp`, `room-${number}-mask-${tier}.webp`);
    }
  }
  assert.deepEqual(readdirSync(join(site, 'shots', 'rooms')).sort(), expected.sort());
});

test('the staged Russian home keeps one Setup action, release link and installation guide', async (t) => {
  const site = stagedSite(t);
  const html = readFileSync(join(site, 'ru/index.html'), 'utf8');
  assert.match(html, /Windows 10 \/ 11 \(x64\)/);
  assert.match(html, />Release notes<\/a>/);
  const { ids } = page(t, new URL('ru/', publishedSite).href, html);
  await import(moduleURL(site, html, 'home.mjs').href);
  assert.equal(ids.get('platform').textContent, 'Windows 10 / 11 (x64)');
  assert.equal(ids.get('manual-download').textContent, 'Описание релиза');
  assert.equal(ids.get('language-en').attributes.has('aria-current'), false);
  assert.equal(ids.get('language-ru').attributes.get('aria-current'), 'page');
  assert.equal(ids.get('download').textContent, 'Скачать для Windows');
  assert.equal(ids.get('footer-setup').textContent, 'Установка');
  assert.equal([...html.matchAll(/>Release notes<\/a>/g)].length, 1);
  assert.equal([...html.matchAll(/href="[^\"]*\/windows-installer\.md"/g)].length, 1);
  assert.equal(ids.get('studio').textContent, 'Студия 37.6 East');
  assert.equal(ids.get('studio').href, 'https://376east.github.io/');
  assert.equal(ids.get('devices').href, 'ru/devices/');
  assert.equal(ids.get('model-form').action, 'ru/devices/');
  assert.equal(ids.get('language-en').href, publishedSite);
  assert.equal(ids.get('language-ru').href, new URL('ru/', publishedSite).href);
  assert.equal([...html.matchAll(/href="devices\/"/g)].length, 1);
  assert.match(ids.get('site-license').href, /\/LICENSE$/);
  assert.doesNotMatch(html, /shots\/editor\.webp|View full size/);
  assert.ok(!existsSync(join(site, 'shots', 'editor.webp')));
});

test('both staged pages use the transparent theme-aware icon and link back to the studio', async (t) => {
  const site = stagedSite(t);
  const home = readFileSync(join(site, 'index.html'), 'utf8');
  const catalog = readFileSync(join(site, 'devices', 'index.html'), 'utf8');
  assert.doesNotMatch(home.match(/<nav\b[\s\S]*?<\/nav>/)[0], /id="download"/);
  assert.match(home, /id="summary"[^>]*>[^<]+<\/p>\s*<a[^>]*id="download"[^>]*aria-describedby="platform"[^>]*>Download for Windows<\/a>\s*<p[^>]*id="platform"/);
  const catalogNavigation = catalog.match(/<nav\b[\s\S]*?<\/nav>/)[0];
  assert.match(catalogNavigation, /<a id="download" [^>]+>Download for Windows<\/a>/);
  assert.match(catalogNavigation, /<a id="manual-download" [^>]+>Release notes<\/a>/);
  const icon = readFileSync(join(site, 'site-icon.svg'), 'utf8');
  assert.match(home, /rel="icon"[^>]*href="site-icon\.svg\?v=monochrome"/);
  assert.match(catalog, /rel="icon"[^>]*href="\.\.\/site-icon\.svg\?v=monochrome"/);
  assert.match(icon, /prefers-color-scheme:\s*dark/);
  assert.doesNotMatch(icon, /<rect\b|\bstroke=/);
  assert.ok(!existsSync(join(site, 'site-icon.png')));
  assert.ok(!existsSync(join(site, 'favicon.ico')));
  const { ids } = await lookup(t, '', 'ru');
  assert.equal(ids.get('studio').href, 'https://376east.github.io/');
  assert.equal(ids.get('studio').textContent, 'Студия 37.6 East');
  assert.equal(ids.get('site-license').textContent, 'Лицензия');
});

test('changing the catalog language preserves the live search and filters', async (t) => {
  const { ids } = await lookup(t, '?q=Skydimo&category=displays&route=research', 'ru');
  assert.equal(ids.get('language-en').attributes.has('aria-current'), false);
  assert.equal(ids.get('language-ru').attributes.get('aria-current'), 'page');
  ids.get('query').value = 'Kraken';
  ids.get('query').listeners.get('input')();
  for (const language of ['en', 'ru']) {
    const url = new URL(ids.get('language-' + language).href);
    assert.equal(url.pathname, language === 'ru' ? '/prismestra/ru/devices/' : '/prismestra/devices/');
    assert.deepEqual(Object.fromEntries(url.searchParams), {
      q: 'Kraken', category: 'displays', route: 'research',
    });
  }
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
  const browser = await lookup(t, '');
  const { ids, history } = browser;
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
  filter.listeners.get('change')();
  assert.equal(browse.hidden, false);
  assert.equal(browser.focused, ids.get('query'));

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
  assert.deepEqual(Object.fromEntries(new URL(ids.get('research').href).searchParams), { route: 'research' });
});

test('source links keep their own hints and capabilities', async (t) => {
  const { ids } = await lookup(t, '?q=VK-99&route=native');
  const keyboard = rowNodes(ids, 'Valkyrie VK99');
  assert.ok(keyboard.some((node) => node.textContent.includes('Open Devices')));
  assert.deepEqual(keyboard.filter((node) => node.tagName === 'a').map((node) => node.textContent), ['Prismestra source']);
});

test('filter recovery keeps the query and language and only offers reporting for an unlisted model', async (t) => {
  const browser = await lookup(t, '?q=VK-99&category=home&route=research', 'ru');
  const { ids, history } = browser;
  assert.equal(ids.get('count').textContent, 'С текущими фильтрами совпадений нет.');
  assert.equal(ids.get('clear-filters').hidden, false);
  assert.equal(ids.get('report-missing').hidden, true);
  assert.equal(ids.has('report'), false);
  assert.equal(ids.get('research').textContent, 'Показать устройства на проверке');

  ids.get('clear-filters').listeners.get('click')();
  const updated = new URL(history.mock.calls.at(-1).arguments[2]);
  assert.equal(updated.pathname, '/prismestra/ru/devices/');
  assert.deepEqual([...updated.searchParams], [['q', 'VK-99']]);
  assert.equal(browser.focused, ids.get('query'));
  assert.equal(ids.get('clear-filters').hidden, true);
  rowNodes(ids, 'Valkyrie VK99');

  ids.get('query').value = 'Unlisted device XZ-0000';
  ids.get('query').listeners.get('input')();
  assert.equal(ids.get('clear-filters').hidden, true);
  assert.equal(ids.get('report-missing').hidden, false);
  assert.match(ids.get('report-missing').href, /issues\/new\?template=device\.yml$/);
});

test('Show more preserves the existing cards and focuses the first new heading', async (t) => {
  const browser = await lookup(t, '?category=peripherals');
  const results = browser.ids.get('results');
  const more = browser.ids.get('more');
  const firstPage = [...results.childNodes];
  assert.equal(firstPage.length, 24);
  assert.equal(more.hidden, false);
  more.listeners.get('click')();
  assert.equal(results.childNodes.length, 48);
  assert.ok(firstPage.every((row, index) => results.childNodes[index] === row));
  assert.equal(browser.focused, results.childNodes[24].childNodes[0]);
  assert.equal(browser.focused.tagName, 'h2');
  assert.equal(browser.focused.tabIndex, -1);
});

test('the research filter can be opened directly and shows the mixed card’s research capability', async (t) => {
  const { ids } = await lookup(t, '?q=Kraken+2024+Elite+RGB&route=research');
  const kraken = rowNodes(ids, 'NZXT Kraken Elite RGB 2024');
  assert.deepEqual(kraken.filter((node) => node.tagName === 'strong').map((node) => node.textContent), ['LCD']);
  assert.ok(kraken.some((node) => node.textContent === 'Technical reference'));
  assert.ok(!kraken.some((node) => node.textContent === 'OpenRGB source'));
});

for (const [lang, unavailable, conditional, exactModel] of [
  ['en', 'Unavailable through OpenRGB', 'Depends on the Home Assistant light entity', /exact model/],
  ['ru', 'Недоступен через OpenRGB', 'Зависит от светильника в Home Assistant', /конкретной модели/],
]) {
  test(`LCD limits and conditional Home Assistant routes retain their sources in ${lang}`, async (t) => {
    const { ids } = await lookup(t, '', lang);
    const query = ids.get('query');
    function search(model) {
      query.value = model;
      query.listeners.get('input')();
      return rowNodes(ids, model);
    }

    for (const model of ['YICO 14 LCD', 'Lian Li 8.8-inch Universal Screen', 'Gigabyte Aorus Waterforce X II 360']) {
      const nodes = search(model);
      assert.deepEqual(nodes.filter((node) => node.className === 'feature-status').map((node) => node.textContent),
        [lang === 'ru' ? 'Поддерживается' : 'Supported', unavailable]);
      assert.ok(nodes.some((node) => node.tagName === 'a' && node.href.includes('/Controllers/')));
    }
    assert.equal(search('Valkyrie VK99').filter((node) => node.className === 'feature-status').length, 1);
    for (const [model, integration] of [['Matter lights via Home Assistant', 'matter'], ['Zigbee lights via ZHA', 'zha']]) {
      const nodes = search(model);
      assert.equal(nodes.find((node) => node.className === 'feature-status').textContent, conditional);
      assert.ok(nodes.some((node) => exactModel.test(node.textContent)));
      const links = nodes.filter((node) => node.tagName === 'a').map((node) => node.href);
      assert.ok(links.some((href) => href.endsWith('#connect-a-home-assistant-light')));
      assert.ok(links.includes(`https://www.home-assistant.io/integrations/${integration}/`));
      assert.ok(!links.some((href) => href.includes('/issues/new')));
    }
    if (lang === 'ru') {
      for (const model of ['NZXT Kraken Z53', 'NZXT Kraken Z63', 'NZXT Kraken Z73', 'NZXT Kraken Elite 2023', 'NZXT Kraken Elite RGB 2024']) {
        assert.ok(search(model).some((node) => /[А-Яа-я].*1E71:30/i.test(node.textContent)), model);
      }
    }
  });
}

for (const [lang, releaseNotes, supported, alias, unsupported, separateServer, protocol, pilot, family, research] of [
  ['en', 'Release notes', 'Supported', 'May appear in OpenRGB as “Valkyrie VK99”.',
    'Scenes unavailable', 'Requires a separate OpenRGB server', 'Protocol support', 'Pilot', 'Compatible models', 'Not supported yet'],
  ['ru', 'Описание релиза', 'Поддерживается', 'В OpenRGB может отображаться как «Valkyrie VK99».',
    'Сцены недоступны', 'Нужен отдельный сервер OpenRGB', 'Поддержка протокола', 'Пилот', 'Совместимые модели', 'Пока не поддерживается'],
]) {
  test(`the staged catalog preserves compatibility distinctions in ${lang}`, async (t) => {
    const { ids } = await lookup(t, '', lang);
    const query = ids.get('query');
    function search(value, model = value) {
      query.value = value;
      query.listeners.get('input')();
      return rowNodes(ids, model);
    }
    const status = (nodes) => nodes.find((node) => node.className === 'feature-status').textContent;
    assert.equal(ids.get('manual-download').textContent, releaseNotes);
    assert.equal(ids.get('manual-download').href, 'https://github.com/376east/prismestra/releases/latest');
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
  ['en', /Prismestra 0\.2\.4 and later.*CH340.*alongside built-in OpenRGB.*administrator disables two OpenRGB detectors/],
  ['ru', /Prismestra 0\.2\.4 и новее.*CH340.*вместе со встроенным OpenRGB.*администратор отключит два детектора OpenRGB/],
]) {
  test(`native Skydimo serial cards explain version-specific coexistence in ${lang}`, async (t) => {
    const { ids } = await lookup(t, '?q=Skydimo', lang);
    for (const model of ['Skydimo SK0121', 'Skydimo SK0402']) {
      const hint = rowNodes(ids, model).find((node) => node.className === 'connection-hint' && notice.test(node.textContent));
      assert.ok(hint, model);
      assert.ok(hint.childNodes.some((node) => node.tagName === 'a' && node.href.endsWith('/docs/managed-openrgb.md#managed-rescan-and-skydimo-coexistence')));
    }
    const query = ids.get('query');
    query.value = '1A86:E316';
    query.listeners.get('input')();
    assert.ok(!rowNodes(ids, 'Skydimo SK0902').some((node) => notice.test(node.textContent)));
  });
}
