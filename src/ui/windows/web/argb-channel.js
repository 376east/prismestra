'use strict';

window.argbChannel = (() => {
  const element = id => document.getElementById('argb-' + id);
  const dialog = element('dialog');
  const form = element('form');
  const channel = element('channel');
  const template = element('template');
  const count = element('count');
  const options = element('options');
  const preview = element('preview');
  const dots = element('dots');
  const summary = element('summary');
  const status = element('status');
  const save = element('save');
  const close = element('close');
  const connections = element('connections');
  const discovery = element('discovery');
  const catalog = [
    {id:'custom', label:['Точное число LED','Exact LED count']},
    {id:'fan', label:['Универсальный вентилятор','Generic fan'], shape:'fan'},
    {id:'fan-8', label:['Вентилятор · 8 LED','Fan · 8 LEDs'], shape:'fan', leds:8},
    {id:'fan-12', label:['Вентилятор · 12 LED','Fan · 12 LEDs'], shape:'fan', leds:12},
    {id:'strip', label:['Универсальная лента','Generic strip'], shape:'strip'},
    {id:'strip-10', label:['Лента · 10 LED','Strip · 10 LEDs'], shape:'strip', leds:10},
    {id:'strip-30', label:['Лента · 30 LED','Strip · 30 LEDs'], shape:'strip', leds:30},
    {id:'strip-60', label:['Лента · 60 LED','Strip · 60 LEDs'], shape:'strip', leds:60},
  ];
  let context = null, pending = null, channels = [], request = 0, saved = false, revision = null;
  let refreshRequired = false;
  let unavailableReason = null;
  let previewFallback = false;
  let exactCount = '';

  const current = () => channels.find(item => item.id === channel.value);
  const bounds = item => {
    if (item?.mode !== 'manual' || !Number.isSafeInteger(item.min) || !Number.isSafeInteger(item.max)) return null;
    const min = Math.max(1, item.min);
    return min <= item.max ? {min, max: item.max} : null;
  };
  const validCount = limits => limits && /^\d+$/.test(count.value) &&
    count.valueAsNumber >= limits.min && count.valueAsNumber <= limits.max;
  const chosenTemplate = () => catalog.find(item => item.id === template.value);
  const canRefresh = () => refreshRequired || unavailableReason === 'backendUnavailable';

  function readOnlyReason() {
    switch (unavailableReason) {
      case 'inventoryChanged':
        return ui('Раскладка контроллера изменилась. Вернитесь к найденным устройствам и откройте свежий результат поиска.',
                  'The controller layout changed. Return to device discovery and open a fresh search result.');
      case 'backendUnavailable':
        return ui('Управляемый OpenRGB пока не готов к записи. Когда он станет доступен, обновите каналы.',
                  'Managed OpenRGB is not ready to write. Refresh the channels when it becomes available.');
      case 'unsupportedTopology':
        return ui('Расположение каналов этого контроллера позволяет только предпросмотр.',
                  'This controller layout supports preview only.');
      default:
        return '';
    }
  }

  function drawPreview(length) {
    const visible = length > 12 ? 11 : length;
    dots.dataset.shape = chosenTemplate()?.shape ?? 'strip';
    const values = Array.from({length:visible}, (_,index) => {
      const led = document.createElement('span');
      led.style.setProperty('--angle', `${index*360/visible}deg`);
      return led;
    });
    if (visible < length) {
      const gap = document.createElement('b');
      gap.textContent = '…';
      values.splice(6, 0, gap);
    }
    dots.replaceChildren(...values);
    summary.textContent = length === 1 ? '1 LED' : `LED 1–${length}`;
  }

  function render() {
    const item = current();
    const limits = bounds(item);
    const canPreview = validCount(limits);
    const writable = !!revision && item?.canSave === true;
    const refresh = canRefresh();
    const locked = !!pending || saved || (refreshRequired && !previewFallback);
    channel.disabled = locked || !channels.length;
    options.hidden = !limits;
    template.disabled = locked || !limits;
    count.disabled = !limits;
    count.readOnly = locked;
    count.setAttribute('aria-invalid', String(!!limits && !!count.value && !canPreview));
    close.setAttribute('aria-disabled', String(pending?.operation === 'save'));
    save.hidden = !writable && !refresh;
    save.textContent = refresh ? ui('Обновить каналы','Refresh channels') : ui('Сохранить','Save');
    save.formNoValidate = refresh;
    save.setAttribute('aria-disabled', String(!!pending || saved || (!refresh && !canPreview)));
    const readOnly = element('read-only');
    const reason = readOnlyReason();
    readOnly.hidden = !reason && !previewFallback && !context.preview && (!limits || writable || refreshRequired);
    readOnly.textContent = reason || (previewFallback
      ? ui('Доступен предпросмотр по результатам поиска. Обновите каналы, чтобы проверить возможность записи.',
           'The search results are available for preview. Refresh the channels to check whether writing is available.')
      : context.preview
      ? ui('Это предпросмотр найденного контроллера. Для записи нужна активная привязка OpenRGB с доступной настройкой каналов.',
           'This is a preview of the discovered controller. Saving requires an active OpenRGB binding that allows channel setup.')
      : ui('Доступен предпросмотр. Сохранение числа LED для этого канала недоступно.',
           'You can preview the layout. Saving the LED count for this channel is unavailable.'));
    connections.hidden = !context.api.openConnections;
    discovery.hidden = !context.api.returnToDiscovery || !!pending || !(refreshRequired || unavailableReason === 'inventoryChanged');
    preview.hidden = !canPreview;
    if (canPreview) drawPreview(count.valueAsNumber);
  }

  function selectChannel() {
    const item = current();
    const limits = bounds(item);
    if (limits) {
      count.min = limits.min;
      count.max = limits.max;
      count.value = item.leds >= limits.min && item.leds <= limits.max ? item.leds : '';
      element('current').textContent = ui(`Сейчас в канале: ${item.leds} LED.`,`Current count: ${item.leds} LEDs.`);
      exactCount = count.value;
      template.replaceChildren(...catalog.map(item => {
        const option = document.createElement('option');
        option.value = item.id;
        option.textContent = ui(...item.label);
        option.disabled = item.leds !== undefined && (item.leds < limits.min || item.leds > limits.max);
        return option;
      }));
      template.value = 'custom';
      element('range').textContent = ui(`Допустимое число LED: ${limits.min}–${limits.max}.`,`Allowed LED count: ${limits.min}–${limits.max}.`);
      if (!refreshRequired) status.textContent = '';
    } else {
      count.value = '';
      if (!refreshRequired) status.textContent = item?.mode === 'autoUnsupported'
        ? ui(`Текущий размер: ${item.leds} LED. Ручная настройка для этой зоны недоступна.`,`Current count: ${item.leds} LEDs. This zone cannot be configured manually.`)
        : ui('Выберите канал.','Choose a channel.');
    }
    render();
  }

  function showChannels(items, selected) {
    channels = items;
    const placeholder = document.createElement('option');
    placeholder.value = '';
    placeholder.textContent = ui('Выберите канал…','Choose a channel…');
    placeholder.disabled = true;
    channel.replaceChildren(placeholder, ...channels.map(item => {
      const option = document.createElement('option');
      option.value = item.id;
      option.textContent = item.label;
      return option;
    }));
    channel.value = channels.some(item => item.id === selected) ? selected : '';
    selectChannel();
  }

  function useFallbackChannels() {
    if (channels.length || !context.api.fallbackChannels?.length) return;
    previewFallback = true;
    showChannels(context.api.fallbackChannels, '');
  }

  function start(operation, data={}) {
    const id = ++request;
    pending = {id, operation, ...data};
    status.title = '';
    status.textContent = operation === 'list' ? ui('Загружаем каналы…','Loading channels…') : ui('Сохраняем настройки канала…','Saving channel settings…');
    render();
    if (!context.api[operation]({device:context.device,request:id,...data})) {
      pending = null;
      if (operation === 'list') {
        refreshRequired = true;
        useFallbackChannels();
      }
      status.textContent = ui('Не удалось отправить запрос. Повторите попытку.','Could not send the request. Try again.');
      render();
    }
  }

  function receive(message) {
    if (!dialog.open || !pending || context.device !== message.device || pending.id !== message.request) return;
    const {operation} = pending;
    if (operation === 'list' && message.kind !== 'argb_channels') return;
    if (operation === 'save' && (message.kind !== 'argb_channel_saved' || pending.revision !== message.revision)) return;
    if (operation === 'list' && message.status === 'ready') {
      const selected = canRefresh() ? channel.value : '';
      pending = null;
      refreshRequired = false;
      previewFallback = false;
      revision = message.writable === true && typeof message.revision === 'string' && message.revision
        && typeof context.api.save === 'function' ? message.revision : null;
      unavailableReason = revision ? null : message.reason ?? null;
      showChannels(message.channels, selected);
      if (!channels.length) {
        status.textContent = ui('Контроллер не сообщил доступных каналов.','The controller reported no available channels.');
        if (document.activeElement === save) close.focus({preventScroll:true});
      } else if (document.activeElement === save || document.activeElement === close) {
        const item = current();
        (revision && item?.canSave === true && bounds(item) ? count : channel).focus({preventScroll:true});
      }
    } else if (operation === 'save' && message.status === 'saved') {
      if (message.zone !== pending.zone || message.leds !== pending.leds ||
          !/^[0-9a-f]{64}$/.test(message.topology ?? '')) return;
      pending = null;
      saved = true;
      current().leds = message.leds;
      element('current').textContent = ui(`Сейчас в канале: ${message.leds} LED.`,`Current count: ${message.leds} LEDs.`);
      const confirmation = ui(message.message || 'Настройки канала сохранены.','Channel settings saved.');
      const reopen = context.api.returnToDiscovery ? ui(
        'Если после поиска эта карточка исчезнет, откройте «Каналы ARGB» в свойствах подключённого OpenRGB-устройства.',
        'If this card disappears after discovery, open ARGB channels in the properties of the connected OpenRGB device.') : '';
      status.textContent = [confirmation,reopen].filter(Boolean).join(' ');
      render();
      if (document.activeElement === save) close.focus({preventScroll:true});
    } else if (message.status === 'failed') {
      pending = null;
      refreshRequired = operation === 'list' || message.refresh === true;
      if (refreshRequired) revision = null;
      unavailableReason = null;
      if (operation === 'list') useFallbackChannels();
      status.textContent = operation === 'list'
        ? ui(message.message || 'Не удалось загрузить каналы.','Could not load channels.')
        : ui(message.message || 'Сохранение не подтверждено.','Could not confirm the save.');
      status.title = english ? message.message || '' : '';
      render();
    }
  }

  function open(device, label, api, preview = false) {
    context = {device, api, preview};
    channels = [];
    saved = false;
    revision = null;
    refreshRequired = false;
    unavailableReason = null;
    previewFallback = false;
    channel.replaceChildren();
    channel.value = '';
    count.value = '';
    element('label').textContent = label;
    dialog.showModal();
    start('list');
  }

  function openPreview(controller, restoreFocus, openConnections) {
    open('preview', controller.label, {
      list(request) {
        receive({...request, kind:'argb_channels', status:'ready', writable:false, channels:controller.channels});
        return true;
      },
      restoreFocus,
      openConnections,
    }, true);
  }

  function dismiss() {
    if (pending?.operation === 'save') return;
    const {api} = context;
    context = pending = null;
    dialog.close();
    api.restoreFocus();
  }

  channel.onchange = selectChannel;
  template.onchange = () => {
    count.value = chosenTemplate()?.leds ?? exactCount;
    render();
  };
  count.oninput = () => {
    exactCount = count.value;
    if (chosenTemplate()?.leds !== undefined) template.value = 'custom';
    render();
  };
  form.onsubmit = event => {
    event.preventDefault();
    if (pending || saved) return;
    if (canRefresh()) {
      start('list');
      return;
    }
    const item = current();
    if (!revision || item?.canSave !== true || !validCount(bounds(item))) return;
    const zone = Number(item.id);
    if (!Number.isSafeInteger(zone) || zone<0 || String(zone)!==item.id) return;
    start('save', {revision,zone,leds:count.valueAsNumber});
  };
  save.onclick = event => {
    if (save.getAttribute('aria-disabled') === 'true') event.preventDefault();
  };
  close.onclick = dismiss;
  connections.onclick = () => {
    const openConnections = context?.api.openConnections;
    if (!openConnections || pending) return;
    dismiss();
    openConnections();
  };
  discovery.onclick = () => {
    const returnToDiscovery = context?.api.returnToDiscovery;
    if (!returnToDiscovery || pending) return;
    dismiss();
    returnToDiscovery();
  };
  dialog.addEventListener('cancel', event => {
    event.preventDefault();
    dismiss();
  });
  return {open, openPreview, receive, blockClose: () => pending?.operation === 'save'};
})();
