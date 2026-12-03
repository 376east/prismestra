import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { releaseSnapshot, renderWindowsDownloads, verifyPublishedDownloads } from './setup-download.mjs';

const releases = 'https://github.com/376east/prismestra/releases';
const pages = ['./index.html', '../devices/index.html'].map((path) =>
  readFileSync(new URL(path, import.meta.url), 'utf8'));

const catalogMarker = '<!-- openrgb-catalog -->';
const catalogJSON = `{\r\n"devices":[{"name":"A & B &lt; &#13; < </script> </template> Свет 🌈 $& $'"}]\r\n}\r\n`;
const catalogPayload = `{&#13;\n"devices":[{"name":"A &amp; B &amp;lt; &amp;#13; &lt; &lt;/script> &lt;/template> Свет 🌈 $&amp; $'"}]&#13;\n}&#13;\n`;
const catalogTemplate = `<template id="openrgb-catalog">${catalogPayload}</template>`;
const catalogSHA256 = createHash('sha256').update(catalogJSON).digest('hex');

function setupAsset(tag, kind = '') {
  const name = `Prismestra-Setup-${kind}${tag.slice(1)}.0-x64.exe`;
  return { name, browser_download_url: `${releases}/download/${tag}/${name}` };
}

test('links directly to the regular Setup and keeps other assets in Release files', () => {
  for (const tag_name of ['v0.2.0', 'v0.3.0']) {
    const primary = setupAsset(tag_name);
    const offline = setupAsset(tag_name, 'Offline-');
    const assets = tag_name === 'v0.2.0' ? [primary] : [offline, primary];
    for (const page of pages) {
      const html = renderWindowsDownloads(page, { tag_name, assets });
      assert.ok(html.includes(`id="download" href="${primary.browser_download_url}"`));
      assert.ok(html.includes(`id="manual-download" href="${releases}/latest"`));
      assert.ok(!html.includes(offline.browser_download_url));
    }
    assert.ok(renderWindowsDownloads(pages[0], { tag_name, assets }).includes(`id="nav-download" href="${primary.browser_download_url}"`));
  }
});

test('embeds the exact UTF-8 catalog in the staged devices page and retains the local fallback', (t) => {
  const site = mkdtempSync(join(tmpdir(), 'prismestra-pages-test-'));
  t.after(() => rmSync(site, { recursive: true, force: true }));
  const devices = join(site, 'devices');
  mkdirSync(devices);
  const index = join(devices, 'index.html');
  const catalog = join(devices, 'openrgb.json');
  const bytes = Buffer.from(catalogJSON);
  writeFileSync(index, pages[1]);
  writeFileSync(catalog, bytes);
  const tool = fileURLToPath(new URL('./setup-download.mjs', import.meta.url));

  const digest = execFileSync(process.execPath, [tool, 'bind-catalog', site], { encoding: 'utf8' }).trim();
  assert.equal(digest, catalogSHA256);
  assert.deepEqual(readFileSync(catalog), bytes);
  assert.deepEqual(readdirSync(devices).sort(), ['index.html', 'openrgb.json']);
  assert.ok(pages[1].includes(catalogMarker));
  assert.equal(readFileSync(index, 'utf8'), pages[1].replace(catalogMarker, () => catalogTemplate));
});

test('verifies both served Setup links and the inline catalog bytes with bounded retries', async (t) => {
  const tag_name = 'v0.3.0';
  const light = setupAsset(tag_name);
  const offline = setupAsset(tag_name, 'Offline-');
  const stale = setupAsset('v0.2.0');
  const [home, fallbackDevices] = pages.map((page) => renderWindowsDownloads(page, { tag_name, assets: [light, offline] }));
  const devices = fallbackDevices.replace(catalogMarker, () => catalogTemplate);
  const staleCatalog = devices.replace('Свет 🌈', 'Stale catalog');
  const staleHome = home.replace(light.browser_download_url, stale.browser_download_url);
  const wrongDevices = devices.replace(light.browser_download_url, offline.browser_download_url)
    + `<!-- <a id="download" href="${light.browser_download_url}">Setup</a> -->`;
  const requests = [];
  const homePath = '/prismestra/';
  const devicesPath = '/prismestra/devices/';
  const reorderedDevices = devices.replace(
    `id="download" href="${light.browser_download_url}"`, `HREF='${light.browser_download_url}' id = download`,
  );
  const served = new Map([
    [homePath, [staleHome, home]],
    [devicesPath, [wrongDevices, fallbackDevices, staleCatalog, reorderedDevices]],
  ]);
  const server = createServer((request, response) => {
    const { pathname, searchParams } = new URL(request.url, 'http://localhost');
    requests.push({ pathname, key: searchParams.get('prismestra-verify'), cache: request.headers['cache-control'] });
    const versions = served.get(pathname);
    if (!versions) return response.writeHead(404).end();
    const content = versions.length > 1 ? versions.shift() : versions[0];
    response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(content);
  });
  server.listen(0, '127.0.0.1');
  t.after(() => new Promise((resolve) => server.close(resolve)));
  await once(server, 'listening');
  const site = `http://127.0.0.1:${server.address().port}${homePath}`;

  await verifyPublishedDownloads(site, light.browser_download_url, catalogSHA256, { attempts: 5, retryDelay: 0 });
  assert.deepEqual(requests.map(({ pathname }) => pathname), [
    homePath,
    homePath, devicesPath,
    homePath, devicesPath,
    homePath, devicesPath,
    homePath, devicesPath,
  ]);
  assert.ok(requests.every(({ key, cache }) => key && cache === 'no-cache'));
  assert.equal(new Set(requests.map(({ key }) => key)).size, requests.length);

  served.set(homePath, [home.replace(`id="nav-download" href="${light.browser_download_url}"`, `id="nav-download" href="${releases}/latest"`)]);
  await assert.rejects(verifyPublishedDownloads(site, light.browser_download_url, catalogSHA256, { attempts: 1 }),
    /Expected homepage navigation Windows Setup link/);
  served.set(homePath, [home]);

  served.set(devicesPath, [staleCatalog]);
  await assert.rejects(
    verifyPublishedDownloads(site, light.browser_download_url, catalogSHA256, { attempts: 1 }),
    /OpenRGB catalog SHA-256 [a-f0-9]{64}, found [a-f0-9]{64}/,
  );

  for (const invalidDevices of [
    fallbackDevices,
    devices.replace(catalogTemplate, () => catalogTemplate + catalogTemplate),
    devices.replace('&amp;lt;', '&#38;lt;'),
    devices.replace('&#13;\n', '\r\n'),
  ]) {
    served.set(devicesPath, [invalidDevices]);
    await assert.rejects(
      verifyPublishedDownloads(site, light.browser_download_url, catalogSHA256, { attempts: 1 }),
      /OpenRGB catalog/i,
    );
  }

  served.set(devicesPath, [wrongDevices]);
  const before = requests.length;
  await assert.rejects(
    verifyPublishedDownloads(site, light.browser_download_url, catalogSHA256, { attempts: 2, retryDelay: 0 }),
    { message: `Cannot verify public Pages content on ${site}devices/ after 2 attempts: Expected Windows Setup link ${light.browser_download_url}, found ${offline.browser_download_url}` },
  );
  assert.deepEqual(requests.slice(before).map(({ pathname }) => pathname), [homePath, devicesPath, homePath, devicesPath]);

  served.set(devicesPath, [wrongDevices + reorderedDevices]);
  await assert.rejects(
    verifyPublishedDownloads(site, light.browser_download_url, catalogSHA256, { attempts: 1 }),
    { message: `Cannot verify public Pages content on ${site}devices/ after 1 attempts: Expected Windows Setup link ${light.browser_download_url}, found ${offline.browser_download_url}, ${light.browser_download_url}` },
  );
});

test('rejects an invalid, unpublished or incomplete latest release', () => {
  const tag_name = 'v0.3.0';
  const primary = setupAsset(tag_name);
  const release = { tag_name, assets: [primary] };
  for (const invalid of [
    null,
    { ...release, tag_name: 'v0.3.0-rc.1' },
    { ...release, prerelease: true },
    { ...release, draft: true },
  ]) assert.throws(() => renderWindowsDownloads(pages[0], invalid), /Expected a stable/);

  for (const assets of [[], [{ ...primary, browser_download_url: 'https://example.com/setup.exe' }]]) {
    assert.throws(() => renderWindowsDownloads(pages[0], { ...release, assets }), /Missing Windows Setup asset/);
  }
});

test('binds the public download and corresponding sources to one published release', () => {
  const tag_name = 'v0.3.0';
  const sha = 'a'.repeat(64);
  const uploaded = { size: 123, state: 'uploaded', digest: `sha256:${sha}` };
  const light = { ...setupAsset(tag_name), ...uploaded, id: 4 };
  const offline = { ...setupAsset(tag_name, 'Offline-'), ...uploaded, id: 5 };
  const name = 'Prismestra-Sources-0.3.0.0.zip';
  const sourceURL = `${releases}/download/${tag_name}/${name}`;
  const sources = { name, browser_download_url: sourceURL, ...uploaded, id: 6 };
  const body = `Setup SHA-256: ${sha}\r\nOffline Setup SHA-256: ${sha}\r\n`;
  const release = { id: 7, tag_name, draft: false, prerelease: false, body, assets: [offline, light, sources] };
  const snapshot = releaseSnapshot(release);
  assert.deepEqual(snapshot, {
    id: 7, tag: tag_name,
    setup: { id: 4, size: 123, sha256: sha, url: light.browser_download_url },
    sources: { id: 6, size: 123, sha256: sha, url: sourceURL },
  });
  assert.deepEqual(snapshot, releaseSnapshot({ ...release, body: `Setup SHA-256: \`${sha}\`\n` }));
  assert.deepEqual(snapshot, releaseSnapshot({ ...release, body: `<!-- Prismestra candidate digests\r\n${body}-->\r\n` }));
  assert.notDeepEqual(snapshot, releaseSnapshot({ ...release, id: 8 }));
  assert.notDeepEqual(snapshot, releaseSnapshot({ ...release, assets: [offline, { ...light, id: 8 }, sources] }));
  assert.throws(() => releaseSnapshot({ ...release, body: body.replace(sha, 'b'.repeat(64)) }), /candidate hash/);
  assert.throws(() => releaseSnapshot({ ...release, body: body + body }), /candidate hash/);
  assert.throws(() => releaseSnapshot({ ...release, assets: [offline, sources] }), /verified release asset/);
  assert.throws(() => releaseSnapshot({ ...release, assets: [light, sources, { ...sources, id: 8 }] }), /verified release asset/);
});
