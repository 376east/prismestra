import { buildCatalog, findCards, modelWithoutRevision } from './catalog.mjs';

const pageSize = 24;
const exampleQueries = ['B650 Eagle AX', 'Surplife E1', 'NZXT Kraken'];
const categories = ['peripherals', 'pc', 'strips', 'displays', 'home', 'other'];
const connectionGuides = {
  govee: 'connect-govee-through-openrgb',
  wled: 'connect-wled',
  hue: 'connect-philips-hue-through-home-assistant',
  alice: 'alice-pilot',
};
const connectionDocs = 'https://github.com/376east/prismestra/blob/master/docs/universal-connections.md';

const copy = {
  en: {
    nav: 'Project',
    title: 'Check your devices', intro: 'Find your model to see what Prismestra can control and how to set it up.',
    download: 'Get Windows Setup', manualDownload: 'Release notes', device: 'Model or device type', filter: 'Category', all: 'All devices',
    examples: 'Try', results: 'Matching devices', more: 'Show more', report: 'Report a device',
    guide: 'Compatibility guide', catalog: 'About the catalog', upstream: 'OpenRGB development catalog',
    placeholder: 'Surplife E1, keyboard, B650 Eagle AX…', loading: 'Loading devices…',
    empty: 'No matches. Try a shorter model name or clear the category. If it is still missing, tell us the exact model.',
    unavailable: 'The catalog could not be loaded. See the compatibility guide.',
    partial: ' Part of the catalog could not be loaded.', details: 'Technical details',
    sourceFilters: { openrgb: 'OpenRGB listings', native: 'Prismestra connections', research: 'Research' },
    clearSource: 'Clear filter',
    openrgbAlias: (name) => `May appear in OpenRGB as “${name}”.`,
    sources: { openrgb: 'OpenRGB source', native: 'Prismestra source', research: 'Technical reference' },
    checked: 'Hardware check', noCheck: 'The catalog uses Prismestra drivers and the OpenRGB version installed by Setup.',
    lighting: 'Lighting', display: 'LCD', openrgb: 'Built-in OpenRGB',
    'openrgb-listed': 'OpenRGB catalog entry', 'no-direct': 'Built-in OpenRGB',
    implemented: 'Prismestra driver', research: 'Research', unconfirmed: 'Model identification',
    board: 'Check the two ARGB headers in Devices.', wired: 'Connect by cable.',
    devicesStep: 'Open Devices in Prismestra to set it up.', lcdStep: 'Open LCD in Prismestra to choose what to display.',
    skydimo: 'Look for an SK model code on the controller or in its documentation.',
    skydimoMixed: 'In Prismestra 0.2.3, a scene can use either a native Skydimo serial connection or the OpenRGB backend included with Setup.',
    revision: 'Check your hardware revision in the source notes.',
    featureStatuses: {
      implemented: 'Supported', openrgb: 'Supported', 'openrgb-listed': 'Listed in OpenRGB', 'no-direct': 'Scenes unavailable',
      verified: 'Supported', research: 'Not supported yet', unconfirmed: 'Compatibility unconfirmed',
    },
    featureSteps: {
      'openrgb-listed': 'Scenes work if your controller offers Direct mode. Check in Devices.',
      'no-direct': 'The OpenRGB driver lacks Direct mode.',
    },
    setup: 'Setup guide', modesSource: 'Driver modes', modelSource: 'Model reference',
    scopes: { family: 'Compatible models', protocol: 'Protocol support', pilot: 'Pilot', 'external-openrgb': 'Requires a separate OpenRGB server' },
    connect: 'How to connect',
    familyStep: 'Check the exact model or controller in Devices.',
    categories: ['Keyboards and mice', 'PC components', 'Strips and controllers', 'Displays', 'Home lighting', 'Other devices'],
  },
  ru: {
    nav: 'Проект',
    title: 'Проверьте свои устройства', intro: 'Найдите свою модель, чтобы узнать, чем можно управлять и как подключить устройство.',
    download: 'Установщик для Windows', manualDownload: 'Описание релиза', device: 'Модель или тип устройства', filter: 'Категория', all: 'Все устройства',
    examples: 'Для примера', results: 'Найденные устройства', more: 'Показать ещё', report: 'Сообщить об устройстве',
    guide: 'Справочник совместимости', catalog: 'О каталоге', upstream: 'Каталог новых сборок OpenRGB',
    placeholder: 'Surplife E1, клавиатура, B650 Eagle AX…', loading: 'Загружаем устройства…',
    empty: 'Совпадений нет. Попробуйте сократить название или убрать фильтр. Если модель так и не нашлась, сообщите о ней.',
    unavailable: 'Каталог не загрузился. Воспользуйтесь справочником совместимости.',
    partial: ' Часть каталога не загрузилась.', details: 'Технические подробности',
    sourceFilters: { openrgb: 'Каталог OpenRGB', native: 'Подключения Prismestra', research: 'Исследование' },
    clearSource: 'Снять фильтр',
    openrgbAlias: (name) => `В OpenRGB может отображаться как «${name}».`,
    sources: { openrgb: 'Исходники OpenRGB', native: 'Исходники Prismestra', research: 'Технический источник' },
    checked: 'Проверка на устройстве', noCheck: 'Каталог основан на драйверах Prismestra и версии OpenRGB, которую ставит установщик.',
    lighting: 'Подсветка', display: 'LCD', openrgb: 'Встроенный OpenRGB',
    'openrgb-listed': 'Запись в каталоге OpenRGB', 'no-direct': 'Встроенный OpenRGB',
    implemented: 'Драйвер Prismestra', research: 'Исследование', unconfirmed: 'Идентификация модели',
    board: 'Проверьте два разъёма ARGB в разделе «Устройства».', wired: 'Подключите кабелем.',
    devicesStep: 'Для настройки откройте «Устройства» в Prismestra.', lcdStep: 'Выберите изображение в разделе «LCD» в Prismestra.',
    skydimo: 'Поищите код модели SK… на контроллере или в его документации.',
    skydimoMixed: 'В Prismestra 0.2.3 в одной сцене можно использовать либо прямое подключение Skydimo по USB Serial, либо OpenRGB из установщика.',
    revision: 'Сверьте ревизию устройства с источником.',
    featureStatuses: {
      implemented: 'Поддерживается', openrgb: 'Поддерживается', 'openrgb-listed': 'В каталоге OpenRGB', 'no-direct': 'Сцены недоступны',
      verified: 'Поддерживается', research: 'Пока не поддерживается', unconfirmed: 'Совместимость не подтверждена',
    },
    featureSteps: {
      'openrgb-listed': 'Сцены работают, если контроллер поддерживает режим Direct. Проверьте в разделе «Устройства».',
      'no-direct': 'Драйвер OpenRGB не поддерживает режим Direct.',
    },
    setup: 'Инструкция по установке', modesSource: 'Режимы драйвера', modelSource: 'Сведения о модели',
    scopes: { family: 'Совместимые модели', protocol: 'Поддержка протокола', pilot: 'Пилот', 'external-openrgb': 'Нужен отдельный сервер OpenRGB' },
    connect: 'Как подключить',
    familyStep: 'Сверьте точную модель или контроллер в разделе «Устройства».',
    categories: ['Клавиатуры и мыши', 'Компоненты ПК', 'Ленты и контроллеры', 'Экраны', 'Домашнее освещение', 'Другие устройства'],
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

export function connectionHint(status, note, fallback, lang, external = false) {
  const generic = copy[lang].featureSteps[status];
  if (external) return note ?? generic ?? fallback;
  return [...new Set([generic, note].filter(Boolean))].join(' ') || fallback;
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
  for (const capability of capabilities) {
    const entries = visibleEntries.filter((entry) => entry.capability === capability);
    const status = ['implemented', 'verified', 'openrgb', 'openrgb-listed', 'no-direct', 'research', 'unconfirmed'].find((name) => entries.some((entry) => entry.status === name));
    const supported = entries.filter((entry) => ['implemented', 'verified', 'openrgb'].includes(entry.status)
      || (entry.status === 'openrgb-listed' && entry.bundled && entry.scope !== 'external-openrgb'));
    const scope = supported[0]?.scope;
    const scoped = scope && supported.every((entry) => entry.scope === scope);
    const external = status === 'openrgb-listed' && entries.filter((entry) => entry.status === status)
      .every((entry) => entry.scope === 'external-openrgb');
    const feature = node('p', '', 'feature');
    const label = external ? t.scopes['external-openrgb'] : scoped ? t.scopes[scope]
      : supported.length ? t.featureStatuses.openrgb : t.featureStatuses[status];
    const statusLabel = node('span', label, 'feature-status');
    if (supported.length && !scoped) statusLabel.dataset.state = 'supported';
    feature.append(node('strong', t[capability]), ' ', statusLabel);
    row.append(feature);
    const connection = entries.find((entry) => entry.status === status && entry.note);
    const note = connection === alias ? undefined : connection?.[noteKey];
    if (status === 'research' || status === 'unconfirmed') {
      const step = node('p', note ?? '', 'connection-hint');
      if (note) step.append(' ');
      step.append(sourceLink('https://github.com/376east/prismestra/issues/new?template=device.yml', t.report));
      row.append(step);
    } else {
      const step = capability === 'display' ? t.lcdStep : scoped && scope === 'family' ? t.familyStep : t.devicesStep;
      const hint = node('p', connectionHint(status, note, step, lang, external), 'connection-hint');
      const anchor = connectionGuides[connection?.connectionGuide];
      if (anchor) hint.append(' ', sourceLink(`${connectionDocs}#${anchor}`, t.connect));
      row.append(hint);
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
  const hint = card.name === 'Gigabyte B650 EAGLE AX' && visibleEntries.some((entry) => entry.route === 'native') ? t.board
    : card.name === 'Skydimo Serial' ? t.skydimo
    : /\(wired\)/i.test(card.name) ? t.wired : '';
  if (hint) row.append(node('p', hint, 'connection-hint'));
  if (visibleEntries.some((entry) => entry.route === 'native' && entry.vendor === 'Skydimo' && entry.connection === 'USB serial')) {
    row.append(node('p', t.skydimoMixed, 'connection-hint'));
  }
  row.append(evidence);
  return row;
}

async function start() {
  const el = (id) => document.getElementById(id);
  const params = new URLSearchParams(location.search);
  const lang = params.get('lang') === 'ru' ? 'ru' : 'en';
  const t = copy[lang];
  el('device-nav').setAttribute('aria-label', t.nav);
  if (lang === 'ru') el('home').href = '../?lang=ru';
  document.documentElement.lang = lang;
  document.title = t.title + ' · Prismestra';

  const query = el('query');
  const filter = el('filter');
  const count = el('count');
  const results = el('results');
  const more = el('more');
  const reportMissing = el('report-missing');
  const examples = el('examples');
  const language = el('language');
  const sourceFilter = el('source-filter');
  const research = el('research');
  const clearSource = el('clear-source');
  for (const [id, value] of Object.entries({
    title: t.title, intro: t.intro, download: t.download, 'manual-download': t.manualDownload, 'query-label': t.device,
    'filter-label': t.filter, count: t.loading, report: t.report, guide: t.guide,
    'catalog-label': t.catalog, upstream: t.upstream, more: t.more, 'report-missing': t.report,
    setup: t.setup, research: t.sourceFilters.research, 'clear-source': t.clearSource,
  })) el(id).textContent = value;
  results.setAttribute('aria-label', t.results);
  query.placeholder = t.placeholder;
  query.value = params.get('q') ?? '';
  filter.options[0].textContent = t.all;
  categories.forEach((value, index) => {
    const option = node('option', t.categories[index]);
    option.value = value;
    filter.append(option);
  });
  const selected = params.get('category') ?? '';
  filter.value = categories.includes(selected) ? selected : '';
  const requestedRoute = selected.startsWith('route:') ? selected.slice(6) : params.get('route');
  let route = Object.hasOwn(t.sourceFilters, requestedRoute) ? requestedRoute : '';

  const embeddedOpenRGB = el('openrgb-catalog');
  const loads = await Promise.allSettled(['openrgb.json', 'prismestra.json'].map(async (path) => {
    let catalog;
    if (path === 'openrgb.json' && embeddedOpenRGB) {
      catalog = JSON.parse(embeddedOpenRGB.content.textContent);
    } else {
      const response = await fetch(path);
      if (!response.ok) throw new Error('Catalog request failed: ' + response.status);
      catalog = await response.json();
    }
    if (!Array.isArray(catalog.devices)) throw new Error('Invalid catalog');
    return catalog;
  }));
  const [openrgb, native] = loads.map((result) => result.status === 'fulfilled' ? result.value : null);
  const cards = buildCatalog(openrgb, native);
  const missing = loads.filter((result) => result.status === 'rejected').length;
  el('provenance').textContent = t.noCheck;
  if (openrgb) {
    const source = sourceLink(openrgb.source, 'OpenRGB ' + openrgb.revision.slice(0, 7));
    if (source) el('provenance').append(' ', source);
  }

  let limit = pageSize;
  function render() {
    const currentUrl = new URL(location.href);
    const otherLang = lang === 'ru' ? 'en' : 'ru';
    currentUrl.searchParams.set('lang', otherLang);
    language.href = currentUrl.href;
    language.hreflang = otherLang;
    language.lang = otherLang;
    language.textContent = otherLang === 'ru' ? 'Русский' : 'English';

    const researchUrl = new URL(location.href);
    researchUrl.searchParams.set('route', 'research');
    research.href = researchUrl.href;
    sourceFilter.hidden = !route;
    el('source-label').textContent = t.sourceFilters[route] ?? '';

    const active = query.value.trim() || filter.value || route;
    examples.hidden = Boolean(active) || missing === loads.length;
    const filtered = active ? findCards(cards, query.value, filter.value, route) : [];
    const size = filtered.length;
    const shown = size > limit ? ' · ' + (lang === 'ru' ? 'показано ' : 'showing ') + limit : '';
    const total = (lang === 'ru' ? 'Найдено: ' : 'Matches: ') + size + shown;
    const message = missing === loads.length ? t.unavailable
      : ((active ? (size ? total : t.empty) : '') + (missing ? t.partial : ''));
    const trimmed = query.value.trim();
    const revision = size > 0 && modelWithoutRevision(trimmed) !== trimmed ? ' ' + t.revision : '';
    count.textContent = message + revision;
    count.hidden = !message;
    reportMissing.hidden = !active || size > 0 || missing === loads.length;
    el('report').hidden = !reportMissing.hidden;
    results.replaceChildren(...filtered.slice(0, limit).map((card) => deviceRow(card, t, lang, route)));
    results.hidden = !size;
    more.hidden = limit >= size;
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

  examples.append(node('span', t.examples));
  for (const sample of exampleQueries) {
    const button = node('button', sample);
    button.type = 'button';
    button.addEventListener('click', () => {
      query.value = sample;
      query.focus();
      applyFilters();
    });
    examples.append(button);
  }
  el('filters').addEventListener('submit', (event) => {
    event.preventDefault();
    applyFilters();
  });
  query.addEventListener('input', applyFilters);
  filter.addEventListener('change', applyFilters);
  clearSource.addEventListener('click', () => {
    route = '';
    query.focus();
    applyFilters();
  });
  more.addEventListener('click', () => {
    limit += pageSize;
    render();
  });
  if (selected.startsWith('route:')) applyFilters();
  else render();
}

if (typeof document !== 'undefined') start();
