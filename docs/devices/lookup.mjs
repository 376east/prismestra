import { buildCatalog, deviceCategories, findCards, modelWithoutRevision } from './catalog.mjs?v=limit-copy';

const pageSize = 24;
const categories = Object.keys(deviceCategories);
const connectionGuides = {
  govee: 'connect-govee-through-openrgb',
  wled: 'connect-wled',
  'home-assistant': 'connect-a-home-assistant-light',
  hue: 'connect-philips-hue-through-home-assistant',
  alice: 'alice-pilot',
};
const connectionDocs = 'https://github.com/376east/prismestra/blob/master/docs/universal-connections.md';
const skydimoCoexistenceDocs = 'https://github.com/376east/prismestra/blob/master/docs/managed-openrgb.md#managed-rescan-and-skydimo-coexistence';

const copy = {
  en: {
    nav: 'Project',
    title: 'Check your devices', intro: 'Find your model to see what Prismestra can control and how to set it up.',
    download: 'Download for Windows', manualDownload: 'Release notes', device: 'Model or device type', filter: 'Category', all: 'Any category',
    browse: 'Browse by category', results: 'Matching devices', more: 'Show more', report: 'Report a device',
    reportInfo: 'The report is public and requires a GitHub account.',
    catalog: 'About the catalog', upstream: 'OpenRGB development catalog',
    placeholder: 'Surplife E1, keyboard, B650 Eagle AX…', loading: 'Loading devices…',
    empty: 'No matches. Try a shorter model name or report your exact model.',
    filteredEmpty: 'No matches with the current filters.',
    unavailable: 'The catalog could not be loaded. See the compatibility guide.',
    partial: ' Part of the catalog could not be loaded.', details: 'Technical details',
    retry: 'Retry loading', retrying: 'Retrying…',
    sourceFilters: { openrgb: 'OpenRGB listings', native: 'Prismestra connections', research: 'Research' },
    clearSource: 'Clear filter', clearFilters: 'Clear filters', showResearch: 'Show devices under research',
    openrgbAlias: (name) => `May appear in OpenRGB as “${name}”.`,
    sources: { openrgb: 'OpenRGB source', native: 'Prismestra source', research: 'Technical reference' },
    checked: 'Hardware check', noCheck: 'The catalog uses Prismestra drivers and the OpenRGB version installed by Setup.',
    lighting: 'Lighting', display: 'LCD', openrgb: 'Built-in OpenRGB',
    lcdUnavailable: 'Unavailable through OpenRGB', homeAssistant: 'Depends on the Home Assistant light entity',
    'openrgb-listed': 'OpenRGB catalog entry', 'no-direct': 'Built-in OpenRGB',
    implemented: 'Prismestra driver', research: 'Research', unconfirmed: 'Model identification',
    board: 'Check the two ARGB headers in Devices.', wired: 'Connect by cable.',
    devicesStep: 'Open Devices in Prismestra to set it up.', lcdStep: 'Open LCD in Prismestra to choose what to display.',
    skydimo: 'Look for an SK model code on the controller or in its documentation.',
    skydimoMixed: 'Prismestra 0.2.4 and later can use compatible CH340 (1A86:7523) serial devices alongside built-in OpenRGB after an administrator disables two OpenRGB detectors.',
    revision: 'Check your hardware revision in the source notes.',
    featureStatuses: {
      implemented: 'Supported', openrgb: 'Supported', 'openrgb-listed': 'Listed in OpenRGB', 'no-direct': 'Scenes unavailable',
      verified: 'Supported', research: 'Not supported yet', unconfirmed: 'Compatibility unconfirmed',
    },
    noDirect: 'The OpenRGB driver lacks Direct mode.',
    setup: 'Setup guide', modesSource: 'Driver modes', modelSource: 'Model reference',
    studio: '37.6 East Studio', license: 'License',
    scopes: { family: 'Compatible models', protocol: 'Protocol support', pilot: 'Pilot', 'external-openrgb': 'Requires a separate OpenRGB server' },
    connect: 'How to connect',
  },
  ru: {
    nav: 'Проект',
    title: 'Проверьте свои устройства', intro: 'Найдите свою модель, чтобы узнать, чем можно управлять и как подключить устройство.',
    download: 'Скачать для Windows', manualDownload: 'Описание релиза', device: 'Модель или тип устройства', filter: 'Категория', all: 'Любая категория',
    browse: 'По категориям', results: 'Найденные устройства', more: 'Показать ещё', report: 'Сообщить об устройстве',
    reportInfo: 'Отчёт будет публичным. Нужен аккаунт GitHub. В английской форме укажите модель и ревизию, способ подключения и что произошло. Можно приложить материалы без личных данных.',
    catalog: 'О каталоге', upstream: 'Каталог новых сборок OpenRGB',
    placeholder: 'Surplife E1, клавиатура, B650 Eagle AX…', loading: 'Загружаем устройства…',
    empty: 'Совпадений нет. Попробуйте сократить название или сообщите точную модель.',
    filteredEmpty: 'С текущими фильтрами совпадений нет.',
    unavailable: 'Каталог не загрузился. Воспользуйтесь справочником совместимости.',
    partial: ' Часть каталога не загрузилась.', details: 'Технические подробности',
    retry: 'Повторить загрузку', retrying: 'Повторяем загрузку…',
    sourceFilters: { openrgb: 'Каталог OpenRGB', native: 'Подключения Prismestra', research: 'Исследование' },
    clearSource: 'Снять фильтр', clearFilters: 'Сбросить фильтры', showResearch: 'Показать устройства на проверке',
    openrgbAlias: (name) => `В OpenRGB может отображаться как «${name}».`,
    sources: { openrgb: 'Исходники OpenRGB', native: 'Исходники Prismestra', research: 'Технический источник' },
    checked: 'Проверка на устройстве', noCheck: 'Каталог основан на драйверах Prismestra и версии OpenRGB, которую ставит установщик.',
    lighting: 'Подсветка', display: 'LCD', openrgb: 'Встроенный OpenRGB',
    lcdUnavailable: 'Недоступен через OpenRGB', homeAssistant: 'Зависит от светильника в Home Assistant',
    'openrgb-listed': 'Запись в каталоге OpenRGB', 'no-direct': 'Встроенный OpenRGB',
    implemented: 'Драйвер Prismestra', research: 'Исследование', unconfirmed: 'Идентификация модели',
    board: 'Проверьте два разъёма ARGB в разделе «Устройства».', wired: 'Подключите кабелем.',
    devicesStep: 'Для настройки откройте «Устройства» в Prismestra.', lcdStep: 'Выберите изображение в разделе «LCD» в Prismestra.',
    skydimo: 'Поищите код модели SK… на контроллере или в его документации.',
    skydimoMixed: 'В Prismestra 0.2.4 и новее совместимые устройства CH340 (1A86:7523) могут работать вместе со встроенным OpenRGB, если администратор отключит два детектора OpenRGB.',
    revision: 'Сверьте ревизию устройства с источником.',
    featureStatuses: {
      implemented: 'Поддерживается', openrgb: 'Поддерживается', 'openrgb-listed': 'В каталоге OpenRGB', 'no-direct': 'Сцены недоступны',
      verified: 'Поддерживается', research: 'Пока не поддерживается', unconfirmed: 'Совместимость не подтверждена',
    },
    noDirect: 'Драйвер OpenRGB не поддерживает режим Direct.',
    setup: 'Инструкция по установке', modesSource: 'Режимы драйвера', modelSource: 'Сведения о модели',
    studio: 'Студия 37.6 East', license: 'Лицензия',
    scopes: { family: 'Совместимые модели', protocol: 'Поддержка протокола', pilot: 'Пилот', 'external-openrgb': 'Нужен отдельный сервер OpenRGB' },
    connect: 'Как подключить',
  },
};

function node(tag, value = '', className = '') {
  const element = document.createElement(tag);
  element.textContent = value;
  if (className) element.className = className;
  return element;
}

function sourceLink(value, label) {
  if (!value) return null;
  try {
    const url = new URL(value, document.baseURI);
    if (url.protocol !== 'https:' && url.origin !== window.location.origin) return null;
    const link = node('a', label);
    link.href = url.href;
    return link;
  } catch {
    return null;
  }
}

export function connectionHint(status, note, fallback, lang) {
  if (status === 'no-direct') return [copy[lang].noDirect, note].filter(Boolean).join(' ');
  return note || fallback;
}

function deviceRow(card, t, lang, route) {
  const visibleEntries = route ? card.entries.filter((entry) => entry.route === route) : card.entries;
  const row = node('li');
  row.append(node('h2', card.name));
  const noteKey = lang === 'ru' ? 'noteRu' : 'note';
  const alias = visibleEntries.find((entry) => entry.openrgbAlias);
  if (alias) {
    const hint = [t.openrgbAlias(alias.openrgbAlias), alias[noteKey]].filter(Boolean).join(' ');
    row.append(node('p', hint, 'device-alias'));
  }
  const evidence = node('details');
  evidence.append(node('summary', t.details));
  const capabilities = new Set(visibleEntries.map((entry) => entry.capability));
  const lcdUnavailable = !capabilities.has('display') && visibleEntries.some((entry) => entry.lightingOnly);
  for (const capability of capabilities) {
    const entries = visibleEntries.filter((entry) => entry.capability === capability);
    const status = ['implemented', 'verified', 'openrgb', 'openrgb-listed', 'no-direct', 'research', 'unconfirmed'].find((name) => entries.some((entry) => entry.status === name));
    const supported = entries.filter((entry) => ['implemented', 'verified', 'openrgb'].includes(entry.status)
      || (entry.status === 'openrgb-listed' && entry.bundled && entry.scope !== 'external-openrgb'));
    const scope = supported[0]?.scope;
    const scoped = scope && supported.every((entry) => entry.scope === scope);
    const external = status === 'openrgb-listed' && entries.filter((entry) => entry.status === status)
      .every((entry) => entry.scope === 'external-openrgb');
    const connection = entries.find((entry) => entry.status === status && entry.note);
    const conditionalHomeAssistant = status === 'research' && connection?.connectionGuide === 'home-assistant';
    const feature = node('p', '', 'feature');
    const label = conditionalHomeAssistant ? t.homeAssistant : external ? t.scopes['external-openrgb'] : scoped ? t.scopes[scope]
      : supported.length ? t.featureStatuses.openrgb : t.featureStatuses[status];
    const statusLabel = node('span', label, 'feature-status');
    if (supported.length && !scoped) statusLabel.dataset.state = 'supported';
    feature.append(node('strong', t[capability]), ' ', statusLabel);
    row.append(feature);
    const note = connection === alias || (lcdUnavailable && connection?.lightingOnly) ? undefined : connection?.[noteKey];
    if (!conditionalHomeAssistant && (status === 'research' || status === 'unconfirmed')) {
      const step = node('p', note ?? '', 'connection-hint');
      if (note) step.append(' ');
      step.append(sourceLink('https://github.com/376east/prismestra/issues/new?template=device.yml', t.report));
      row.append(step);
    } else {
      const step = capability === 'display' ? t.lcdStep : t.devicesStep;
      const hint = node('p', connectionHint(status, note, step, lang), 'connection-hint');
      const anchor = connectionGuides[connection?.connectionGuide];
      if (anchor) hint.append(' ', sourceLink(`${connectionDocs}#${anchor}`, t.connect));
      row.append(hint);
    }
    if (status !== 'verified') {
      const verifiedNote = entries.find((entry) => entry.status === 'verified' && entry[noteKey])?.[noteKey];
      if (verifiedNote) row.append(node('p', verifiedNote, 'connection-hint'));
    }
    const group = node('div', '', 'evidence-group');
    if (capabilities.size > 1) group.append(node('h3', t[capability]));
    for (const entry of entries) {
      const statusText = entry.scope === 'external-openrgb' ? t.scopes[entry.scope]
        : entry.status === 'verified' ? t.checked : t[entry.status];
      const usbIds = (entry.aliases ?? []).filter((alias) => /^\p{ASCII_Hex_Digit}{4}[: ]\p{ASCII_Hex_Digit}{4}$/u.test(alias));
      group.append(node('p', [statusText, entry.connection, ...usbIds].filter(Boolean).join(' · ')));
      const detail = lang === 'ru' ? entry.detailRu : entry.detail;
      if (detail) group.append(node('p', detail));
      const links = node('p');
      const label = entry.status === 'verified' ? t.checked : t.sources[entry.route];
      for (const [url, text] of [[entry.source, label], [entry.modesSource, t.modesSource], [entry.modelSource, t.modelSource]]) {
        const link = sourceLink(url, text);
        if (!link) continue;
        if (links.childNodes.length) links.append(' · ');
        links.append(link);
      }
      if (links.childNodes.length) group.append(links);
    }
    evidence.append(group);
  }
  if (lcdUnavailable) {
    const feature = node('p', '', 'feature');
    feature.append(node('strong', t.display), ' ', node('span', t.lcdUnavailable, 'feature-status'));
    row.append(feature);
  }
  const hint = card.name === 'Gigabyte B650 EAGLE AX' && visibleEntries.some((entry) => entry.route === 'native') ? t.board
    : card.name === 'Skydimo Serial' ? t.skydimo
    : /\(wired\)/i.test(card.name) ? t.wired : '';
  if (hint) row.append(node('p', hint, 'connection-hint'));
  if (visibleEntries.some((entry) => entry.route === 'native' && entry.vendor === 'Skydimo' && entry.connection === 'USB serial')) {
    const coexistence = node('p', t.skydimoMixed, 'connection-hint');
    coexistence.append(' ', sourceLink(skydimoCoexistenceDocs, t.connect));
    row.append(coexistence);
  }
  row.append(evidence);
  return row;
}

async function start() {
  const el = (id) => document.getElementById(id);
  const params = new URLSearchParams(location.search);
  const lang = document.documentElement.lang === 'ru' ? 'ru' : 'en';
  const t = copy[lang];
  el('site-navigation').setAttribute('aria-label', t.nav);
  if (lang === 'ru') {
    el('home').href = '../ru/';
    el('devices').href = '../ru/devices/';
    el('devices').textContent = 'Устройства';
    el('language-options').setAttribute('aria-label', 'Язык');
    el('language-en').removeAttribute('aria-current');
    el('language-ru').setAttribute('aria-current', 'page');
  }
  document.documentElement.lang = lang;
  document.title = t.title + ' · Prismestra';

  const query = el('query');
  const filter = el('filter');
  const count = el('count');
  const results = el('results');
  const more = el('more');
  const reportMissing = el('report-missing');
  const reportInfo = el('report-missing-info');
  const retryCatalog = el('retry-catalog');
  const clearFilters = el('clear-filters');
  const browse = el('browse');
  const sourceFilter = el('source-filter');
  const research = el('research');
  const clearSource = el('clear-source');
  for (const [id, value] of Object.entries({
    title: t.title, intro: t.intro, download: t.download, 'manual-download': t.manualDownload, 'query-label': t.device,
    'filter-label': t.filter, count: t.loading,
    'catalog-label': t.catalog, upstream: t.upstream, more: t.more, 'report-missing': t.report,
    setup: t.setup, research: t.showResearch, 'clear-source': t.clearSource, 'clear-filters': t.clearFilters,
    'retry-catalog': t.retry, 'report-missing-info': t.reportInfo,
    studio: t.studio, 'site-license': t.license,
  })) el(id).textContent = value;
  results.setAttribute('aria-label', t.results);
  query.placeholder = t.placeholder;
  query.value = params.get('q') ?? '';
  filter.options[0].textContent = t.all;
  categories.forEach((value) => {
    const option = node('option', deviceCategories[value][lang]);
    option.value = value;
    filter.append(option);
  });
  const selected = params.get('category') ?? '';
  filter.value = categories.includes(selected) ? selected : '';
  const requestedRoute = selected.startsWith('route:') ? selected.slice(6) : params.get('route');
  let route = Object.hasOwn(t.sourceFilters, requestedRoute) ? requestedRoute : '';

  const researchUrl = new URL(location.href);
  researchUrl.searchParams.delete('q');
  researchUrl.searchParams.delete('category');
  researchUrl.searchParams.set('route', 'research');
  research.href = researchUrl.href;

  const embeddedOpenRGB = el('openrgb-catalog');
  const sources = ['openrgb.json', 'prismestra.json'];
  const catalogs = new Map();
  let cards, retrying = false;

  async function loadSources(paths, retry = false) {
    await Promise.allSettled(paths.map(async (path) => {
      let catalog;
      if (path === 'openrgb.json' && embeddedOpenRGB && !retry) {
        catalog = JSON.parse(embeddedOpenRGB.content.textContent);
      } else {
        const response = await fetch(path, retry ? { cache: 'reload' } : undefined);
        if (!response.ok) throw new Error('Catalog request failed: ' + response.status);
        catalog = await response.json();
      }
      if (!Array.isArray(catalog?.devices)) throw new Error('Invalid catalog');
      catalogs.set(path, catalog);
    }));
  }

  function updateCatalog() {
    const openrgb = catalogs.get('openrgb.json');
    cards = buildCatalog(openrgb, catalogs.get('prismestra.json'));
    const provenance = el('provenance');
    provenance.textContent = t.noCheck;
    if (typeof openrgb?.revision === 'string') {
      const source = sourceLink(openrgb.source, 'OpenRGB ' + openrgb.revision.slice(0, 7));
      if (source) provenance.append(' ', source);
    }
    updateBrowse();
  }

  await loadSources(sources);
  updateCatalog();

  const languageLinks = ['language-en', 'language-ru'].map(el);
  let limit = pageSize;
  function render(appendFrom = 0) {
    for (const link of languageLinks) {
      const target = new URL(link.href);
      target.search = location.search;
      target.hash = location.hash;
      link.href = target.href;
    }

    sourceFilter.hidden = !route;
    el('source-label').textContent = t.sourceFilters[route] ?? '';

    const trimmed = query.value.trim();
    const active = trimmed || filter.value || route;
    browse.hidden = Boolean(active) || !browse.childNodes.length;
    const filtered = active ? findCards(cards, query.value, filter.value, route) : [];
    const size = filtered.length;
    const filtersHideMatches = !size && Boolean(filter.value || route)
      && (trimmed ? findCards(cards, query.value).length > 0 : cards.length > 0);
    const shown = size > limit ? ' · ' + (lang === 'ru' ? 'показано ' : 'showing ') + limit : '';
    const total = (lang === 'ru' ? 'Найдено: ' : 'Matches: ') + size + shown;
    const missing = sources.length - catalogs.size;
    const message = missing === sources.length ? t.unavailable
      : ((active ? (size ? total : filtersHideMatches ? t.filteredEmpty : t.empty) : '') + (missing ? t.partial : ''));
    const revision = size > 0 && modelWithoutRevision(trimmed) !== trimmed ? ' ' + t.revision : '';
    count.textContent = message + revision;
    count.hidden = !message;
    retryCatalog.hidden = !missing;
    clearFilters.hidden = !filtersHideMatches;
    reportInfo.hidden = reportMissing.hidden = !trimmed || size > 0 || filtersHideMatches || missing === sources.length;
    const newRows = filtered.slice(appendFrom, limit).map((card) => deviceRow(card, t, lang, route));
    if (appendFrom) results.append(...newRows);
    else results.replaceChildren(...newRows);
    results.hidden = !size;
    more.hidden = limit >= size;
    if (appendFrom && newRows.length) {
      const heading = newRows[0].childNodes[0];
      heading.tabIndex = -1;
      heading.focus();
    }
  }

  function applyFilters() {
    limit = pageSize;
    const url = new URL(location.href);
    for (const [key, value] of [['q', query.value.trim()], ['category', filter.value], ['route', route]]) {
      if (value) url.searchParams.set(key, value);
      else url.searchParams.delete(key);
    }
    history.replaceState(null, '', url);
    render();
  }

  function updateBrowse() {
    browse.replaceChildren();
    if (!cards.length) return;
    const availableCategories = new Set(cards.map((card) => card.category));
    browse.append(node('span', t.browse));
    for (const category of categories.filter((value) => availableCategories.has(value))) {
      const button = node('button', deviceCategories[category][lang]);
      button.type = 'button';
      button.addEventListener('click', () => {
        filter.value = category;
        applyFilters();
        filter.focus();
      });
      browse.append(button);
    }
  }

  async function retryMissingSources() {
    if (retrying || catalogs.size === sources.length) return;
    const previousCount = catalogs.size;
    retrying = true;
    retryCatalog.setAttribute('aria-disabled', 'true');
    retryCatalog.textContent = t.retrying;
    await loadSources(sources.filter((path) => !catalogs.has(path)), true);
    retrying = false;
    retryCatalog.removeAttribute('aria-disabled');
    retryCatalog.textContent = t.retry;
    if (catalogs.size === previousCount) return;
    if (catalogs.size === sources.length && document.activeElement === retryCatalog) query.focus();
    updateCatalog();
    render();
  }

  el('filters').addEventListener('submit', (event) => {
    event.preventDefault();
    applyFilters();
    return retryMissingSources();
  });
  retryCatalog.addEventListener('click', retryMissingSources);
  query.addEventListener('input', applyFilters);
  filter.addEventListener('change', () => {
    applyFilters();
    if (!browse.hidden) query.focus();
  });
  clearSource.addEventListener('click', () => {
    route = '';
    query.focus();
    applyFilters();
  });
  clearFilters.addEventListener('click', () => {
    filter.value = '';
    route = '';
    applyFilters();
    query.focus();
  });
  more.addEventListener('click', () => {
    const previousLimit = limit;
    limit += pageSize;
    render(previousLimit);
  });
  if (selected.startsWith('route:')) applyFilters();
  else render();
}

if (typeof document !== 'undefined') start();
