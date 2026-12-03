const params = new URLSearchParams(location.search);
const devices = document.getElementById('devices');
const russian = document.documentElement.lang === 'ru';
const catalog = russian ? 'ru/devices/' : 'devices/';

if (['q', 'category', 'route'].some((key) => params.has(key))) {
  location.replace(new URL(catalog + location.search + location.hash, document.baseURI));
} else {
  if (russian) showRussian();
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
    platform: 'Windows 10 / 11 (x64)',
    'manual-download': 'Описание релиза',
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
    contribute: 'Как помочь проекту',
    studio: 'Студия 37.6 East',
    'footer-setup': 'Установка',
    'footer-report': 'Сообщить о проблеме',
    'site-license': 'Лицензия',
  };
  document.documentElement.lang = 'ru';
  document.title = 'Prismestra · Подсветка ПК и комнаты';
  for (const [id, text] of Object.entries(copy)) document.getElementById(id).textContent = text;
  document.getElementById('scene-options').setAttribute('aria-label', 'Сцены подсветки');
  document.getElementById('scene-art').setAttribute('aria-label', 'Prismestra на фоне разных рабочих мест с синхронной подсветкой');
  document.getElementById('scene-previous').setAttribute('aria-label', 'Предыдущая комната');
  document.getElementById('scene-pause').setAttribute('aria-label', 'Пауза автосмены комнат');
  document.getElementById('scene-next').setAttribute('aria-label', 'Следующая комната');
  document.getElementById('model').placeholder = 'Например, Dark Project KD98A';
  document.getElementById('model-form').action = catalog;
  document.getElementById('browse-types').setAttribute('aria-label', 'Каталог по типу устройства');
  for (const link of document.querySelectorAll('.browse-types a')) {
    const url = new URL(link.href);
    link.href = new URL(catalog + url.search + url.hash, document.baseURI);
  }
  document.getElementById('home').href = 'ru/';
  document.getElementById('site-navigation').setAttribute('aria-label', 'Проект');
  devices.href = catalog;
  document.getElementById('footer-links').setAttribute('aria-label', 'Ссылки проекта');
  document.getElementById('language-options').setAttribute('aria-label', 'Язык');
  document.getElementById('language-en').removeAttribute('aria-current');
  document.getElementById('language-ru').setAttribute('aria-current', 'page');
}
