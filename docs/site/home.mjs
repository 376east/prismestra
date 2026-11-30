import { connectScenePreview } from './scene-preview.mjs?v=flipbook-align';

const params = new URLSearchParams(location.search);
const language = document.getElementById('language');
const devices = document.getElementById('devices');
const russian = params.get('lang') === 'ru';

if (['q', 'category', 'route'].some((key) => params.has(key))) {
  location.replace(new URL('devices/' + location.search + location.hash, location.href));
} else {
  if (russian) showRussian();
  connectScenePreview();
  if (params.get('download') === '1') {
    params.delete('download');
    const query = params.toString();
    history.replaceState(null, '', location.pathname + (query ? '?' + query : '') + location.hash);
    const setup = document.getElementById('download').href;
    if (setup !== document.getElementById('manual-download').href) {
      location.assign(setup);
    } else {
      document.getElementById('download-status').textContent = russian
        ? 'Загрузка не началась. Откройте описание релиза и выберите установщик Prismestra для x64.'
        : 'The download did not start. Open the release notes and choose the Prismestra x64 installer.';
    }
  }
}

function showRussian() {
  const copy = {
    title: 'Вся подсветка играет вместе',
    summary: 'Синхронизируйте подсветку клавиатуры, ПК и светодиодных лент. Выберите готовый эффект или создайте свой.',
    download: 'Скачать для Windows',
    devices: 'Устройства',
    platform: 'Windows 10 (1903+) или 11, x64',
    'signature-note': 'Установщик без цифровой подписи, поэтому Windows SmartScreen может показать предупреждение.',
    'manual-download': 'Описание релиза и SHA-256',
    'effect-miami': 'Майами',
    'effect-breathing': 'Дыхание',
    'effect-rainbow': 'Радуга',
    'compatibility-title': 'Подойдёт ли моё устройство?',
    'compatibility-summary': 'Найдите свою модель и узнайте, чем Prismestra может управлять и как её подключить.',
    'browse-pc': 'Комплектующие ПК',
    'browse-strips': 'Светодиодные ленты',
    'browse-displays': 'LCD и мониторы',
    'browse-home': 'Умный свет',
    'model-label': 'Модель устройства',
    'model-search': 'Найти устройство',
    bundled: 'Установщик добавляет OpenRGB для совместимой подсветки ПК.',
    'first-scene': 'Первая сцена',
    'step-title-1': 'Установите Prismestra',
    'step-title-2': 'Проверьте подсветку',
    'step-title-3': 'Выберите сцену',
    'step-1': 'Запустите установщик и откройте Prismestra. Сцена запустится на устройствах, которые настроились автоматически. По умолчанию приложение открывается на английском. Чтобы переключить язык, выберите «Русский» в Settings → Application language, затем нажмите Exit Prismestra в меню значка в трее и откройте приложение снова.',
    'step-2': 'Откройте «Устройства», чтобы увидеть, что подключилось и что ещё нужно настроить.',
    'step-3': 'Выберите эффект в разделе «Сцены» и нажмите «Применить сцену». Подсветка продолжит работать после закрытия редактора.',
    guide: 'Помощь с установкой',
    contribute: 'Как помочь проекту',
  };
  document.documentElement.lang = 'ru';
  document.title = 'Prismestra · Подсветка ПК и комнаты';
  for (const [id, text] of Object.entries(copy)) document.getElementById(id).textContent = text;
  document.getElementById('scene-options').setAttribute('aria-label', 'Сцены подсветки');
  document.getElementById('scene-art').setAttribute('aria-label', 'Prismestra на фоне разных рабочих мест с синхронной подсветкой');
  document.getElementById('model').placeholder = 'Например, Dark Project KD98A';
  document.getElementById('search-language').value = 'ru';
  document.getElementById('browse-types').setAttribute('aria-label', 'Каталог по типу устройства');
  for (const link of document.querySelectorAll('.browse-types a')) {
    const url = new URL(link.href);
    url.searchParams.set('lang', 'ru');
    link.href = url;
  }
  document.getElementById('home').href = '?lang=ru';
  devices.href = 'devices/?lang=ru';
  language.href = '?lang=en';
  language.lang = 'en';
  language.hreflang = 'en';
  language.textContent = 'English';
}
