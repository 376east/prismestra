import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { createReadStream, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';

const repository = '376east/prismestra';
const releases = `https://github.com/${repository}/releases`;
const publishedSite = 'https://376east.github.io/prismestra/';

function stableVersion(release) {
  const version = /^v(\d+\.\d+\.\d+)$/.exec(release?.tag_name)?.[1];
  if (!version || release.draft || release.prerelease || !Array.isArray(release.assets)) {
    throw new Error('Expected a stable Prismestra release');
  }
  return version;
}

function releaseAsset(release, filename) {
  const url = `${releases}/download/${release.tag_name}/${filename}`;
  const matches = release.assets.filter((asset) => asset?.name === filename);
  return matches.length === 1 && matches[0].browser_download_url === url ? matches[0] : undefined;
}

export function renderWindowsDownloads(html, release) {
  const setup = releaseAsset(release, `Prismestra-Setup-${stableVersion(release)}.0-x64.exe`);
  if (!setup) {
    throw new Error(`Missing Windows Setup asset for ${release.tag_name}`);
  }
  const link = `id="download" href="${releases}/latest"`;
  if (!html.includes(link)) throw new Error('Missing Windows Setup link in the site template');
  return html.replace(link, `id="download" href="${setup.browser_download_url}"`);
}

function assetSnapshot(release, filename) {
  const asset = releaseAsset(release, filename);
  if (!asset || asset.state !== 'uploaded' || !Number.isSafeInteger(asset.id) || asset.id <= 0 ||
      !Number.isSafeInteger(asset.size) || asset.size <= 0 || !/^sha256:[a-f0-9]{64}$/.test(asset.digest)) {
    throw new Error(`Missing verified release asset ${filename}`);
  }
  return { id: asset.id, size: asset.size, sha256: asset.digest.slice(7), url: asset.browser_download_url };
}

export function releaseSnapshot(release) {
  const version = stableVersion(release);
  if (release.draft !== false || release.prerelease !== false || !Number.isSafeInteger(release.id) || release.id <= 0) {
    throw new Error('Expected a published release ID');
  }
  const setup = assetSnapshot(release, `Prismestra-Setup-${version}.0-x64.exe`);
  const expected = [...(release.body ?? '').matchAll(/^Setup SHA-256: (`?)([a-f0-9]{64})\1\r?$/gm)];
  if (expected.length !== 1 || expected[0][2] !== setup.sha256) {
    throw new Error('Published Setup digest differs from the candidate hash in the release notes');
  }
  const sources = assetSnapshot(release, `Prismestra-Sources-${version}.0.zip`);
  return { id: release.id, tag: release.tag_name, setup, sources };
}

function latestRelease() {
  return JSON.parse(execFileSync('gh', ['api', '--hostname', 'github.com', '-H', 'Cache-Control: no-cache',
    `repos/${repository}/releases/latest`], { encoding: 'utf8' }));
}

function verifyLatest(expected) {
  assert.deepEqual(releaseSnapshot(latestRelease()), expected, 'Latest changed during this Pages run. Replay Pages for current Latest.');
}

async function downloadPublicAsset(asset, path) {
  execFileSync('curl', ['--fail', '--silent', '--show-error', '--location', '--proto', '=https',
    '--proto-redir', '=https', '--retry', '3', '--retry-max-time', '120', '--max-time', '90', '--output', path, asset.url]);
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  if (statSync(path).size !== asset.size || hash.digest('hex') !== asset.sha256) {
    throw new Error(`Downloaded public release asset differs from its published hash or size: ${asset.url}`);
  }
}

function catalogDigest(bytes) {
  return createHash('sha256').update(bytes).digest('hex');
}

function encodeCatalogText(data) {
  return data.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('\r', '&#13;');
}

function publishedCatalogDigest(html) {
  const matches = [...html.matchAll(/<template id="openrgb-catalog">([^<]*)<\/template>/g)];
  if (matches.length !== 1 || !matches[0][1]) throw new Error('Expected one embedded OpenRGB catalog');
  const encoded = matches[0][1];
  const entities = { '&amp;': '&', '&lt;': '<', '&#13;': '\r' };
  const data = encoded.replace(/&(?:amp|lt|#13);/g, (entity) => entities[entity]);
  if (encodeCatalogText(data) !== encoded) throw new Error('Invalid embedded OpenRGB catalog text encoding');
  return catalogDigest(data);
}

export function stageRussianPages(site) {
  for (const [file, base] of [['index.html', '../'], ['devices/index.html', '../../devices/']]) {
    const source = readFileSync(join(site, file), 'utf8');
    const russian = source.replace('<html lang="en">', '<html lang="ru">')
      .replace('<head>', `<head>\n  <base href="${base}">`);
    const folder = file.startsWith('devices/') ? 'ru/devices' : 'ru';
    mkdirSync(join(site, folder), { recursive: true });
    writeFileSync(join(site, 'ru', file), russian);
  }
}

function bindOpenRGBCatalog(site) {
  const marker = '<!-- openrgb-catalog -->';
  const index = join(site, 'devices/index.html');
  const html = readFileSync(index, 'utf8');
  if (html.split(marker).length !== 2) throw new Error('Expected one OpenRGB catalog marker in the devices template');
  const bytes = readFileSync(join(site, 'devices/openrgb.json'));
  const data = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
  // Keep the release catalog with its Setup link through an HTML cache rollover.
  const embedded = `<template id="openrgb-catalog">${encodeCatalogText(data)}</template>`;
  writeFileSync(index, html.replace(marker, () => embedded));
  stageRussianPages(site);
  return catalogDigest(bytes);
}

export async function verifyPublishedDownloads(site, setupURL, catalogSHA256, { attempts = 6, retryDelay = 5000 } = {}) {
  if (!/^[a-f0-9]{64}$/.test(catalogSHA256)) throw new Error('Expected an OpenRGB catalog SHA-256');
  for (let attempt = 1; ; attempt++) {
    let page;
    try {
      for (const path of ['', 'devices/', 'ru/', 'ru/devices/']) {
        page = new URL(path, site);
        const request = new URL(page);
        request.searchParams.set('prismestra-verify', randomUUID());
        const response = await fetch(request, {
          headers: { 'Cache-Control': 'no-cache' },
          redirect: 'error',
          signal: AbortSignal.timeout(10000),
        });
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const html = (await response.text()).replace(/<!--[\s\S]*?-->/g, '');
        const links = [];
        for (const [anchor] of html.matchAll(/<a(?=[\s>])(?:[^>"']|"[^"]*"|'[^']*')*>/gi)) {
          const attributes = [...anchor.matchAll(/\s([\w:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/g)];
          const attribute = (name) => {
            const found = attributes.find(([, key]) => key.toLowerCase() === name);
            return found && (found[2] ?? found[3] ?? found[4]);
          };
          if (attribute('id') === 'download') links.push(attribute('href'));
        }
        if (links.length !== 1 || links[0] !== setupURL) {
          const actual = links.map((link) => link ?? '(missing href)').join(', ') || 'none';
          throw new Error(`Expected Windows Setup link ${setupURL}, found ${actual}`);
        }
        if (path.endsWith('devices/')) {
          const actual = publishedCatalogDigest(html);
          if (actual !== catalogSHA256) {
            throw new Error(`Expected OpenRGB catalog SHA-256 ${catalogSHA256}, found ${actual}`);
          }
        }
      }
      return;
    } catch (error) {
      if (attempt >= attempts) {
        throw new Error(`Cannot verify public Pages content on ${page} after ${attempt} attempts: ${error.message}`, { cause: error });
      }
      await setTimeout(retryDelay);
    }
  }
}

async function main(command, ...args) {
  if (command === 'stage-ru' && args.length === 1) {
    stageRussianPages(args[0]);
  } else if (command === 'prepare' && args.length === 3) {
    const [site, snapshotPath, sourcesPath] = args;
    const release = latestRelease();
    const snapshot = releaseSnapshot(release);
    await downloadPublicAsset(snapshot.sources, sourcesPath);
    verifyLatest(snapshot);
    for (const path of [join(site, 'index.html'), join(site, 'devices/index.html')]) {
      writeFileSync(path, renderWindowsDownloads(readFileSync(path, 'utf8'), release));
    }
    writeFileSync(snapshotPath, JSON.stringify(snapshot) + '\n');
  } else if (command === 'bind-catalog' && args.length === 1) {
    console.log(bindOpenRGBCatalog(args[0]));
  } else if ((command === 'verify' && args.length === 1) || (command === 'verify-deployed' && args.length === 2)) {
    const expected = JSON.parse(args[0]);
    const directory = await mkdtemp(join(tmpdir(), 'prismestra-pages-'));
    try {
      verifyLatest(expected);
      await downloadPublicAsset(expected.setup, join(directory, 'setup.exe'));
      if (command === 'verify-deployed') {
        await verifyPublishedDownloads(publishedSite, expected.setup.url, args[1]);
      }
      verifyLatest(expected);
      console.log(`Verified Latest ${expected.tag}, public Setup SHA-256 ${expected.setup.sha256}`);
      if (command === 'verify-deployed') {
        console.log(`Verified Windows Setup links and OpenRGB catalog SHA-256 ${args[1]} at ${publishedSite}`);
      }
    } finally {
      await rm(directory, { recursive: true, force: true });
    }
  } else {
    throw new Error('Use stage-ru <site directory>, prepare <site directory> <snapshot JSON file> <sources ZIP file>, bind-catalog <site directory>, verify <snapshot JSON> or verify-deployed <snapshot JSON> <catalog SHA-256>');
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await main(...process.argv.slice(2));
}
