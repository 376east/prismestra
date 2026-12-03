'use strict';
const $ = (selector, root = document) => root.querySelector(selector);
const esc = value => String(value ?? '').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const clone = value => structuredClone(value);
const same = (a,b) => JSON.stringify(a) === JSON.stringify(b);
const hex = color => '#' + (Number(color) >>> 0).toString(16).padStart(6,'0').slice(-6);
// Also read by the portable scene layer dialog.
let effects = Object.create(null);
let audioEffects = new Set();
let contextEffects = new Set();
let reactiveEffects = new Map();
let directEffects = new Set();
const titleFromId = id => id.replace(/[_-]/g,' ').replace(/^./,letter=>letter.toUpperCase())
 .replace(/\b(cpu|lcd|rgb|led|ansi|cs2|wled)\b/gi,word=>word.toUpperCase());
const effectLabel = id => effects[id] ?? ui('Эффект сцены',titleFromId(id));
const seededSceneNames = new Map([
 ['current',['Моя сцена','Current scene']],
 ['noise',['Мягкий свет','Soft light','noise_map']],
 ['breathing',['Дыхание','Breathing','breathing']],
 ['rainbow',['Радуга','Rainbow','rainbow_wave']],
]);
function sceneLabel(entry) {
 if(!english)return entry.name;
 if(entry.builtIn&&entry.id.startsWith('builtin:'))return titleFromId(entry.id.slice('builtin:'.length));
 const seed=seededSceneNames.get(entry.id);
 return seed&&entry.name===seed[0]&&(!seed[2]||entry.scene?.effect===seed[2])?seed[1]:entry.name;
}
const effectOption = (id, selected) => `<option value="${esc(id)}" ${id===selected?'selected':''}>${esc(effectLabel(id))}</option>`;
const fixtureLanguage=window.location?.protocol==='file:'?new URLSearchParams(window.location.search).get('lang'):null;
const uiLanguage=(window.prismestraLanguage??fixtureLanguage)==='en'?'en':'ru';
const english=uiLanguage==='en';
const ui=(ru,en)=>english?en:ru;
const pages = {library:ui('Сцены','Scenes'),editor:ui('Редактор','Editor'),devices:ui('Устройства','Devices'),
 lcd:'LCD',ambient:ui('Экран','Screen lighting'),settings:ui('Настройки','Settings'),
 temperatures:ui('Температуры','Temperatures'),connections:ui('Подключения','Connections'),
 sources:ui('Источники','Sources'),schedule:ui('Расписание','Schedule')};
const englishStartupStatus = new Map([
 ['restoring','Restoring the saved scene and connections…'],
 ['restored','Saved connections restored. Check output status in Devices.'],
 ['searching','Looking for supported devices. Any devices found will be set up automatically.'],
 ['searchingMore','Looking for more supported devices…'],
 ['empty','No supported devices found yet.'],
 ['unconfiguredArgb','Found ARGB controllers with no LEDs configured. Open ARGB channels on the Devices page.'],
 ['noNewDevices','No new devices found. Check Connections for details.'],
 ['applying','Devices found. Adding them to the shared scene…'],
 ['applied','Devices added to the profile. Check their output status in Devices.'],
 ['complete','Automatic discovery finished.'],
 ['cancelled','Automatic setup stopped. Your edits are still in the editor.'],
 ['failed','Automatic setup could not finish. Check Connections or try searching again when available.'],
]);
const englishRuntimeStatus=new Map([
 ['Готово','Ready'],['Профиль сохранён.','Profile saved.'],['Profile copy saved.','Profile copy saved.'],
 ['Сцена сохранена','Scene saved'],['Сцена сохранена.','Scene saved.'],
 ['Параметр изменён. Нажмите «Применить».','A setting changed. Select Apply.'],
 ['Проверка и применение параметров…','Checking and applying settings…'],
 ['Изменения параметров отменены.','Changes discarded.'],
 ['Изменения расписания отменены.','Schedule changes discarded.'],
 ['Повторная проверка подключений…','Checking connections again…'],
 ['Открытие профиля: ожидаю завершения текущих операций…','Waiting for active operations before opening the profile…'],
 ['Файл добавлен в профиль. Нажмите «Применить».','File added to the profile. Select Apply.'],
 ['Связь добавлена выключенной. Настройте её и нажмите «Применить».','Route added in the off state. Configure it, then select Apply.'],
 ['LCD добавлен выключенным. Выберите фон или настройте панель температур.','LCD added in the off state. Choose a background or configure the temperature panel.'],
 ['Связь удалена в черновике; устройство выключено, источник сохранён.','Route removed from the draft. The output is off and the source is kept.'],
 ['Захват выбранного экрана запрошен; проверьте статус источника.','Capture requested for the selected screen. Check the source status.'],
 ['Включён синтетический кадр. Рабочий стол не захватывается.','The test pattern is active. Desktop capture is off.'],
 ['Параметры обновлены. Проверяйте статусы передачи устройств.','Settings updated. Check device output status.'],
 ['Параметры обновлены на программном стенде.','Settings updated in the software test environment.'],
 ['Завершаем операции подсветки, LCD и датчиков…','Finishing lighting, LCD and sensor operations…'],
 ['Операции завершены.','Operations finished.'],
 ['Аппаратная подсветка · проверьте статусы устройств.','Hardware lighting is enabled. Check output status in Devices.'],
 ['Сцена, карта и расписание · Предпросмотр без подключения устройств','Preview scenes, layout and schedule without connecting devices.'],
 ['Состояние группы изменено. Проверьте статусы устройств.','Lighting group updated. Check output status in Devices.'],
 ['Видимость изменена только в предпросмотре.','Visibility changed in the preview.'],
 ['Расписание обновлено для подключённых устройств.','Schedule updated for the connected devices.'],
 ['Расписание применяется к предпросмотру. Устройства не подключены.','The schedule applies to the preview. No devices are connected.'],
 ['Открываю профиль в предпросмотре…','Opening the profile in preview…'],
 ['Ожидаю завершения поиска метаданных устройств…','Waiting for device discovery to finish…'],
 ['Поданы явно тестовые 40°C; они устареют через 5 секунд.','Using a test reading of 40 °C for five seconds.'],
 ['Настройки локального входа экспортированы.','Local sign-in settings exported.'],
 ['Lighting and LCD output stopped. Prismestra is still running. The LCD may keep its last image. Select Turn lights on to resume.','Lighting and LCD output stopped. Prismestra is still running. The LCD may keep its last image. Select Turn lights on to resume.'],
 ['Lighting and LCD output stopped. Prismestra is still running. The LCD may keep its last image. To resume, open Connections and select Apply.','Lighting and LCD output stopped. Prismestra is still running. The LCD may keep its last image. To resume, open Connections and select Apply.'],
 ['Removed draft bindings for devices and screen sources outside this profile.','Removed draft bindings for devices and screen sources outside this profile.'],
]);
const russianRuntimeStatus=new Map([
 ['Profile copy saved.','Копия профиля сохранена.'],
 ['Removed draft bindings for devices and screen sources outside this profile.','Из черновика удалены привязки устройств и источников экрана, которых нет в профиле.'],
]);
const hasCyrillic = text => /[А-Яа-яЁё]/u.test(text);
function runtimeStatusText(text) {
 if(!text)return '';
 if(!english)return russianRuntimeStatus.get(text)??text;
 if(englishRuntimeStatus.has(text))return englishRuntimeStatus.get(text);
 if(text.startsWith('Не удалось применить:'))return outputPage(view)?'Could not apply the output settings.':'Could not apply the settings.';
 if(!hasCyrillic(text)&&text!==state?.error)return text;
 return state?.pending?'Working…':'See profile status in Devices';
}
const outputDetails=new Map([
 ['Экранная подсветка выключена','Screen lighting is off'],
 ['Источник кадров — края общей сцены','Frame source: Scene edges'],
 ['Источник кадров — монитор','Frame source: Monitor'],
 ['Базовая сцена · нет свежего кадра монитора','Base scene · Waiting for a fresh monitor frame'],
 ['Базовая сцена · источник экрана недоступен','Base scene · Screen source unavailable'],
 ['Добавьте ленту в «Устройствах» и выберите назначение «От экрана».','Add a lighting device in Devices and select Screen lighting as its output mode.'],
 ['Источник здесь логический. Предпросмотр получает только явно включённый тестовый кадр.','This source is a profile reference. The preview shows a test frame when you explicitly request it.'],
 ['Сохранён старый маршрут Home Assistant. Чтобы вернуть свет в сцены, откройте «Устройства», выберите «Общий холст» и снова включите свет.','This Home Assistant light uses an older screen-lighting route. To use it in scenes, open Devices, select Shared canvas, then turn the light back on.'],
 ['Добавьте TT LCD кнопкой ниже, затем выберите анимацию.','Add a TT LCD below, then choose a background or animation.'],
 ['Анимация и панель температур. Передача выполняется в памяти, без доступа к помпе.','Configure display media and the temperature panel. The preview runs in memory.'],
 ['Логические источники. Тестовые показания задаются отдельной кнопкой и действуют 5 секунд.','Profile temperature sources. A test reading lasts five seconds.'],
 ['Нет показаний','No readings'],
]);
const editorErrors=new Map([
 ['Выбранный профиль изменился.','The selected profile changed.'],
 ['Примените или сбросьте параметры устройств','Apply or discard device settings first.'],
 ['Сцена изменилась. Откройте её из библиотеки и примените снова.','The scene changed. Open it from the library and apply it again.'],
 ['Введите корректное число','Enter a valid number.'],
 ['Выберите устройство','Select an output.'],
 ['Выберите устройство экранной подсветки','Select a screen lighting output.'],
 ['Выберите связь с экраном','Select a screen lighting route.'],
 ['Выберите источник экрана','Select a capture source.'],
 ['Выберите существующий источник экрана','Select an existing capture source.'],
 ['Неизвестный источник','This capture source is unknown.'],
 ['Нет источника','This route has no capture source.'],
 ['Устройство уже связано с экраном','This output already has a screen lighting route.'],
 ['Уже есть 16 источников. Выберите существующий.','There are already 16 sources. Select an existing source.'],
 ['Для Home Assistant доступны сцены через «Общий холст».','Use Shared canvas to include Home Assistant lights in scenes.'],
 ['Выберите LCD','Select an LCD.'],
 ['Для LCD выберите фон или включите панель температур.','Choose an LCD background or enable the temperature panel.'],
 ['LCD отсутствует в схеме','This LCD is missing from the profile.'],
 ['Выберите режим','Select a lighting mode.'],
 ['Выберите файл кнопкой или известный параметр','Use Choose to select a file, or select a supported setting.'],
 ['Введите X и Y через запятую.','Enter X and Y separated by a comma.'],
 ['Неизвестный вид показаний','Select a temperature gauge style.'],
 ['Выберите температурный источник.','Select a temperature source.'],
 ['Температурный источник отсутствует в профиле.','This temperature source is missing from the profile.'],
 ['Достигнут предел показателей LCD.','The LCD has reached its temperature source limit.'],
 ['Выберите хотя бы один показатель для панели температур.','Select at least one reading for the temperature panel.'],
 ['Показатель: имя=подпись','Use key=label for each reading.'],
 ['Имя должно быть уникальным: латинские буквы, цифры, - или _','Use a unique name made of Latin letters, digits, hyphens or underscores.'],
 ['Выберите тип источника','Select a temperature source type.'],
 ['Недопустимое имя входа','Enter a valid reading input name.'],
 ['Неизвестный параметр','This setting is unavailable. Reopen the page and try again.'],
 ['Значение слишком длинное или содержит нулевой символ','Shorten the value and remove any null characters.'],
 ['Неверный пункт списка','Select a valid option.'],
 ['Пункт списка недоступен','This option is no longer available. Choose another option.'],
 ['Расписание изменено. Примените его или нажмите «Отменить изменения».','Apply or discard your schedule changes before leaving.'],
]);
function outputDetail(text) {
 if(english&&outputDetails.has(text))return outputDetails.get(text);
 if(english&&view==='temperatures'&&text&&hasCyrillic(text)){
  return state?.temperatureStatus?.message || 'Open Temperature sources for provider diagnostics.';
 }
 if(view==='ambient'&&text==='Базовая сцена · кадр монитора устарел')
  return ui('Используем цвета сцены, пока с экрана не поступает новое изображение.','Using scene colors while screen capture is delayed.');
 if(english&&view==='devices'){
  const updates=/^Отправлено обновлений: ([0-9]+)$/.exec(text);
  if(updates)return `Updates sent: ${updates[1]}`;
  const commands=/^Отправлено команд: ([0-9]+)$/.exec(text);
  if(commands)return `Commands sent: ${commands[1]}`;
 }
 if(!english||!outputPage(view))return text;
 if(text.startsWith('Предпросмотр недоступен: '))return 'LCD preview unavailable. Check the device connection.';
 return text;
}
const settingsPages = ['temperatures','connections','sources','schedule'];
const devicePresetField = 714;
const lcdDeviceActions = new Set([711,712]);
const saveConnectionBinding = 1811, applySavedConnections = 1818;
const connectionTargetField = 1801, connectionEndpointField = 1806;
const applySchedule = 407, saveSensor = 1104;
const glyphs = {
 library:'<rect x="3" y="3" width="7" height="7"/><rect x="14" y="3" width="7" height="7"/><rect x="3" y="14" width="7" height="7"/><rect x="14" y="14" width="7" height="7"/>',
 editor:'<path d="M7 3v6m0 4v8M17 3v11m0 4v3M4 9h6v4H4zm10 5h6v4h-6z"/>',
 devices:'<rect x="6" y="6" width="12" height="12" rx="2"/><path d="M10 10h4v4h-4zM9 6V3m6 3V3M9 21v-3m6 3v-3M6 9H3m3 6H3m18-6h-3m3 6h-3"/>',
 lcd:'<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M7 10h10M7 14h6"/>',
 ambient:'<rect x="3" y="4" width="18" height="13" rx="2"/><path d="M8 21h8m-4-4v4M7 10V8h3m4 0h3v2"/>',
 temperatures:'<path d="M9 14.5V5a3 3 0 0 1 6 0v9.5a5 5 0 1 1-6 0ZM12 9v8"/><circle cx="12" cy="17" r="1"/>',
 connections:'<path d="M9 3v5m6-5v5M7 8h10v4a5 5 0 0 1-10 0V8Zm5 9v4"/>',
 sources:'<path d="M13 5h6a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-6M3 12h13m-4-4 4 4-4 4"/>',
 schedule:'<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
 edit:'<path d="m15 4 5 5M4 20l5-1L21 7a2 2 0 0 0-5-5L4 14Z"/>',
 trash:'<path d="M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14M10 11v6m4-6v6"/>',
 plus:'<path d="M12 5v14M5 12h14"/>',
 sun:'<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2"/>',
};
glyphs.settings='<path d="M4 6h16M4 12h16M4 18h16"/><circle cx="8" cy="6" r="2" fill="var(--ui-sidebar)"/><circle cx="15" cy="12" r="2" fill="var(--ui-sidebar)"/><circle cx="10" cy="18" r="2" fill="var(--ui-sidebar)"/>';
const icon = name => `<svg viewBox="0 0 24 24" aria-hidden="true">${glyphs[name] ?? ''}</svg>`;
let state = null, draft = null, draftOrigin = null, draftName = ui('Текущая сцена','Current scene'), selectedId = null, draftSwitchId = null;
const activeSceneTarget = Symbol('active scene');
let draftDisplayName = draftName;
let view = 'library', search = '', previewTimer = null, frame = null, commandPending = false, error = '', dialogMode = 'new', dialogReturn = null, savedSceneRequest = null, previewQueued = false, closing = false, nativeAwaitingAck = false, pendingView = null, advancedOpen = false, submittedStages = [], pointerGesture = false, keyGesture = false, composing = false, renderQueued = false, awaitingCommandAck = false, errorIsCommand = false;
const formStages = new Map();
const ipcMaxMessageBytes = 65_536; // WebView's incoming queue limit per UTF-8 message.
const ipcEncoder = new TextEncoder();
const connectionSaveTimeoutMs = 5_000;
let draftFeedback = null, draftAction = null;
let deviceEnabledApplying = null, deviceEnabledIssue = null;
let screenOfferInFlight = null, screenBindingIssue = null;
let connectionSave = null, connectionSaveSequence = 0, settingsInFlight = null;
const libraryPageSize = 24;
let libraryLimit = libraryPageSize, libraryEffect = '', libraryReturn = null;
let sceneActivation = null, sceneActivationRequest = 0, editorSceneResult = null;
let editorOutputInspection = null;
let activeBrightnessDraft = null, activeBrightnessReceipt = null;
let activeSceneSnapshotWait = null;
let sourceNameRejected=false, sourceLeave=null, sourceReset=null;
let consumedSceneUndo = null, sceneUndoNotice = null;
let acceptedOutputScene = null;
let deviceInspection = null, deviceRemovalAnnouncement = null;
let visibleCandidateIds = new Set();
const outputRetries = new Map();
let retryRequest = 0;
const retryScope = () => state?.deviceActivity?.retryScope;
const selectedRetryOutput = () => view==='devices' && state?.editor?.page==='devices'
 ? state.draftDevices?.[state.editor.index]?.id
 : undefined;
function outputRetryTicket(id) {
 if(selectedRetryOutput()!==id)return null;
 const tickets=state?.deviceActivity?.retryTickets;
 const ticket=tickets&&Object.hasOwn(tickets,id)?tickets[id]:null;
 const retry=outputRetries.get(id);
 return retry&&ticket===retry.ticket&&!retry.republished?null:ticket;
}
function reconcileRetryActivity(activity) {
 if(!activity)return;
 for(const [id,retry] of outputRetries) {
  if(retry.status==='failed'){
   const tickets=activity.retryTickets;
   retry.republished=!!tickets&&Object.hasOwn(tickets,id)&&tickets[id]===retry.ticket;
  }
  const label=activity.labels?.[id];
  if(retry.awaitingActivity && label && label!=='Подключается')retry.awaitingActivity=false;
 }
}
function syncOutputStatuses() {
 document.querySelectorAll('[data-output-status]').forEach(node=>{
  const status=deviceStatus(state?.devices.find(device=>device.id===node.dataset.outputStatus));
  if(node.textContent!==status)node.textContent=status;
 });
}
function syncUnavailableOutputHelp() {
 const help=$('#unavailable-output-help');
 if(!help)return;
 const editor=state?.editor;
 if(editor?.page!=='devices')return;
 const id=editor.deviceId;
 const device=state.devices.find(item=>item.id===id);
 const status=state.deviceActivity?.labels?.[id];
 const enabled=editor.fields?.find(field=>field.key==='enabled')?.value==='true';
 // The host exposes per-output availability, but no external owner identity.
 const visible=state.native&&editor.deviceBinding==='bound'&&device?.enabled&&enabled&&
  device.driver?.type==='open_rgb'&&!state.deviceActivity?.reasons?.[id]&&
  (status==='Недоступно'||status==='Ожидает повтора');
 const disableHelp=ui(
  'Если этим выходом управляет другая программа, выберите «Нет» в поле «Включено» и нажмите «Применить». Привязка сохранится.',
  'If another app controls this output, set Enabled to No and choose Apply. Its binding will be kept.');
 const saveHelp=state.installedProfile===true?ui(
  ' Чтобы выход оставался выключенным после перезапуска, откройте «Настройки» → «Профиль» и нажмите «Сохранить активный профиль».',
  ' To keep it off after a restart, open Settings → Profile and choose Save active profile.'):'';
 const text=visible?disableHelp+saveHelp:'';
 if(help.textContent!==text)help.textContent=text;
 setBooleanIfChanged(help,'hidden',!text);
 setBooleanIfChanged($('#output-owner-guide'),'hidden',!text);
}
function syncOutputRetries(keepFocus) {
 document.querySelectorAll('[data-output-retry]').forEach(button=>{
  const id=button.dataset.outputRetry, retry=outputRetries.get(id), ticket=outputRetryTicket(id);
  const status=button.parentElement.querySelector('[data-retry-status]');
  const help=button.parentElement.querySelector('[data-retry-help]');
  const selected=selectedRetryOutput()===id;
  const leaseBusy=selected && state.deviceActivity?.reasons?.[id]==='endpointLeaseBusy' && retry?.status!=='pending';
  const instruction=leaseBusy
   ? ui('Подключение было занято другим выходом Prismestra. Дождитесь его отключения. Когда кнопка доступна, нажмите «Повторить подключение».','Another Prismestra output was using this connection. Wait for it to disconnect, then select Retry connection when available.')
   : '';
  if(help.textContent!==instruction)help.textContent=instruction;
  help.hidden=!instruction;
  const preserveFocus=button===document.activeElement||id===keepFocus;
  const message=retry?.status==='pending'?ui('Подключаемся…','Connecting…'):retry?.status==='submitted'&&!preserveFocus?'':retry?.message||'';
  if(status.textContent!==message)status.textContent=message;
  button.setAttribute('aria-disabled',String(busy()||!!pendingView||!ticket||retry?.status==='pending'));
  button.hidden=!selected||(!ticket&&retry?.status!=='pending'&&!preserveFocus);
  button.parentElement.hidden=button.hidden&&!message&&!instruction;
 });
}
function receiveOutputRetry({id,request,scope,status,message}) {
 const retry=outputRetries.get(id);
 if(!retry||scope!==retryScope()||retry.request!==request||retry.status!=='pending')return;
 if(status==='failed')retry.message=ui(message||'Подключение не удалось','Connection failed');
 else if(status==='submitted')retry.message=ui('Отправлено на устройство','Sent to device');
 else if(status==='cancelled')retry.message=ui('Подключение отменено','Connection cancelled');
 else return;
 retry.status=status;
 if(status==='submitted' && state.deviceActivity?.labels?.[id]==='Подключается'){
  retry.awaitingActivity=true;
  syncOutputStatuses();
 }
 syncOutputRetries();
}
let settingsOpener = null, settingsFocusReturn = null;
let lcdConnectionReturn = null, lcdRouteRetry = null, lcdFocusReturn = null;
let profileFileRequest=0, pendingProfileFile=null, profileFileResult=null;
const busy = () => closing || !state || !!state.pending || commandPending || pendingProfileFile!==null || sceneActivation?.pending || savedSceneRequest !== null;
const disabled = () => busy() ? 'disabled' : '';
const changed = () => !!draft && !!state && !same(draft,state.scene);
const sourceNeedsApply = () => !!state?.native && !!draft
 && ['camera','keys'].includes(reactiveEffects.get(draft.effect))
 && (draft.effect!==state.scene.effect || !state.captureAuthorized);
const savedDraft = () => selectedId && state?.library.find(item=>item.id===selectedId && same(item.scene,draft));
const applyNeeded = () => changed() || sourceNeedsApply() || Boolean(state?.native && savedDraft()?.aliceLamp);
let placementOpen=false, placementDrag=null, placementSelection=null;
let deviceLookOpen=true, sceneMoreOpen=false;
let placementProblem=null, placementLastScalable=null;
let placementPreview=null, placementRequest=0, placementTimer=null;
const placementCanPreview=()=>state?.canvasPlacement?.devicePreview===true||state?.cardPreviewIntervalMs>0;
const selectedPlacement=()=>state?.canvasPlacement?.objects.find(object=>object.id===placementSelection);
const currentPlacementPreview=()=>placementPreview?.revision===state?.draftMapRevision
 ? placementPreview?.results.get(placementSelection) : null;
const placementScalable=()=>currentPlacementPreview()?.availability==='ready'&&
 currentPlacementPreview().entries.length>1&&selectedPlacement()?.bounds?.some((value,index,bounds)=>index<2&&value!==bounds[index+2]);
const placementHelp=()=>placementProblem==='edge'
 ? ui('Все точки LED должны оставаться внутри холста.','Keep every LED point inside the canvas.')
 : placementProblem==='overlap'
 ? ui('При таком масштабе разные точки LED совпадут.','This scale would merge distinct LED points.')
 : !selectedPlacement()?.bounds
  ? ui('Геометрия LED этого устройства неизвестна. Проверьте раскладку в свойствах устройства.','LED geometry for this device is unavailable. Check the layout in device properties.')
  : placementCanPreview()&&(!currentPlacementPreview()||currentPlacementPreview().availability==='pending')
   ? ui('Загружаем точки LED…','Loading LED points…')
   : !currentPlacementPreview()?.entries.length
    ? ui('Доступна только позиция устройства. Точки LED и их цвета не получены.','Only the device position is available. LED points and colors are unavailable.')
    : placementScalable()
      ? ui('Перемещайте устройство за рамку. Потяните угол, чтобы изменить масштаб.','Drag inside the frame to move the device. Drag a corner to scale it.')
      : ui('Перемещайте устройство за рамку. Чтобы менять масштаб, нужны точки в разных ячейках.','Drag inside the frame to move the device. Scaling requires points in different cells.');
const placementDirty=()=>view==='editor' && placementOpen && state?.editor?.page==='devices' && state.editor.dirty;
const unsavedDraft = () => !!draft && (!draftOrigin || !same(draft,draftOrigin.scene));
const deviceFocusKey = id => `[data-device-id="${CSS.escape(id)}"]`;
function focusKey(node=document.activeElement) {
 if(!node) return null;
 if(node.id) return '#'+CSS.escape(node.id);
 if(node.dataset?.deviceId!==undefined)return deviceFocusKey(node.dataset.deviceId);
 for(const key of ['view','action','preview','edit','apply','remove','field','param','color','target','group','asset','remove-color','native-field','native-action']) if(node.dataset?.[key] !== undefined) return `[data-${key}="${CSS.escape(node.dataset[key])}"]`;
 if(node.dataset?.aliceScene!==undefined)return `[data-alice-scene="${CSS.escape(node.dataset.aliceScene)}"]`;
 return null;
}
function restoreFocus(key, selection, reveal=false) {
 const node = key && $(key);
 if(node && !node.disabled) {
  node.focus({preventScroll:true});
  if(reveal)node.scrollIntoView?.({block:'nearest'});
  if(selection && node.setSelectionRange) try{node.setSelectionRange(...selection);}catch{}
 }
 else if(key) focusHeading();
}
function focusHeading(resetScroll=false) {
 const heading=$('h1');
 if(!heading)return;
 if(resetScroll)window.scrollTo?.({top:0,behavior:'instant'});
 heading.tabIndex=-1;heading.focus({preventScroll:true});
}
const recoveryOperation = op => ['revert_document','retry_document','classic'].includes(op);
const recoveryAction = action => ['revert-document','retry-document','classic'].includes(action);
function controlDisabled(node) {
 if(closing)return true;
 const code=node.dataset.action;
 if(code==='classic')return !state;
 if(code==='device-look-add-color')return busy()||(currentDeviceLook().colors?.length??8)>=8;
 if(code==='device-look-remove-color')return busy()||(currentDeviceLook().colors?.length??0)<=1;
 if(node.dataset.placementTransform!==undefined)return busy()||!state?.draftMapRevision||!placementScalable();
 if(code==='retry-startup-discovery')return !state?.startupDiscoveryRetry||busy()||stagedDirty();
 if(code==='revert-document')return !state || !(busy()||state.editor?.dirty||stagedDirty());
 if(code==='retry-document')return !state || !(busy()||error||state.error);
 if(node.dataset.enableBlocked!==undefined)return true;
 if(code==='retry-lcd-route')return busy()||!lcdRouteRetry||lcdRouteRetry.previous!==view||
  !lcdRouteAvailable(lcdRouteRetry.lcdRoute)||(view==='lcd'&&selectedLcdId()!==lcdRouteRetry.lcdRoute.device);
 if(['insert-palette-color','move-palette-earlier','move-palette-later'].includes(code)){
  if(busy()||!sceneUsesPalette(draft))return true;
  if(code==='insert-palette-color')return draft.colors.length>=8;
  return code==='move-palette-earlier'?paletteIndex()===0:paletteIndex()===draft.colors.length-1;
 }
 return busy() || (code==='add-color'&&draft?.colors.length>=8) || (node.dataset.removeColor!==undefined&&draft?.colors.length<=1);
}
const advancedPage = () => ['connections','sources','schedule'].includes(view);
function nativeFormForView() {return advancedPage()?state?.nativeForm:state?.nativeAux;}
const outputPage = page => page==='lcd' || page==='ambient';
const fieldTarget = editor => editor?.deviceId ?? editor?.index;
let renderedOutputEditor = null;
function stageKey(kind,key,editor=state?.editor) {return JSON.stringify(kind==='generic'?[kind,editor?.page,fieldTarget(editor),key]:[kind,view,String(key)]);}
function genericValue(field) {return formStages.get(stageKey('generic',field.key))?.value??String(field.value??'');}
function nativeValue(field) {return formStages.get(stageKey('native',field.id))?.value??String(field.value??'');}
function currentGenericStages() {return (state?.editor?.page===view?state.editor.fields:[]).filter(field=>!field.choices?.length&&formStages.has(stageKey('generic',field.key))).map(field=>({key:field.key,value:genericValue(field)}));}
function currentNativeStages() {return (nativeFormForView()?.page===view?nativeFormForView().fields:[]).filter(field=>field.enabled&&['text','secret'].includes(field.kind)&&formStages.has(stageKey('native',field.id))).map(field=>({id:field.id,value:nativeValue(field)}));}
let scheduleForecast=null, scheduleForecastRequest=0, scheduleForecastTimer=null;
const scheduleMinuteMs=60_000;
function scheduleForecastExpired(now=Date.now()) {
 const sentAt=scheduleForecast?.sentAt;
 return sentAt!==undefined&&(now<sentAt||Math.floor(now/scheduleMinuteMs)!==Math.floor(sentAt/scheduleMinuteMs));
}
function syncScheduleForecast() {
 const form=state?.nativeForm;
 const available=view==='schedule'&&form?.page===view&&state.schedulePreview===true&&typeof state.profileRevision==='string';
 const fields=available?currentNativeStages().filter(({id})=>[403,404,405,406].includes(id)):[];
 const scope=available&&!busy()&&(form.dirty||fields.length)?JSON.stringify([
  state.profileRevision,state.groups?.pc,state.groups?.door,form.fields.map(field=>[field.id,nativeValue(field)]),
 ]):null;
 if(scope!==(scheduleForecast?.scope??null)||(scheduleForecast?.result?.status==='ok'&&scheduleForecastExpired())){
  clearTimeout(scheduleForecastTimer);
  scheduleForecast=null;
  if(scope!==null){
   const request=scheduleForecastRequest=scheduleForecastRequest%0xffffffff+1;
   const profileRevision=state.profileRevision;
   scheduleForecast={scope,request,profileRevision,result:null};
   scheduleForecastTimer=setTimeout(()=>{
    if(scheduleForecast?.request!==request)return;
    scheduleForecast.sentAt=Date.now();
    scheduleForecastTimer=setTimeout(()=>finishScheduleForecast({request,profileRevision,status:'unavailable'}),4000);
    if(!send({op:'preview_schedule',request,profileRevision,fields})){
     finishScheduleForecast({request,profileRevision,status:'unavailable'});
    }
   },150);
  }
 }
 if(view!=='schedule')return;
 const panel=$('#schedule-impact');
 if(!panel)return;
 setBooleanIfChanged(panel,'hidden',!scheduleForecast);
 if(!scheduleForecast)return;
 const result=scheduleForecast.result;
 const now=result?.status==='ok'?scheduleImpactGroups(result.immediate):'';
 const next=result?.status==='ok'?result.next:null;
 const message=!result?ui('Проверяем действие расписания…','Checking what the schedule will do…'):
  result.status==='invalid'?ui('Проверьте время и часовой пояс.','Check the times and time zone.'):
  result.status==='unavailable'?ui('Предпросмотр расписания недоступен.','Schedule preview is unavailable.'):
  !next&&!now?ui('Нет запланированных действий.','No actions are scheduled.'):'';
 setTextIfChanged($('#schedule-impact-status'),message);
 setTextIfChanged($('#schedule-impact-now'),now?ui(`При применении: ${now}.`,`On Apply: ${now}.`):'');
 setTextIfChanged($('#schedule-impact-next'),next?ui(
  `Следующее событие: ${next.timeLocal} (${next.timezone}) · ${scheduleImpactGroups(next.changes)}.`,
  `Next event: ${next.timeLocal} (${next.timezone}) · ${scheduleImpactGroups(next.changes)}.`):'');
}
function scheduleImpactGroups(changes) {
 return [false,true].map(on=>{
  const primary=changes?.some(change=>change.group==='pc'&&change.on===on);
  const secondary=changes?.some(change=>change.group==='door'&&change.on===on);
  if(!primary&&!secondary)return '';
  const both=primary&&secondary;
  const groups=both?ui('основной и дополнительный свет','primary and secondary lighting'):
   primary?ui('основной свет','primary lighting'):ui('дополнительный свет','secondary lighting');
  const action=on?ui(both?'включатся':'включится','turn on'):ui(both?'выключатся':'выключится','turn off');
  return `${action} ${groups}`;
 }).filter(Boolean).join(', ');
}
function finishScheduleForecast(message) {
 if(!scheduleForecast||scheduleForecast.result||message.request!==scheduleForecast.request||
  message.profileRevision!==scheduleForecast.profileRevision||message.profileRevision!==state?.profileRevision||
  !['ok','invalid','unavailable'].includes(message.status))return;
 clearTimeout(scheduleForecastTimer);
 if(message.status==='ok'&&scheduleForecastExpired()){
  scheduleForecast=null;
  syncControls();
  return;
 }
 scheduleForecast.result=message;
 if(message.status==='ok')scheduleForecastTimer=setTimeout(syncControls,scheduleMinuteMs-Date.now()%scheduleMinuteMs);
 syncControls();
}
function stageText(input) {
 if(!input||closing)return false;
 let key,record,baseline;
 if(input.dataset?.nativeField!==undefined&&['text','secret'].includes(input.dataset.nativeKind)){
  if(input.readOnly)return true;
  const field=nativeFormForView()?.fields.find(field=>String(field.id)===input.dataset.nativeField);if(!field)return false;
  key=stageKey('native',field.id);baseline=field.kind==='secret'?'':String(field.value??'');record={kind:'native',page:view,id:field.id,value:input.value,secret:field.kind==='secret'};
 }else if(input.dataset?.lcdLabel!==undefined&&view==='lcd'){
  const field=lcdReadingField(renderedOutputEditor);
  if(!field)return false;
  const entries=[...document.querySelectorAll('[data-lcd-label]')].map(entry=>({key:entry.dataset.lcdLabel,label:entry.value}));
  return stageText({tagName:'INPUT',dataset:{field:field.key},value:serializeLcdReadings(field,entries)});
 }else if(input.dataset?.field&&input.tagName==='INPUT'&&input.type!=='checkbox'){
  const editor=outputPage(view)?renderedOutputEditor:state?.editor;
  const field=editor?.fields.find(field=>field.key===input.dataset.field);if(!field)return false;
  key=stageKey('generic',field.key,editor);baseline=String(field.value??'');record={kind:'generic',page:editor.page,target:fieldTarget(editor),key:field.key,value:input.value};
 }else return false;
 if(record.value===baseline)formStages.delete(key);else formStages.set(key,record);
 syncControls();return true;
}
function stagedDirty() {return formStages.size>0;}
function currentPageStaged() {return [...formStages.values()].some(record=>record.page===view);}
function detachedOutputEdits() {
 if(!outputPage(view))return false;
 const editor = state?.editor;
 return [...formStages.values()].some(record=>record.kind==='generic' && record.page===view &&
  (editor?.page!==view || fieldTarget(editor)!==record.target));
}
function discardPageFields() {const removed=new Set();for(const [key,record] of formStages)if(record.page===view){formStages.delete(key);removed.add(key);}submittedStages=submittedStages.filter(([key])=>!removed.has(key));render();}
function completeStageAck() {for(const [key,value] of submittedStages)if(formStages.get(key)?.value===value)formStages.delete(key);submittedStages=[];}
function selectTarget(command,input=null) {if(stagedDirty()){if(input)input.value=state.editor.index<state.editor.targets.length?String(state.editor.index):'';showError(ui('Примените или отмените незавершённый ввод перед выбором другого объекта.','Apply or discard unfinished input before selecting another item.'));return false;}return send(command,true);}
function deferRender() {if(pointerGesture||keyGesture||composing){renderQueued=true;return true;}return false;}
function releaseGesture() {requestAnimationFrame(()=>{if(renderQueued&&!pointerGesture&&!keyGesture&&!composing){renderQueued=false;render();}});}
function nativeControlDisabled(node) {
 if(view==='sources'&&sourceReset)return true;
 const form=nativeFormForView();
 const items=node.dataset.nativeAction!==undefined?form?.actions:form?.fields;
 const id=node.dataset.nativeAction??node.dataset.nativeField;
 if(view==='connections'&&node.dataset.nativeAction===String(applySavedConnections)&&currentPageStaged())return true;
 const item=items?.find(item=>String(item.id)===id);
 const staged=item?.accepts_staged_text && form.page===view && form.fields.some(field=>
  field.enabled && field.kind==='text' && formStages.has(stageKey('native',field.id)));
 return closing || commandPending || !(item?.enabled || staged);
}
function footerCommand() {
 if(!state||closing||pendingView||commandPending||connectionSave!==null)return null;
 const nativeAction=id=>nativeControlDisabled({dataset:{nativeAction:String(id)}})?null:{op:'native_action',id};
 const form=state.nativeForm;
 if(view==='connections'&&form?.page===view){
  if(currentNativeStages().some(stage=>form.fields.some(field=>field.id===stage.id&&field.kind==='secret')))return null;
  const bindingDraft=currentPageStaged()||form.actions.some(action=>action.id===saveConnectionBinding&&action.enabled);
  if(bindingDraft)return busy()?null:nativeAction(saveConnectionBinding);
  return form.needsApply!==false?nativeAction(applySavedConnections):null;
 }
 if(busy()||draftAction||sourceReset)return null;
 if(view==='schedule'||view==='sources'){
  if(form?.page!==view||!(form.dirty||currentNativeStages().length))return null;
  if(view==='schedule'&&scheduleForecast&&!scheduleForecast.result)return null;
  return nativeAction(view==='schedule'?applySchedule:saveSensor);
 }
 if(view==='settings')return settingsCommand();
 if(view==='editor'&&placementDirty())return {op:'apply_document'};
 if(activeBrightnessAvailable()&&activeBrightnessDraft)return {op:'apply_active_brightness'};
 if(view==='library')return null;
 if(view==='editor')return applyNeeded()?{op:'apply_scene'}:null;
 const editor=state.editor;
 const screen=screenBinding();
 if(screen&&same(screen.scope,screenOfferInFlight?.scope))return null;
 const offer=screen?.status==='suggested'&&screen.enabled==='false'&&typeof screen.label==='string'&&screen.label&&
  typeof screen.offer==='string'&&screen.offer&&screen.offer!==screenBindingIssue?.offer?screen.offer:null;
 if(editor?.page!==view||!(editor.dirty||currentGenericStages().length||offer))return null;
 if(outputPage(view)&&(detachedOutputEdits()||fieldTarget(renderedOutputEditor)!==fieldTarget(editor)))return null;
 if(view==='lcd'&&(!editor.targets.length||invalidLcdReadings()))return null;
 return offer?{op:'apply_fields',monitorOffer:offer}:{op:'apply_fields'};
}
function screenBinding(sourceState=state) {
 const editor=sourceState?.editor;
 if(view!=='devices'||editor?.page!=='devices'||!editor.deviceId)return null;
 const binding=editor.screenBinding;
 const source=editor.fields.find(field=>field.key==='screen_source')?.value;
 if(!source||source==='@scene_edges'||binding?.source!==source||
  !['applied','suggested','unavailable','choiceRequired'].includes(binding.status))return null;
 return {...binding,scope:[sourceState.profileRevision,editor.deviceId,source],
  enabled:editor.fields.find(field=>field.key==='enabled')?.value};
}
function reconcileScreenBinding() {
 const screen=screenBinding();
 if(!same(screen?.scope,screenOfferInFlight?.scope)||(screen?.status==='applied'&&!state.pending))screenOfferInFlight=null;
 if(!same(screen?.scope,screenBindingIssue?.scope)||screen?.status==='applied')screenBindingIssue=null;
}
function waitingForMonitorSnapshot(nextState) {
 const attempted=screenOfferInFlight;
 if(!attempted)return false;
 const screen=screenBinding(nextState);
 if(!same(attempted.scope,screen?.scope))return false;
 if(nextState.pending){
  attempted.sawPending=true;
  return true;
 }
 if(screen.status==='applied')return false;
 if(!attempted.sawPending)return true;
 // A canceled connection switch leaves the old binding and its staged fields.
 submittedStages=[];
 screenOfferInFlight=null;
 return false;
}
function screenBindingFailure(message) {
 const attempted=screenOfferInFlight;
 screenOfferInFlight=null;
 if(!attempted)return false;
 const stale=message==='Screen monitor suggestion changed. Review the current source and try again.';
 let text;
 if(message==='Turn off the screen output before applying a suggested monitor.')text=ui(
   'Перед применением предложенного монитора выключите экранную подсветку.',
   'Turn off the screen output before applying a suggested monitor.');
 if(stale)text=ui(
   'Предложение монитора изменилось. Проверьте текущий источник и повторите.',
   'Screen monitor suggestion changed. Review the current source and try again.');
 if(!text)return false;
 screenBindingIssue={scope:attempted.scope,offer:stale?attempted.offer:null,text};
 if(stale)send({op:'snapshot'});
 return true;
}
function screenBindingText(screen) {
 if(!screen)return '';
 const label=typeof screen.label==='string'?screen.label:'';
 if(screen.status==='applied')return label?ui(
  `Активная привязка: ${label}.`,`Active binding: ${label}.`):
  ui('Привязка монитора активна.','The monitor binding is active.');
 if(screen.status==='suggested'&&label){
  if(screenBindingIssue?.offer===screen.offer)return ui(
   'Проверьте монитор в «Подключениях» или дождитесь нового предложения.',
   'Check the monitor in Connections or wait for a new suggestion.');
  return screen.enabled==='false'?ui(
   `Предлагаемый монитор: ${label}. Нажмите «Применить», чтобы сохранить привязку. Затем включите подсветку.`,
   `Suggested monitor: ${label}. Select Apply to save the binding, then enable the screen output.`):ui(
   `Предлагаемый монитор: ${label}. Выключите подсветку перед применением привязки.`,
   `Suggested monitor: ${label}. Turn off the screen output before applying the binding.`);
 }
 if(screen.status==='choiceRequired')return ui('Выберите монитор вручную в «Подключениях».','Choose a monitor in Connections.');
 if(screen.status==='unavailable')return ui('Монитор недоступен. Проверьте «Подключения».','The monitor is unavailable. Check Connections.');
 return '';
}
const preferenceValue = key => formStages.get(stageKey('preference',key))?.value;
function languagePreferenceStatus() {
 if(preferenceValue('language')!==undefined){
  return settingsInFlight==='set_ui_language'?ui('Сохраняем язык…','Saving language…'):
   ui('Язык ещё не сохранён. Нажмите «Применить». Интерфейс сменит язык после полного перезапуска.',
    'Language is not saved yet. Select Apply. The interface will switch after a full restart.');
 }
 return state.preferredUiLanguage!==uiLanguage?
  ui('Язык сохранён. Полностью выйдите из Prismestra и запустите её снова.','Language saved. Exit Prismestra completely and reopen it.'):
  ui('Текущий язык редактора.','Current editor language.');
}
function stagePreference(key,value,confirmed) {
 const stage=stageKey('preference',key);
 if(value===confirmed)formStages.delete(stage);
 else formStages.set(stage,{kind:'preference',page:'settings',value});
 syncControls();
}
function settingsCommand() {
 if(settingsInFlight||state.signInStartup?.pending)return null;
 const enabled=preferenceValue('startup'), language=preferenceValue('language');
 if(enabled!==undefined&&typeof state.signInStartup?.enabled==='boolean')return {op:'set_sign_in_startup',enabled};
 if(language!==undefined)return {op:'set_ui_language',language};
 return null;
}
function applySettings() {
 const command=settingsCommand();
 if(!command)return;
 settingsInFlight=command.op;
 if(!send(command,true))settingsInFlight=null;
}
function reconcileSettings() {
 if(view!=='settings')return;
 const startup=state.signInStartup;
 if(preferenceValue('language')===state.preferredUiLanguage)formStages.delete(stageKey('preference','language'));
 if(!startup?.pending&&preferenceValue('startup')===startup?.enabled)formStages.delete(stageKey('preference','startup'));
 if(settingsInFlight==='set_sign_in_startup'&&!startup?.pending){
  settingsInFlight=null;
  if(!startup?.error&&preferenceValue('startup')===undefined)applySettings();
 }else if(settingsInFlight==='set_ui_language')settingsInFlight=null;
}
function showError(message,fromCommand=false,{detail='',retrySearch=false,retryLcdRoute=false,allowRetry=true}={}) {
 errorIsCommand=fromCommand;error=String(message);const box=$('#native-error');box.hidden=false;
 const recovery=retrySearch
  ?action(ui('Повторить поиск','Retry search'),'retry-startup-discovery',false,'id="startup-discovery-retry-error"')
  :retryLcdRoute?action(ui('Повторить переход','Retry opening'),'retry-lcd-route',false,'id="retry-lcd-route"')
  :allowRetry?'<button class="button" data-action="retry-document" data-mutation>'+ui('Повторить','Retry')+'</button>':'';
 const details=detail?`<details><summary>${ui('Технические подробности','Technical details')}</summary><p>${esc(detail)}</p></details>`:'';
 box.innerHTML=`<button class="icon-button" data-action="dismiss-error" aria-label="${ui('Закрыть сообщение','Dismiss message')}">×</button><p>${esc(error)}</p>${stagedDirty()?`<button class="button" data-action="discard-fields">${ui('Отменить незавершённый ввод','Discard unfinished input')}</button>`:''}${recovery}${details}`;
}
function showRuntimeError(message,fromCommand=false) {
 if(view==='sources'&&['Имя существующего датчика не меняется. Для нового имени создайте новый датчик.',
  'Create a new sensor to use a different name.'].includes(message)){
  sourceNameRejected=true;
  syncSourceFeedback();
  $('[data-native-field="1102"]')?.focus({preventScroll:true});
  return;
 }
 if(message==='Enabled ambient route has no local monitor binding'){
  showError(ui('У источника нет активной привязки монитора. Примените параметры с выключенной подсветкой. Затем откройте «Подключения», выберите источник экрана, найдите монитор и нажмите «Применить».',
   'This source has no active monitor binding. Apply these settings with the output turned off. Then open Connections, select the screen source, find the monitor, and select Apply.'),fromCommand,{allowRetry:false});return;
 }
 if(message==='Выберите источник экранной подсветки перед включением.'){
  showError(ui(message,'Choose a screen lighting source before enabling the output.'),fromCommand,{allowRetry:false});return;
 }
 const bindingError=message==='Binding does not match supported device driver'
  ? ui('Локальная привязка не соответствует типу устройства. Проверьте устройство и его привязку.','The local binding does not match the device type. Check the device and its binding.')
  : message==='Этот протокол пока не поддерживается.'
   ? ui('Этот протокол пока не поддерживается. Выберите поддерживаемый тип устройства.','This protocol is not supported. Choose a supported device type.')
   : '';
 if(bindingError){showError(bindingError,fromCommand,{allowRetry:false});return;}
 if(english)showError(editorErrors.get(message)||'Prismestra could not complete the operation.',fromCommand,{detail:message});
 else if(!hasCyrillic(message))showError('Не удалось выполнить операцию.',fromCommand,{detail:message});
 else showError(message,fromCommand);
}
const lcdMissingReading = 'Выберите хотя бы один показатель для панели температур.';
const lcdOverlayField = () => state?.editor?.fields?.find(field=>field.key==='overlay');
function draftScope() {
 const editor=state?.editor, profile=state?.profileRevision;
 if(view==='lcd'&&editor?.page==='lcd')return {kind:'lcd',profile,target:fieldTarget(editor)};
 if(view==='editor'&&placementOpen&&editor?.page==='devices')return {kind:'layout',profile};
 return null;
}
function showDraftBlock(fallback) {
 const scope=draftScope();
 const editing=scope?.kind==='layout'?placementDirty():state?.editor?.dirty||currentPageStaged();
 if(!scope||(!editing&&!same(draftAction,scope))){showError(fallback,false,{allowRetry:false});return;}
 if(!same(draftFeedback?.scope,scope))draftFeedback={scope};
 syncControls();
}
function sendDraftAction(op) {
 const scope=draftScope();
 if(!scope){send({op},true);return;}
 const previous=draftAction;
 draftAction=scope;
 if(!send({op},true)){
  draftAction=previous;
  syncControls();
 }
}
function captureDraftError(problem,retry=false) {
 if(!draftAction||!same(draftAction,draftScope()))return false;
 draftFeedback={scope:draftAction,problem,retry};
 if(!retry)draftAction=null;
 return true;
}
const pendingDraftFault = () => state?.pending&&state.error&&state.status===`Не удалось применить: ${state.error}`;
function reconcileDraftAction() {
 if(!draftAction||!same(draftAction,draftScope()))return;
 // A fault can leave the submitted configuration pending for Retry or Discard.
 if(pendingDraftFault())captureDraftError(state.error,true);
 else if(!state.pending){
  if(!pageHasEdits()){
   draftFeedback=null;
   if(draftAction.kind==='layout')showPlacementProblem(null);
  }
  draftAction=null;
 }
}
function setTextIfChanged(node,text) {
 if(node.textContent!==text)node.textContent=text;
}
function setAttributeIfChanged(node,attribute,text) {
 if(node.getAttribute(attribute)!==text)node.setAttribute(attribute,text);
}
function setBooleanIfChanged(node,property,value) {
 const enabled=Boolean(value);
 if(node[property]!==enabled)node[property]=enabled;
}
function syncDraftFeedback() {
 const scope=draftScope();
 if(draftAction&&!same(draftAction,scope))draftAction=null;
 if(draftFeedback&&(!same(draftFeedback.scope,scope)||
  (!draftAction&&!state.pending&&!draftFeedback.problem&&!pageHasEdits())))draftFeedback=null;
 const feedback=draftFeedback, problem=feedback?.problem;
 const layout=feedback?.scope.kind==='layout';
 const missingReading=!layout&&problem===lcdMissingReading;
 const lcdEditing=scope?.kind==='lcd'&&(state.editor.dirty||currentPageStaged());
 const overlayEnabled=lcdOverlayField()?.value==='true';
 const readings=(lcdEditing||missingReading)&&lcdReadingField(state.editor);
 const entries=readings&&parseLcdReadings(readings,genericValue(readings));
 const missing=(missingReading||lcdEditing&&!problem)&&overlayEnabled&&!entries?.length;
 const addReading=missing&&lcdReadingRecovery();
 let text='';
 if(layout)text=problem
  ? ui(problem,'Could not apply or discard the layout. Review the changes and try again.')
  : ui('Раскладка не применена. Нажмите «Применить» внизу или отмените изменения перед переходом.','Layout not applied. Select Apply below or discard the changes before leaving.');
 else if(missingReading||missing)text=missing
  ? (addReading
   ? ui('Выберите показатель или выключите панель температур, чтобы применить остальные настройки LCD.','Choose a reading or turn off the temperature panel to apply the other LCD settings.')
   : ui('Нет доступных показаний. Выключите панель температур, чтобы применить остальные настройки LCD.','No readings are available. Turn off the temperature panel to apply the other LCD settings.'))
  : ui('Проверьте изменения LCD и нажмите «Применить» ещё раз.','Review the LCD changes and select Apply again.');
 else if(feedback)text=problem
  ? ui(problem,editorErrors.get(problem)||'Could not apply or discard the LCD settings.')
  : ui('Примените настройки LCD или отмените изменения перед переходом.','Apply the LCD settings or discard the changes before leaving.');
 else if(lcdEditing&&overlayEnabled&&entries?.length){
  const labels=entries.slice(0,2).map(({label,key})=>{
   const text=[...(label||key)];
   return text.length>40?text.slice(0,39).join('')+'…':text.join('');
  }).join(', ');
  const more=entries.length>2?ui(` и ещё ${entries.length-2}`,` and ${entries.length-2} more`):'';
  text=ui(`Показания в черновике: ${labels}${more}. Нажмите «Применить».`,`Draft readings: ${labels}${more}. Select Apply.`);
 }
 const sourceEdits=view==='sources'&&sourceHasEdits();
 if(view==='sources'){
  if(sourceReset)text=ui('Отменяем правки источника…','Discarding source changes…');
  else if(sourceNameRejected)text=sourceNameRule();
  else if(sourceEdits)text=ui('Правки источника не сохранены.','Source changes are unsaved.');
 }
 const discardSource=$('#discard-source-changes');
 setBooleanIfChanged(discardSource,'hidden',!sourceEdits);
 setBooleanIfChanged(discardSource,'disabled',busy()||!!sourceReset);
 const message=$('#draft-feedback-message');
 setTextIfChanged(message,text);
 setAttributeIfChanged(message,'title',english?problem||'':'');
 setBooleanIfChanged($('#draft-feedback'),'hidden',!text);
 setBooleanIfChanged($('#draft-feedback-reading'),'hidden',!addReading);
 setBooleanIfChanged($('#draft-feedback-overlay'),'hidden',!missing);
 setBooleanIfChanged($('#draft-feedback-retry'),'hidden',!feedback?.retry||!pendingDraftFault()||commandPending);
 setBooleanIfChanged($('#draft-feedback-discard'),'hidden',!feedback||!(state?.pending||pageHasEdits()));
}
function send(command, mutation=false) {
 if(closing)return false;
 const outputCommand=['apply_fields','set_field','asset','lcd_add_temperature','lcd_bind_sensor'].includes(command.op);
 const replacesReadings=view==='lcd'&&command.op==='set_field'&&['sources','sources_json'].includes(command.key);
 if(view==='lcd'&&outputCommand&&!replacesReadings&&invalidLcdReadings())return false;
 if(outputPage(view)&&outputCommand&&
  (detachedOutputEdits() || fieldTarget(renderedOutputEditor)!==fieldTarget(state?.editor)))return false;
 const nativeCommand=['native_field','native_action'].includes(command.op);
 if(nativeCommand){const node={dataset:{[command.op==='native_field'?'nativeField':'nativeAction']:String(command.id)}};if(nativeControlDisabled(node))return false;const items=command.op==='native_field'?nativeFormForView().fields:nativeFormForView().actions;command.id=items.find(item=>String(item.id)===String(command.id)).id;}
 else if(mutation && busy() && !recoveryOperation(command.op)) return false;
 if((['open','save','save_profile_copy','export'].includes(command.op)&&(stagedDirty()||placementDirty()))
  ||(state?.installedProfile&&['save','save_profile_copy'].includes(command.op)&&state.editor?.dirty)){showDraftBlock(ui('Примените или отмените незавершённый ввод перед сохранением профиля.','Apply or discard unfinished input before saving the profile.'));return false;}
 const stagedCommand=outputCommand||nativeCommand;
 const discardNative=nativeCommand&&['408','1812','1819','1107','1141'].includes(String(command.id));
 if(stagedCommand&&!discardNative){
  if(nativeCommand){
   command.fields=currentNativeStages();
   command.editor_fields=state.pending?[]:currentGenericStages().filter(item=>state.editor.fields.find(field=>field.key===item.key)?.enabled!==false);
  }else command.fields=currentGenericStages().filter(field=>!replacesReadings||field.key!==command.key);
 }
 if(['apply_scene','open','save','export'].includes(command.op))flushPreview(true);
 if(!window.ipc || typeof window.ipc.postMessage !== 'function') {showError(ui('Нет подключения к приложению Prismestra. Откройте интерфейс из нативного приложения.','Prismestra is disconnected. Open the editor from the application.'));return false;}
 try {
  const payload=JSON.stringify(command);
  if(payload.length>ipcMaxMessageBytes||ipcEncoder.encode(payload).length>ipcMaxMessageBytes){
   showError(ui('Слишком много данных для одной команды. Сократите введённый текст и нажмите «Применить» ещё раз.','This request is too large. Shorten the input and select Apply again.'),true,{allowRetry:false});
   return false;
  }
  window.ipc.postMessage(payload);
  if(mutation||command.op==='page')awaitingCommandAck=true;
  if(stagedCommand){
   const keys=discardNative?[...formStages].filter(([,record])=>record.page===view).map(([key])=>key)
    :nativeCommand?[...(command.fields||[]).map(item=>stageKey('native',item.id)),...(command.editor_fields||[]).map(item=>stageKey('generic',item.key))]
    :(command.fields||[]).map(item=>stageKey('generic',item.key));
   if(replacesReadings)keys.push(stageKey('generic',command.key));
   submittedStages=keys.filter(key=>formStages.has(key)).map(key=>[key,formStages.get(key).value]);
   if(nativeCommand&&!discardNative){
    for(const [key] of submittedStages)if(formStages.get(key)?.secret)formStages.delete(key);
    document.querySelectorAll('[data-native-kind="secret"]').forEach(input=>{if(!formStages.has(stageKey('native',input.dataset.nativeField)))input.value='';});
   }
  }
  if(mutation){commandPending=true;nativeAwaitingAck=nativeCommand||stagedCommand;syncControls();}
  return true;
 }catch(e){awaitingCommandAck=false;commandPending=false;showError(e.message);syncControls();return false;}
}
function finishConnectionSave(request) {
 if(!connectionSave||connectionSave.request!==request)return false;
 clearTimeout(connectionSave.timer);
 connectionSave=null;
 return true;
}
function rejectConnectionSave(request) {
 if(!finishConnectionSave(request))return false;
 awaitingCommandAck=false;commandPending=false;nativeAwaitingAck=false;submittedStages=[];
 return true;
}
function expireConnectionSave(request) {
 if(!rejectConnectionSave(request))return;
 showError(ui('Сохранение привязки не подтверждено. Переключение не запускалось. Нажмите «Применить», чтобы попробовать снова.','The binding save was not confirmed. Activation was not started. Select Apply to try again.'),true,{allowRetry:false});
 syncControls();
}
function syncControls(keepRetryFocus) {
 syncScheduleForecast();
 if(view==='devices'){
  const screen=screenBinding();
  const status=$('#screen-binding-status'), issue=$('#screen-binding-error');
  if(status){
   const text=screenBindingText(screen);
   setTextIfChanged(status,text);
   setBooleanIfChanged(status,'hidden',!text);
  }
  if(issue){
   const text=same(screen?.scope,screenBindingIssue?.scope)?screenBindingIssue?.text??'':'';
   setTextIfChanged(issue,text);
   setBooleanIfChanged(issue,'hidden',!text);
  }
 }else if(view==='sources'){syncSourceReading();syncSourceFeedback();}
 if(activeBrightnessDraft&&!sceneActivation?.activeBrightness&&!activeBrightnessMatches(activeBrightnessDraft))activeBrightnessDraft=null;
 syncDraftFeedback();
 const profileStatus=$('#profile-operation-status');
 if(profileStatus){
  const text=profileFileStatus();
  if(profileStatus.textContent!==text)profileStatus.textContent=text;
  profileStatus.hidden=!text;
 }
 const temperature=view==='lcd'?lcdTemperatureFor(state?.editor):null;
 const freshReading=$('#lcd-fresh-reading');
 if(freshReading?.options){
  const choices=temperature?.choices??[];
  for(const [index,choice] of choices.entries()){
   const option=freshReading.options[index+1];
   if(option?.value!==choice.key)continue;
   const label=lcdTemperatureLabel(choice);
   if(option.textContent!==label)option.textContent=label;
  }
 }
 document.querySelectorAll('[data-lcd-temperature]').forEach(node=>{
  const label=lcdAssignedTemperature(temperature,node.dataset.lcdTemperature);
  if(node.textContent!==label)node.textContent=label;
 });
 syncLcdPlacement();
 document.querySelectorAll('[data-mutation]').forEach(node=>{
  const disabled=controlDisabled(node) || (view==='lcd'&&node.dataset.field==='add_source'&&invalidLcdReadings());
  // Keep the row focusable across the command acknowledgement and list updates.
  if(node.dataset.deviceId!==undefined||node.dataset.apply!==undefined||node.dataset.placementTransform!==undefined||node.id==='ui-language')setAttributeIfChanged(node,'aria-disabled',String(disabled));
  else setBooleanIfChanged(node,'disabled',disabled);
 });
 document.querySelectorAll('[data-native-control]').forEach(node=>node.disabled=nativeControlDisabled(node));
 const copyOutput=$('[data-copy-output]');if(copyOutput)copyOutput.disabled=closing||!!pendingView||commandPending;
 if(recoveryJournal){
  if(state?.recoveryJournal!==true||recoveryJournal.profile!==state.profileRevision)closeRecoveryJournal();
  else if(!same(recoveryJournal.scope,recoveryJournalScope()))requestRecoveryJournal();
 }
 document.querySelectorAll('[data-local-discard]').forEach(node=>{node.hidden=!currentPageStaged();node.disabled=closing||commandPending;});
 const masterBrightness=$('#master-brightness');
 setBooleanIfChanged(masterBrightness,'disabled',busy()||!activeBrightnessAvailable()||placementDirty());
 setAttributeIfChanged(masterBrightness,'aria-label',ui('Яркость активной сцены','Active scene brightness'));
 const footerApply=$('#footer-apply');
 const command=footerCommand();
 setTextIfChanged(footerApply,ui('Применить','Apply'));
 const formApply=command&&(view==='devices'?ui('Применить изменения устройств','Apply device changes'):
  view==='sources'?ui('Применить правки источника','Apply source changes'):null);
 if(formApply)setAttributeIfChanged(footerApply,'aria-label',formApply);
 else if(footerApply.hasAttribute('aria-label'))footerApply.removeAttribute('aria-label');
 setAttributeIfChanged(footerApply,'title',command?.op==='apply_document'?ui('Применить раскладку RGB','Apply RGB layout'):
  command?.op==='apply_active_brightness'?ui('Применить яркость активной сцены','Apply active scene brightness'):
  command?.op==='apply_scene'?ui('Применить сцену','Apply scene'):
  ui('Применить изменения в открытом разделе','Apply changes on this page'));
 setBooleanIfChanged(footerApply,'disabled',!command);
 if(view==='devices')syncDeviceEnabledFeedback();
 const languageStatus=$('#ui-language-status');
 if(view==='settings'&&state&&languageStatus){
  const text=languagePreferenceStatus();
  if(languageStatus.textContent!==text)languageStatus.textContent=text;
 }
 const startup=$('#sign-in-startup');
 if(startup&&view==='settings')startup.disabled=busy()||!!settingsInFlight||state?.signInStartup?.pending||typeof state?.signInStartup?.enabled!=='boolean';
 const play=$('#play');
 setBooleanIfChanged(play,'disabled',busy());
 const light=!!(state?.groups?.pc||state?.groups?.door);
 setTextIfChanged(play,light?ui('Выключить свет','Turn lights off'):ui('Включить свет','Turn lights on'));
 const activeScene=state?.library.find(entry=>entry.id===state.activeSceneId);
 setTextIfChanged($('#player-name'),activeScene?sceneLabel(activeScene):state?effectLabel(state.scene.effect):'Prismestra');
 const startupStatus=english?englishStartupStatus.get(state?.startupStatus):null;
 const playerStatus=$('#player-status');
 const runtimeStatus=state?.status==='Сцена изменена и ещё не сохранена.'?'':state?.status;
 const profileRepair=state?.startupStatus==='profileNeedsAttention'?runtimeStatusText(runtimeStatus):'';
 const repairNotice=$('#startup-profile-repair');
 setTextIfChanged(repairNotice,profileRepair);
 setBooleanIfChanged(repairNotice,'hidden',!profileRepair);
 const statusText=syncSceneUndo()||(profileRepair?ui('Предпросмотр','Preview'):
  startupStatus||runtimeStatusText(runtimeStatus)||(state?'':ui('Подключение к приложению…','Connecting to the app…')));
 setTextIfChanged(playerStatus,statusText);
 setAttributeIfChanged(playerStatus,'title',statusText);
 const runtimeDetail=$('#native-runtime-detail');
 if(runtimeDetail){
  const detail=state?.detail||'';
  runtimeDetail.textContent=outputDetail(detail);
  if(english&&outputPage(view))runtimeDetail.title=detail.startsWith('Предпросмотр недоступен: ')?detail:'';
 }
 const diagnostics=$('#native-runtime-diagnostics');if(diagnostics)diagnostics.hidden=!state?.detail;
 if(sceneActivation?.id)syncSceneActivation(sceneActivation.id,sceneActivation);
 const editorLamp=$('#editor-lamp-status');
 if(editorLamp){
  const message=sceneActivation?.editor && sceneActivation.id===selectedId &&
   same(sceneActivation.scene,draft) ? sceneActivation.lampMessage||'' : '';
  if(editorLamp.textContent!==message)editorLamp.textContent=message;
 }
 const audioSource=$('#scene-audio-source');
 if(audioSource)audioSource.textContent=state?.native
  ? state.audioError&&audioEffects.has(state.scene.effect)?ui('Системный звук недоступен. Повторяю подключение.','System audio is unavailable. Reconnecting.')
   : ui('Источник — звук, который воспроизводит Windows. Данные появляются после применения при включённом RGB.','Uses audio playing in Windows after applying the scene with RGB enabled.')
  : ui('Системный звук доступен в профиле с локальным RGB-подключением.','System audio is available with a local RGB connection.');
 const reactiveSource=$('#scene-reactive-source');
 if(reactiveSource&&state&&draft){
  const kind=reactiveEffects.get(draft.effect);
  const hints={
   keys:ui('Источник — нажатия клавиш. Для подсветки используются позиции клавиш полноразмерной ANSI-клавиатуры.','Uses keystrokes to light up positions on a full-size ANSI keyboard.'),
   camera:ui('После применения используется первая камера в списке Windows.','Uses the first camera listed in Windows after applying the scene.'),
   game:ui('После применения ожидаются события CS2, Dota 2 или локального адаптера игры.','Waits for events from CS2, Dota 2, or a local game adapter after applying the scene.'),
   external:draft.effect==='media_ambience'
    ?ui('Источник — текущий проигрыватель Windows с обложкой или данные локального адаптера.','Uses the active Windows media player with cover art, or a local adapter.')
    :ui('После применения ожидаются данные от подключённого локального источника.','Waits for data from the connected local source after applying the scene.')
  };
  reactiveSource.textContent=!state.native?ui('Подключите локальный профиль RGB.','Connect a local RGB profile.'):
   state.reactiveError&&reactiveEffects.get(state.scene.effect)===kind?state.reactiveError:
   hints[kind]??'';
 }
 syncOutputStatuses();
 syncUnavailableOutputHelp();
 syncOutputRetries(keepRetryFocus);
 const discoveryHelp=$('#startup-discovery-help');
 if(discoveryHelp)discoveryHelp.hidden=state?.startupDiscoveryUnknownController!==true||searchingEmptyProfile();
 const emptySearch=$('#startup-empty-search');
 if(emptySearch){
  const result=!state?.devices.length&&!state?.deviceCandidates?.length ? state?.startupEmptySearchResult : null;
  const message=searchingEmptyProfile()
   ? ui('Ищем поддерживаемые устройства. Подходящее устройство настроится автоматически.',
     'Looking for supported devices. Eligible devices will be set up automatically.')
   :result==='continuing'?ui('Поддерживаемые устройства пока не найдены. Автопоиск продолжится в фоне.','No supported devices found yet. Automatic discovery will continue in the background.')
   :result==='complete'?ui('Автопоиск завершён. Поддерживаемые устройства не найдены.','Automatic discovery finished. No supported devices found.')
   :view==='devices'&&startupSearching(state?.startupStatus)&&!state?.deviceCandidates?.length
    ?ui('Ищем поддерживаемые устройства…','Looking for supported devices…')
    :view==='devices'&&state?.startupStatus==='noNewDevices'
     ?ui('Новых устройств не найдено.','No new devices found.'):'';
  setBooleanIfChanged(emptySearch,'hidden',!message);
  setTextIfChanged(emptySearch,message);
 }
 setTextIfChanged($('#save-status'),busy()&&state?ui('Выполняется…','Working…'):state?.dirty?ui('Профиль изменён','Profile modified'):ui('Локальный профиль','Local profile'));
 const brightness=activeBrightnessDraft?.brightness??state?.scene.brightness;
 if(brightness!==undefined){
  masterBrightness.value=brightness;
  setTextIfChanged($('#master-value'),brightness+'%');
 }
 if(editorOutputInspection&&!inspectingEditorOutputs())editorOutputInspection=null;
 if(libraryReturn&&libraryReturn.profile!==state?.profileRevision)libraryReturn=null;
 const draftReturn=$('#return-editor-output-draft');
 if(draftReturn)setBooleanIfChanged(draftReturn,'hidden',!inspectingEditorOutputs());
 if(editorSceneResult&&(!same(editorSceneResult.scene,draft)||
   (Object.hasOwn(editorSceneResult,'profile')&&editorSceneResult.profile!==state?.profileRevision)))editorSceneResult=null;
 const status=$('.scene-status');
 if(status){
  const message=sceneActivation?.editor&&sceneActivation.pending?ui('Применяем сцену…','Applying the scene…'):
   editorSceneResult?.message??(changed()?ui('Изменения ещё не применены','Changes not yet applied'):
   sourceNeedsApply()?ui('Для источника нужно применить сцену','Apply the scene to use this source'):
   ui('Черновик совпадает с активной сценой','Draft matches the active scene'));
  if(status.textContent!==message)status.textContent=message;
  const check=$('#editor-output-devices');
  if(check)setBooleanIfChanged(check,'hidden',!state?.native||editorSceneResult?.output!=='no_active_rgb');
  const details=$('#editor-scene-error-details');
  if(details){
   const detail=editorSceneResult?.detail??'';
   setBooleanIfChanged(details,'hidden',!detail);
   setTextIfChanged($('#editor-scene-error-text'),detail);
  }
 }
 paintFooterPreview();
 if(state?.error&&!draftAction&&state.error!==draftFeedback?.problem&&
    !(deviceEnabledApplying&&same(deviceEnabledApplying,deviceEnabledEdit())))showRuntimeError(state.error,true);
}
function palette(scene) {
 if(!sceneUsesPalette(scene))return '';
 return `<div class="palette-art" aria-label="${ui('Палитра сцены','Scene palette')}">${scene.colors.map(c=>`<span style="background:${hex(c)}"></span>`).join('')}</div>`;
}
function sceneFileAction() {
 return window.sceneFile&&draft?action(ui('Файл сцены','Scene file'),'scene-file',false,'id="scene-file-launch"'):'';
}
function heading(title,description,actions='') {
 return `<div class="page-heading"><div><h1>${esc(title)}</h1><p>${esc(description)}</p></div><div class="heading-actions">${actions}${view==='library'?sceneFileAction():''}</div></div>`;
}
function action(label,code,primary=false,extra='') {return `<button class="button ${primary?'primary':''}" data-action="${code}" data-mutation ${disabled()} ${extra}>${label}</button>`;}
function searchText(text) {
 return text.normalize('NFC').toLowerCase().replaceAll('ё','е');
}
function renderLibrary() {
 const lcdOnly=state.devices.length>0&&state.devices.every(device=>device.role==='lcd');
 const words=searchText(search).match(/[\p{L}\p{N}]+/gu)??[];
 const library=state.library.filter(item=>!item.seededCurrent||!state.library.some(saved=>
  saved.id!==item.id&&!saved.builtIn&&!saved.seededCurrent&&same(saved.scene,item.scene)));
 const matching=library.filter(item=>same(item.scene,state.scene));
 const appliedHere=sceneActivation?.applied&&sceneActivation.profileRevision===state.profileRevision
  ? matching.find(item=>item.id===sceneActivation.id&&same(item.scene,sceneActivation.scene)) : null;
 const inferredActive=appliedHere?.id??matching.find(item=>item.id!=='current'&&!item.builtIn)?.id??matching[0]?.id;
 const activeId=Object.hasOwn(state,'activeSceneId')
  ? state.activeSceneId==='current'&&!library.some(item=>item.id==='current')?inferredActive:state.activeSceneId
  : inferredActive;
 const available=new Set(library.map(item=>item.scene.effect));
 const list=library.filter(item=>{
  const effect=item.scene.effect;
  if(libraryEffect&&effect!==libraryEffect)return false;
  if(!words.length)return true;
  const searchable=searchText(`${sceneLabel(item)}\n${item.name}\n${effectLabel(effect)}\n${effect}`);
  return words.every(word=>searchable.includes(word));
 });
 const effectIds=[...Object.keys(effects).filter(id=>available.has(id)),...Array.from(available).filter(id=>!Object.hasOwn(effects,id))];
 const options=effectIds.map(id=>effectOption(id,libraryEffect)).join('');
 const cards=list.slice(0,libraryLimit).map(item=>`<article class="scene-card ${item.id===activeId?'selected':''}">
   <div class="art-wrap"><button class="scene-preview" data-preview="${esc(item.id)}" aria-label="${ui('Открыть в редакторе','Open in editor')}: ${esc(sceneLabel(item))}">
    ${item.preview?`<canvas data-library-preview="${esc(item.id)}" aria-hidden="true"></canvas>`:palette(item.scene)}
    <span class="scene-preview-label">${ui('Открыть в редакторе','Open in editor')}</span>
   </button></div>
   <div class="scene-body"><div class="scene-title"><h2>${esc(sceneLabel(item))}</h2><small class="muted">${item.id===activeId?ui('Активна · ','Active · '):''}${item.builtIn?ui('Шаблон · ','Preset · '):''}${esc(effectLabel(item.scene.effect))}${item.audioDemo?ui(' · Тестовый сигнал',' · Test signal'):''}</small></div>
    <div class="card-actions"><button class="button primary" data-apply="${esc(item.id)}" aria-label="${ui('Применить сцену','Apply scene')}: ${esc(sceneLabel(item))}" aria-disabled="${!!busy()}" data-mutation>${ui('Применить сцену','Apply scene')}</button>
     <button class="icon-button" data-edit="${esc(item.id)}" aria-label="${ui('Редактировать','Edit')}: ${esc(sceneLabel(item))}" title="${ui('Редактировать','Edit')}" data-mutation ${disabled()}>${icon('edit')}</button>
     ${item.builtIn?'':`<button class="icon-button" data-remove="${esc(item.id)}" aria-label="${ui('Удалить','Delete')}: ${esc(sceneLabel(item))}" data-mutation ${disabled()}>${icon('trash')}</button>`}
    </div>
    ${sceneLampButton(item)}
    <div id="scene-activation-${esc(item.id)}" class="scene-activation-status" role="status" aria-atomic="true"></div>
    <button id="scene-devices-${esc(item.id)}" class="button scene-devices" data-view="devices" hidden>${ui('Проверить устройства','Check devices')}</button>
   </div>
  </article>`).join('');
 const description=lcdOnly
  ? ui('В профиле только LCD. Фон и показания температуры настраиваются отдельно от RGB-сцен.','This profile has only LCD outputs. Set the background and temperatures separately from RGB scenes.')
  : ui('Сцены сохраняют параметры RGB. Устройства и LCD сохраняются в профиле.','Scenes store RGB settings. Devices and LCDs belong to the profile.');
 const showStartupSearch=!state.devices.length&&state.startupDiscoveryRetry;
 const outputAction=lcdOnly?pageButton('lcd',ui('Настроить LCD','Set up LCD'),true):showStartupSearch?startupDiscoveryAction():'';
 return heading(pages.library,description,outputAction+action(icon('plus')+' '+ui('Новая сцена','New scene'),'new',!lcdOnly&&!showStartupSearch))+startupSearchSummary+`
  ${library.length?`<div class="toolbar">
   <select id="library-effect" aria-label="${ui('Тип эффекта','Effect type')}"><option value="">${ui('Все эффекты','All effects')}</option>${options}</select>
   <output class="muted" aria-live="polite">${ui('Показано','Showing')} ${Math.min(libraryLimit,list.length)} ${ui('из','of')} ${list.length}</output>
   <label class="search"><input id="search" placeholder="${ui('Название сцены или эффект','Scene name or effect')}" aria-label="${ui('Поиск по названию сцены или эффекту','Search by scene name or effect')}" value="${esc(search)}"></label>
  </div>`:''}
  <div class="library-grid">${cards||(library.length
   ?`<div class="empty"><h2>${ui('Сцен не найдено','No scenes found')}</h2><p>${ui('Измените запрос или выберите другой тип эффекта.','Change your search or select another effect type.')}</p><button class="button" data-action="clear-library-filter">${ui('Сбросить фильтр','Clear filter')}</button></div>`
   :`<div class="empty"><h2>${ui('Библиотека пуста','Your library is empty')}</h2><p>${window.sceneFile?ui('Создайте сцену или откройте файл сцены.','Create a scene or open a scene file.'):ui('Создайте свою первую сцену.','Create your first scene.')}</p></div>`)}</div>
  ${list.length>libraryLimit?`<button class="button" id="library-more">${ui('Показать ещё','Show more')}</button>`:''}`;
}
function range(key,label,min,max,step=1,suffix='') {
 const value=key.startsWith('noise.')?draft.noise[key.slice(6)]:draft[key];
 return `<div class="control-block"><label class="control-label" for="param-${key}"><span>${label}</span><output id="value-${key}">${value}${suffix}</output></label><input id="param-${key}" type="range" data-param="${key}" data-suffix="${suffix}" min="${min}" max="${max}" step="${step}" value="${value}" data-mutation ${disabled()}></div>`;
}
function sceneUsesPalette(scene) {
 return scene && !directEffects.has(scene.effect) && scene.effect!=='rainbow_wave' &&
  (scene.effect!=='noise_map'||scene.noise_palette==='custom');
}
function patternScale() {
 if(audioEffects.has(draft.effect)||contextEffects.has(draft.effect))return '';
 const source=reactiveEffects.get(draft.effect);
 if(source&&source!=='keys')return '';
 if(draft.effect==='noise_map'||draft.effect==='breathing')return '';
 return range('rainbow_width',draft.effect==='rainbow_wave'?ui('Ширина волны','Wave width'):'Масштаб рисунка',1,50);
}
function sceneSourceControls() {
 if(audioEffects.has(draft.effect))return '<p class="muted" id="scene-audio-source"></p>';
 const source=reactiveEffects.get(draft.effect);
 if(source){
  const exportButtons=state?.native?source==='game'
   ?action(ui('Сохранить настройку CS2','Export CS2 setup'),'export-cs2')+action(ui('Сохранить настройку Dota 2','Export Dota 2 setup'),'export-dota2')+action(ui('Сохранить адрес и ключ','Export address and key'),'export-event-source')
   :source==='external'?action(ui('Сохранить адрес и ключ','Export address and key'),'export-event-source'):'':'';
  const cadence=['game_resources','game_round','weather_scene'].includes(draft.effect)?range('speed',ui('Скорость','Speed'),1,100):'';
  return '<p class="muted" id="scene-reactive-source"></p>'+exportButtons+cadence;
 }
 if(draft.effect==='day_night')return `<p class="muted">${ui('Источник — местное время с часовым поясом из расписания.','Uses local time in the schedule time zone.')}</p>`;
 if(draft.effect==='thermal_tint'||draft.effect==='thermal_gauge')return `<p class="muted">${ui('Источник — самая высокая свежая температура из настроенных источников.','Uses the highest recent temperature from the configured sources.')}</p>`;
 const speed=range('speed',ui('Скорость','Speed'),draft.effect==='breathing'?10:1,draft.effect==='breathing'?200:100);
 return draft.effect==='cpu_pulse'?`<p class="muted">${ui('Источник — загрузка CPU в подключённом профиле.','Uses CPU load from the connected profile.')}</p>`+speed:speed;
}
let palettePosition=0;
function paletteIndex() {return Math.min(palettePosition,draft.colors.length-1);}
function palettePositionLabel(color,index) {return `${index+1} · ${hex(color)}`;}
function paletteOrderMarkup() {
 palettePosition=paletteIndex();
 if(!sceneUsesPalette(draft))return '';
 const options=draft.colors.map((color,i)=>
  `<option value="${i}" ${i===palettePosition?'selected':''}>${palettePositionLabel(color,i)}</option>`
 ).join('');
 return `<div class="native-palette-order">
   <div class="native-field">
     <label for="palette-position">${ui('Позиция цвета','Color position')}</label>
     <select id="palette-position" data-mutation ${disabled()}>${options}</select>
   </div>
   <div class="native-palette-order-actions" role="group" aria-label="${ui('Порядок цветов','Color order')}">
     ${action(ui('Вставить после','Insert after'),'insert-palette-color',false,`title="${ui('Вставить копию выбранного цвета','Insert a copy of the selected color')}"`)}
     ${action(ui('← Раньше','← Earlier'),'move-palette-earlier')}
     ${action(ui('Позже →','Later →'),'move-palette-later')}
   </div>
 </div>`;
}
function reorderPalette(actionCode) {
 if(!sceneUsesPalette(draft)||busy())return;
 const index=paletteIndex();
 if(actionCode==='insert-palette-color'){
  if(draft.colors.length>=8)return;
  palettePosition=index+1;
  draft.colors.splice(palettePosition,0,draft.colors[index]);
  render();
  $(`#palette-color-${palettePosition}`)?.focus();
 }else{
  const direction=actionCode==='move-palette-earlier'?-1:1;
  const target=index+direction;
  if(target<0||target>=draft.colors.length)return;
  [draft.colors[index],draft.colors[target]]=[draft.colors[target],draft.colors[index]];
  palettePosition=target;
  if(target+direction<0||target+direction>=draft.colors.length)$('#palette-position')?.focus();
  render();
 }
 requestPreview();
}
function canOpenSceneLamp(entry) {
 return entry&&!entry.builtIn&&(state?.native||entry.aliceLampStale);
}
function sceneLampButton(entry) {
 if(!canOpenSceneLamp(entry))return '';
 const label=entry.aliceLampStale?ui('Привязка лампы устарела','Lamp binding needs review')
  :entry.aliceLamp?ui('Лампа · ','Lamp · ')+entry.aliceLamp.label:ui('Добавить лампу','Add a lamp');
 return `<button class="button" data-alice-scene="${esc(entry.id)}" data-mutation ${disabled()} aria-label="${esc(`${label}: ${sceneLabel(entry)}`)}">${esc(label)}</button>`;
}
function renderScene() {
 const saved=selectedId&&state.library.find(item=>item.id===selectedId);
 const lamp=sceneLampButton(saved);
 const lampHint=state.native&&!lamp?`<p class="parameter-note">${ui('Сохраните сцену в библиотеку, чтобы привязать лампу Алисы.','Save the scene to your library to link an Alice light.')}</p>`:'';
 const more=`<details id="scene-more"${sceneMoreOpen?' open':''}>
  <summary id="scene-more-trigger">${ui('Ещё','More')}</summary>
  <div class="scene-more-actions">
   ${action(ui('Создать копию сцены','Make a scene copy'),'clone')}
   ${selectedId?action(ui('Переименовать в библиотеке','Rename in library'),'rename'):''}
   ${sceneFileAction()}${lamp}${lampHint}
  </div>
 </details>`;
 const objects=placementDevices();
 if(!objects.some(object=>object.id===placementSelection))placementSelection=objects[0]?.id??null;
 const effectIds=Object.keys(effects);
 if(!Object.hasOwn(effects,draft.effect))effectIds.unshift(draft.effect);
 return heading(draftDisplayName,ui('Черновик сцены','Scene draft'),
  action(ui('Сохранить в библиотеку','Save to library'),'save-scene')+more)+`
   <div class="scene-result">
    <p class="scene-status" role="status" aria-atomic="true"></p>
    ${action(ui('Проверить устройства','Check devices'),'check-editor-outputs',false,'id="editor-output-devices" hidden')}
    <details id="editor-scene-error-details" hidden>
     <summary>${ui('Технические подробности','Technical details')}</summary>
     <p id="editor-scene-error-text"></p>
    </details>
   </div>
  <p id="editor-lamp-status" class="scene-activation-status" role="status"></p>
  <div class="editor-layout${placementOpen?' placement-editing':''}">
   <section class="preview-panel" aria-label="${ui('Предпросмотр','Preview')}">
    <div class="stage">
     <canvas id="stage" aria-label="${ui('Предпросмотр черновика сцены','Scene draft preview')}"></canvas>
     ${renderPlacementObjects()}
    </div>
    ${renderPlacementControls(objects)}
    <p class="preview-description">${ui('Переключатели ниже управляют передачей на подсветку и LCD.','The switches below control lighting and LCD output.')}</p>
    <div class="native-field"><label for="scene-effect">${ui('Эффект','Effect')}</label>
     <select id="scene-effect" data-mutation ${disabled()}>${effectIds.map(id=>effectOption(id,draft.effect)).join('')}</select>
    </div>
    <div class="parameter-panel" style="margin-top:20px"><h2>${ui('Выходы','Outputs')}</h2>
     <label class="native-group"><input type="checkbox" data-group="pc" ${state.groups.pc?'checked':''} data-mutation ${disabled()}> ${ui('Основной свет · RGB и LCD','Primary lighting · RGB and LCD')}</label>
     <label class="native-group"><input type="checkbox" data-group="door" ${state.groups.door?'checked':''} data-mutation ${disabled()}> ${ui('Дополнительный свет','Secondary lighting')}</label>
     <button class="button" data-view="devices">${ui('Устройства и свойства','Devices and properties')}</button>
    </div>
   </section>
   <aside class="parameter-panel" id="scene-parameters" aria-label="${ui('Параметры сцены','Scene parameters')}">
    ${range('brightness',ui('Яркость черновика','Draft brightness'),0,100,1,'%')}
    ${objects.length?renderPlacementPicker(objects):''}
    ${renderDeviceLookPanel(objects)}
    <div id="scene-effect-parameters">${sceneParameters()}</div>
   </aside>
  </div>`;
}
function deviceLabel(device,devices) {
 const ids=[...new Set(devices.filter(item=>item.label===device.label).map(item=>item.id))].sort();
 return ids.length>1 ? `${device.label} · ${ids.indexOf(device.id)+1}` : device.label;
}
function placementDevices() {
 const mapped=state.canvasPlacement?.objects??[];
 return [...mapped,...(state.draftDevices??state.devices??[]).filter(device=>device.role==='canvas'
  && !mapped.some(object=>object.id===device.id))];
}
function placementLabel(object) {
 return deviceLabel(object,[...placementDevices(),...(state.draftDevices??state.devices)]);
}
function renderPlacementObjects() {
 if(!placementOpen||!state.draftMapRevision||!state.canvasPlacement)return '';
 const {width,height,objects}=state.canvasPlacement;
 const markers=objects.filter(object=>object.bounds).map(object=>{
  const {id,bounds:[x,y,right,bottom]}=object;
  const name=esc(placementLabel(object));
  const left=(x+right+1)*50/width;
  const top=(y+bottom+1)*50/height;
  return `<button type="button" class="placement-object" id="placement-${esc(id)}" data-placement-device="${esc(id)}" aria-pressed="${id===placementSelection}" aria-describedby="placement-help" aria-label="${name}" style="left:${left}%;top:${top}%"></button>`;
 }).join('');
 const corners=[
  ['nw',ui('Верхний левый угол','Top left corner')],
  ['ne',ui('Верхний правый угол','Top right corner')],
  ['sw',ui('Нижний левый угол','Bottom left corner')],
  ['se',ui('Нижний правый угол','Bottom right corner')],
 ].map(([corner,label])=>`<button type="button" class="placement-handle" id="placement-${corner}"
  data-placement-corner="${corner}" aria-label="${label} · ${ui('Масштаб','Scale')}" aria-describedby="placement-help" hidden></button>`).join('');
 return '<canvas id="placement-leds" aria-hidden="true"></canvas>'+markers+
  `<button type="button" id="placement-frame" aria-label="${ui('Переместить выбранное устройство','Move selected device')}" aria-describedby="placement-help" hidden></button>${corners}`;
}
function renderPlacementPicker(objects) {
 return `<label class="native-field placement-picker" for="placement-picker">${ui('RGB-устройство','RGB device')}
  <select id="placement-picker">${objects.map(object=>`<option value="${esc(object.id)}" ${object.id===placementSelection?'selected':''}>${esc(placementLabel(object))}</option>`).join('')}</select>
 </label>`;
}
function renderPlacementControls(objects) {
 if(!objects.length)return '';
 if(!placementOpen)return action(ui('Разместить RGB','Position RGB devices'),'open-placement',false,'id="open-placement"');
 const transforms=placementCanPreview()?[
  ['shrink',ui('Уменьшить масштаб','Scale down')],
  ['grow',ui('Увеличить масштаб','Scale up')],
  ['rotate-left',ui('Повернуть влево на 90°','Rotate left 90°')],
  ['rotate-right',ui('Повернуть вправо на 90°','Rotate right 90°')],
 ].map(([kind,label])=>`<button type="button" class="button" id="placement-${kind}" data-mutation
  data-action="transform-placement" data-placement-transform="${kind}">${label}</button>`).join(''):'';
 return `<div class="placement-actions" aria-label="${ui('Раскладка RGB','RGB layout')}">
  <button type="button" id="focus-placement" class="button" data-action="focus-placement" ${selectedPlacement()?.bounds?'':'disabled'}>${ui('К устройству','Go to device')}</button>
  <span id="placement-size"></span>
  ${transforms?`<div class="placement-transforms" role="group" aria-label="${ui('Масштаб и поворот RGB','RGB scale and rotation')}">${transforms}</div>`:''}
  <p id="placement-help" role="status">${placementHelp()}</p>
  <span role="status">${placementDirty()?(applyNeeded()
   ? ui('Черновик раскладки. Кнопка «Применить» внизу сначала сохранит раскладку.','Layout draft. Apply at the bottom commits the layout first.')
   : ui('Черновик раскладки','Layout draft')):''}</span>
  ${action(ui('Отменить правки','Discard changes'),'revert-document')}
 </div>`;
}
function renderDeviceLookPanel(objects) {
 return objects.length&&state.sceneDeviceLooks===true
  ? `<details id="device-look-details" class="parameter-panel device-look" ${deviceLookOpen?'open':''}>
   <summary id="device-look-title">${ui('Вид устройства','Device appearance')}</summary><div id="device-look-panel">${renderDeviceLook()}</div>
  </details>`:'';
}
function currentDeviceLook() {
 const looks=draft?.device_looks;
 return looks&&Object.hasOwn(looks,placementSelection)?looks[placementSelection]:{};
}
function deviceLookAvailable() {
 return view==='editor'&&state?.sceneDeviceLooks===true&&!!selectedPlacement()?.bounds;
}
function deviceLookEffectOptions() {
 return state?.effects?.filter(effect=>effect.perDevice===true)??[];
}
function deviceLookUsesColors(effect) {
 return sceneUsesPalette({...draft,effect,noise_palette:'custom'});
}
function renderDeviceLook() {
 const object=selectedPlacement();
 if(!object?.bounds)return `<p class="parameter-note">${ui('Выберите RGB-устройство с LED-раскладкой.','Select an RGB device with an LED layout.')}</p>`;
 const look=currentDeviceLook();
 const availableEffects=deviceLookEffectOptions();
 const effective=look.effect??draft.effect;
 const colors=look.colors;
 const canUseColors=deviceLookUsesColors(effective);
 const palette=colors?.map((color,index)=>`<div class="native-palette-item">
  <label class="color-control"><input type="color" id="device-look-color-${index}" data-device-look-color="${index}" value="${hex(color)}"
   aria-label="${ui('Цвет устройства','Device color')} ${index+1}" data-mutation ${disabled()}></label>
  <button type="button" class="icon-button" id="device-look-remove-${index}" data-action="device-look-remove-color" data-index="${index}"
   data-mutation ${colors.length===1?'disabled':disabled()} aria-label="${ui('Удалить цвет','Remove color')} ${index+1}">×</button></div>`).join('')??'';
 const paletteActions=canUseColors?(colors
  ? action(ui('Добавить цвет','Add color'),'device-look-add-color',false,`id="device-look-add" ${colors.length>=8?'disabled':''}`)
   +action(ui('Общая палитра','Use scene palette'),'device-look-inherit-colors',false,'id="device-look-inherit"')
  : action(ui('Своя палитра','Set a device palette'),'device-look-custom-colors',false,'id="device-look-custom"')):'';
 return `<label class="native-field" for="device-look-effect">${ui('Эффект устройства','Device effect')}
   <select id="device-look-effect" data-mutation ${disabled()}>
    <option value="" ${look.effect?'':'selected'}>${ui('Эффект сцены','Scene effect')} · ${esc(effectLabel(draft.effect))}</option>
    ${availableEffects.map(effect=>effectOption(effect.id,look.effect)).join('')}
   </select></label>
  ${canUseColors?(palette?`<div class="native-palette">${palette}</div>`:'')
    :`<p class="parameter-note">${ui('Этот эффект не использует палитру.','This effect does not use a palette.')}</p>`}
  <div class="device-look-actions">${paletteActions}${look.effect||colors
   ?action(ui('Вернуть вид сцены','Use scene appearance'),'device-look-reset',false,'id="device-look-reset"'):''}</div>`;
}
function refreshDeviceLook() {
 const panel=$('#device-look-panel');
 if(!panel||!state?.sceneDeviceLooks)return;
 const focus=document.activeElement;
 const restore=focus?.closest?.('#device-look-panel')?focusKey(focus):null;
 panel.innerHTML=renderDeviceLook();
 if(restore)restoreFocus($(restore)&&!$(restore).disabled?restore:'#device-look-effect');
}
function setDeviceLook(patch,refresh=true) {
 if(!deviceLookAvailable()||busy())return false;
 const {effect,colors}={...currentDeviceLook(),...patch};
 const look={...(effect?{effect}:{}),...(colors?{colors}:{})};
 if(same(look,currentDeviceLook()))return false;
 const looks={...draft.device_looks,[placementSelection]:look};
 if(!Object.keys(look).length)delete looks[placementSelection];
 const ids=Object.keys(looks).sort();
 if(ids.length)draft.device_looks=Object.fromEntries(ids.map(id=>[id,looks[id]]));
 else delete draft.device_looks;
 if(refresh)refreshDeviceLook();
 editDraft();
 return true;
}
function openPlacement() {
 if(busy()||!state.canvasPlacement)return;
 placementOpen=true;
 if(state.editor?.page==='devices'){render();return;}
 if(send({op:'page',page:'devices'},true))pendingView={previous:view,next:view};
 else placementOpen=false;
}
function movePlacement(device,revision,dx,dy) {
 if(!placementOpen||!revision||!(dx||dy)||busy())return;
 const {width,height,objects}=state.canvasPlacement;
 const bounds=objects.find(object=>object.id===device)?.bounds;
 if(!bounds)return;
 const [left,top,right,bottom]=bounds;
 const problem=left+dx<0||top+dy<0||right+dx>=width||bottom+dy>=height?'edge':null;
 showPlacementProblem(problem);
 if(!problem)return send({op:'move_canvas_device',device,revision,dx,dy},true);
}
function transformPlacement(kind) {
 const target={device:placementSelection,revision:state.draftMapRevision};
 if(kind==='rotate-left'||kind==='rotate-right'){
  send({op:'rotate_canvas_device',...target,quarter_turns:kind==='rotate-left'?-1:1},true);
 }else if(kind==='shrink'||kind==='grow'){
  scalePlacement(target,kind==='shrink'?80:125);
 }
}
function scalePlacement(target,percent) {
 const result=scaledPlacement(selectedPlacement().bounds,currentPlacementPreview().entries,percent,state.canvasPlacement);
 showPlacementProblem(result.problem);
 if(!result.problem&&percent!==100)send({op:'scale_canvas_device',...target,percent},true);
}
function selectPlacement(device) {
 if(device===placementSelection)return;
 placementSelection=device;
 const picker=$('#placement-picker');
 if(picker)picker.value=device;
 const focus=$('#focus-placement');
 if(focus)focus.disabled=!selectedPlacement()?.bounds;
 document.querySelectorAll('[data-placement-device]').forEach(node=>{
  if(node.dataset.placementDevice!==undefined)node.setAttribute('aria-pressed',String(node.dataset.placementDevice===device));
 });
 placementProblem=null;
 placementLastScalable=null;
 if(placementPreview?.pending&&placementPreview.pending.device!==device){
  clearTimeout(placementTimer);
  placementPreview.results.delete(placementPreview.pending.device);
  placementPreview.pending=null;
 }
 syncPlacementPreview();
 updatePlacementPreview();
 refreshDeviceLook();
}
function selectPlacementPoint(event) {
 if(!placementOpen||!placementPreview||placementPreview.revision!==state.draftMapRevision)return;
 const bounds=event.target.getBoundingClientRect();
 const {width,height}=state.canvasPlacement;
 const x=event.clientX-bounds.left,y=event.clientY-bounds.top;
 let distance=12**2,hit=null;
 for(const [id,preview] of placementPreview.results){
  for(const point of preview.entries){
   const next=((point.x+0.5)*bounds.width/width-x)**2+((point.y+0.5)*bounds.height/height-y)**2;
   if(next<distance){distance=next;hit=id;}
  }
 }
 if(hit!==null)selectPlacement(hit);
}
function syncPlacementPreview() {
 if(!placementOpen||!placementCanPreview()||!state.draftMapRevision){
  clearTimeout(placementTimer);
  placementPreview=null;
  return;
 }
 if(busy()||placementDrag)return;
 const revision=state.draftMapRevision;
 if(placementPreview?.revision!==revision||!same(placementPreview.scene,draft)){
  clearTimeout(placementTimer);
  placementPreview={revision,scene:clone(draft),results:new Map(),pending:null};
 }
 if(placementPreview.pending)return;
 const next=[selectedPlacement(),...state.canvasPlacement.objects].find(object=>object?.bounds&&!placementPreview.results.has(object.id));
 if(!next)return;
 placementPreview.results.set(next.id,{entries:[],availability:'pending'});
 requestPlacementPage(next.id,0);
}
function requestPlacementPage(device,offset) {
 const {revision,scene}=placementPreview;
 const request=++placementRequest;
 placementPreview.pending={device,request,offset};
 const unavailable=()=>receivePlacementPreview({device,revision,request,availability:'unavailable'});
 if(send({op:'preview_canvas_device',request,device,revision,offset,scene}))placementTimer=setTimeout(unavailable,2000);
 else unavailable();
}
function receivePlacementPreview(message) {
 const pending=placementPreview?.pending;
 if(!placementOpen||!pending||message.request!==pending.request||message.device!==pending.device||
  message.revision!==state.draftMapRevision||!same(placementPreview.scene,draft))return;
 clearTimeout(placementTimer);
 const result=placementPreview.results.get(message.device);
 const data=message.preview;
 if(message.availability==='ready'&&data?.offset===pending.offset&&Array.isArray(data.entries)&&data.entries.length>0&&
  Number.isInteger(data.total)&&data.total>0&&data.total<=65536&&(result.total===undefined||result.total===data.total)&&
  result.entries.length+data.entries.length<=data.total){
  result.total=data.total;
  result.entries.push(...data.entries);
  if(result.entries.length<data.total){
   requestPlacementPage(message.device,result.entries.length);
   return;
  }else result.availability='ready';
 }else {
  result.entries=[];
  result.availability='unavailable';
 }
 placementPreview.pending=null;
 syncPlacementPreview();
 updatePlacementPreview();
}
function updatePlacementPreview() {
 const help=$('#placement-help');
 if(help)help.textContent=placementHelp();
 syncControls();
 if(!placementDrag)paintPlacement();
}
function showPlacementProblem(problem) {
 if(placementProblem===problem)return;
 placementProblem=problem;
 const help=$('#placement-help');
 if(help)help.textContent=placementHelp();
}
function placementDelta(drag,clientX,clientY) {
 const dx=Math.round((clientX-drag.x)/drag.cellX);
 const dy=Math.round((clientY-drag.y)/drag.cellY);
 return {dx,dy,problem:dx<drag.minX||dx>drag.maxX||dy<drag.minY||dy>drag.maxY?'edge':null};
}
function scaledPlacement(bounds,entries,percent,{width,height}) {
 const [xmin,ymin,xmax,ymax]=bounds;
 const cx=xmin+xmax,cy=ymin+ymax;
 const occupied=new Map(),points=[];
 for(const point of entries){
  // Match transform_canvas_device: validate the unrounded coordinate, then round half up.
  const x=cx*100+(2*point.x-cx)*percent,y=cy*100+(2*point.y-cy)*percent;
  if(x<0||y<0||x>(width-1)*200||y>(height-1)*200)return {problem:'edge'};
  const nx=Math.floor((x+100)/200),ny=Math.floor((y+100)/200);
  const destination=ny*width+nx,source=point.y*width+point.x;
  if(occupied.has(destination)&&occupied.get(destination)!==source)return {problem:'overlap'};
  occupied.set(destination,source);
  points.push({...point,x:nx,y:ny});
 }
 const [left,top,right,bottom]=bounds.map((value,index)=>{
  const center=index%2?cy:cx;
  return Math.floor((center*100+(2*value-center)*percent+100)/200);
 });
 return {bounds:[left,top,right,bottom],entries:points,problem:null};
}
function placementGesture(drag,clientX,clientY) {
 if(!drag.corner)return placementDelta(drag,clientX,clientY);
 const x=(clientX-drag.x)/drag.cellX,y=(clientY-drag.y)/drag.cellY;
 const percent=Math.max(1,Math.min(800,Math.round(100*(1+(x*drag.vectorX+y*drag.vectorY)/(drag.vectorX**2+drag.vectorY**2)))));
 return {...scaledPlacement(drag.bounds,drag.entries,percent,drag.canvas),percent};
}
function sceneParameters() {
 const noise=draft.effect==='noise_map';
 return `${!sceneUsesPalette(draft)?'':`<div class="control-block"><div class="control-label">${ui('Палитра','Palette')} <small>${draft.colors.length} / 8</small></div><div class="native-palette">${draft.colors.map((c,i)=>`<div class="native-palette-item"><label class="color-control"><input type="color" id="palette-color-${i}" data-color="${i}" value="${hex(c)}" aria-label="${ui('Цвет','Color')} ${i+1}" data-mutation ${disabled()}></label><button class="icon-button" data-remove-color="${i}" data-mutation aria-label="${ui('Удалить цвет','Remove color')} ${i+1}" ${draft.colors.length===1?'disabled':disabled()}>×</button></div>`).join('')}<button class="icon-button" data-action="add-color" aria-label="${ui('Добавить цвет','Add color')}" data-mutation ${draft.colors.length>=8?'disabled':disabled()}>${icon('plus')}</button></div>${paletteOrderMarkup()}</div>`}${sceneSourceControls()}<details id="advanced-scene" ${advancedOpen?'open':''}><summary>${ui('Дополнительно','Advanced')}</summary>${range('fps',ui('Частота кадров','Frame rate'),1,144,1,' fps')}${range('temperature',ui('Температура','Temperature'),-100,100)}${range('tint',ui('Оттенок','Tint'),-100,100)}${patternScale()}${noise?`<div class="native-field control-block"><label for="noise-palette">${ui('Палитра шума','Noise palette')}</label><select id="noise-palette" data-scene-select="noise_palette" data-mutation ${disabled()}>${Object.entries({custom:ui('Своя палитра','Custom palette'),rainbow:ui('Радуга','Rainbow'),inverse_rainbow:ui('Обратная радуга','Reverse rainbow')}).map(([v,t])=>`<option value="${v}" ${draft.noise_palette===v?'selected':''}>${t}</option>`).join('')}</select></div>${range('noise.frequency',ui('Частота шума','Noise frequency'),0.0001,0.5,0.0001)}${range('noise.amplitude',ui('Амплитуда','Amplitude'),0.0001,5,0.0001)}${range('noise.lacunarity',ui('Лакунарность','Lacunarity'),0.0001,5,0.0001)}${range('noise.persistence',ui('Затухание','Falloff'),0.0001,5,0.0001)}${range('noise.octaves',ui('Октавы','Octaves'),1,20)}${range('noise.motion',ui('Направление движения','Motion direction'),0,3)}${range('noise.motion_speed',ui('Скорость движения','Motion speed'),0,99)}`:''}</details>`;
}
const deviceFieldLabels=new Map([
 ['name','Name'],['enabled','Enabled'],['rate','Refresh rate'],['group','Lighting group'],
 ['preset','Device family'],['role','Output mode'],['screen_source','Screen lighting source'],['layout_line','Arrange in a line'],
 ['layout_grid','Arrange in a grid'],['point','Move an LED'],['leds_line','LED count and layout'],
 ['replace_line','Replace device and layout'],['headers','LEDs per header'],['headers_line','Headers and layout'],
]);
const deviceFieldHints=new Map([
 ['name','Name in the profile.'],['enabled','Allows output when the device is connected.'],
 ['group','Devices in the same group can be turned on or off together.'],
 ['preset','To change the LED count, use Replace device and layout. The new family starts disabled.'],
 ['layout_line','x0,y0,x1,y1. Replaces the existing layout.'],
 ['layout_grid','x,y,width,height,columns,serpentine (true/false).'],
 ['point','index,x,y. LED indices start at zero.'],
 ['leds_line','count;x0,y0,x1,y1. Use a count supported by the driver.'],
 ['replace_line','preset_id;x0,y0,x1,y1. The new family starts disabled.'],
 ['headers','1–256,1–256. To change the total, use Headers and layout.'],
 ['headers_line','N,N;x0,y0,x1,y1. Replaces the existing layout.'],
]);
const deviceFieldChoices=new Map([
 ['enabled:true','Yes'],['enabled:false','No'],['group:pc','Primary lighting'],
 ['group:door','Secondary lighting'],['preset:current','Current'],
 ['role:canvas','Shared canvas'],['role:ambient','Screen lighting'],
 ['screen_source:','Choose a source…'],['screen_source:@scene_edges','Shared scene edges'],
]);
function deviceFieldHint(field) {
 if(view==='devices'&&field.key==='screen_source'){
  if(field.value==='@scene_edges')return ui('Подсветка повторяет края общей сцены без захвата монитора.',
   'The output follows shared scene edges without capturing the monitor.');
  return ui('Для захвата монитора примените его привязку в «Подключениях». Если источник новый, сначала примените параметры с выключенной подсветкой.',
   'To capture a monitor, apply its binding in Connections. For a new source, apply these settings with the output turned off first.');
 }
 if(!english||view!=='devices')return field.hint;
 if(field.key==='rate'){
  const type=state.draftDevices?.[state.editor.index]?.driver?.type;
  return ({
   home_assistant:'Home Assistant: one light, 1 Hz.',
   wled_ddp:'WLED: 1–60 Hz, up to 1 MB RGB/s per output.',
   open_rgb:'OpenRGB: 1–60 Hz. The limit depends on the controller.',
  })[type]??'1–144 Hz.';
 }
 if(field.key==='role'){
  const device=state.draftDevices?.[state.editor.index];
  return device?.driver?.type==='home_assistant'&&device.role==='ambient'
   ?'This Home Assistant light uses an older screen-lighting assignment.'
   :'Changing the output mode turns off the strip and removes its previous layout or assignment. Canvas mode creates a line.';
 }
 return deviceFieldHints.get(field.key)??field.hint;
}
const outputFieldText = {
 lcd: {
  enabled:['LCD playback','Turns on LCD output. Choose a background, enable temperature readings, or use both.'],
  media:['LCD background','Choose an image or animation up to 32 MiB. Clear this field for temperatures on a black background.'],
  rotation:['Rotation, °','Rotates the display while keeping the temperature panel readable.'],
  overlay:['Temperature panel','Enable this panel, then add a reading to display it on the LCD.'],
  gauge_style:['Gauge style','The scale, bar and flame change with the temperature.'],
  card_position:['Card position','Enter X (0–292) and Y (0–404), separated by a comma. Leave blank for the default position.'],
  font:['Panel font','Choose a TTF or OTF file up to 8 MiB. The built-in font is used by default.'],
  interval:['Reading rotation interval, s','How long each reading stays on screen before the next one. Enter 2–60 seconds.'],
  sources:['Readings and labels','Add a temperature source in Temperatures first.'],
  add_source:['Add a reading','Adds the selected source to the draft. Edit its display label in the list above.'],
 },
 ambient: {
  enabled:['Enabled','Turns the route and its lighting output on or off in the profile.'],
  source:['Source','Scene edges run clockwise from the top left and work without display capture.'],
  mode:['Mode','Match screen colors or use one average color.'],
  output_rate:['Output rate, Hz','1–144 Hz. The limit depends on the device.'],
  capture_rate:['Capture rate, Hz','1–144 Hz. Shared by outputs using this source.'],
  brightness:['Brightness, %','0–100%.'],
  smoothness:['Smoothing, %','0–100%. Higher values slow down color changes.'],
  reverse:['Reverse direction','Mirrors the horizontal LED mapping.'],
  gamma:['Gamma','0.1–4.'],
  saturation:['Saturation','0–3. Use 1 for the original saturation.'],
  kelvin:['White point, K','2000–10000 K. Use 6500 K for neutral white.'],
  gain_r:['Red channel','Multiplier from 0 to 2.'],
  gain_g:['Green channel','Multiplier from 0 to 2.'],
  gain_b:['Blue channel','Multiplier from 0 to 2.'],
  temperature:['Warm / cool','−100 to 100.'],
  tint:['Tint','−100 to 100.'],
  blur:['Blur','0–10.'],
  borders:['Detect black bars','Automatically excludes persistent black edges.'],
  threshold:['Black threshold, %','0–100%.'],
  stable:['Frames to confirm bars','1–200 frames.'],
  unknown:['Frames to reset bars','1–2000 frames when the image is entirely black.'],
  crop:['Crop','Enter x, y, width and height. Leave blank for the full screen. Shared by outputs using this source.'],
  stale:['Return to the base scene after signal loss, ms','100–60000 ms. The base scene plays until a fresh frame arrives.'],
 },
};
const outputChoiceText=new Map([
 ['enabled:true','Yes'],['enabled:false','No'],['overlay:true','Yes'],['overlay:false','No'],
 ['reverse:true','Yes'],['reverse:false','No'],['borders:true','Yes'],['borders:false','No'],
 ['gauge_style:reading','Number and icon'],['gauge_style:arc','Arc gauge'],
 ['gauge_style:bar','Bar gauge'],['gauge_style:flame','Flame height'],
 ['source:@scene_edges','Scene edges'],['mode:screen_copy','Match screen colors'],['mode:average','Average color'],
]);
const sourceChoicePlaceholder=new Map([
 ['Достигнут предел показателей','Reading limit reached'],
 ['Все источники добавлены','All sources added'],
 ['Выберите источник…','Choose a source…'],
]);
function outputField(page,field,sceneEdges) {
 const strings=english&&outputFieldText[page]?.[field.key];
 if(!strings)return field;
 const [label,defaultHint]=strings;
 const example=page==='lcd'&&field.key==='sources'&&field.hint?.match(/«([^»]+)»\.$/)?.[1];
 const hint=example?`Enter the source key, then its LCD label. Separate readings with semicolons. Example for this profile: “${example}”.`:
  sceneEdges&&field.key==='reverse'?'Reverses the direction along the entire perimeter.':defaultHint;
 let value=field.value;
 if(page==='lcd'&&field.file&&(field.key==='media'||field.key==='font')){
  value=value==='Встроенный'?'Built-in':value?.replace(/^Выбран · (?=[0-9a-f]{8}$)/,'Selected · ');
 }
 const choices=field.choices?.map(choice=>({
  ...choice,
  label:(field.key==='add_source'&&choice.value===''?sourceChoicePlaceholder.get(choice.label):
   outputChoiceText.get(field.key+':'+choice.value))??choice.label,
 }));
 return {...field,label,hint,value,choices};
}
function nativeProperties() {
 const editor=state.editor;
 if(!editor || editor.page!==view)return state.nativeAux?.page===view?renderNativeForm(state.nativeAux):`<div class="native-wait">${ui('Настройки загружаются…','Loading settings…')}</div>`;
 const aux=state.nativeAux?.page===view?state.nativeAux:null;
 const lcdActions=view==='lcd'&&aux?aux.actions.filter(item=>lcdDeviceActions.has(Number(item.id))):[];
 const management=lcdActions.length?`<div class="lcd-device-actions">${lcdActions.map(item=>nativeActionButton(aux,item)).join('')}</div>`:'';
 const remaining=lcdActions.length?{...aux,actions:aux.actions.filter(item=>!lcdDeviceActions.has(Number(item.id)))}:aux;
 const binding=view==='devices'?editor.deviceBinding:null;
 const device=binding?(state.draftDevices??state.devices).find(item=>item.id===editor.deviceId):null;
 const bindingHint=deviceBindingHelp(binding,device?.driver?.type);
 const argb=view==='devices'&&state.argbDevice
  ? `<button id="open-argb" class="button" data-action="open-argb" data-mutation>${ui('Каналы ARGB','ARGB channels')}</button>` : '';
 const repair=state.devices.some(device=>device.id===editor.deviceId)
  ? `<button class="button"${view==='lcd'?' id="lcd-connection-properties"':''} data-view="connections" data-connection-device="${esc(editor.deviceId)}" data-mutation ${disabled()}>${binding==='unbound'?ui('Настроить привязку','Set up binding'):ui('Открыть подключение устройства','Open device connection')}</button>` : '';
 const journal=view==='devices'&&journalDevice(editor.deviceId)?recoveryJournalButton(editor.deviceId):'';
 const copy=view==='devices'&&repair
  ? `<button class="button" data-action="copy-output-status" data-copy-output="${esc(editor.deviceId)}">${ui('Скопировать статус','Copy status')}</button><span id="output-copy-result" class="muted" role="status"></span>` : '';
 const target = view==='temperatures'&&!editor.targets.length
  ? `<p class="parameter-note" role="status">${ui('В профиле нет источников температур. Добавьте источник ниже.','There are no temperature sources in this profile. Add a source below.')}</p>`
  : renderDocumentTarget(editor);
 const fields=view==='lcd'&&editor.fields.some(field=>field.key==='overlay')?renderLcdFields(editor):
  editor.fields.map((field,index)=>renderGenericField(bindingHint&&field.key==='enabled'&&field.value==='false'
   ? {...field,choices:field.choices.filter(choice=>choice.value!=='true')} : field,index)).join('');
 const technicalId=editor.deviceId&&['devices','lcd'].includes(view)
  ? `<details class="device-id-details"><summary>${ui('Идентификатор устройства','Device identifier')}</summary><code>${esc(editor.deviceId)}</code></details>` : '';
 const diagnostics=english&&!outputPage(view)
  ? `<details id="native-runtime-diagnostics" ${state.detail?'':'hidden'}><summary>Technical details</summary><p id="native-runtime-detail">${esc(outputDetail(state.detail||''))}</p></details>`
  : `<p class="parameter-note" id="native-runtime-detail"${view==='devices'?'':' role="status"'}>${esc(outputDetail(state.detail||''))}</p>`;
 const empty=view==='temperatures'?'' : `<p class="muted">${ui('Параметров объекта нет.','No settings for this item.')}</p>`;
 return `<section class="native-properties"><div class="native-inline">${target}${repair}${argb}${copy}${journal}${management}</div>
  <div class="parameter-panel">${bindingHint?`<p id="device-binding-hint" class="parameter-note" role="status">${bindingHint}</p>`:''}${diagnostics}${view==='temperatures'?temperatureNotice():''}<div class="native-form">${fields||empty}</div>
  <div class="native-property-actions">${action(ui('Отменить изменения','Discard changes'),'revert-document')}${view==='lcd'?'':action(ui('Повторить','Retry'),'retry-document')}</div>${technicalId}</div>
 </section>${remaining&&(view!=='lcd'||remaining.fields.length||remaining.actions.length||remaining.notes.length||remaining.notice)?renderNativeForm(remaining):''}`;
}
function bleBindingMethod(driver) {
 if(driver==='door_ble')return ui('Введите известный MAC-адрес контроллера вручную.','Enter the known controller MAC address manually.');
 if(driver==='surplife_e1_pixels')return ui(
  'Введите известный MAC-адрес. Чтобы проверить адрес и прочитать число точек, нажмите «Найти устройства».',
  'Enter the known MAC address. To check the address and read the LED count, choose Find devices.');
 return '';
}
function deviceBindingHelp(binding,driver) {
 const ble=bleBindingMethod(driver);
 if(binding==='draftOnly')return ble
  ? ui('Сначала примените добавление, пока устройство выключено. Затем в «Подключениях» понадобится известный MAC-адрес контроллера.','Apply the new device while it is off. Then you will need the known controller MAC address in Connections.')
  : ui('Сначала примените добавление. Устройство пока выключено. Затем откройте «Подключения» и настройте привязку.','Apply the new device while it is off. Then open Connections to set up its binding.');
 if(binding==='unbound')return ble
  ? `${ui('Откройте «Подключения».','Open Connections.')} ${ble} ${ui('Примените привязку перед включением устройства.','Apply the binding before enabling the device.')}`
  : ui('Перед включением откройте «Подключения», найдите устройство и примените привязку.','Before enabling, open Connections, find the device, and apply its binding.');
 return '';
}
function renderDocumentTarget(editor) {
 const devices=view==='devices'?(state.draftDevices??state.devices):state.devices;
 const matches=view==='lcd'?devices.filter(item=>item.role==='lcd'):view==='devices'?devices:[];
 const options=editor.targets.map((name,i)=>{
  const id=editor.targetIds?.[i]??(view==='devices'?matches[i]?.id:null);
  const device=id?matches.find(item=>item.id===id):matches.find(item=>
   name===`${item.label} (${item.id})`||(i===editor.index&&item.id===editor.deviceId));
  const occurrences=editor.targets.filter(target=>target===name);
  const position=editor.targets.slice(0,i+1).filter(target=>target===name).length;
  const label=view==='lcd'&&occurrences.length>1&&!editor.targetIds?`${name} · ${position}`:
   device?deviceLabel(device,devices):name;
  return `<option value="${i}" ${i===editor.index?'selected':''}>${esc(label)}</option>`;
 }).join('');
 const placeholder=view==='devices'&&editor.index>=editor.targets.length
  ? `<option value="" disabled selected>${ui('Выберите устройство…','Choose a device…')}</option>` : '';
 return `<label for="native-target">${ui('Объект','Item')}</label><select id="native-target" class="native-target" data-target data-mutation ${disabled()}>${placeholder}${options}</select>`;
}
const temperatureFields={
 key:['Profile name','Use up to 64 Latin letters, digits, hyphens or underscores.'],
 kind:['Type','A direct reading or the average of all selected fresh readings.'],
 input:['Reading input','The input must be connected to a provider to receive readings.'],
 members:['Sensors to average','Enter direct sensor names separated by commas. The average requires every reading to be fresh.'],
};
function renderOutputOwnerGuide() {
 return `<details id="output-owner-guide" hidden>
  <summary>${ui('Управление подсветкой из другой программы','Lighting control from another app')}</summary>
  <p>${ui(
   'Статус выхода не показывает, какая программа им управляет. Выбирайте действия ниже, если знаете, кому принадлежит этот выход. Не останавливайте мониторинг или охлаждение.',
   'The output status does not identify its owner. Use these steps if you know which app controls this output. Keep monitoring and cooling running.')}</p>
  <p><strong>OpenRGB</strong> · ${ui(
   'Сначала убедитесь, что можно отключить всех SDK-клиентов отдельного OpenRGB. Если им нужно остаться подключёнными, оставьте управление в OpenRGB и выход выключенным в Prismestra. Если клиентов можно отключить, выберите SDK Server → Stop Server. Если устройство всё ещё занято, закройте только подтверждённый экземпляр OpenRGB для подсветки. Для возврата оставьте выход выключенным в Prismestra и при необходимости выберите Start Server.',
   'First check whether all SDK clients of the separate OpenRGB instance can be disconnected. If they need to stay connected, keep control in OpenRGB and leave the output disabled in Prismestra. If they can be disconnected, choose SDK Server → Stop Server. If the device stays busy, exit only the confirmed lighting-only OpenRGB instance. To restore control, leave the output disabled in Prismestra and use Start Server if needed.')}</p>
  <p><strong>SignalRGB</strong> · ${ui(
   'Для нужного устройства откройте Devices → Settings и выключите Device Enabled, если настройка доступна и устройство используется только для подсветки. Для возврата сначала выключите выход в Prismestra, затем снова включите Device Enabled.',
   'For the selected device, open Devices → Settings and turn off Device Enabled if the setting is available and the device is used only for lighting. To restore control, first disable the output in Prismestra, then turn Device Enabled back on.')}</p>
  <p><strong>ASUS Armoury Crate</strong> · ${ui(
   'В Aura Sync → Sync devices снимите отметку с нужного устройства. Для возврата сначала выключите этот выход в Prismestra и нажмите «Применить», затем снова отметьте устройство в Aura Sync. Выход может оставаться занятым отдельной подсветкой ASUS или её службами. Проверьте, что выход появился и реагирует.',
   'In Aura Sync → Sync devices, deselect the device. To restore sync, first turn off this output in Prismestra and select Apply, then reselect the device in Aura Sync. Device lighting or ASUS services can still hold the output. Check that the selected output appears and responds.')}</p>
  <p>${ui(
   'Если выход всё ещё недоступен, оставьте управление у текущей программы и выключите только этот выход в Prismestra.',
   'If the output remains unavailable, leave it with its current owner and disable only this output in Prismestra.')}</p>
 </details>`;
}
function renderGenericField(field,index) {
 const id='field-'+index;
 const translation=english&&view==='temperatures'?temperatureFields[field.key]:null;
 const label=translation?.[0]??(english&&view==='devices'?deviceFieldLabels.get(field.key)??field.label:field.label);
 const outputAvailability=view==='devices'&&field.key==='enabled';
 const screenSource=view==='devices'&&field.key==='screen_source';
 const screen=screenBinding();
 const common=`id="${id}" data-field="${esc(field.key)}"${outputAvailability?' aria-describedby="unavailable-output-help device-enabled-draft device-enabled-error"':
  screenSource?' aria-describedby="screen-binding-status screen-binding-error"':''}`;
 const needsScreenSource=outputAvailability&&(state.editor?.fields.some(item=>item.key==='screen_source'&&!item.value)||
  (screen&&screen.status!=='applied'));
 const checked=field.value==='true';
 const enableBlocked=outputAvailability&&!checked&&(needsScreenSource||!field.choices?.some(choice=>choice.value==='true'));
 const control=outputAvailability
  ? `<div class="device-enabled-control"><input type="checkbox" ${common} data-mutation ${checked?'checked':''} ${enableBlocked?'data-enable-blocked disabled':disabled()}></div>`
  : field.choices?.length
  ? `<select ${common} data-mutation ${disabled()}>${field.choices.map(choice=>{
   const localized=english&&view==='devices'?deviceFieldChoices.get(field.key+':'+choice.value):
    translation&&field.key==='kind'?{sensor:'Sensor',mean:'Average'}[choice.value]:null;
   const unavailable=(needsScreenSource&&choice.value==='true')||(field.key==='screen_source'&&!choice.value);
   return `<option value="${esc(choice.value)}" ${String(choice.value)===String(field.value)?'selected':''}${unavailable?' disabled':''}>${esc(localized??choice.label)}</option>`;
  }).join('')}</select>`
  : `<div class="native-field-file"><input ${common} value="${esc(genericValue(field))}" data-mutation ${disabled()}>${field.file?`<button class="button" data-asset="${esc(field.key)}" data-mutation ${disabled()}>${ui('Выбрать…','Choose…')}</button>`:''}</div>`;
 const bindingExplained=screenSource&&['applied','suggested'].includes(screen?.status)&&screenBindingText(screen);
 const hint=bindingExplained?'':translation?.[1]??deviceFieldHint(field);
 const screenHelp=screenSource?'<small id="screen-binding-status" role="status" hidden></small><small id="screen-binding-error" role="alert" hidden></small>':'';
 const help=outputAvailability?'<small id="device-enabled-draft" role="status" hidden></small><small id="device-enabled-error" role="alert" hidden></small><small id="unavailable-output-help" role="status" hidden></small>'+renderOutputOwnerGuide():'';
 const supplemental=screenHelp+(hint?`<small>${esc(hint)}</small>`:'')+help;
 return `<div class="native-field"><label for="${id}">${esc(label)}</label>${control}${view==='devices'?`<div class="field-help">${supplemental}</div>`:supplemental}</div>`;
}
function deviceEnabledEdit() {
 const editor=state?.editor;
 if(view!=='devices'||editor?.page!=='devices'||!editor.dirty)return null;
 const applied=state.devices.find(item=>item.id===editor.deviceId);
 const value=editor.fields.find(field=>field.key==='enabled')?.value;
 return applied&&['true','false'].includes(value)&&applied.enabled!==(value==='true')
  ? [state.profileRevision,editor.deviceId,value]:null;
}
function syncDeviceEnabledFeedback() {
 const edit=deviceEnabledEdit(), status=$('#device-enabled-draft'), failure=$('#device-enabled-error');
 if(status){
  setTextIfChanged(status,edit?ui('Не применено','Not applied'):'');
  setBooleanIfChanged(status,'hidden',!edit);
 }
 if(failure){
  const failed=!!edit&&(same(edit,deviceEnabledIssue)||
   (same(edit,deviceEnabledApplying)&&!!state.error));
  setTextIfChanged(failure,failed?ui('Не удалось применить состояние выхода. Проверьте подключение и повторите.',
   'Could not apply the output setting. Check the connection and try again.'):'');
  setBooleanIfChanged(failure,'hidden',!failed);
 }
}
function lcdReadingField(editor) {
 const fields=editor?.fields??[];
 return fields.find(field=>field.key==='sources_json')??fields.find(field=>field.key==='sources');
}
function parseLcdReadings(field,value) {
 if(field.key==='sources_json'){
  try{
   const entries=JSON.parse(value);
   if(Array.isArray(entries)&&entries.every(entry=>entry&&typeof entry.key==='string'&&typeof entry.label==='string')){
    return entries.map(({key,label})=>({key,label}));
   }
  }catch{}
  return null;
 }
 const segments=value.split(';').map(part=>part.trim()).filter(Boolean);
 if(segments.some(part=>!part.includes('=')))return null;
 return segments.map(part=>{
  const separator=part.indexOf('=');
  return {key:part.slice(0,separator).trim(),label:part.slice(separator+1).trim()};
 });
}
function serializeLcdReadings(field,entries) {
 if(field.key!=='sources_json')return entries.map(({key,label})=>`${key}=${label}`).join('; ');
 const original=String(field.value??'');
 const serialized=JSON.stringify(entries);
 return serialized===JSON.stringify(parseLcdReadings(field,original))?original:serialized;
}
function lcdReplacementChoices(editor) {
 const fields=editor?.fields??[];
 return (fields.find(field=>field.key==='replace_source')??
  fields.find(field=>field.key==='add_source'))?.choices?.filter(choice=>choice.value)??[];
}
function editLcdReading(key,replacement) {
 if(view!=='lcd'||busy())return false;
 const field=lcdReadingField(renderedOutputEditor);
 const entries=field&&parseLcdReadings(field,genericValue(field));
 const index=entries?.findIndex(entry=>entry.key===key)??-1;
 if(index<0)return false;
 if(replacement!==null){
  if(entries.some(entry=>entry.key===replacement)||!lcdReplacementChoices(renderedOutputEditor).some(choice=>choice.value===replacement))return false;
  entries[index].key=replacement;
 }else entries.splice(index,1);
 const invalid=entries.find(entry=>!entry.label.trim()||(field.key!=='sources_json'&&entry.label.includes(';')));
 if(invalid){
  const invalidKey=invalid.key===replacement?key:invalid.key;
  document.querySelectorAll('[data-lcd-label]').forEach(input=>{if(input.dataset.lcdLabel===invalidKey)input.reportValidity();});
  return false;
 }
 return send({op:'set_field',key:field.key,value:serializeLcdReadings(field,entries)},true);
}
function invalidLcdReadings() {
 const legacy=lcdReadingField(renderedOutputEditor)?.key!=='sources_json';
 return [...document.querySelectorAll('[data-lcd-label]')].some(input=>
  input.dataset.lcdLabel!==undefined&&(!input.value.trim()||(legacy&&input.value.includes(';'))));
}
function renderLcdFields(editor) {
 const byKey=new Map(editor.fields.map((field,i)=>[field.key,{field,i}]));
 const renderField=key=>{
  const item=byKey.get(key);
  if(!item)return '';
  const field=key==='enabled'?{...item.field,label:ui('Вывод на LCD','LCD output'),hint:
   ui('При выключении приложение перестаёт отправлять кадры. Дисплей может погаснуть.','When turned off, Prismestra stops sending frames. The display may go blank.')}:item.field;
  return renderGenericField(field,item.i);
 };
 const overlay=byKey.get('overlay').field;
 const sources=lcdReadingField(editor);
 const add=byKey.get('add_source')?.field;
 const background=['enabled','media','rotation'].map(renderField).join('');
 const enabled=overlay.value==='true';
 const temperature=lcdTemperatureFor(editor);
 const readings=enabled&&sources?renderLcdReadings(sources):'';
 const choice=add?.choices.some(choice=>choice.value)
  ? renderField('add_source')
  : temperature?.scanAvailable?''
   : add?`<p class="parameter-note">${esc(add.choices[0]?.label||ui('Нет доступных источников.','No sources available.'))}</p>`
   :`<p class="parameter-note">${ui('Сначала добавьте источник в разделе «Температуры».','Add a temperature source in Temperatures first.')}</p>`;
 const settings=['gauge_style','card_position','font','interval'].map(renderField).join('');
 return `<section class="lcd-section"><h2>${ui('Вывод и фон','Output and background')}</h2><div class="native-form">${background}</div></section>
  <section class="lcd-section"><h2>${ui('Показания температуры','Temperature readings')}</h2><div class="native-form">${renderField('overlay')}
  ${enabled?`<div class="lcd-reading-controls">${readings}${choice}</div>${byKey.has('card_position')?renderLcdPlacement():''}${settings}`
  :`${renderLcdSensorSearch(temperature)}<p class="parameter-note">${temperature?.scanAvailable
   ?ui('Включите панель, чтобы настроить оформление показаний.','Enable the panel to customize the appearance of readings.')
   :ui('Включите панель, чтобы добавить показания и настроить их оформление.','Enable the panel to add readings and customize their appearance.')}</p>`}</div></section>`;
}
const lcdPlacementSize=480, lcdCardWidth=188, lcdCardHeight=76;
const lcdDefaultPosition=[146,350];
let lcdPlacementDrag=null;
function renderLcdPlacement() {
 return `<section class="lcd-placement" aria-labelledby="lcd-placement-title">
  <h3 id="lcd-placement-title">${ui('Размещение на LCD','Placement on LCD')}</h3>
  <div id="lcd-placement-stage" tabindex="-1" role="group" aria-labelledby="lcd-placement-title">
   <button id="lcd-placement-card" type="button" aria-label="${ui('Переместить карточку температуры','Move temperature card')}"
    aria-describedby="lcd-placement-help" hidden><span id="lcd-placement-label"></span><strong id="lcd-placement-value"></strong></button>
  </div>
  <p id="lcd-placement-status" role="status" aria-atomic="true"></p>
  <div class="lcd-placement-sensor-slot"><details id="lcd-placement-sensor" hidden>
   <summary id="lcd-placement-sensor-trigger">${ui('Проверить датчик','Check sensor')}</summary>
   <p id="lcd-placement-sensor-detail"></p>
  </details></div>
  <p id="lcd-placement-help" class="parameter-note">${ui('Перетащите карточку или переместите стрелками. Shift увеличивает шаг.','Drag the card or use the arrow keys. Hold Shift for a larger step.')}</p>
 </section>`;
}
function lcdPlacementTarget() {
 const editor=renderedOutputEditor;
 return view==='lcd'&&state?.editor?.page==='lcd'&&editor?.deviceId&&editor.deviceId===state.editor.deviceId
  ? [state.profileRevision,editor.deviceId]:null;
}
function lcdPlacementPosition(field) {
 const value=genericValue(field).trim();
 if(!value)return lcdDefaultPosition;
 const match=/^(\d+)\s*,\s*(\d+)$/.exec(value);
 if(!match)return null;
 const position=match.slice(1).map(Number);
 return same(position,clampLcdPosition(...position))?position:null;
}
function clampLcdPosition(x,y) {
 return [Math.max(0,Math.min(lcdPlacementSize-lcdCardWidth,Math.round(x))),
  Math.max(0,Math.min(lcdPlacementSize-lcdCardHeight,Math.round(y)))];
}
function paintLcdCardPosition(card,[x,y]) {
 if(card.style.getPropertyValue('--lcd-card-x')!==String(x))card.style.setProperty('--lcd-card-x',x);
 if(card.style.getPropertyValue('--lcd-card-y')!==String(y))card.style.setProperty('--lcd-card-y',y);
}
function lcdPlacementReadings(editor) {
 const field=lcdReadingField(editor);
 const assigned=lcdTemperatureFor(editor)?.assigned??[];
 const labels=field?parseLcdReadings(field,genericValue(field))??[]:[];
 return labels.map(({key,label})=>({...assigned.find(reading=>reading.key===key),key,label}));
}
function syncLcdPlacement() {
 if(!lcdPlacementTarget())return;
 const card=$('#lcd-placement-card'),stage=$('#lcd-placement-stage'),status=$('#lcd-placement-status');
 if(!stage||!card||!status)return;
 const editor=renderedOutputEditor;
 const field=editor.fields.find(field=>field.key==='card_position');
 if(!field)return;
 const readings=lcdPlacementReadings(editor);
 const fresh=readings.find(reading=>Number.isFinite(reading.celsius));
 const missing=readings.find(reading=>!Number.isFinite(reading.celsius));
 const position=lcdPlacementPosition(field);
 if(!fresh){
  if(lcdPlacementDrag)finishLcdPlacementDrag();
  if(document.activeElement===card)stage.focus({preventScroll:true});
 }
 setBooleanIfChanged(card,'hidden',!fresh);
 setBooleanIfChanged(card,'disabled',busy());
 if(fresh){
  const celsius=Math.round(Math.abs(fresh.celsius));
  setTextIfChanged($('#lcd-placement-label'),fresh.label);
  setTextIfChanged($('#lcd-placement-value'),`${fresh.celsius<0&&celsius?'−':''}${celsius}°C`);
  if(!lcdPlacementDrag&&position)paintLcdCardPosition(card,position);
 }
 const message=!position?ui('Проверьте координаты карточки.','Check the card coordinates.'):
  missing?(lcdTemperatureFor(editor)?.readingState==='starting'
   ?ui('Ожидаем первое показание.','Waiting for the first reading.')
   :fresh?ui('Для части датчиков нет свежих показаний.','Some sensors have no fresh readings.'):
   ui('Нет свежего показания. На LCD остаётся фон.','No fresh reading. The LCD shows the background.')):
  fresh?'':ui('Выберите датчик, чтобы разместить карточку.','Choose a sensor to place its card.');
 setTextIfChanged(status,message);
 const sensor=$('#lcd-placement-sensor');
 if(sensor){
  if(!missing&&sensor.contains(document.activeElement))stage.focus({preventScroll:true});
  if(!missing&&sensor.open)sensor.open=false;
  setBooleanIfChanged(sensor,'hidden',!missing);
  if(missing)setTextIfChanged($('#lcd-placement-sensor-detail'),
   `${missing.label} · ${ui('Тип не определён','Unknown sensor type')} · ${missing.key}`);
 }
}
function commitLcdPlacement(position,target) {
 if(!target||!same(lcdPlacementTarget(),target)||busy())return;
 const input=$('[data-field="card_position"]');
 if(!input||input.disabled)return;
 const field=renderedOutputEditor.fields.find(field=>field.key==='card_position');
 if(!field||same(lcdPlacementPosition(field),position))return;
 input.value=position.join(', ');
 stageText(input);
}
function beginLcdPlacementDrag(event,card) {
 const target=lcdPlacementTarget();
 const field=renderedOutputEditor?.fields.find(field=>field.key==='card_position');
 const origin=field&&lcdPlacementPosition(field);
 if(event.button!==0||lcdPlacementDrag||!target||!origin||busy()||card.hidden)return;
 const bounds=card.parentElement.getBoundingClientRect();
 lcdPlacementDrag={card,target,origin,position:origin,pointer:event.pointerId,x:event.clientX,y:event.clientY,
  width:bounds.width,height:bounds.height};
 card.setPointerCapture(event.pointerId);
}
function updateLcdPlacementDrag(event) {
 const drag=lcdPlacementDrag;
 if(!drag||drag.pointer!==event.pointerId)return;
 drag.position=clampLcdPosition(drag.origin[0]+(event.clientX-drag.x)*lcdPlacementSize/drag.width,
  drag.origin[1]+(event.clientY-drag.y)*lcdPlacementSize/drag.height);
 paintLcdCardPosition(drag.card,drag.position);
}
function finishLcdPlacementDrag(event) {
 const drag=lcdPlacementDrag;
 if(!drag||(event&&event.pointerId!==drag.pointer))return;
 if(event?.type==='pointerup')updateLcdPlacementDrag(event);
 lcdPlacementDrag=null;
 if(drag.card.hasPointerCapture?.(drag.pointer))drag.card.releasePointerCapture(drag.pointer);
 if(event?.type==='pointerup'&&!drag.card.hidden)commitLcdPlacement(drag.position,drag.target);
 else paintLcdCardPosition(drag.card,drag.origin);
}
function renderLcdReadings(field) {
 const entries=parseLcdReadings(field,genericValue(field));
 if(!entries)return `<p class="parameter-note">${ui('Не удалось прочитать список сохранённых показаний.','The saved readings could not be displayed.')}</p>`;
 const legacy=field.key!=='sources_json';
 const temperature=lcdTemperatureFor(state?.editor);
 const choices=lcdReplacementChoices(state.editor);
 const rows=entries.map(({key,label},i)=>`<div class="lcd-reading-row"><label class="native-field" for="lcd-label-${i}">${ui('Подпись','Label')} · ${esc(key)}${temperature?.assigned?` <small data-lcd-temperature="${esc(key)}">${esc(lcdAssignedTemperature(temperature,key))}</small>`:''}
   <input id="lcd-label-${i}" data-lcd-label="${esc(key)}" maxlength="128" ${legacy?'pattern="[^;]*" aria-describedby="lcd-label-help"':''} required value="${esc(label)}" data-mutation ${disabled()}>
  </label><div class="lcd-reading-actions">
  ${choices.length?`<select id="lcd-replace-${i}" class="native-target" data-lcd-replace="${esc(key)}" aria-label="${ui('Заменить показание','Replace reading')}: ${esc(key)}" data-mutation ${disabled()}>
   <option value="" selected disabled>${ui('Заменить…','Replace…')}</option>
   ${choices.map(choice=>`<option value="${esc(choice.value)}">${esc(choice.label)}</option>`).join('')}
  </select>`:''}
  <button type="button" class="button" id="lcd-remove-${i}" data-lcd-remove="${esc(key)}" data-mutation ${disabled()}
   aria-label="${ui('Удалить показание','Remove reading')}: ${esc(key)}">${ui('Удалить','Remove')}</button>
  </div></div>`).join('');
 return `<div class="lcd-readings"><h3>${ui('Показания и подписи','Readings and labels')}</h3>${rows?
  rows+(legacy?`<small id="lcd-label-help">${ui('Введите непустую подпись без точки с запятой.','Enter a label without semicolons.')}</small>`:''):
  `<p class="muted">${ui('Показаний пока нет.','No readings yet.')}</p>`}${renderFreshLcdReadings(temperature)}${renderLcdSensorSearch(temperature)}</div>`;
}
function lcdTemperatureFor(editor) {
 return editor?.deviceId&&state?.lcdTemperature?.device===editor.deviceId?state.lcdTemperature:null;
}
function lcdTemperatureShape(temperature) {
 return temperature&&[temperature.device,temperature.availability,temperature.choices.map(({key})=>key),
  temperature.sensors,temperature.scanState,temperature.scanAvailable,temperature.bindingPending,temperature.readingState];
}
function formattedCelsius(celsius) {
 const format=new Intl.NumberFormat(english?'en':'ru',{maximumFractionDigits:1});
 return `${format.format(celsius)} °C`;
}
function lcdTemperatureLabel({key,celsius}) {return `${key} · ${formattedCelsius(celsius)}`;}
function lcdAssignedTemperature(temperature,key) {
 const assigned=temperature?.assigned?.find(entry=>entry.key===key);
 if(!assigned)return '';
 return assigned.celsius===null?ui('Нет свежего показания','No fresh reading'):formattedCelsius(assigned.celsius);
}
function lcdReadingRecovery() {
 const temperature=lcdTemperatureFor(state?.editor);
 if(temperature?.availability==='ready')return '#lcd-fresh-reading';
 if(temperature?.availability!=='full'&&!temperature?.bindingPending&&temperature?.scanState!=='scanning'){
  if(temperature?.sensors?.some(item=>item.selectable))return '#lcd-found-sensor';
  if(temperature?.scanAvailable)return '[data-action="lcd-find-sensors"]';
 }
 return state?.editor?.fields.some(field=>field.key==='add_source'&&field.choices?.some(choice=>choice.value))?'[data-field="add_source"]':null;
}
function renderFreshLcdReadings(temperature) {
 if(!temperature)return '';
 if(temperature.availability==='ready'&&temperature.choices.length){
  return `<label class="native-field" for="lcd-fresh-reading">${ui('Добавить свежее показание','Add a fresh reading')}
   <select id="lcd-fresh-reading" class="native-target" data-mutation ${disabled()}>
    <option value="" disabled selected>${ui('Выберите датчик…','Choose a sensor…')}</option>
    ${temperature.choices.map(choice=>`<option value="${esc(choice.key)}">${esc(lcdTemperatureLabel(choice))}</option>`).join('')}
   </select></label>`;
 }
 const reason={
  noSources:temperature.scanAvailable?'':ui('Датчики ещё не настроены. Можно добавить источник в разделе «Температуры».','No sensors are configured. Add a source in Temperatures.'),
  noReadings:ui('Свежих показаний нет. Проверьте подключения датчиков.','No fresh readings. Check the sensor connections.'),
  allAdded:ui('Все доступные свежие показания уже добавлены.','All available fresh readings are already added.'),
  full:ui('Достигнут предел показаний LCD. Удалите ненужное показание.','The LCD has reached its reading limit. Remove an unused reading.'),
 }[temperature.availability];
 return reason?`<p class="parameter-note" role="status">${reason}</p>`:'';
}
function renderLcdSensorSearch(temperature) {
 if(!temperature)return '';
 const {sensors=[],scanState,scanAvailable,bindingPending,readingState}=temperature;
 const status=bindingPending?ui('Датчик добавлен в черновик. Нажмите «Применить», чтобы начать чтение.','Sensor added to the draft. Select Apply to start reading.'):
  readingState==='starting'?ui('Ожидаем первое показание датчика…','Waiting for the first sensor reading…'):
  readingState==='unavailable'?ui('Показание не получено. Проверьте подключение датчика.','No reading received. Check the sensor connection.'):
  scanState==='scanning'?ui('Ищем датчики…','Searching for sensors…'):
  scanState==='failed'?ui('Поиск не завершился. Проверьте подключение и повторите поиск.','Discovery failed. Check the connection and search again.'):
  scanState==='ready'&&sensors.length&&!sensors.some(item=>item.selectable)?ui('Найденным датчикам нужна настройка в разделе «Датчики».','Set up the discovered sensors in Sensors.'):
  scanState==='ready'&&!sensors.some(item=>item.selectable)?ui('Подходящие датчики не найдены. Проверьте подключение и повторите поиск.','No supported sensors found. Check the connection and search again.'):'';
 const notice=status?`<p class="parameter-note" role="status">${status}</p>`:'';
 if(temperature.availability==='full'||bindingPending)return notice;
 const search=scanAvailable&&scanState!=='scanning'?`<div><button type="button" class="ghost" data-action="lcd-find-sensors" data-mutation ${disabled()}>${ui('Найти датчики','Find sensors')}</button></div>`:'';
 const pick=sensors.some(item=>item.selectable)&&scanState!=='scanning'?`<label class="native-field" for="lcd-found-sensor">${ui('Подключить найденный датчик','Connect a discovered sensor')}
  <select id="lcd-found-sensor" class="native-target" data-mutation ${disabled()}>
   <option value="" disabled selected>${ui('Выберите датчик…','Choose a sensor…')}</option>
   ${sensors.filter(item=>item.selectable).map(item=>`<option value="${esc(item.id)}">${esc(item.label)}</option>`).join('')}
  </select></label>`:'';
 return `${search}${notice}${pick}`;
}
function temperatureNoticeText(fallback='') {
 const status=state.temperatureStatus;
 return status?.message??({
  searching:ui('Ищем датчики…','Searching for sensors…'),
  stale:ui('Свежих показаний нет. Проверьте подключение датчика.','No fresh readings. Check the sensor connection.'),
  error:ui('Провайдер температур недоступен. Проверьте подключение или повторите поиск.','The temperature provider is unavailable. Check the connection or try searching again.'),
 })[status?.kind]??fallback;
}
function temperatureNotice(fallback='') {
 const text=temperatureNoticeText(fallback);
 return text?`<p class="parameter-note" role="status">${esc(text)}</p>`:'';
}
function sourceSearchActive(form,status) {
 return status?.kind==='searching'||(!status&&form.actions.some(action=>Number(action.id)===1141&&action.enabled));
}
function sourceReadingText(form) {
 return temperatureNoticeText(form.notes[0]||
  (sourceSearchActive(form,state.temperatureStatus)?ui('Ищем датчики…','Searching for sensors…'):''));
}
const sourceNameRule=()=>ui('Имя существующего датчика изменить нельзя. Создайте новый датчик.',
 'An existing sensor’s name can’t be changed. Create a new sensor.');
function syncSourceFeedback() {
 const field=$('[data-native-field="1102"]'),hint=$('#sensor-name-help');
 if(!field||!hint)return;
 setBooleanIfChanged(hint,'hidden',!(field.readOnly||sourceNameRejected));
 if(sourceNameRejected)setAttributeIfChanged(field,'aria-invalid','true');
 else if(field.hasAttribute('aria-invalid'))field.removeAttribute('aria-invalid');
}
function syncSourceReading() {
 const node=$('#source-reading-status'),form=state?.nativeForm;
 if(form?.page!=='sources'||!node)return;
 const text=sourceReadingText(form);
 setTextIfChanged(node,text);
 setBooleanIfChanged(node,'hidden',!text);
}
const englishSourceFields={
 1100:'Sensor section',1101:'Sensor or search result',1102:'Sensor name',1103:'Family',
 1108:'Profile',1109:'Physical sensor',
};
const englishSourceActions={
 1104:'Save sensor',1105:'New sensor',1106:'Remove',1107:'Discard changes',1110:'Bind',1111:'Unbind',
 1140:'Find sensors',1141:'Cancel search',1142:'Set up selected sensor',
};
function deviceStatus(device) {
 const raw=rawDeviceStatus(device);
 const status=outputStatusLabel(raw,device);
 const sceneAccepted=deviceSceneAccepted(device,raw);
 return sceneAccepted?`${status} · ${sceneAccepted}`:status;
}
function deviceSceneAccepted(device,raw) {
 // The scene receipt belongs to the application. OutputActivity is reported
 // separately and does not tie the worker's frame count to a scene revision.
 if(!state?.native||!device?.enabled||device.role!=='canvas'||
    ['Выключено','Выключается','Команда выключения отправлена'].includes(raw))return '';
 if(!acceptedOutputScene||!same(acceptedOutputScene.scene,state.scene))return '';
 return ui('Сцена принята приложением','Scene accepted by the app');
}
function reconcileAcceptedOutputScene() {
 if(acceptedOutputScene&&(!state.native||acceptedOutputScene.profile!==state.profileRevision||
    !same(acceptedOutputScene.scene,state.scene)))acceptedOutputScene=null;
}
function rawDeviceStatus(device) {
 if(!device)return '';
 const labels=state.deviceActivity?.labels;
 if(state.deviceActivity?.reasons?.[device.id]==='endpointLeaseBusy')return 'Подключение занято другим выходом Prismestra';
 if(labels?.[device.id]==='Подключается' && outputRetries.get(device.id)?.awaitingActivity)return 'Кадры отправлены';
 if(labels&&Object.hasOwn(labels,device.id))return labels[device.id];
 return !device.enabled?'Выключено':state.native?'Нет данных о состоянии':'Предпросмотр';
}
const roleLabels = new Map([['canvas',ui('Общий холст','Shared canvas')],['lcd','LCD'],['ambient',ui('Экранная подсветка','Screen lighting')]]);
const transportLabels = new Map([
 ['skydimo_serial',ui('Последовательный порт','Serial port')],['door_ble','Bluetooth LE'],
 ['surplife_e1_pixels','Bluetooth LE'],['wled_ddp','WLED (DDP)'],['open_rgb','OpenRGB'],
 ['home_assistant','Home Assistant'],['tt_lcd','USB HID'],['fusion2','USB HID'],
 ['ene_dram','SMBus'],['valkyrie','USB HID'],['unsupported',ui('Не поддерживается','Unsupported')],
]);
const outputStatuses=new Map([
 ['Выключено','Off'],['Выключается','Turning off'],['Подключается','Connecting'],
 ['Команда выключения отправлена','Off command sent'],
 ['Ожидает повтора','Waiting to retry'],['Кадры отправлены','Sent to device'],['Недоступно','Unavailable'],
 ['Предпросмотр','Preview'],['Подключение занято другим выходом Prismestra','Connection in use by another Prismestra output'],
 ['Проверьте доступ Home Assistant','Check Home Assistant access'],
 ['Нет данных о состоянии','Status unavailable'],
]);
const outputStatusLabel=(label,device)=>label==='Кадры отправлены'
 ? (device?.driver?.type==='home_assistant'?ui('Команды отправлены','Commands sent'):ui('Отправлено на устройство','Sent to device'))
 : ui(label,outputStatuses.get(label)??(label?'Status unavailable':''));
async function copyOutputStatus(id) {
 if(view!=='devices'||closing||pendingView||commandPending||state?.editor?.page!=='devices'||state.editor.deviceId!==id)return;
 const device=state.devices.find(item=>item.id===id);
 const feedback=$('#output-copy-result');
 if(!device||!feedback)return;
 const transport=transportLabels.get(device.driver?.type)??ui('Неизвестен','Unknown');
 const rawStatus=rawDeviceStatus(device);
 const safeStatus=outputStatuses.has(rawStatus)?outputStatusLabel(rawStatus,device):ui('Нет данных о состоянии','Status unavailable');
 const frames=state.deviceActivity?.framesSent?.[id];
 const lines=[ui(`Транспорт: ${transport}`,`Transport: ${transport}`),ui(`Состояние: ${safeStatus}`,`Status: ${safeStatus}`)];
 if(rawStatus==='Кадры отправлены'&&typeof frames==='string'&&/^[1-9][0-9]{0,19}$/.test(frames)){
  lines.push(device.driver?.type==='home_assistant'?ui(`Отправлено команд: ${frames}`,`Commands sent: ${frames}`)
   :ui(`Отправлено обновлений: ${frames}`,`Updates sent: ${frames}`));
 }
 const sceneAccepted=deviceSceneAccepted(device,rawStatus);
 if(sceneAccepted)lines.push(sceneAccepted);
 feedback.textContent='';
 try{
  await navigator.clipboard.writeText(lines.join('\n'));
  feedback.textContent=ui('Статус скопирован','Status copied');
 }catch{
  feedback.textContent=ui('Не удалось скопировать статус','Could not copy status');
 }
}
function syncDeviceAnnouncement() {
 if(view!=='devices'){
  deviceInspection=null;
  deviceRemovalAnnouncement=null;
 }
 const region=$('#device-status-announcement');
 if(deviceRemovalAnnouncement){
  const devices=state.editor?.page==='devices'?(state.draftDevices??state.devices):state.devices;
  if(devices.some(device=>device.id===deviceRemovalAnnouncement.id))deviceRemovalAnnouncement=null;
  else {
   const {text}=deviceRemovalAnnouncement;
   if(region.textContent!==text)region.textContent=text;
   return;
  }
 }
 const focus=document.activeElement;
 const selected=state?.editor?.page==='devices' && state.draftDevices?.[state.editor.index]?.id;
 const id=deviceInspection?.id;
 const device=id && selected===id &&
  (focus?.dataset?.deviceId===id || focus?.closest?.('#device-properties')) &&
  state.devices.find(device=>device.id===id);
 if(!device){
  if(deviceInspection)deviceInspection.status=null;
  if(region.textContent)region.textContent='';
  return;
 }
 const status=deviceStatus(device);
 if(deviceInspection.status!==null && deviceInspection.status!==status){
  region.textContent=`${device.label}. ${status}.`;
 }
 deviceInspection.status=status;
}
function announceDeviceDiscovery(candidates) {
 const newCandidates=candidates.filter(candidate=>!visibleCandidateIds.has(candidate.id));
 visibleCandidateIds=new Set(candidates.map(candidate=>candidate.id));
 const region=$('#device-discovery-announcement');
 if(!candidates.length){
  if(region.textContent)region.textContent='';
 } else if(newCandidates.length){
  region.textContent=newCandidates.length===1
   ? ui(`Найдено устройство: ${newCandidates[0].label}.`,`Device found: ${newCandidates[0].label}.`)
   : ui(`Найдено устройств: ${newCandidates.length}.`,`Devices found: ${newCandidates.length}.`);
 }
}
function pageButton(page, label=pages[page], primary=false) {
 return `<button class="button${primary?' primary':''}" data-view="${page}">${label}</button>`;
}

function outputPageAvailable(page) {
 return !outputPage(page) || !!state?.devices.some(device=>device.role===page);
}

function startupDiscoveryAction() {
 return state.startupDiscoveryRetry ? action(ui('Найти устройства','Find devices'),'retry-startup-discovery',!state.devices.length) : '';
}
const startupSearchSummary='<p id="startup-empty-search" class="device-summary" role="status" aria-atomic="true" hidden></p>';
const startupSearching=status=>status==='searching'||status==='searchingMore';
const searchingEmptyProfile=()=>startupSearching(state?.startupStatus)&&
 !state.devices.length&&!state.draftDevices?.length&&!state.deviceCandidates?.length&&!state.unconfiguredArgb?.length;

function renderDevices(candidates) {
 const emptySearch=searchingEmptyProfile()&&!pageHasEdits();
 const firstSetup=state.pending===true && !state.devices.length && candidates.length>0 && !pageHasEdits();
 const draft=state.editor?.page==='devices'?(state.draftDevices??state.devices):state.devices;
 const devices=draft.map(d=>{
  const live=state.devices.find(item=>item.id===d.id);
  const statusId=`device-status-${encodeURIComponent(d.id)}`;
  const label=deviceLabel(d,draft);
  const type=d.driver?.type;
  const pixelOutput=d.role!=='lcd'&&type!=='home_assistant'&&type!=='unsupported';
  const capability=type==='unsupported'?''
   :type==='home_assistant'?ui('Команды светильнику','Light commands')
   :d.role==='lcd'?ui('Медиа LCD','LCD media')
   :d.role==='canvas'?ui('Поток RGB','RGB stream')
   :d.role==='ambient'?ui('Экранная подсветка','Screen lighting'):d.role;
  const ble=type==='door_ble'?ui('Surplife BLE, ручной MAC','Surplife BLE, manual MAC')
   :type==='surplife_e1_pixels'?ui('Surplife E1, проверка числа LED','Surplife E1, LED count check'):'';
  const description=[ble||transportLabels.get(type)||type,capability].filter(Boolean).join(' · ');
  return `<article class="device">
  <div class="device-symbol">${icon('devices')}</div>
  <div class="device-info"><h2>${esc(label)}</h2><p>${esc(description)}</p></div>
  <div class="device-meta">${pixelOutput?`<span>${esc(d.leds)} LED · ${esc(d.rate_hz)} ${ui('Гц','Hz')}</span>`:''}<small id="${statusId}"${live?` data-output-status="${esc(d.id)}"`:''}>${esc(live?deviceStatus(live):ui('В черновике','Draft'))}</small></div>
  <button class="icon-button" data-device-id="${esc(d.id)}" data-mutation aria-disabled="${busy()}" aria-label="${ui('Свойства','Properties')}: ${esc(label)}" aria-describedby="${statusId}">${icon('edit')}</button>
  ${live?`<div class="device-retry" hidden><span id="${statusId}-retry-help" data-retry-help hidden></span><button class="button" id="${statusId}-retry" data-output-retry="${esc(d.id)}" aria-describedby="${statusId}-retry-help ${statusId}-retry-status" aria-disabled="true" hidden>${ui('Повторить подключение','Retry connection')}</button><span id="${statusId}-retry-status" data-retry-status role="status"></span></div>`:''}
 </article>`;
 });
 const found=candidates.map(candidate=>`<article class="device" data-candidate-id="${esc(candidate.id)}">
  <div class="device-symbol">${icon('devices')}</div>
  <div class="device-info"><h2>${esc(candidate.label)}</h2><p>${roleLabels.get(candidate.role)??ui('Устройство подсветки','Lighting device')}</p></div>
  <div class="device-meta"><small>${firstSetup?ui('Настраивается автоматически','Setting up automatically'):ui('Найдено','Found')}</small></div>
 </article>`);
 const unconfigured=(state.unconfiguredArgb??[]).map((controller,index)=>{
  const argbLabel=discoveredArgbRef(controller)
   ?ui('Открыть настройки ARGB','Open ARGB settings')
   :ui('Посмотреть каналы ARGB','View ARGB channels');
  return `<article class="device">
  <div class="device-symbol">${icon('devices')}</div>
  <div class="device-info"><h2>${esc(controller.label)}</h2><p>OpenRGB · ${ui('нет настроенных LED','no LEDs configured')}</p></div>
  <button id="preview-argb-${index}" class="button" data-action="preview-argb" data-argb-index="${index}" aria-label="${argbLabel}: ${esc(controller.label)}">${argbLabel}</button>
 </article>`;
 });
 const entries=[...devices,...found,...unconfigured].join('')||(emptySearch?'':`<div class="empty"><h2>${ui('В профиле нет устройств','No devices in this profile')}</h2><p>${state.startupDiscoveryRetry?ui('Подключите устройство и запустите поиск.','Connect a device and start a search.'):ui('Добавьте устройство в свойствах профиля.','You can add a device in the profile properties.')}</p></div>`);
 const add = !firstSetup && !emptySearch && state.nativeAux?.page==='devices' && state.nativeAux.fields.some(field=>field.id===devicePresetField && field.enabled)
  ? action(ui('Добавить устройство','Add device'),'focus-device-setup',true)
  : '';
 const shortcuts = action(ui('К черновику сцены','Back to scene draft'),'return-editor-output-draft',false,'id="return-editor-output-draft" hidden')
  + startupDiscoveryAction() + add + pageButton('connections')
  + action(ui('Лампы Алисы','Alice lights'),'alice-open')
  + (outputPageAvailable('lcd') ? pageButton('lcd',ui('Настроить LCD','Set up LCD')) : '')
  + (outputPageAvailable('ambient') ? pageButton('ambient',ui('Настроить экран','Set up screen lighting')) : '');
 const description=firstSetup
  ? (candidates.length===1?ui('Prismestra добавляет найденное устройство в профиль.','Prismestra is adding the device to this profile.'):ui('Prismestra добавляет найденные устройства в профиль.','Prismestra is adding the devices to this profile.'))
  : ui('Изменения действуют после «Применить». Профиль сохраняется отдельно.','Choose Apply to use your changes. The profile is saved separately.');
 const editor=state.editor?.page==='devices'?state.editor:null;
 const inspected=editor?.deviceId??(editor?(state.draftDevices??state.devices)[editor.index]?.id:null);
 return heading(pages.devices,description,shortcuts)
  + startupSearchSummary
  + `<p id="startup-discovery-help" class="device-summary" hidden>${ui('OpenRGB не определил тип одного из устройств. Проверьте, есть ли подходящий тип в «Добавить устройство». После применения можно настроить привязку в «Подключениях».','OpenRGB could not identify a device type. Look for a matching type under Add device. After applying it, configure the binding in Connections.')}</p>`
  + `<div class="device-list">${entries}</div>`
  + (firstSetup||emptySearch?'':`<div id="device-properties"${inspected?` data-inspected-device="${esc(inspected)}"`:''} style="margin-top:24px">${nativeProperties()}</div>`);
}
function discoveredArgbRef(controller) {
 return state?.native&&typeof controller?.setupRef==='string'&&controller.setupRef?controller.setupRef:null;
}
let recoveryJournal = null, recoveryJournalSequence = 0;
const recoveryJournalLimit = 48;
const journalDate = new Intl.DateTimeFormat(english?'en':'ru', {dateStyle:'medium',timeStyle:'medium'});
function journalDevice(id) {
 return state?.devices.find(device=>device.id===id&&['canvas','ambient'].includes(device.role)&&
  !['home_assistant','unsupported'].includes(device.driver?.type));
}
function recoveryJournalButton(device) {
 return state?.recoveryJournal===true?
  `<button class="button" id="open-recovery-journal" data-action="recovery-journal"${device===undefined?'':` data-journal-device="${esc(device)}"`}>${ui('Журнал восстановления','Recovery journal')}</button>`:'';
}
function openRecoveryJournal(button) {
 if(closing||recoveryJournal||state?.recoveryJournal!==true)return;
 const device=button.dataset.journalDevice;
 if(device!==undefined&&!journalDevice(device))return;
 recoveryJournal={device,profile:state.profileRevision,opener:button,pending:false,timer:null};
 $('#recovery-journal-dialog').showModal();
 $('#journal-title').focus();
 requestRecoveryJournal();
}
function resetRecoveryJournal() {
 if(!recoveryJournal)return;
 const {opener,timer}=recoveryJournal;
 clearTimeout(timer);
 recoveryJournal=null;
 if(closing)return;
 if(opener.isConnected)opener.focus({preventScroll:true});
 else restoreFocus('#open-recovery-journal');
}
function closeRecoveryJournal() {
 if(!recoveryJournal)return;
 $('#recovery-journal-dialog').close();
 resetRecoveryJournal();
}
$('#recovery-journal-dialog').addEventListener('close',()=>{
 if(!$('#recovery-journal-dialog').open)resetRecoveryJournal();
});

function recoveryJournalScope() {
 const files=state?.profileFiles;
 return files?[files.edited?.id??null,files.output?.id??null]:null;
}
function requestRecoveryJournal() {
 const journal=recoveryJournal;
 if(!journal||closing)return;
 clearTimeout(journal.timer);
 const device=journalDevice(journal.device);
 $('#journal-scope').textContent=journal.device===undefined?ui('Все выходы','All outputs'):
  device?deviceLabel(device,state.devices):ui('Выбранный выход','Selected output');
 $('#journal-all').hidden=journal.device===undefined;
 $('#journal-entries').innerHTML='';
 journal.scope=recoveryJournalScope();
 $('#journal-refresh').setAttribute('aria-disabled','true');
 if(journal.scope&&journal.scope[0]!==journal.scope[1]){
  journal.pending=false;
  $('#journal-status').textContent=journal.scope[1]
   ?ui('Журнал временно недоступен. Подсветка использует другой профиль.',
    'The journal is temporarily unavailable. The lights are using a different profile.')
   :ui('Журнал временно недоступен. Сначала примените профиль к выходам.',
    'The journal is temporarily unavailable. Apply the profile to the outputs first.');
  return;
 }
 const request=recoveryJournalSequence=recoveryJournalSequence%0xffffffff+1;
 journal.request=request;
 journal.pending=true;
 $('#journal-status').textContent=ui('Читаем журнал…','Reading the journal…');
 const payload={op:'recovery_journal',request};
 if(journal.device!==undefined)payload.device=journal.device;
 if(!send(payload)){
  receiveRecoveryJournal({request,status:'unavailable'});
 }else if(journal.pending){
  journal.timer=setTimeout(()=>receiveRecoveryJournal({request,status:'unavailable'}),10000);
 }
}
function receiveRecoveryJournal({request,status,entries,truncated}) {
 const journal=recoveryJournal;
 if(!journal?.pending||request!==journal.request||journal.profile!==state?.profileRevision||
    !same(journal.scope,recoveryJournalScope()))return;
 journal.pending=false;
 clearTimeout(journal.timer);
 $('#journal-refresh').setAttribute('aria-disabled','false');
 const notices={
  unavailable:ui('Журнал недоступен. Попробуйте обновить.','The journal is unavailable. Try refreshing.'),
  busy:ui('Журнал занят. Попробуйте обновить.','The journal is busy. Try refreshing.'),
  invalid_device:ui('Выход больше недоступен. Откройте журнал всех выходов.','That output is unavailable. Open the journal for all outputs.'),
  stale:ui('Данные изменились во время чтения. Обновите журнал.','The data changed during the request. Refresh the journal.')
 };
 let message=Object.hasOwn(notices,status)?notices[status]:notices.unavailable;
 if(status==='ok'&&Array.isArray(entries)){
  const incidents=new Map();
  let count=0;
  for(const entry of entries.slice(0,recoveryJournalLimit)){
   if(!entry||entry.attribution!=='verified'||!['frame_lost','frame_resumed'].includes(entry.event)||
      typeof entry.incidentId!=='string'||
      !Number.isSafeInteger(entry.occurredAtUtcMs)||Math.abs(entry.occurredAtUtcMs)>8640000000000000||
      (journal.device!==undefined&&entry.deviceId!==journal.device))continue;
   const device=journalDevice(entry.deviceId);
   if(!device)continue;
   const key=JSON.stringify([device.id,entry.incidentId]);
   const incident=incidents.get(key)??{device,events:[]};
   incident.events.push(entry);
   incidents.set(key,incident);
   count++;
  }
  $('#journal-entries').innerHTML=[...incidents.values()].map(({device,events})=>{
   const label=deviceLabel(device,state.devices);
   const transport=transportLabels.get(device.driver?.type)??ui('Неизвестный транспорт','Unknown transport');
   const outcomes=events.map(entry=>{
    const time=new Date(entry.occurredAtUtcMs);
    const label=entry.event==='frame_lost'?ui('Передача прервалась','Frame delivery stopped'):
     ui('Передача возобновилась','Frame delivery resumed');
    const revision=/^[a-f0-9]{40}$/i.test(entry.revision??'')?entry.revision.slice(0,8):'';
    const build=typeof entry.buildVersion==='string'&&entry.buildVersion?
     `<small>${ui('Сборка','Build')} ${esc(entry.buildVersion)}${revision?` · ${esc(revision)}`:''}</small>`:'';
    return `<li><strong>${label}</strong> <time datetime="${time.toISOString()}">${esc(journalDate.format(time))}</time>${build}</li>`;
   }).join('');
   const complete=events.some(entry=>entry.event==='frame_lost')&&events.some(entry=>entry.event==='frame_resumed');
   return `<li class="journal-incident"><h3>${esc(label)}</h3><p class="muted">${esc(transport)} · <code>${esc(device.id)}</code></p>
    <ul>${outcomes}</ul>${complete?'':`<p class="muted">${ui('Парного события в этой выборке нет.','The matching event is absent from these results.')}</p>`}</li>`;
  }).join('');
  message=count?ui(`Событий: ${count}.`,`Events: ${count}.`):ui('Событий восстановления не найдено.','No recovery events found.');
  if(truncated===true)message+=' '+ui('Показана только последняя доступная часть журнала.','Only the most recent available part of the journal is shown.');
 }
 $('#journal-status').textContent=message;
}
function openArgbChannels(device,label,restoreFocus,returnToDiscovery,fallbackChannels) {
 window.argbChannel?.open(device,label,{
  list: request=>send({op:'argb_channels',...request}),
  save: request=>send({op:'argb_channel_save',...request}),
  restoreFocus,
  returnToDiscovery,
  fallbackChannels,
 });
}
function focusArgbDiscovery() {
 restoreFocus('[data-action="retry-startup-discovery"]');
}
function emptySourceChoices(id, mode, searching) {
 if(id===1109)return ui('Добавьте датчик в разделе «Датчики».','Add a sensor under Sensors.');
 if(id!==1101)return ui('Нет доступных вариантов.','No options available.');
 if(searching)return ui('Результаты появятся после завершения поиска.','Results will appear after the search finishes.');
 if(mode==='2')return ui('Нет результатов поиска. Нажмите «Найти датчики», когда кнопка доступна.','No search results. Select Find sensors when available.');
 if(mode==='1')return ui('Добавьте температурный вход в разделе «Температуры».','Add a temperature input in Temperatures.');
 return ui('Нет сохранённых датчиков. Добавьте датчик или запустите поиск в разделе «Обнаружение».','No saved sensors. Add a sensor or search under Discovery.');
}
function nativeActionButton(form,item) {
 const label=english&&form.page==='sources'?englishSourceActions[item.id]??item.label:item.label;
 return `<button class="button" data-native-action="${esc(item.id)}" data-native-control ${nativeControlDisabled({dataset:{nativeAction:String(item.id)}})?'disabled':''}>${esc(label)}</button>`;
}
function renderNativeForm(form=nativeFormForView()) {
 if(!form||form.page!==view)return `<div class="native-wait" role="status">${ui('Загрузка настроек…','Loading settings…')}</div>`;
 const notice=form.notice?`<p class="parameter-note" role="status">${esc(form.notice)}</p>`:'';
 const scheduleImpact=form.page==='schedule'&&state.schedulePreview===true?
  '<div id="schedule-impact" class="parameter-note" role="status" aria-atomic="true" hidden><div id="schedule-impact-status"></div><div id="schedule-impact-now"></div><div id="schedule-impact-next"></div></div>':'';
 const sources=form.page==='sources';
 const sourceMode=sources?String(form.fields.find(field=>Number(field.id)===1100)?.value):null;
 const searching=sources&&sourceSearchActive(form,state.temperatureStatus);
 const sensorChoice=sources&&sourceMode==='0'?form.fields.find(field=>Number(field.id)===1101):null;
 const existingSensor=sensorChoice?.choices.some(choice=>String(choice.value)===sensorChoice.value);
 const notes=form.notes.slice(sources?1:0).map(note=>`<p class="parameter-note">${esc(note)}</p>`).join('');
 const reading=sources?sourceReadingText(form):'';
 const sourceStatus=sources?`<div class="source-reading-slot"><p id="source-reading-status" class="parameter-note" role="status"${reading?'':' hidden'}>${esc(reading)}</p></div>`:'';
 const bindingHelp=form.page==='connections'&&form.actions.some(item=>item.id===saveConnectionBinding&&item.accepts_staged_text)
  ? `<p class="parameter-note">${ui('Кнопка «Применить» сохранит привязку и предложит переключить подключения, если это доступно.','Apply saves the binding and offers to switch connections when available.')}</p>`
  : '';
 const selected=form.page==='connections'?form.fields.find(field=>field.id===connectionTargetField)?.value:null;
 // Connections lists applied devices in profile order before any monitor targets.
 const connectionDevice=typeof selected==='string'&&/^\d+$/.test(selected)?state.devices[Number(selected)]:null;
 const bleHelp=bleBindingMethod(connectionDevice?.driver?.type);
 const journal=journalDevice(connectionDevice?.id)?recoveryJournalButton(connectionDevice.id):'';
 return `<section class="native-properties"><div class="parameter-panel">${notice}${sourceStatus}<div class="native-form">${form.fields.map((field,index)=>{
  const help=field.id===connectionEndpointField?bleHelp:'';
  const sensorName=sources&&Number(field.id)===1102&&field.kind==='text';
  const fixedSensorName=existingSensor&&sensorName;
  const id='native-field-'+index,common=`id="${id}" data-native-field="${esc(field.id)}" data-native-kind="${esc(field.kind)}" data-native-control ${nativeControlDisabled({dataset:{nativeField:String(field.id)}})?'disabled':''} ${help?'aria-describedby="ble-connection-help"':''}`;
  const label=english&&form.page==='sources'?englishSourceFields[field.id]??field.label:field.label;
  if(sources&&field.kind==='select'&&!field.choices.some(choice=>
   !['','Выберите…','Choose…'].includes(choice.label.trim()))) {
   const emptyChoices=emptySourceChoices(Number(field.id),sourceMode,searching);
   return `<div class="native-field"><span>${esc(label)}</span><span></span><div class="field-help"><small>${emptyChoices}</small></div></div>`;
  }
  if(field.kind==='checkbox')return `<label class="native-group" for="${id}"><input type="checkbox" ${common} ${field.value==='true'?'checked':''}>${esc(label)}</label>`;
  const control=field.kind==='select'?`<select ${common}>${!field.choices.some(choice=>String(choice.value)===String(field.value))?`<option value="" disabled selected>${ui('Выберите…','Choose…')}</option>`:''}${field.choices.map(choice=>{
   const label=english&&form.page==='sources'
    ? ({1100:['Sensors','Bindings','Discovery'],1108:['Lighting and LCD']}[field.id]?.[choice.value]??choice.label)
    : choice.label;
   return `<option value="${esc(choice.value)}" ${String(choice.value)===field.value?'selected':''}>${esc(label)}</option>`;
  }).join('')}</select>`:`<input ${common} type="${field.kind==='secret'?'password':'text'}" autocomplete="off" value="${field.kind==='secret'?'':esc(nativeValue(field))}"${fixedSensorName?' readonly':''}${sensorName?' aria-describedby="sensor-name-help"':''}>`;
  const supplemental=(help?`<small id="ble-connection-help">${help}</small>`:'')+
   (sensorName?`<small id="sensor-name-help"${fixedSensorName||sourceNameRejected?'':' hidden'}>${sourceNameRule()}</small>`:'');
  return `<div class="native-field"><label for="${id}">${esc(label)}</label>${control}${sources?`<div class="field-help">${supplemental}</div>`:supplemental}</div>`;
 }).join('')}</div>${bindingHelp}${scheduleImpact}<div class="native-property-actions">${journal}${form.actions.filter(item=>
  !((form.page==='schedule'&&item.id===applySchedule)||(sources&&[saveSensor,1107].includes(item.id))||
    (form.page==='connections'&&(item.id===saveConnectionBinding||item.id===applySavedConnections)))).map(item=>nativeActionButton(form,item)).join('')}${sources?'':`<button class="button" data-action="discard-page-fields" data-local-discard ${currentPageStaged()?'':'hidden'}>${ui('Отменить незавершённый ввод','Discard unfinished input')}</button>`}</div>${notes}</div></section>`;
}
let signInSettingsVisible=false;
function renderSignInStartup() {
 const startup=state.signInStartup;
 if(!startup)return '';
 const {enabled,error,pending}=startup;
 const note=pending
  ? ui('Ожидание Windows…','Waiting for Windows…')
  : error ? ui('Не удалось проверить или изменить автозапуск.','Could not check or change sign-in startup.')
  : enabled===null ? ui('Проверяем автозапуск…','Checking sign-in startup…')
  : ui('Для изменения Windows запросит подтверждение.','Windows will ask for approval to change this setting.');
 return `<section class="parameter-panel"><h2>${ui('Автозапуск','Windows startup')}</h2>
  <label class="native-group" for="sign-in-startup"><input id="sign-in-startup" type="checkbox" aria-describedby="sign-in-startup-status" ${(preferenceValue('startup')??enabled)===true?'checked':''} ${enabled===null||pending||settingsInFlight?'disabled':''}>${ui('Запускать Prismestra при входе в Windows','Start Prismestra when I sign in')}</label>
  <p class="parameter-note" id="sign-in-startup-status" role="status">${note}${error?` ${esc(error)}`:''}</p>
  ${error&&enabled===null?`<button class="button" data-action="read-sign-in-startup">${ui('Повторить проверку','Check again')}</button>`:''}</section>`;
}
function profileFileName(file) {
 const format=['json','zip'].includes(file?.format)?file.format.toUpperCase():'';
 return [file?.name,format].filter(Boolean).join(' · ');
}
function profileFileStatus() {
 if(pendingProfileFile)return ui('Выполняется операция с профилем…','Working on the profile…');
 const result=profileFileResult;
 if(!result)return '';
 if(result.outcome==='cancelled')return ui('Операция отменена.','Operation cancelled.');
 if(result.outcome==='error'){
  const message=result.message;
  if(message&&english&&editorErrors.has(message))return editorErrors.get(message);
  if(message&&(english?!hasCyrillic(message):hasCyrillic(message)))return message;
  return ui('Не удалось выполнить операцию с профилем.','Could not complete the profile operation.');
 }
 const completed={
  open:ui('Профиль открыт в предпросмотре.','Profile opened in preview.'),
  save:ui('Профиль сохранён.','Profile saved.'),
  save_profile_copy:ui('Копия профиля сохранена.','Profile copy saved.'),
  export:ui('Профиль и медиа экспортированы.','Profile and media exported.')
 }[result.action];
 return [completed,profileFileName(result.file)].filter(Boolean).join(' ');
}
function requestProfileFile(action) {
 if(view!=='settings'||pendingProfileFile||busy())return;
 profileFileResult=null;
 const request=state.profileFiles?++profileFileRequest:null;
 if(send({op:action,...(request===null?{}:{request})},true)){
  pendingProfileFile={action,request};
  syncControls();
 }
}
function receiveProfileFile(message) {
 if(!pendingProfileFile||message.action!==pendingProfileFile.action||message.request!==pendingProfileFile.request)return;
 if(!['ok','cancelled','error'].includes(message.outcome))return;
 pendingProfileFile=null;
 commandPending=false;
 awaitingCommandAck=false;
 profileFileResult=message;
 syncControls();
}
function renderProfileSettings() {
 const installed=state?.installedProfile===true;
 const path=state?.profilePath;
 const {edited,output,startup}=state?.profileFiles??{};
 const file=profileFileName(edited)||path?.split(/[\\/]/).pop()||ui('Без файла','No file');
 const shownRole=(role,label)=>role&&role.id!==edited?.id
  ? `<p class="parameter-note">${label} · ${esc(profileFileName(role))}
   ${role.name===edited?.name?ui('(другой файл с тем же именем)','(a different file with the same name)'):''}</p>`:'';
 const preview=edited&&edited.id!==output?.id;
 const exportDescription=ui('При экспорте используется ZIP. Библиотека сцен и локальные привязки хранятся отдельно.',
  'Export writes a ZIP file. The scene library and local bindings are stored separately.');
 const saveLabel=installed?ui('Сохранить активный профиль','Save active profile'):ui('Сохранить профиль…','Save profile…');
 const saveHint=installed?ui('Профиль для следующего запуска','Profile for the next launch'):ui('Файл профиля JSON','JSON profile file');
 const copyHint=ui('Записывает отдельный файл. Стартовый профиль остаётся прежним.',
  'Writes a separate file and keeps your startup profile.');
 return `<section class="parameter-panel" id="profile-settings"><h2>${ui('Профиль','Profile')}</h2>
  <p class="parameter-note" title="${esc(path||'')}">${ui('Открыт в редакторе','Open in editor')} · ${esc(file)}</p>
  ${shownRole(output,ui('Управляет выводом','Controls the outputs'))}
  ${shownRole(startup,ui('При следующем запуске','On next launch'))}
  ${preview?`<p class="parameter-note">${ui('Открыт предпросмотр. Примените подключения для переключения вывода.','Preview is open. Apply Connections to switch the outputs.')}
   ${pageButton('connections',ui('К подключениям','Go to Connections'))}</p>`:''}
  <div class="settings-links">
   ${action(ui('Открыть профиль…','Open profile…'),'open')}
   ${action(saveLabel,'save',false,`title="${esc(saveHint)}"`)}
   ${installed?action(ui('Сохранить копию JSON…','Save a JSON copy…'),'save-profile-copy',false,`title="${esc(copyHint)}"`):''}
   ${action(ui('Экспортировать профиль и медиа (ZIP)…','Export profile and media (ZIP)…'),'export',false,'aria-describedby="profile-export-scope"')}
  </div>
  <p id="profile-export-scope" class="parameter-note">${exportDescription}</p>
  <p id="profile-operation-status" class="parameter-note" role="status" hidden></p>
 </section>`;
}
function renderSettings() {
 const preference=state.preferredUiLanguage;
 const draftLanguage=preferenceValue('language')??preference;
 const language=preference==='en'||preference==='ru' ? `<section class="parameter-panel">
   <h2>${ui('Язык приложения','Application language')}</h2>
   <div class="native-field"><label for="ui-language">${ui('Язык','Language')}</label>
   <select id="ui-language" data-mutation aria-disabled="${!!busy()}" aria-describedby="ui-language-status">
    <option value="en" lang="en" ${draftLanguage==='en'?'selected':''}>English</option>
    <option value="ru" lang="ru" ${draftLanguage==='ru'?'selected':''}>Русский</option>
   </select></div>
   <p id="ui-language-status" class="parameter-note" role="status">${languagePreferenceStatus()}</p>
  </section>` : '';
 const schedule = state.schedule?.enabled
  ? (state.schedule.paused ? ui('Расписание на паузе','Schedule paused') : ui('Расписание активно','Schedule active'))
  : ui('Расписание выключено','Schedule off');
 return heading(pages.settings,ui('Настройки приложения и профиля.','Application and profile settings.'))
  + `<div class="settings-sections">${renderProfileSettings()}${renderSignInStartup()}${language}
    <button class="button" data-action="discard-page-fields" data-local-discard ${currentPageStaged()?'':'hidden'}>${ui('Отменить изменения настроек','Discard settings changes')}</button>
    <section class="parameter-panel"><h2>${ui('Диагностика','Diagnostics')}</h2><div class="settings-links">${pageButton('temperatures')}${pageButton('connections')}${pageButton('sources',ui('Источники температур','Temperature sources'))}${recoveryJournalButton()}</div></section>
    <section class="parameter-panel"><h2>${ui('Алиса','Alice')}</h2><div class="settings-links"><button class="button" data-action="alice-open">${ui('Управление лампами','Lamp controls')}</button></div></section>
    <section class="parameter-panel"><h2>${ui('Расписание','Schedule')}</h2><p class="parameter-note">${schedule}</p><div class="settings-links">${pageButton('schedule',ui('Управлять расписанием','Manage schedule'))}</div></section>
  </div>`;
}

function renderProfilePage() {
 if (view==='settings') return renderSettings();
 if (outputPage(view)) {
  if(detachedOutputEdits()){
   return heading(pages[view],ui('Выход больше не выбран. Незавершённый ввод сохранён для этого выхода.','This output is no longer selected. Unfinished input is kept for this output.'))
    + `<div class="native-property-actions">${action(ui('Отменить незавершённый ввод','Discard unfinished input'),'discard-page-fields')}</div>`;
  }
  const available = outputPageAvailable(view);
  const lcd=selectedLcdId();
  const check=view==='lcd'
   ?available?`<button id="lcd-connection-heading" class="button" data-view="connections" ${lcd?`data-connection-device="${esc(lcd)}" data-mutation ${disabled()}`:'disabled'}>${ui('Проверить подключение','Check connection')}</button>`:''
   :available?pageButton('connections',ui('Проверить подключение','Check connection')):'';
  const actions = check
   + (available && view==='lcd' ? pageButton('temperatures') : '') + pageButton('devices',ui('К устройствам','Back to Devices'));
  return heading(pages[view],available?ui('Настройки локального профиля.','Settings for the local profile.'):ui('В применённом профиле нет такого выхода.','The applied profile has no output of this type.'),actions)
   + nativeProperties();
 }
 const back=view==='connections'&&lcdRouteAvailable(lcdConnectionReturn)?pageButton('lcd',ui('К LCD','Back to LCD')):
  pageButton('settings',ui('К настройкам','Back to Settings'));
 return heading(pages[view],ui('Настройки локального профиля.','Settings for the local profile.'),back)
  + (advancedPage()?renderNativeForm():nativeProperties());
}

function pageHasEdits() {
 return stagedDirty() || placementDirty() || (state?.nativeForm?.page===view&&state.nativeForm.dirty)
  || (state?.editor?.page===view&&state.editor.dirty);
}

function recoverRemovedDeviceFocus(id,oldRows) {
 if($(deviceFocusKey(id)))return false;
 const index=oldRows.findIndex(row=>row.dataset.deviceId===id);
 if(index<0)return false;
 const label=oldRows[index].closest('.device')?.querySelector('h2')?.textContent;
 deviceInspection=null;
 const text=label
  ?ui(`${label} больше не в списке устройств.`,`${label} is no longer in the device list.`)
  :ui('Выход больше не в списке устройств.','The output is no longer in the device list.');
 deviceRemovalAnnouncement={id,text};
 const remaining=[...document.querySelectorAll('.device-list [data-device-id]')].filter(row=>!row.disabled);
 const ids=new Set(remaining.map(row=>row.dataset.deviceId));
 let neighbor;
 for(let distance=1;distance<oldRows.length&&!neighbor;distance++){
  const right=oldRows[index+distance]?.dataset.deviceId;
  const left=oldRows[index-distance]?.dataset.deviceId;
  if(ids.has(right))neighbor=right;
  else if(ids.has(left))neighbor=left;
 }
 neighbor??=remaining[Math.min(index,remaining.length-1)]?.dataset.deviceId;
 if(neighbor)restoreFocus(deviceFocusKey(neighbor),null,true);
 else focusHeading(true);
 return true;
}
function render() {
 if(deferRender())return;renderQueued=false;
 if(!busy()&&!pendingView&&!pageHasEdits()&&!outputPageAvailable(view)){
  changeView('devices');
  return;
 }
 const key=focusKey(),node=document.activeElement,selection=typeof node?.selectionStart==='number'?[node.selectionStart,node.selectionEnd]:null;
 const focusedDevice=view==='devices'?(node?.dataset?.deviceId??node?.closest?.('#device-properties')?.dataset?.inspectedDevice):null;
 const oldRows=focusedDevice?[...document.querySelectorAll('.device-list [data-device-id]')]:[];
 const headingFocused = node === $('#main h1');
 const returnKey = headingFocused?(view==='settings'?settingsFocusReturn:view==='lcd'?lcdFocusReturn:null):null;
 const returnScene=view==='library'&&libraryReturn?.profile===state?.profileRevision?libraryReturn?.id??null:null;
 if(view==='library')libraryReturn=null;
 settingsFocusReturn = null;
 lcdFocusReturn = null;
 const hiddenNavFocused = node?.closest?.('nav') && !outputPageAvailable(node.dataset.view);
 renderedOutputEditor = outputPage(view)&&state?.editor?.page===view?state.editor:null;
 setAttributeIfChanged($('#main'),'data-form-shell',['devices','sources'].includes(view)?view:'');
 const selectedPage = settingsPages.includes(view)?'settings':view;
 const knownIds = new Set(view==='devices' ? [...state?.devices??[],...state?.draftDevices??[]].map(device=>device.id) : []);
 const candidates = view==='devices' ? (state?.deviceCandidates??[]).filter(candidate=>!knownIds.has(candidate.id)) : [];
 $('nav').innerHTML=Object.entries(pages).filter(([key])=>!settingsPages.includes(key)&&outputPageAvailable(key)).map(([key,title])=>`<button data-view="${key}" class="${selectedPage===key?'active':''}" aria-label="${title}" title="${title}" ${selectedPage===key?'aria-current="page"':''}>${icon(key)}<span>${title}</span></button>`).join('');
 if(!state)$('#main').innerHTML=`<div class="native-wait"><h1>${ui('Подключение к Prismestra…','Connecting to Prismestra…')}</h1><p>${ui('Ожидание локального профиля.','Waiting for the local profile.')}</p></div>`;
 else $('#main').innerHTML=view==='library'?renderLibrary():view==='editor'?renderScene():view==='devices'?renderDevices(candidates):renderProfilePage();
 document.querySelectorAll('[data-native-kind="secret"]').forEach(input=>{const staged=formStages.get(stageKey('native',input.dataset.nativeField));if(staged)input.value=staged.value;});
 if(view==='devices')window.outputMap?.mount(state,send,currentGenericStages);
 stopCardMotion();syncPlacementPreview();syncControls(node?.dataset?.outputRetry);paintPreview();paintLibraryPreviews();
 if(placementOpen)paintPlacement();
 if(!focusedDevice||!recoverRemovedDeviceFocus(focusedDevice,oldRows)){
  if(returnScene!==null)restoreLibraryFocus(returnScene);
  else if(returnKey)restoreFocus(returnKey,null,true);
  else if((key==='#lcd-placement-card'&&$('#lcd-placement-card')?.hidden)||
    (key==='#lcd-placement-sensor-trigger'&&$('#lcd-placement-sensor')?.hidden))restoreFocus('#lcd-placement-stage');
  else if(headingFocused || (node?.dataset?.field && detachedOutputEdits()))focusHeading();
  else if(hiddenNavFocused)$('nav [data-view="devices"]')?.focus({preventScroll:true});
  else restoreFocus(key,selection,view==='devices'&&!!node?.dataset?.deviceId);
 }
 syncCardMotion();
 syncEditorPreview();
 announceDeviceDiscovery(candidates);
 syncDeviceAnnouncement();
 const signInVisible=view==='settings'&&!!state?.signInStartup;
 if(signInVisible&&!signInSettingsVisible)send({op:'read_sign_in_startup'});
 signInSettingsVisible=signInVisible;
}
function flushPreview(force=false) {
 clearTimeout(previewTimer);previewTimer=null;
 if(!draft||(!previewQueued&&!force))return;
 previewQueued=true;
 if(send({op:'preview_scene',scene:draft,origin:draftOrigin}))previewQueued=false;
 if(placementOpen){syncPlacementPreview();updatePlacementPreview();}
}
function requestPreview() {if(closing)return;previewQueued=true;clearTimeout(previewTimer);previewTimer=setTimeout(()=>flushPreview(),90);}
function editDraft() {syncControls();requestPreview();}
let paintedFooterFrame, paintedFooterBrightness;
function paintFooterPreview() {
 const full=activeBrightnessDraft&&state.footerPreviewFull;
 const next=full||state?.footerPreview;
 const brightness=full?activeBrightnessDraft.brightness/100:1;
 if(next===paintedFooterFrame&&brightness===paintedFooterBrightness)return;
 paintedFooterFrame=next;paintedFooterBrightness=brightness;
 const canvas=$('#player-art');
 canvas.hidden=!paintPixels(canvas,next,brightness);
}
function paintPixels(canvas,pixelsFrame,brightness=1) {
 if(!canvas || !pixelsFrame || !Number.isInteger(pixelsFrame.width)||!Number.isInteger(pixelsFrame.height)||pixelsFrame.width<1||pixelsFrame.height<1||pixelsFrame.width*pixelsFrame.height>1048576||!Array.isArray(pixelsFrame.colors)||pixelsFrame.colors.length!==pixelsFrame.width*pixelsFrame.height)return;
 if(canvas.width!==pixelsFrame.width)canvas.width=pixelsFrame.width;
 if(canvas.height!==pixelsFrame.height)canvas.height=pixelsFrame.height;
 const ctx=canvas.getContext('2d'),pixels=ctx.createImageData(pixelsFrame.width,pixelsFrame.height);
 pixelsFrame.colors.forEach((c,i)=>{
  pixels.data[i*4]=((c>>>16)&255)*brightness;
  pixels.data[i*4+1]=((c>>>8)&255)*brightness;
  pixels.data[i*4+2]=(c&255)*brightness;
  pixels.data[i*4+3]=255;
 });
 ctx.putImageData(pixels,0,0);
 return true;
}
function paintPreview() {paintPixels($('#stage'),frame);}
function positionPlacementControls(bounds,cellX,cellY,cssWidth,cssHeight,percent) {
 const box=$('#placement-frame');
 if(box)box.hidden=!bounds;
 let area=null;
 if(bounds){
  const [left,top,right,bottom]=bounds;
  area=[left*cellX,top*cellY,(right+1)*cellX,(bottom+1)*cellY];
  if(box)Object.assign(box.style,{left:area[0]+'px',top:area[1]+'px',width:(area[2]-area[0])+'px',height:(area[3]-area[1])+'px'});
 }
 const preview=currentPlacementPreview();
 if(placementScalable())placementLastScalable=placementSelection;
 else if(preview?.availability&&preview.availability!=='pending')placementLastScalable=null;
 const canScale=bounds&&placementLastScalable===placementSelection;
 const separate=(start,end,length)=>{
  const low=Math.max(14,Math.min(length-42,start));
  return [low,Math.max(low+28,Math.min(length-14,end))];
 };
 const coordinates=canScale?[...separate(area[0],area[2],cssWidth),...separate(area[1],area[3],cssHeight)]:null;
 for(const [vertical,horizontal] of ['nw','ne','sw','se']){
  const handle=$('#placement-'+vertical+horizontal);
  if(!handle)continue;
  handle.hidden=!coordinates;
  handle.setAttribute('aria-disabled',String(!placementScalable()||busy()));
  if(!coordinates)continue;
  handle.style.left=coordinates[horizontal==='w'?0:1]+'px';
  handle.style.top=coordinates[vertical==='n'?2:3]+'px';
 }
 const size=$('#placement-size');
 if(size){
  const value=bounds?`${bounds[0]}, ${bounds[1]} · ${bounds[2]-bounds[0]+1} × ${bounds[3]-bounds[1]+1}${percent===undefined?'':` · ${percent}%`}`:'';
  if(size.textContent!==value)size.textContent=value;
 }
}
function paintPlacement(change=null) {
 const overlay=$('#placement-leds'),object=selectedPlacement();
 if(!overlay||!state?.canvasPlacement)return;
 const cssWidth=overlay.clientWidth,cssHeight=overlay.clientHeight;
 if(!cssWidth||!cssHeight)return;
 const dpr=window.devicePixelRatio||1;
 overlay.width=Math.round(cssWidth*dpr);overlay.height=Math.round(cssHeight*dpr);
 const ctx=overlay.getContext('2d');
 const {width,height}=state.canvasPlacement;
 ctx.scale(overlay.width/width,overlay.height/height);
 ctx.lineWidth=width/cssWidth;
 const appliedChange=change?.problem?null:change;
 const {dx=0,dy=0,entries:scaled,bounds:scaledBounds,percent}=appliedChange??{};
 const bounds=scaledBounds??object?.bounds?.map((value,index)=>value+(index%2?dy:dx));
 positionPlacementControls(bounds,cssWidth/width,cssHeight/height,cssWidth,cssHeight,percent);
 if(bounds){
  const [left,top,right,bottom]=bounds;
  ctx.strokeStyle='#080d15';
  ctx.lineWidth=3*width/cssWidth;
  ctx.strokeRect(left,top,right-left+1,bottom-top+1);
  ctx.strokeStyle='#ffffff';
  ctx.lineWidth=width/cssWidth;
  ctx.strokeRect(left,top,right-left+1,bottom-top+1);
 }
 if(!placementPreview||placementPreview.revision!==state.draftMapRevision)return;
 const order=[...placementPreview.results.keys()].filter(id=>id!==placementSelection);
 order.push(placementSelection);
 for(const id of order){
  const selected=id===placementSelection;
  const [shiftX,shiftY]=selected?[dx,dy]:[0,0];
  const radius=selected?4:2.5;
  const preview=placementPreview.results.get(id);
  const entries=selected&&scaled?scaled:preview?.availability==='ready'?preview.entries:[];
  for(const {x,y,color} of entries){
   const px=x+shiftX+0.5,py=y+shiftY+0.5;
   const sampled=frame&&(scaled&&selected||shiftX||shiftY)?frame.colors?.[Math.floor(py/height*frame.height)*frame.width+Math.floor(px/width*frame.width)]:null;
   const pixel=sampled??color;
   ctx.beginPath();
   ctx.ellipse(px,py,radius*width/cssWidth,radius*height/cssHeight,0,0,2*Math.PI);
   ctx.fillStyle=Number.isInteger(pixel)?hex(pixel):'#657184';
   ctx.fill();
   ctx.lineWidth=3*width/cssWidth;
   ctx.strokeStyle='#080d15';
   ctx.stroke();
   ctx.lineWidth=width/cssWidth;
   ctx.strokeStyle=selected?'#ffffff':'#ffffff9e';
   ctx.stroke();
  }
 }
}
let editorPreviewVisible=false;
function syncEditorPreview() {
 const visible=!!state&&view==='editor'&&!document.hidden;
 if(visible===editorPreviewVisible)return;
 if(send({op:'editor_preview_visible',visible})){
  editorPreviewVisible=visible;
  if(!visible)frame=null;
 }
}
const cardPosters=new Map(), visibleCardCanvases=new Set();
let cardPosterObserver=null, pendingCardPoster=null, cardPosterTimeout=null, cardPosterRaf=null;
function cardStill(entry) {
 const poster=cardPosters.get(entry?.id);
 return (poster&&same(poster.scene,entry.scene)?poster.frame:null)??entry?.preview;
}
function paintLibraryPreviews() {
 cardPosterObserver?.disconnect();
 visibleCardCanvases.clear();
 const entries=new Map(state?.library.map(entry=>[entry.id,entry]));
 for(const [id,poster] of cardPosters){
  if(!same(entries.get(id)?.scene,poster.scene))cardPosters.delete(id);
 }
 const canvases=document.querySelectorAll('[data-library-preview]');
 canvases.forEach(canvas=>paintPixels(canvas,cardStill(entries.get(canvas.dataset.libraryPreview))));
 if(state?.cardPosterVersion!==1||!window.IntersectionObserver||!canvases.length)return;
 cardPosterObserver??=new window.IntersectionObserver(changes=>{
  for(const {target,isIntersecting} of changes){
   if(isIntersecting&&target.isConnected)visibleCardCanvases.add(target);
   else visibleCardCanvases.delete(target);
  }
  queueCardPoster();
 });
 canvases.forEach(canvas=>cardPosterObserver.observe(canvas));
}
function queueCardPoster() {
 if(cardPosterRaf===null&&pendingCardPoster===null&&visibleCardCanvases.size&&view==='library'&&!closing&&!document.hidden)
  cardPosterRaf=requestAnimationFrame(requestCardPoster);
}
function requestCardPoster() {
 cardPosterRaf=null;
 if(view!=='library'||closing||document.hidden||state?.cardPosterVersion!==1)return;
 const now=performance.now();
 for(const canvas of visibleCardCanvases){
  const id=canvas.dataset.libraryPreview;
  const entry=state.library.find(item=>item.id===id);
  const cached=cardPosters.get(id);
  if(!canvas.isConnected||!entry||(cached&&(cached.retryAfter===undefined||now<cached.retryAfter)))continue;
  const request=++cardRequest;
  if(!send({op:'card_preview',id,request,high_detail:true,poster:true}))return;
  const poster={scene:entry.scene,frame:null,attempts:(cached?.attempts??0)+1};
  cardPosters.set(id,poster);
  pendingCardPoster={id,request,poster};
  cardPosterTimeout=setTimeout(()=>{
   if(poster.attempts<3)poster.retryAfter=performance.now()+5000*poster.attempts;
   finishCardPoster();
  },5000);
  if(cardPosters.size>64){
   const visible=new Set([...visibleCardCanvases].map(canvas=>canvas.dataset.libraryPreview));
   for(const cached of cardPosters.keys()){
    if(!visible.has(cached)){cardPosters.delete(cached);break;}
   }
  }
  return;
 }
}
function finishCardPoster() {
 clearTimeout(cardPosterTimeout);
 pendingCardPoster=null;
 queueCardPoster();
}
function receiveCardPoster(message) {
 if(!pendingCardPoster||message.id!==pendingCardPoster.id||message.request!==pendingCardPoster.request)return;
 const {id,poster}=pendingCardPoster;
 const current=state?.library.find(entry=>entry.id===id);
 if(cardPosters.get(id)===poster&&same(current?.scene,poster.scene)){
  poster.frame=message.frame;
  for(const canvas of visibleCardCanvases){
   if(canvas.isConnected&&canvas.dataset.libraryPreview===id&&canvas!==cardMotion?.canvas)
    paintPixels(canvas,poster.frame);
  }
 }
 finishCardPoster();
}
const reducedCardMotion=window.matchMedia?.('(prefers-reduced-motion: reduce)');
let cardMotion=null, cardMotionTimer=null, cardMotionRaf=null, cardRequest=0, lastCardRequest=-Infinity, nextCardFrame=-Infinity;
function cancelCardCallbacks() {
 clearTimeout(cardMotionTimer);cardMotionTimer=null;
 if(cardMotionRaf!==null)window.cancelAnimationFrame(cardMotionRaf);
 cardMotionRaf=null;
}
function stopCardMotion() {
 cancelCardCallbacks();
 if(!cardMotion)return;
 const {canvas,id}=cardMotion;
 cardMotion=null;
 if(canvas.isConnected)paintPixels(canvas,cardStill(state?.library.find(item=>item.id===id)));
}
function syncCardMotion() {
 const button=view==='library'&&!closing&&!document.hidden&&document.hasFocus?.()!==false&&!reducedCardMotion?.matches
  ? $('.scene-card:hover .scene-preview')||$('.scene-card:focus-within .scene-preview')
  : null;
 const canvas=button?.querySelector?.('[data-library-preview]');
 const entry=canvas&&state.library.find(item=>item.id===button.dataset.preview);
 if(canvas===cardMotion?.canvas)return;
 stopCardMotion();
 if(!canvas||entry?.animated===false||contextEffects.has(entry?.scene.effect)||reactiveEffects.has(entry?.scene.effect))return;
 cardMotion={canvas,id:button.dataset.preview,first:true,pending:null};
 requestCardFrame();
}
function requestCardFrame() {
 cardMotionRaf=null;
 if(!cardMotion)return;
 if(!cardMotion.canvas.isConnected||closing||document.hidden){stopCardMotion();return;}
 const now=performance.now();
 const highDetail=state.cardPreviewIntervalMs>0;
 const interval=highDetail?state.cardPreviewIntervalMs:125;
 const deadline=highDetail?nextCardFrame:lastCardRequest+interval;
 if(cardMotion.pending!==null&&now-lastCardRequest>=1000){
  cardMotion.pending=null;cardMotion.first=true;
 }
 if(cardMotion.pending===null&&now>=deadline){
  const request=++cardRequest;
  const command={op:'card_preview',id:cardMotion.id,request,start:cardMotion.first};
  if(highDetail)command.high_detail=true;
  if(!send(command)){
   stopCardMotion();return;
  }
  cardMotion.pending=request;lastCardRequest=now;
  nextCardFrame=Number.isFinite(deadline)?Math.max(now-interval,deadline)+interval:now+interval;
 }
 if(cardMotion.pending===null&&highDetail){
  cardMotionRaf=requestAnimationFrame(requestCardFrame);
  return;
 }
 const next=cardMotion.pending===null?deadline:lastCardRequest+1000;
 cardMotionTimer=setTimeout(requestCardFrame,Math.max(1,Math.ceil(next-now)));
}
function receiveCardFrame(message) {
 if(!cardMotion||message.id!==cardMotion.id||message.request!==cardMotion.pending)return;
 cardMotion.pending=null;
 if(message.frame){
  cardMotion.first=false;
  paintPixels(cardMotion.canvas,message.frame);
 }else if(state.cardPreviewIntervalMs>0){
  nextCardFrame=Math.min(nextCardFrame,performance.now()+4);
 }
 cancelCardCallbacks();requestCardFrame();
}
function restoreLibraryFocus(id) {
 const key='#main [data-preview="'+CSS.escape(id)+'"]';
 if($(key))restoreFocus(key,null,true);
 else if($('#search'))restoreFocus('#search',null,true);
 else focusHeading(true);
}
function sourceHasEdits() {
 return currentPageStaged()||(state?.nativeForm?.page==='sources'&&state.nativeForm.dirty);
}
function askToLeaveSources(next,opener) {
 sourceLeave={next,opener:focusKey(opener)};
 $('#source-leave-message').textContent=sourceNameRejected?sourceNameRule():
  ui('Правки источника не сохранены.','Source changes are unsaved.');
 $('#source-leave').showModal();
 $('#source-leave-stay').focus();
}
function closeSourceLeave() {
 const leave=sourceLeave;
 sourceLeave=null;
 $('#source-leave').close();
 return leave;
}
function stayInSources() {
 const leave=closeSourceLeave();
 restoreFocus(leave?.opener);
}
function discardSourceEdits(next=null) {
 if(view!=='sources'||sourceReset||busy())return;
 if(state.nativeForm?.dirty){
  if(send({op:'native_action',id:1107},true)){
   // Keep the staged text until the host publishes a clean source form.
   submittedStages=[];
   sourceReset={next};
   syncControls();
  }
  return;
 }
 sourceNameRejected=false;
 discardPageFields();
 if(next)changeView(next);
}
function finishSourceReset() {
 if(!sourceReset||view!=='sources'||state.pending||state.nativeForm?.page!=='sources'||state.nativeForm.dirty!==false)return false;
 const {next}=sourceReset;
 sourceReset=null;
 discardSourceEdits(next);
 return true;
}
function selectedLcdId() {
 const editor=state?.editor;
 if(editor?.page!=='lcd')return null;
 const id=editor.deviceId;
 return state.devices.some(device=>device.id===id&&device.role==='lcd')?id:null;
}
function lcdRouteAvailable(route,snapshot=state) {
 return !!route&&!!snapshot&&snapshot.profileRevision===route.profile&&
  snapshot.devices.some(device=>device.id===route.device&&device.role==='lcd');
}
function lcdRouteConfirmed(pending,snapshot) {
 const route=pending.lcdRoute;
 if(pending.next==='lcd')return snapshot.editor?.page==='lcd'&&snapshot.editor.deviceId===route.device;
 const form=snapshot.nativeForm;
 const selected=form?.fields.find(field=>field.id===connectionTargetField)?.value;
 // The Connections target list starts with devices in applied profile order.
 return form?.page==='connections'&&selected===String(snapshot.devices.findIndex(device=>device.id===route.device));
}
function showLcdRouteError(pending,detail='') {
 lcdRouteRetry=lcdRouteAvailable(pending.lcdRoute)?pending:null;
 showError(pending.next==='connections'
  ?ui('Не удалось открыть подключение выбранного LCD.','Could not open the selected LCD connection.')
  :ui('Не удалось вернуться к выбранному LCD.','Could not return to the selected LCD.'),
  true,{detail,retryLcdRoute:!!lcdRouteRetry,allowRetry:false});
 if(lcdRouteRetry)$('#retry-lcd-route')?.focus();
}
function changeView(next, source, libraryEntryId=null, retryRoute=null) {
 if(!Object.hasOwn(pages,next)||!outputPageAvailable(next)||next===view||closing||pendingView)return;
 if(view==='sources'){
  if(sourceReset||sourceLeave)return;
  if(sourceHasEdits()){askToLeaveSources(next,source);return;}
  sourceNameRejected=false;
 }else if(pageHasEdits()||draftAction){showDraftBlock(ui('Примените или отмените изменения перед переходом в другой раздел.','Apply or discard changes before leaving this page.'));return;}
 const previous=view;
 const lcd=previous==='lcd'&&next==='connections'?selectedLcdId():null;
 if(previous==='lcd'&&next==='connections'&&(!lcd||busy()))return;
 const lcdRoute=retryRoute??(lcd?{device:lcd,profile:state.profileRevision,focus:focusKey(source)}:
  previous==='connections'&&next==='lcd'&&lcdRouteAvailable(lcdConnectionReturn)?lcdConnectionReturn:null);
 if(retryRoute&&(!lcdRouteAvailable(retryRoute)||(previous==='lcd'&&retryRoute.device!==lcd)))return;
 if(previous==='connections'&&next!=='lcd')lcdConnectionReturn=null;
 if(lcdRoute)lcdRouteRetry=null;
 if(next!=='devices'&&next!=='editor')editorOutputInspection=null;
 const returningToEntry=previous==='editor'&&next==='library'&&libraryReturn!==null;
 const checkingOutputs=inspectingEditorOutputs()&&(
  (previous==='editor'&&next==='devices')||(previous==='devices'&&next==='editor'));
 if(previous==='library'&&next==='editor')libraryReturn=libraryEntryId===null?null:{id:libraryEntryId,profile:state.profileRevision};
 else if((previous==='editor'||previous==='devices')&&!returningToEntry&&!checkingOutputs)libraryReturn=null;
 const opener = previous==='settings' && settingsPages.includes(next) && source?.closest('.settings-links')
  ? '#main .settings-links '+focusKey(source)
  : null;
 placementOpen=false;
 deviceLookOpen=true;
 sceneMoreOpen=false;
 placementSelection=null;
 placementPreview=null;
 placementProblem=null;
 placementLastScalable=null;
 view=next;render();
 if(!returningToEntry)focusHeading(true);
 if(!['library','editor'].includes(next)){
  const pending={previous,next,opener,lcdRoute};
  pendingView=pending;
  const device=lcdRoute?.device??source?.dataset.connectionDevice;
  if(!send({op:'page',page:next,device})){
   view=previous;pendingView=null;render();
   if(lcdRoute)showLcdRouteError(pending);else focusHeading(true);
  }
 } else settingsOpener=null;
 if(next==='editor')requestPreview();
}
function setDraftOrigin(origin,displayName) {
 draftOrigin=origin?{id:origin.id,name:origin.name,scene:clone(origin.scene)}:null;
 selectedId=origin?.id??null;
 draftName=origin?origin.name??ui('Текущая сцена','Current scene'):ui('Восстановленный черновик','Recovered draft');
 draftDisplayName=displayName??(origin?.id?sceneLabel(origin):draftName);
}
function inspectingEditorOutputs() {
 return editorOutputInspection!==null&&editorOutputInspection.scene===draft&&editorOutputInspection.profile===state?.profileRevision;
}
function followActiveScene() {
 if(!closing&&!inspectingEditorOutputs()&&draftOrigin?.name===null&&!unsavedDraft()&&!same(draft,state.scene)){
  draft=clone(state.scene);
  setDraftOrigin({id:null,name:null,scene:state.scene});
  requestPreview();
 }
}
function checkDraftOrigin() {
 if(!selectedId)return;
 const entry=state.library.find(item=>item.id===selectedId);
 if(entry?.name===draftOrigin.name&&same(entry.scene,draft))setDraftOrigin(entry);
 else if(entry?.name!==draftOrigin.name||!same(entry.scene,draftOrigin.scene))setDraftOrigin({...draftOrigin,id:null});
}
function loadEntry(entry, message=null, libraryEntryId=null) {
 editorSceneResult=message?{scene:entry.scene,message}:null;
 draft=clone(entry.scene);
 setDraftOrigin({id:entry.builtIn?null:entry.id,name:entry.name,scene:entry.scene},entry.displayName??sceneLabel(entry));
 if(view==='editor')render();else changeView('editor',null,libraryEntryId);
 requestPreview();
 flushPreview();
}
function openEntry(entry) {
 if(entry.id===selectedId){changeView('editor',null,entry.id);return;}
 if(!unsavedDraft()){loadEntry(entry,null,entry.id);return;}
 confirmDraftSwitch(entry.id,entry.name,sceneLabel(entry));
}
function activeSceneForEditor() {
 if(!state)return null;
 const entry=Object.hasOwn(state,'activeSceneId')?state.library.find(item=>item.id===state.activeSceneId):
  state.library.find(item=>same(item.scene,state.scene));
 if(entry&&same(entry.scene,state.scene))return entry;
 return {id:null,name:null,scene:state.scene,displayName:entry?sceneLabel(entry):ui('Текущая сцена','Current scene')};
}
function resolveSceneTarget(id) {
 return id===activeSceneTarget?activeSceneForEditor():state?.library.find(item=>item.id===id);
}
function openActiveScene() {
 if(!state||busy()||pendingView)return;
 if(view!=='editor'&&(pageHasEdits()||draftAction)){
  showDraftBlock(ui('Примените или отмените изменения перед переходом в другой раздел.','Apply or discard changes before leaving this page.'));
  return;
 }
 const entry=activeSceneForEditor();
 if(same(draft,entry.scene)&&entry.id===selectedId){changeView('editor');return;}
 if(!unsavedDraft()){loadEntry(entry);return;}
 confirmDraftSwitch(activeSceneTarget,entry.name??entry.displayName,entry.displayName??sceneLabel(entry));
}
function confirmDraftSwitch(target, name, displayName) {
 draftSwitchId=target;
 $('#draft-switch-description').textContent=ui(`Сохранить изменения в сцене «${draftName}» перед открытием «${name}»?`,`Save changes to “${draftDisplayName}” before opening “${displayName}”?`);
 $('#draft-switch').showModal();
 $('#draft-stay').focus();
}
function activateScene(scene,entry=null,editor=false) {
 if(busy())return;
 sceneUndoNotice=null;
 activeBrightnessReceipt=null;
 const request=++sceneActivationRequest;
 const submitted=clone(scene);
 const command={op:'apply_scene',scene:submitted,request};
 if(entry&&!entry.builtIn)command.id=entry.id;
 if(!send(command))return;
 if(sceneActivation?.id)syncSceneActivation(sceneActivation.id,null);
 sceneActivation={request,scene:submitted,editor,pending:true,profileRevision:state.profileRevision};
 if(entry)Object.assign(sceneActivation,{
  id:entry.id,name:entry.name,displayName:sceneLabel(entry),binding:entry.aliceLamp,
  message:ui(`Применяем «${entry.name}»…`,`Applying “${sceneLabel(entry)}”…`)
 });
 if(editor)editorSceneResult=null;
 syncControls();
}
function activeBrightnessAvailable() {
 return !activeSceneSnapshotWait&&['editor','library'].includes(view)&&typeof state?.profileRevision==='string';
}
function reconcileActiveSceneSnapshot() {
 if(activeSceneSnapshotWait&&(state.profileRevision!==activeSceneSnapshotWait.profileRevision||
    state.lastSceneApplyRequest>=activeSceneSnapshotWait.request))activeSceneSnapshotWait=null;
}
function activeBrightnessMatches(edit) {
 return state?.profileRevision===edit.profileRevision&&(state.activeSceneId??null)===edit.id&&same(state.scene,edit.base);
}
function applyActiveBrightness() {
 const edit=activeBrightnessDraft;
 if(!edit||!activeBrightnessAvailable()||!activeBrightnessMatches(edit)||busy())return;
 const request=++sceneActivationRequest;
 if(!send({op:'apply_active_brightness',request,brightness:edit.brightness,expected_scene:edit.base,
  expected_id:edit.id,profile_revision:edit.profileRevision}))return;
 if(sceneActivation?.id)syncSceneActivation(sceneActivation.id,null);
 sceneActivation={request,pending:true,activeBrightness:true,brightnessId:edit.id,
  profileRevision:edit.profileRevision,scene:{...edit.base,brightness:edit.brightness}};
 syncControls();
}
function availableSceneUndo() {
 const undo=state?.sceneUndo;
 if(!undo||typeof undo.token!=='string'||!undo.token||typeof undo.revision!=='string'||!undo.revision||
    !['scene','brightness'].includes(undo.kind))return null;
 return consumedSceneUndo?.token===undo.token&&consumedSceneUndo.profile===state.profileRevision?null:undo;
}
function syncSceneUndo() {
 const controls=$('#scene-undo');
 const visible=['editor','library'].includes(view);
 const undo=availableSceneUndo();
 const pending=sceneActivation?.undo;
 const cancel=!!activeBrightnessDraft;
 const hide=!visible||!(cancel||undo||pending);
 if(hide&&document.activeElement===controls)$('#open-active').focus({preventScroll:true});
 setBooleanIfChanged(controls,'hidden',hide);
 setAttributeIfChanged(controls,'aria-disabled',String(!!busy()));
 setTextIfChanged(controls,pending?ui('Возвращаем…','Restoring…'):cancel?ui('Отменить правку яркости','Discard brightness edit'):
  undo?.kind==='brightness'?ui('Вернуть яркость','Restore brightness'):ui('Вернуть сцену','Restore scene'));
 if(sceneUndoNotice&&(sceneUndoNotice.profile!==state?.profileRevision||
    state.sceneUndo&&state.sceneUndo.token!==sceneUndoNotice.token))sceneUndoNotice=null;
 const status=!visible?'':pending?ui('Возвращаем предыдущее состояние…','Restoring the previous state…'):
  sceneActivation?.activeBrightness?ui('Применяем яркость активной сцены…','Applying active scene brightness…'):
  activeSceneSnapshotWait?ui('Обновляем активную сцену. Подождите перед изменением яркости.','Updating the active scene. Wait before changing brightness.'):
  cancel?ui('Предпросмотр яркости активной сцены. Изменение ещё не применено.','Active scene brightness preview. The change is not applied.'):
  sceneUndoNotice?.text??brightnessReceiptMessage();
 setTextIfChanged($('#scene-undo-status'),status);
 return status;
}
function brightnessReceiptMessage() {
 if(!activeBrightnessReceipt)return '';
 if(!activeBrightnessMatches(activeBrightnessReceipt)){
  activeBrightnessReceipt=null;
  return '';
 }
 const output=activeBrightnessReceipt.output;
 const applied=output==='preview_only'?ui('Яркость применена в предпросмотре.','Brightness applied to preview.'):
  output==='no_active_rgb'?ui('Яркость применена. Нет активных RGB-выходов.','Brightness applied. No active RGB outputs.'):
  ui('Яркость активной сцены применена.','Active scene brightness applied.');
 return state.dirty?applied+' '+ui('Сохраните профиль отдельно.','Save the profile separately.'):applied;
}
function undoSceneChange() {
 if(busy()||!['editor','library'].includes(view))return;
 if(activeBrightnessDraft){
  activeBrightnessDraft=null;
  sceneUndoNotice=null;
  if(document.activeElement===$('#scene-undo')){
   const slider=$('#master-brightness');
   (slider.disabled?$('#open-active'):slider).focus({preventScroll:true});
  }
  syncControls();
  return;
 }
 const undo=availableSceneUndo();
 if(!undo)return;
 const request=++sceneActivationRequest;
 if(!send({op:'undo_active_scene',request,token:undo.token,expectedRevision:undo.revision}))return;
 if(sceneActivation?.id)syncSceneActivation(sceneActivation.id,null);
 sceneUndoNotice=null;
 sceneActivation={request,pending:true,undo,profileRevision:state.profileRevision};
 syncControls();
}
function sceneActivationMessage(result) {
 return result?.lampMessage ? result.message+' '+result.lampMessage : result?.message||'';
}
function clearSceneLamp(id) {
 if(!sceneActivation?.binding || sceneActivation.id!==id)return false;
 sceneActivation.binding=null;
 sceneActivation.lampMessage='';
 return true;
}
function reconcileSceneLamp() {
 if(!sceneActivation?.binding)return;
 const {id,name,scene,binding,profileRevision,applied}=sceneActivation;
 const entry=state.library.find(item=>item.id===id);
 if(profileRevision!==state.profileRevision || !state.native || !entry || entry.name!==name || !same(entry.scene,scene) || !same(entry.aliceLamp,binding) ||
    (applied && !same(state.scene,scene)))clearSceneLamp(id);
}
function syncSceneActivation(id,result) {
 const key=CSS.escape(id);
 const status=$('#scene-activation-'+key);
 const message=sceneActivationMessage(result);
 if(status&&status.textContent!==message)status.textContent=message;
 const devices=$('#scene-devices-'+key);
 if(devices)setBooleanIfChanged(devices,'hidden',!(result?.applied&&state?.native));
}
function receiveSceneActivation({request,status,output,message,lamp}) {
 if(!sceneActivation?.pending||request!==sceneActivation.request)return;
 if(sceneActivation.undo){
  if(status!=='applied'&&status!=='failed')return;
  const {undo,profileRevision:profile}=sceneActivation;
  sceneActivation=null;
  if(profile===state.profileRevision){
   const brightness=undo.kind==='brightness';
   if(status==='applied')consumedSceneUndo={profile,token:undo.token};
   sceneUndoNotice={profile,token:undo.token,text:status==='failed'
    ?ui('Не удалось вернуть предыдущее состояние.','Could not restore the previous state.')
    :brightness?ui('Предыдущая яркость восстановлена.','Previous brightness restored.')
     :ui('Предыдущая сцена восстановлена.','Previous scene restored.')};
  }
  syncControls();
  return;
 }
 if(status==='applied'&&['active_rgb','no_active_rgb'].includes(output)&&sceneActivation.profileRevision===state.profileRevision){
  acceptedOutputScene={profile:state.profileRevision,scene:sceneActivation.scene};
 }
 if(sceneActivation.activeBrightness){
  if(status==='applied'){
   const {scene,brightnessId:id,profileRevision}=sceneActivation;
   if(activeBrightnessDraft&&activeBrightnessMatches(activeBrightnessDraft))state.scene=scene;
   const receipt={base:scene,id,profileRevision,output};
   if(activeBrightnessMatches(receipt))activeBrightnessReceipt=receipt;
   activeBrightnessDraft=null;
  }else if(status==='failed')showError(ui(message||'Не удалось применить яркость активной сцены.','Could not apply active scene brightness.'),false,{allowRetry:false});
  else return;
  sceneActivation=null;
  syncControls();
  return;
 }
 if(status==='applied'&&Number.isInteger(state.lastSceneApplyRequest)){
  activeSceneSnapshotWait={request,profileRevision:sceneActivation.profileRevision};
  reconcileActiveSceneSnapshot();
 }
 if(sceneActivation.editor){
   let result,detail;
   if(status==='failed'){
    result=ui('Не удалось применить сцену.','Could not apply the scene.');
    const reason=english?(editorErrors.get(message)??(!/[А-Яа-яЁё]/u.test(message??'')?message:null)):message;
    if(reason)result+=' '+reason;
    else detail=message;
   }
  else if(status==='applied'){
   if(output==='preview_only')result=ui('Применено в предпросмотре.','Applied to preview.');
   else if(output==='no_active_rgb')result=ui('Сцена применена. Нет активных RGB-выходов.','Scene applied. No active RGB outputs.');
   else result=ui('Сцена применена.','Scene applied.');
  }else return;
   if(sceneActivation.profileRevision===state.profileRevision){
    editorSceneResult={scene:sceneActivation.scene,profile:state.profileRevision,message:result,detail,
     output:status==='applied'?output:null};
   }
  if(!sceneActivation.id){
   sceneActivation=null;
   syncControls();
   return;
  }
 }
 if(status==='applied'){
  const detail=output==='preview_only'?ui(' Режим предпросмотра.',' Preview mode.'):output==='no_active_rgb'?ui(' Нет активных RGB-выходов для этой сцены.',' No active RGB outputs for this scene.'):'';
  sceneActivation.message=ui(`Сцена «${sceneActivation.name}» применена.${detail}`,`Scene “${sceneActivation.displayName}” applied.${detail}`);
 }
 else if(status==='failed'){
  sceneActivation.message=ui(`Не удалось применить «${sceneActivation.name}».${message?' '+message:''}`,
   `Could not apply “${sceneActivation.displayName}”. Check Devices for output status.`);
 }
 else return;
 sceneActivation.pending=false;
 sceneActivation.applied=status==='applied';
 if(sceneActivation.applied&&sceneActivation.binding)sceneActivation.lampMessage=aliceStatusText(lamp);
 if(sceneActivation.applied&&view==='library'&&!Object.hasOwn(state,'activeSceneId'))render();
 else syncControls();
}
const englishAliceStatus=new Map([
 ['Яндекс подтвердил команду лампе.','Yandex confirmed the lamp command.'],
 ['Для лампы сцены войдите через Яндекс ID.','Sign in with Yandex ID to use the scene lamp.'],
 ['Дождитесь завершения операции Алисы и примените сцену заново.','Wait for the current Alice operation before applying the scene again.'],
 ['Команда лампе отменена.','The lamp command was cancelled.'],
 ['Проверьте системное время для входа в Алису.','Check the system clock before signing in to Alice.'],
 ['Доступ к Алисе истёк или отозван. Войдите через Яндекс ID заново.','Alice access expired or was revoked. Sign in with Yandex ID again.'],
 ['Яндекс отклонил доступ. Войдите заново и проверьте права на лампу.','Yandex denied access. Sign in again and check access to the lamp.'],
 ['Ждём подтверждения в браузере. Войдите через Яндекс ID и вернитесь в Prismestra.','Waiting for your browser. Sign in with Yandex ID, then return to Prismestra.'],
 ['Ответ получен. Получаем доступ от Яндекса…','Browser response received. Getting access from Yandex…'],
 ['Загружаем доступные лампы…','Loading available lights…'],
 ['Не удалось получить доступ от Яндекса. Повторите вход.','Could not get access from Yandex. Sign in again.'],
 ['Не удалось загрузить список ламп. Повторите попытку.','Could not load available lights. Try again.'],
 ['Яндекс не предоставил права на список и управление лампами. Повторите вход.','Yandex did not grant permission to list and control lights. Sign in again.'],
 ['Вход отменён или доступ не разрешён. Начните вход заново.','Sign-in was cancelled or access was denied. Start sign-in again.'],
 ['Время ожидания входа истекло. Начните вход заново.','The sign-in attempt timed out. Start sign-in again.'],
 ['Не удалось открыть вход в браузере. Повторите вход.','Could not open sign-in in your browser. Try again.'],
 ['Не удалось принять ответ Яндекса.','Could not receive the browser response. Sign in again.'],
 ['Ответ Яндекса не содержит допустимого кода.','The browser returned an invalid sign-in response. Sign in again.'],
 ['Порт входа Алисы 45183 занят.','The local sign-in port is busy. Close the other sign-in attempt and try again.'],
 ['Не удалось запустить приём входа.','Could not start the local sign-in listener. Try again.'],
 ['Не удалось подготовить безопасный вход.','Could not prepare secure sign-in. Try again.'],
 ['Операция Алисы прервалась.','The Alice operation stopped. Try again.'],
 ['Дождитесь завершения операции Алисы.','Wait for the current Alice operation to finish.'],
 ['Не удалось прочитать сохранённый вход Алисы.','Could not read the saved Alice sign-in on this PC.'],
 ['Доступ получен, но не удалось сохранить вход для следующего запуска.','Access is ready, but Prismestra could not remember your sign-in.'],
 ['Проверяем лампу и отправляем разовую команду.','Checking the selected light and sending one command…'],
 ['Сначала включите выбранную лампу.','Turn on the selected light before changing brightness.'],
 ['Выбранная лампа изменилась или недоступна.','The selected light changed or is unavailable. Reopen lamp controls and choose it again.'],
 ['Назначение лампы изменилось. Закройте и снова откройте настройки Алисы.','The selected light changed. Reopen lamp controls and choose it again.'],
 ['Лампа уже включена.','The light is already on.'],
 ['Лампа уже выключена.','The light is already off.'],
 ['Связь с Яндексом прервалась.','The connection to Yandex was interrupted.'],
 ['Не удалось разобрать ответ Яндекса.','Prismestra received an unreadable response from Yandex.'],
 ['Не удалось связаться с Prismestra.','Could not reach Prismestra.'],
 ['Выберите лампу.','Choose a light.'],
 ['Нет доступных ламп.','No lights are available.'],
 ['Нет доступных ламп с регулировкой яркости.','No dimmable lights are available.'],
 ['Вы вышли из Алисы в Prismestra.','Signed out of Alice in Prismestra.'],
 ['Завершаем выход из Алисы…','Signing out of Alice…'],
 ['Яндекс подтвердил изменение яркости.','Yandex confirmed the brightness change.'],
 ['Яндекс подтвердил включение лампы.','Yandex confirmed that the light is on.'],
 ['Яндекс подтвердил выключение лампы.','Yandex confirmed that the light is off.'],
 ['Яндекс не подтвердил все команды. Часть ламп могла измениться. Автоматического повтора не будет.','Yandex didn’t confirm every command. Some lights may already have changed. Prismestra won’t retry automatically.'],
]);
function aliceStatusText(message) {
 if(message==='Применяем яркость лампы сцены…')return ui('Отправляем разовую команду лампе сцены…','Sending one command to the scene light…');
 if(message==='Яндекс не подтвердил команду. Автоматического повтора не будет.'
    || message?.startsWith('Результат команды не подтверждён. Автоматического повтора не будет.')){
  const before=message.includes('Последнее наблюдение перед командой: лампа была включена.')
   ?ui(' До команды лампа была включена.',' Before the command, the lamp was on.')
   :message.includes('Последнее наблюдение перед командой: лампа была выключена.')
    ?ui(' До команды лампа была выключена.',' Before the command, the lamp was off.')
    :'';
  return ui('Яндекс не подтвердил результат. Prismestra не повторит команду автоматически.','Yandex didn’t confirm the result. Prismestra won’t retry automatically.')
   +before+ui(' Проверьте лампу перед повтором.',' Check the lamp before trying again.');
 }
 if(!english||!message)return message;
 return englishAliceStatus.get(message)??(/[А-Яа-яЁё]/u.test(message)?'Alice could not complete the request.':message);
}
function receiveSceneLamp({request,message}) {
 if(sceneActivation?.request!==request||!sceneActivation.applied||!sceneActivation.binding)return;
 sceneActivation.lampMessage=aliceStatusText(message);
 syncControls();
}
function applyEditorScene() {
 if(!draft||placementDirty()||activeBrightnessDraft)return;
 editorOutputInspection=null;
 const entry=savedDraft();
 activateScene(draft,state?.native&&entry?.aliceLamp?entry:null,true);
}
function closeDraftSwitch() {
 const id=draftSwitchId;
 draftSwitchId=null;
 $('#draft-switch').close();
 return id;
}
function stayInDraft() {
 closeDraftSwitch();
 changeView('editor');
}
// The native snapshot may serialize the same scene with a different object key order.
function sameScenePayload(a,b) {
 if(a===b)return true;
 if(!a||!b||typeof a!=='object'||typeof b!=='object'||Array.isArray(a)!==Array.isArray(b))return false;
 const keys=Object.keys(a);
 return keys.length===Object.keys(b).length&&keys.every(key=>Object.hasOwn(b,key)&&sameScenePayload(a[key],b[key]));
}
function saveDraft(name,id=null,nextId=null,editCreatedFrom=null) {
 const scene=clone(draft);
 if(!send({op:'save_scene',id,name,scene},true))return false;
 editorSceneResult=null;
 savedSceneRequest={id,name,scene,nextId,editCreatedFrom,ids:state.library.map(item=>item.id)};
 return true;
}
function nameDialog(mode) {
 if(!draft||busy())return;
 dialogMode=mode;dialogReturn=focusKey();$('#dialog-title').textContent={new:ui('Новая сцена','New scene'),clone:ui('Создать копию сцены','Make a scene copy'),rename:ui('Переименовать сцену','Rename scene'),save:ui('Сохранить в библиотеку','Save to library'),'save-switch':ui('Сохранить в библиотеку','Save to library')}[mode];
 $('#scene-name').value=mode==='new'?'':mode==='clone'?(draftName+ui(' · копия',' · copy')).slice(0,48):draftName;$('#scene-name').setCustomValidity('');$('#name-dialog').showModal();$('#scene-name').focus();$('#scene-name').select();
}
window.prismestraReceive = message => {
 try {
  if(typeof message==='string')message=JSON.parse(message);
  if(message.kind==='profile_file_action'){receiveProfileFile(message);return;}
  if(message.kind==='alice'){
   if(alicePickerStarted&&message.sequence===aliceSequence){
    if(aliceAction==='sign_out'&&!message.error&&clearSceneLamp(sceneActivation?.id))syncControls();
    receiveAlice(message);
   }
   return;
  }
  if(message.kind==='alice_binding'){receiveAliceBinding(message);return;}
  if(message.kind==='scene_lamp'){receiveSceneLamp(message);return;}
  if(message.kind==='output_preview'){window.outputMap?.receive(message);return;}
  if(message.kind==='canvas_device_preview'){receivePlacementPreview(message);return;}
  if(message.kind==='argb_channels'||message.kind==='argb_channel_saved'){window.argbChannel?.receive(message);return;}
  if(message.kind==='output_retry'){receiveOutputRetry(message);return;}
  if(message.kind==='recovery_journal'){receiveRecoveryJournal(message);return;}
  if(message.kind==='scene_activation'){receiveSceneActivation(message);return;}
  if(message.kind==='schedule_preview'){finishScheduleForecast(message);return;}
  if(message.kind==='card_preview'){
   if(message.poster===true)receiveCardPoster(message);
   else receiveCardFrame(message);
   return;
  }
  if(message.kind==='flush'){
   if(!Number.isSafeInteger(message.id)||message.id<0)throw Error('Некорректный запрос закрытия');
   if(window.sceneFile?.blockClose()||window.argbChannel?.blockClose?.()){
    window.ipc.postMessage(JSON.stringify({op:'close_ready',id:message.id,scene:null,blocked:true}));return;
   }
   stageText(document.activeElement);closing=true;clearTimeout(previewTimer);previewTimer=null;previewQueued=false;syncControls();
   window.ipc.postMessage(JSON.stringify({op:'close_ready',id:message.id,scene:draft,origin:draftOrigin,form_dirty:stagedDirty()}));return;
  }
  if(message.kind==='close_cancelled'){closing=false;syncControls();queueCardPoster();return;}
  if(message.kind==='draft_error'){showRuntimeError(message.message,true);syncControls();return;}
  if(message.kind==='connection_binding_save_failed'){
   if(!rejectConnectionSave(message.request))return;
   showRuntimeError(message.message,true);syncControls();return;
  }
  if(message.kind==='error'){
   if(pendingProfileFile?.request===null)pendingProfileFile=null;
   if(connectionSave!==null){closing=false;showRuntimeError(message.message,true);syncControls();return;}
   const failedDeviceEnable=message.message!=='Enabled ambient route has no local monitor binding'&&
    !editorErrors.has(message.message)&&
    deviceEnabledApplying&&same(deviceEnabledApplying,deviceEnabledEdit());
   if(failedDeviceEnable)deviceEnabledIssue=deviceEnabledApplying;
   deviceEnabledApplying=null;
   if(state?.editor?.page!=='devices')placementOpen=false;awaitingCommandAck=false;closing=false;submittedStages=[];savedSceneRequest=null;commandPending=false;nativeAwaitingAck=false;
   sourceReset=null;
   settingsInFlight=null;
   if(pendingView){
    const pending=pendingView;
    view=pending.previous;pendingView=null;render();focusHeading(true);
    if(pending.lcdRoute){showLcdRouteError(pending,message.message);syncControls();return;}
   }
   if(message.code==='startupDiscoveryRetry'){
    showError(ui('Не удалось повторить поиск устройств. Попробуйте снова, когда поиск станет доступен.',
     'Could not start device search. Try again when search is available.'),true,{detail:message.message,retrySearch:true});
   } else if(message.code==='uiLanguage'){
    const language=$('#ui-language');
    if(language)language.value=preferenceValue('language')??state.preferredUiLanguage;
    showError(ui('Не удалось сохранить язык приложения.','Could not save the application language.'),true,{detail:message.message,allowRetry:false});
   }else if(!screenBindingFailure(message.message)&&!failedDeviceEnable&&!captureDraftError(message.message))showRuntimeError(message.message,true);
   syncControls();if(placementOpen&&!placementDrag)paintPlacement();return;
  }
  if(['scene_file','scene_file_frame','scene_file_lcd_frame'].includes(message.kind)){window.sceneFile?.receive(message);return;}
  if(message.kind==='snapshot') {
   if(pendingView?.lcdRoute&&lcdRouteAvailable(pendingView.lcdRoute,message.state)&&
      !lcdRouteConfirmed(pendingView,message.state))return;
   if(pendingProfileFile?.request===null&&awaitingCommandAck)pendingProfileFile=null;
   const bindingSaved=connectionSave!==null&&message.connectionBindingSaved===connectionSave.request;
   if(Object.hasOwn(message,'connectionBindingSaved')&&!bindingSaved)return;
   if(bindingSaved&&performance.now()>=connectionSave.deadline){expireConnectionSave(connectionSave.request);return;}
   const waitingForBinding=connectionSave!==null&&!bindingSaved;
   const waitingForCommand=waitingForBinding||waitingForMonitorSnapshot(message.state);
   const acknowledged=awaitingCommandAck&&!waitingForCommand;
   if(!waitingForCommand){awaitingCommandAck=false;completeStageAck();}
   if(bindingSaved)finishConnectionSave(message.connectionBindingSaved);
   if(retryScope()!==message.state.deviceActivity?.retryScope)outputRetries.clear();
   state=message.state;
   if(!same(deviceEnabledApplying,deviceEnabledEdit()))deviceEnabledApplying=null;
   if(!same(deviceEnabledIssue,deviceEnabledEdit()))deviceEnabledIssue=null;
   reconcileScreenBinding();
   if(english&&state.editor&&outputPage(state.editor.page)){
    const editor=state.editor;
    const sceneEdges=editor.page==='ambient'&&editor.fields.some(field=>field.key==='source'&&field.value==='@scene_edges');
    state={...state,editor:{...editor,fields:editor.fields.map(field=>outputField(editor.page,field,sceneEdges))}};
   }
   reconcileSceneLamp();
   reconcileAcceptedOutputScene();
   reconcileActiveSceneSnapshot();
   sceneActivationRequest=Math.max(sceneActivationRequest,state.lastSceneApplyRequest??0);
   if(Array.isArray(state.effects)){
    effects=Object.create(null);
    audioEffects=new Set(state.effects.filter(effect=>effect.audio).map(effect=>effect.id));
    contextEffects=new Set(state.effects.filter(effect=>effect.context).map(effect=>effect.id));
    reactiveEffects=new Map(state.effects.filter(effect=>effect.reactive).map(effect=>[effect.id,effect.reactive]));
    directEffects=new Set(state.effects.filter(effect=>effect.directColor).map(effect=>effect.id));
    for(const {id,name} of state.effects)effects[id]=english?titleFromId(id):name;
   }
   reconcileRetryActivity(message.state.deviceActivity);
   window.outputMap?.update(state);
   if(acknowledged&&errorIsCommand&&!state.error){error='';errorIsCommand=false;$('#native-error').hidden=true;$('#native-error').innerHTML='';}
   if(!waitingForCommand){commandPending=false;nativeAwaitingAck=false;}
   if(pendingView){
    const pending=pendingView;
    pendingView=null;
    if(pending.lcdRoute){
     if(!lcdRouteAvailable(pending.lcdRoute)){
      lcdConnectionReturn=null;
      view=pending.previous;
      render();
      showLcdRouteError(pending);
      return;
     }
     if(pending.next==='lcd'){
      lcdFocusReturn=pending.lcdRoute.focus;
      lcdConnectionReturn=null;
     }else lcdConnectionReturn=pending.lcdRoute;
    }
    if(pending.next==='settings')settingsFocusReturn=settingsOpener;
    settingsOpener=pending.opener??null;
   }
   reconcileDraftAction();
   reconcileSettings();
   if(bindingSaved&&view==='connections'&&footerCommand()?.id===applySavedConnections)send({op:'native_action',id:applySavedConnections},true);
   if(!draft){
    draft=clone(state.draftScene??state.scene);
    setDraftOrigin(state.draftScene?state.draftOrigin??null:{id:null,name:null,scene:state.scene});
   }
   if(savedSceneRequest){
    const {id,name,scene,ids,nextId,editCreatedFrom}=savedSceneRequest;
    const saved=state.library.find(item=>(id?item.id===id:!ids.includes(item.id))&&item.name===name&&sameScenePayload(item.scene,scene));
    if(saved){
     savedSceneRequest=null;
     const savedMessage=ui('Сохранено в библиотеку.','Saved to your library.');
     if(editCreatedFrom===view){
      loadEntry(saved,savedMessage);
      $('#scene-effect')?.focus();
      return;
     }
     if(sameScenePayload(draft,scene))draft=clone(saved.scene);
     setDraftOrigin({id:saved.id,name:saved.name,scene:saved.scene});
     requestPreview();
     const next=resolveSceneTarget(nextId);
     if(next){loadEntry(next,null,typeof nextId==='string'?nextId:null);return;}
     editorSceneResult={scene:saved.scene,message:savedMessage};
    }
   }
   checkDraftOrigin();
   followActiveScene();
   if(finishSourceReset())return;
   render();if(!busy())flushPreview();
  } else if(message.kind==='status'&&state) {
   if(screenOfferInFlight&&message.state.pending)screenOfferInFlight.sawPending=true;
   const searchChanged=(view==='library'||view==='devices')&&Object.hasOwn(message.state,'startupDiscoveryRetry')
    && state.startupDiscoveryRetry!==message.state.startupDiscoveryRetry;
   const scanActiveChanged=view==='devices'&&Object.hasOwn(message.state,'startupStatus')&&
    startupSearching(state.startupStatus)!==startupSearching(message.state.startupStatus);
   const firstSetupPendingChanged=view==='devices'&&!state.devices.length&&state.deviceCandidates?.length>0
    && Object.hasOwn(message.state,'pending')&&state.pending!==message.state.pending;
   const foundChanged=view==='devices'&&(
    (Object.hasOwn(message.state,'deviceCandidates')&&!same(state.deviceCandidates,message.state.deviceCandidates)) ||
     (Object.hasOwn(message.state,'unconfiguredArgb')&&!same(state.unconfiguredArgb,message.state.unconfiguredArgb)) ||
    (Object.hasOwn(message.state,'argbDevice')&&state.argbDevice!==message.state.argbDevice)
   );
   const journalChanged=Object.hasOwn(message.state,'recoveryJournal')&&state.recoveryJournal!==message.state.recoveryJournal;
   const nextNativeForm=message.state.nativeForm;
   const sourceReadingOnly=view==='sources'&&state.nativeForm?.page==='sources'&&nextNativeForm?.page==='sources'
    &&same({...state.nativeForm,notes:state.nativeForm.notes.slice(1)},{...nextNativeForm,notes:nextNativeForm.notes.slice(1)});
   const nativeFormChanged=journalChanged||(Object.hasOwn(message.state,'nativeForm')&&!sourceReadingOnly&&!same(state.nativeForm,nextNativeForm))||(Object.hasOwn(message.state,'nativeAux')&&!same(state.nativeAux,message.state.nativeAux));
   const temperatureChanged=view==='temperatures'&&Object.hasOwn(message.state,'temperatureStatus')
    && !same(state.temperatureStatus,message.state.temperatureStatus);
   const sourceSearchChanged=view==='sources'&&state.nativeForm?.page==='sources'&&Object.hasOwn(message.state,'temperatureStatus')
    &&sourceSearchActive(state.nativeForm,state.temperatureStatus)!==sourceSearchActive(nextNativeForm??state.nativeForm,message.state.temperatureStatus);
   const lcdTemperatureChanged=view==='lcd'&&Object.hasOwn(message.state,'lcdTemperature')&&
    !same(lcdTemperatureShape(state.lcdTemperature),lcdTemperatureShape(message.state.lcdTemperature));
   const appliedSceneChanged=message.state.scene&&!same(state.scene,message.state.scene);
   const activeChanged=view==='library'&&(
    (Object.hasOwn(message.state,'activeSceneId')&&state.activeSceneId!==message.state.activeSceneId)||
    appliedSceneChanged);
   if(message.state.deviceActivity&&retryScope()!==message.state.deviceActivity.retryScope)outputRetries.clear();
   if(appliedSceneChanged){
    if(!Object.hasOwn(message.state,'footerPreview'))state.footerPreview=null;
    if(!Object.hasOwn(message.state,'footerPreviewFull'))state.footerPreviewFull=null;
   }
   Object.assign(state,message.state);
   if(pendingDraftFault())captureDraftError(state.error,true);
   reconcileSceneLamp();
   reconcileAcceptedOutputScene();
   reconcileRetryActivity(message.state.deviceActivity);
   if(state.pending||Object.hasOwn(message.state,'mapConnection'))window.outputMap?.update(state);
   followActiveScene();
   if(!state.pending&&!nativeAwaitingAck&&!savedSceneRequest)commandPending=false;
   if(editorPreviewVisible&&message.state.preview)frame=message.state.preview;
   if(nativeFormChanged||foundChanged||searchChanged||scanActiveChanged||firstSetupPendingChanged||temperatureChanged||sourceSearchChanged||lcdTemperatureChanged||activeChanged||(!busy()&&!outputPageAvailable(view)))render();else {syncControls();syncDeviceAnnouncement();paintPreview();}if(!busy())flushPreview();
  }
 }catch(e){
  awaitingCommandAck=false;closing=false;commandPending=false;
  showError('Ошибка ответа приложения: '+e.message);
  syncControls();
 }
};
let aliceTimer, aliceState, aliceSequence=0, aliceAction, aliceScene, aliceBindingPending=false, alicePickerStarted=false;
let aliceCatalog;
const aliceBatchLimit=16;
function aliceRequest(action, options={}) {
 clearTimeout(aliceTimer);
 aliceAction=action;
 if(!send({op:'alice',sequence:++aliceSequence,request:{action,...options}}) && action!=='cancel')
  receiveAlice({error:'Не удалось связаться с Prismestra.'});
}
function aliceWait() {
 clearTimeout(aliceTimer);
 aliceTimer=setTimeout(()=>{if($('#alice-dialog')?.open)aliceRequest('status');},500);
}
function aliceBatchMode() {return !aliceScene&&Array.isArray(aliceState?.lampCapabilities);}
function aliceCan(index,capability) {
 if(!Number.isInteger(index)||index<0||index>=aliceState.lamps.length)return false;
 const capabilities=aliceState.lampCapabilities;
 return Array.isArray(capabilities)?capabilities[index]?.[capability]===true:capability!=='color';
}
function aliceTargets() {
 if(aliceBatchMode())return Array.from($('#alice-lamp-list').querySelectorAll('input:checked'),item=>Number(item.value));
 const value=$('#alice-lamp').value;
 return value===''?[]:[Number(value)];
}
function aliceSelection() {
 const level=$('#alice-brightness');
 const picker=$('#alice-lamp');
 const batch=aliceBatchMode(), pending=Boolean(aliceState?.busy);
 const targets=aliceTargets();
 const overLimit=batch&&targets.length>aliceBatchLimit;
 const available=Boolean(aliceState?.ticket)&&!pending&&!overLimit;
 const can=kind=>targets.length>0&&targets.every(index=>aliceState&&aliceCan(index,kind));
 const power=can('power'), brightness=can('brightness'), color=can('color');
 const validBrightness=brightness&&Boolean(level.value)&&level.checkValidity();
 picker.disabled=level.disabled=pending;
 $('#alice-batch-picker').disabled=pending;
 $('#alice-batch-picker').hidden=!batch;
 $('#alice-single-lamp').hidden=batch;
 $('#alice-brightness-control').hidden=batch&&!brightness;
 $('#alice-turn-on').hidden=$('#alice-turn-off').hidden=batch&&!power;
 $('#alice-turn-on').disabled=$('#alice-turn-off').disabled=!available||!power;
 $('#alice-apply').hidden=batch&&!brightness;
 $('#alice-apply').disabled=!available||!validBrightness;
 $('#alice-color-actions').hidden=!batch||!color;
 $('#alice-color').disabled=pending;
 $('#alice-apply-color').disabled=!available||!color;
 $('#alice-allow-power-control').hidden=Boolean(aliceScene)&&!power;
 $('#alice-bind').disabled=aliceBindingPending||!available||!validBrightness;
 $('#alice-unbind').disabled=aliceBindingPending;
 const note=$('#alice-selection-note');
 const text=overLimit?ui(`Выберите до ${aliceBatchLimit} ламп за раз.`,`Select up to ${aliceBatchLimit} lights at a time.`)
  : batch&&targets.length&&!power&&!brightness&&!color
  ? ui('У выбранных ламп нет общего действия. Измените выбор.','The selected lights share no controls. Change your selection.')
  : aliceScene&&aliceState?.lamps.length&&!aliceState.lamps.some((_,index)=>aliceCan(index,'brightness'))
   ? ui('Для сцены подходит лампа с управлением яркостью.','Scenes require a light with brightness control.') : '';
 if(note.textContent!==text)note.textContent=text;
 note.hidden=!text;
}
function openAlice(scene) {
 aliceScene=scene;
 aliceBindingPending=false;
 alicePickerStarted=false;
 $('#alice-title').textContent=scene ? ui(`Лампа сцены «${scene.name}»`,`Lamp for “${scene.name}”`) : ui('Управление лампами','Lamp controls');
 const binding=scene?.aliceLamp;
 const stale=scene?.aliceLampStale;
 $('#alice-bound-lamp').textContent=stale ? ui('Сцена изменилась. Лампа не будет участвовать, пока вы заново не сохраните привязку.','The scene changed. Save the lamp binding again to use it with this scene.')
  : binding ? ui(`Выбрана лампа «${binding.label}».`,`Selected lamp: “${binding.label}”.`) : '';
 $('#alice-bound-lamp').hidden=!binding&&!stale;
 $('#alice-scene-scope').hidden=!scene;
 $('#alice-unbind').hidden=!binding&&!stale;
 $('#alice-reconfigure').hidden=!stale||!state.native;
 $('#alice-direct-actions').hidden=Boolean(scene);
 $('#alice-scene-actions').hidden=!scene;
 $('#alice-lamp').value='';
 $('#alice-color').value='#ffffff';
 $('#alice-brightness').value=String(binding?.brightness??40);
 $('#alice-allow-power').checked=binding?.allowPowerOn??false;
 $('#alice-dialog').showModal();
 if(stale)receiveAlice({state:{busy:false,lamps:[],needsLogin:false,message:''}});
 else startAlicePicker();
}
function startAlicePicker() {
 if(alicePickerStarted)return;
 alicePickerStarted=true;
 $('#alice-reconfigure').hidden=true;
 receiveAlice({state:{busy:true,lamps:[],needsLogin:true,message:ui('Проверяем вход…','Checking sign-in…')}});
 aliceRequest('open');
}
function configureAliceBinding(selection) {
 if(!aliceScene||aliceBindingPending)return;
 if(!send({op:'configure_scene_lamp',id:aliceScene.id,selection}))return;
 aliceBindingPending=true;
 aliceSelection();
}
function receiveAliceBinding({id,error}) {
 if(!error&&clearSceneLamp(id))syncControls();
 if(!aliceScene||aliceScene.id!==id)return;
 aliceBindingPending=false;
 if(error){$('#alice-status').textContent=aliceStatusText(error);$('#alice-status').title=english?error:'';aliceSelection();return;}
 $('#alice-dialog').close();
}
function receiveAlice(message) {
 const dialog=$('#alice-dialog');
 if(!dialog?.open)return;
 clearTimeout(aliceTimer);
 const retry=dialog.querySelector('[data-action="alice-retry"]');
 const signOut=dialog.querySelector('[data-action="alice-sign-out"]');
 const state=message.error
  ? {...(aliceState||{lamps:[],needsLogin:true}),busy:false,message:message.error}
  : message.state;
 aliceState=state;
 const status=$('#alice-status');
 const text=aliceStatusText(state.message);
 if(status.textContent!==text)status.textContent=text;
 status.title=english&&(status.textContent!==state.message)?state.message:'';
 $('#alice-login').hidden=state.busy || !state.needsLogin;
 retry.hidden=state.busy || !state.saved || state.needsLogin || Boolean(state.ticket);
 signOut.hidden=!state.saved && !state.ticket;
 signOut.disabled=state.busy;
 const catalog=[Boolean(aliceScene),state.lamps,state.lampCapabilities];
 if(!same(aliceCatalog,catalog)){
  aliceCatalog=catalog;
  const batch=aliceBatchMode();
  $('#alice-lamp-list').innerHTML=batch?state.lamps.map((label,index)=>
   `<label><input type="checkbox" value="${index}"> <span>${esc(label)}</span></label>`).join(''):'';
  const picker=$('#alice-lamp');
  picker.value='';
  picker.replaceChildren();
  const placeholder=document.createElement('option');
  placeholder.value='';
  placeholder.textContent=ui('Выберите лампу','Choose a light');
  picker.append(placeholder);
  state.lamps.forEach((label,index)=>{
   if(batch||(aliceScene&&!aliceCan(index,'brightness')))return;
   const option=document.createElement('option');
   option.value=String(index);
   option.textContent=label;
   picker.append(option);
  });
 }
 $('#alice-choice').hidden=!state.lamps.length;
 aliceSelection();
 if(state.busy&&message.sequence!==undefined)aliceWait();
}
$('#alice-dialog')?.addEventListener('close',()=>{
 clearTimeout(aliceTimer);
 aliceState=undefined;
 aliceScene=undefined;
 aliceBindingPending=false;
 $('#alice-lamp').value='';
 $('#alice-choice').hidden=true;
 $('#alice-remember').checked=false;
 if(alicePickerStarted)aliceRequest('cancel');
 alicePickerStarted=false;
});
$('#alice-lamp')?.addEventListener('change',aliceSelection);
$('#alice-lamp-list')?.addEventListener('change',aliceSelection);
$('#alice-brightness')?.addEventListener('input',aliceSelection);
document.addEventListener('click',event=>{
 if(event.target.id==='stage')selectPlacementPoint(event);
 const b=event.target.closest('button');if(!b||b.disabled||(busy()&&b.hasAttribute('data-mutation')&&!recoveryAction(b.dataset.action)))return;
 if(b.dataset.lcdRemove!==undefined){editLcdReading(b.dataset.lcdRemove,null);return;}
 if(b.dataset.placementDevice!==undefined){selectPlacement(b.dataset.placementDevice);return;}
 if(b.id==='library-more'){
  const first=$('.library-grid').children.length;
  libraryLimit+=libraryPageSize;
  render();
  $('.library-grid').children[first]?.querySelector('.scene-preview')?.focus();
  return;
 }
 if(b.dataset.outputRetry!==undefined){
  const id=b.dataset.outputRetry, ticket=outputRetryTicket(id);
  if(view!=='devices'||busy()||pendingView||!ticket||outputRetries.get(id)?.status==='pending')return;
  const request=++retryRequest;
  outputRetries.set(id,{request,ticket,status:'pending'});
  if(!send({op:'retry_output',id,request,ticket}))outputRetries.delete(id);
  syncOutputRetries();
  return;
 }
 if(b.dataset.nativeAction!==undefined)return void send({op:'native_action',id:b.dataset.nativeAction},true);
 if(b.dataset.view)return changeView(b.dataset.view,b);
 if(b.dataset.preview!==undefined){const entry=state?.library.find(e=>e.id===b.dataset.preview);if(entry)openEntry(entry);return;}
 if(b.dataset.edit){const entry=state.library.find(e=>e.id===b.dataset.edit);if(entry)openEntry(entry);return;}
 if(b.dataset.apply){const entry=state.library.find(e=>e.id===b.dataset.apply);if(entry)activateScene(entry.scene,entry);return;}
 if(b.dataset.aliceScene){const entry=state.library.find(e=>e.id===b.dataset.aliceScene);if(canOpenSceneLamp(entry))openAlice(entry);return;}
 if(b.dataset.remove){const entry=state.library.find(e=>e.id===b.dataset.remove);if(entry&&!entry.builtIn){dialogReturn=focusKey();$('#remove-description').textContent=ui(`Удалить сцену «${entry.name}» из профиля? Запущенный эффект продолжит работать.`,`Delete “${entry.name}” from the profile? The active effect will keep running.`);$('#remove-dialog').dataset.id=entry.id;$('#remove-dialog').showModal();$('#cancel-remove').focus();}return;}
 if(b.dataset.removeColor!==undefined){
  if(draft.colors.length>1){
   const index=+b.dataset.removeColor;
   if(index<paletteIndex())palettePosition=paletteIndex()-1;
   draft.colors.splice(index,1);
   palettePosition=paletteIndex();
  }
  render();requestPreview();return;
 }
 if(b.dataset.asset)return void send({op:'asset',key:b.dataset.asset},true);
 if(b.dataset.deviceId!==undefined){
  if(!pendingView && !renderQueued && view==='devices' && state?.editor?.page==='devices'){
   const id=b.dataset.deviceId;
   if(selectTarget({op:'select_device',id})){
    deviceInspection={id,status:null};
    deviceRemovalAnnouncement=null;
    syncDeviceAnnouncement();
   }
  }
  return;
 }
 switch(b.dataset.action){
 case 'recovery-journal':openRecoveryJournal(b);break;
 case 'recovery-journal-refresh':
  if(recoveryJournal&&!recoveryJournal.pending)requestRecoveryJournal();
  break;
 case 'recovery-journal-all':
  if(recoveryJournal&&recoveryJournal.device!==undefined){
   recoveryJournal.device=undefined;
   $('#journal-refresh').focus();
   requestRecoveryJournal();
  }
  break;
 case 'recovery-journal-close':closeRecoveryJournal();break;
 case 'copy-output-status':void copyOutputStatus(b.dataset.copyOutput);break;
 case 'alice-open':openAlice();break;
 case 'alice-close':$('#alice-dialog').close();break;
 case 'alice-reconfigure':if(aliceScene?.aliceLampStale&&state.native)startAlicePicker();break;
 case 'alice-sign-in':
 case 'alice-retry':
 case 'alice-sign-out':
  if(aliceState?.busy)break;
  const pendingText={
   'alice-sign-in':ui('Открываем вход в браузере…','Opening sign-in in your browser…'),
   'alice-retry':ui('Загружаем доступные лампы…','Loading available lights…'),
   'alice-sign-out':ui('Завершаем выход из Алисы…','Signing out of Alice…')
  };
  receiveAlice({state:{...aliceState,busy:true,lamps:[],message:pendingText[b.dataset.action]}});
  if(b.dataset.action==='read-sign-in-startup'&&view==='settings'&&state?.signInStartup&&!state.signInStartup.pending)send({op:'read_sign_in_startup'});
  if(b.dataset.action==='alice-sign-in')aliceRequest('sign_in',{remember:$('#alice-remember').checked,language:english?'en':'ru'});
  else aliceRequest(b.dataset.action==='alice-retry'?'open':'sign_out');
  break;
 case 'alice-turn-on':
 case 'alice-turn-off':
 case 'alice-bind':
 case 'alice-apply':case 'alice-apply-color':{
  const ticket=aliceState?.ticket;
  if(!ticket||aliceState.busy)break;
  const lamps=aliceTargets();
  if(!lamps.length||lamps.length>aliceBatchLimit)break;
  const lamp=lamps[0];
  const level=$('#alice-brightness');
  const action=b.dataset.action;
  if(b.dataset.action==='alice-bind'){
   if(aliceScene&&aliceCan(lamp,'brightness')&&level.value&&level.checkValidity())
    configureAliceBinding({ticket,lamp,brightness:Number(level.value),allow_power_on:aliceCan(lamp,'power')&&$('#alice-allow-power').checked});
   break;
  }
  if(aliceScene)break;
  const change=action==='alice-apply'?{kind:'brightness',brightness:Number(level.value)}:
   action==='alice-apply-color'?{kind:'color',rgb:Number.parseInt($('#alice-color').value.slice(1),16)}:
   {kind:'power',on:action==='alice-turn-on'};
  if(!lamps.every(index=>aliceCan(index,change.kind))||
   (change.kind==='brightness'&&(!level.value||!level.checkValidity()))||
   (change.kind==='color'&&!/^#[\da-f]{6}$/i.test($('#alice-color').value)))break;
  const batch=aliceBatchMode();
  receiveAlice({state:{...aliceState,busy:true}});
  if(batch)aliceRequest('batch',{ticket,lamps,change});
  else if(change.kind==='power')aliceRequest('power',{ticket,lamp,on:change.on});
  else aliceRequest('apply',{ticket,lamp,brightness:change.brightness});
  break;
 }
 case 'alice-unbind':configureAliceBinding(null);break;
 case 'preview-argb': {
  const index=Number(b.dataset.argbIndex);
  const controller=state?.unconfiguredArgb?.[index];
  if(!controller||view!=='devices')return;
  const reference=discoveredArgbRef(controller);
  if(reference){
   openArgbChannels(reference,controller.label,()=>{
    const position=state?.unconfiguredArgb?.findIndex(item=>discoveredArgbRef(item)===reference);
    if(position>=0)restoreFocus(`#preview-argb-${position}`);
    else focusArgbDiscovery();
   },focusArgbDiscovery,controller.channels);
  }else window.argbChannel?.openPreview(controller,()=>restoreFocus(`#preview-argb-${index}`),
    state.native?()=>changeView('connections'):undefined);
  return;
 }
 case 'open-argb': {
  const device=state?.devices.find(item=>item.id===state.argbDevice);
  if(device&&view==='devices')openArgbChannels(device.id,device.label,()=>restoreFocus('#open-argb'));
  break;
 }
 case 'focus-device-setup':$(`[data-native-field="${devicePresetField}"]`)?.focus();break;
 case 'check-editor-outputs':
  if(view==='editor'&&state.native&&editorSceneResult?.output==='no_active_rgb'){
   editorOutputInspection={scene:draft,profile:state.profileRevision};
   changeView('devices',b);
   if(view!=='devices')editorOutputInspection=null;
  }
  break;
 case 'return-editor-output-draft':
  if(view==='devices'&&inspectingEditorOutputs()){
   changeView('editor',b);
   const check=$('#editor-output-devices');
   if(view==='editor'&&check&&!check.hidden)check.focus();
  }
  break;
 case 'retry-startup-discovery':if(!controlDisabled(b))send({op:'retry_startup_discovery'},true);break;
 case 'new':case 'clone':case 'rename':return nameDialog(b.dataset.action);
 case 'save-scene':return nameDialog('save');
 case 'clear-library-filter':search='';libraryEffect='';libraryLimit=libraryPageSize;render();$('#search')?.focus();break;
 case 'open-placement':openPlacement();break;
 case 'focus-placement':document.getElementById('placement-'+$('#placement-picker')?.value)?.focus();break;
 case 'transform-placement':if(!controlDisabled(b))transformPlacement(b.dataset.placementTransform);break;
 case 'device-look-custom-colors':setDeviceLook({colors:[...draft.colors]});break;
 case 'device-look-inherit-colors':setDeviceLook({colors:null});break;
 case 'device-look-reset':setDeviceLook({effect:null,colors:null});break;
 case 'device-look-add-color':{
  const {colors}=currentDeviceLook();
  if(colors?.length<8)setDeviceLook({colors:[...colors,colors.at(-1)]});
  break;
 }
 case 'device-look-remove-color':{
  const {colors}=currentDeviceLook();
  const index=Number(b.dataset.index);
  if(colors?.length>1&&Number.isInteger(index)&&index>=0&&index<colors.length)
   setDeviceLook({colors:colors.filter((_,position)=>position!==index)});
  break;
 }
 case 'focus-lcd-reading':{const selector=lcdReadingRecovery();if(selector)$(selector)?.focus();break;}
 case 'lcd-find-sensors':{
  const temperature=view==='lcd'&&lcdTemperatureFor(renderedOutputEditor);
  if(!controlDisabled(b)&&temperature?.scanAvailable&&temperature.scanState!=='scanning'&&!temperature.bindingPending&&temperature.availability!=='full')
   send({op:'lcd_find_sensors',device:temperature.device},true);
  break;
 }
 case 'disable-lcd-overlay':if(view==='lcd'&&lcdOverlayField()?.value==='true')send({op:'set_field',key:'overlay',value:'false'},true);break;
 case 'insert-palette-color':case 'move-palette-earlier':case 'move-palette-later':return reorderPalette(b.dataset.action);
 case 'add-color':if(draft.colors.length<8)draft.colors.push(draft.colors.at(-1));render();requestPreview();break;
 case 'revert-document':formStages.clear();submittedStages=[];if(state.editor?.dirty||state.pending||commandPending)sendDraftAction('revert_document');else {draftFeedback=null;render();}break;
 case 'discard-page-fields':discardPageFields();break;
 case 'discard-fields':discardPageFields();showError(ui('Незавершённый ввод отменён.','Unfinished input discarded.'));break;
 case 'retry-document':
  if(b.id!=='draft-feedback-retry')send({op:'retry_document'},true);
  else if(draftFeedback?.retry&&pendingDraftFault()&&!commandPending)sendDraftAction('retry_document');
  break;
 case 'retry-lcd-route':
  if(lcdRouteRetry?.previous===view)changeView(lcdRouteRetry.next,null,null,lcdRouteRetry.lcdRoute);
  break;
 case 'classic':send({op:'classic',page:view},true);break;
 case 'dismiss-error':lcdRouteRetry=null;error='';errorIsCommand=false;$('#native-error').hidden=true;if(state)state.error=null;break;
 case 'scene-file':return window.sceneFile?.open(draft,draftDisplayName,send,paintPixels);
 case 'open':case 'save':case 'export':requestProfileFile(b.dataset.action);break;
 case 'save-profile-copy':requestProfileFile('save_profile_copy');break;
 case 'export-cs2':case 'export-dota2':case 'export-event-source':
  if(state?.native)send({op:'export_event_source',format:({'export-cs2':'cs2','export-dota2':'dota2','export-event-source':'connection'})[b.dataset.action]},true);
  break;
 }
});
document.addEventListener('input',event=>{
 const input=event.target;if(stageText(input))return;if(busy()||!draft)return;
 if(input.id==='search'){search=input.value;libraryLimit=libraryPageSize;render();return;}
 if(input.dataset.param){const n=Number(input.value);if(!Number.isFinite(n))return;const key=input.dataset.param;if(key.startsWith('noise.'))draft.noise[key.slice(6)]=n;else draft[key]=n;document.getElementById('value-'+key).textContent=n+input.dataset.suffix;editDraft();}
 if(input.dataset.color!==undefined){
  const index=+input.dataset.color;
  draft.colors[index]=parseInt(input.value.slice(1),16);
  const option=$('#palette-position')?.options?.[index];
  if(option)option.textContent=palettePositionLabel(draft.colors[index],index);
  editDraft();
 }
 if(input.dataset.deviceLookColor!==undefined){
  const index=Number(input.dataset.deviceLookColor),colors=currentDeviceLook().colors;
  if(colors&&Number.isInteger(index)&&index>=0&&index<colors.length&&/^#[a-f0-9]{6}$/i.test(input.value)){
   const next=colors.slice();
   next[index]=Number.parseInt(input.value.slice(1),16);
   setDeviceLook({colors:next},false);
  }
 }
 if(input.id==='master-brightness'){
  const brightness=Number(input.value);
  if(!Number.isInteger(brightness)||brightness<0||brightness>100)return;
  if(busy()||!activeBrightnessAvailable()||placementDirty())return;
  activeBrightnessDraft=brightness===state.scene.brightness?null:{brightness,base:clone(state.scene),id:state.activeSceneId??null,profileRevision:state.profileRevision};
  syncControls();
 }
});
document.addEventListener('change',event=>{
 const input=event.target;
 if(input.id==='sign-in-startup'){
  const startup=state?.signInStartup;
  if(view!=='settings'||!startup)return;
  if(typeof startup.enabled==='boolean'&&!startup.pending&&!busy()&&!settingsInFlight)stagePreference('startup',input.checked,startup.enabled);
  else input.checked=(preferenceValue('startup')??startup.enabled)===true;
  return;
 }
 if(input.id==='ui-language'){
  if(view!=='settings'||!state)return;
  if(busy()||settingsInFlight||!['en','ru'].includes(input.value)){
   input.value=preferenceValue('language')??state.preferredUiLanguage;
   return;
  }
  stagePreference('language',input.value,state.preferredUiLanguage);
  return;
 }
 if(input.id==='placement-picker'){selectPlacement(input.value);return;}
 if(input.id==='library-effect'){libraryEffect=input.value;libraryLimit=libraryPageSize;render();return;}
 if(input.dataset.nativeField!==undefined){if(['text','secret'].includes(input.dataset.nativeKind)){stageText(input);return;}if(nativeControlDisabled(input))return;send({op:'native_field',id:input.dataset.nativeField,value:input.dataset.nativeKind==='checkbox'?String(input.checked):input.value},true);return;}
 if(busy())return;
 if(input.dataset.lcdReplace!==undefined){
  const replacement=input.value;
  input.value='';
  if(replacement)editLcdReading(input.dataset.lcdReplace,replacement);
  return;
 }
 if(input.id==='lcd-fresh-reading'){
  const selected=input.value;
  input.value='';
  const temperature=view==='lcd'&&lcdTemperatureFor(renderedOutputEditor);
  if(temperature?.availability==='ready'&&temperature.choices.some(item=>item.key===selected))
   send({op:'lcd_add_temperature',device:temperature.device,key:selected},true);
  return;
 }
 if(input.id==='lcd-found-sensor'){
  const selected=input.value;
  input.value='';
  const temperature=view==='lcd'&&lcdTemperatureFor(renderedOutputEditor);
  if(temperature&&temperature.availability!=='full'&&!temperature.bindingPending&&temperature.scanState!=='scanning'&&
   temperature.sensors?.some(item=>item.id===selected&&item.selectable))
   send({op:'lcd_bind_sensor',device:temperature.device,sensor:selected},true);
  return;
 }
 if(input.id==='scene-effect'&&view==='editor'){
  if(!Object.hasOwn(effects,input.value)||draft.effect===input.value)return;
  draft.effect=input.value;
  draft.speed=Math.min(draft.effect==='breathing'?200:100,Math.max(draft.effect==='breathing'?10:1,draft.speed));
  const advanced=$('#advanced-scene');
  if(advanced)advancedOpen=advanced.open;
  $('#scene-effect-parameters').innerHTML=sceneParameters();
  refreshDeviceLook();
  editDraft();
  return;
 }
 if(input.id==='device-look-effect'){
  if(!input.value||deviceLookEffectOptions().some(effect=>effect.id===input.value))setDeviceLook({effect:input.value||null});
  return;
 }
 if(input.dataset.group){send({op:'groups',...state.groups,[input.dataset.group]:input.checked},true);return;}
 if(input.hasAttribute('data-target')){
  if(input.value!=='' && selectTarget({op:'select_item',index:+input.value},input)){
   deviceInspection=null;
   deviceRemovalAnnouncement=null;
   syncDeviceAnnouncement();
  }
  return;
 }
 if(input.dataset.field){
  if(input.type==='checkbox'){
   if(controlDisabled(input))return;
   const next=String(input.checked);
   input.checked=state.editor.fields.find(field=>field.key===input.dataset.field)?.value==='true';
   deviceEnabledIssue=null;
   return void send({op:'set_field',key:input.dataset.field,value:next},true);
  }
  if(input.tagName==='INPUT'){stageText(input);return;}
  return void send({op:'set_field',key:input.dataset.field,value:input.value},true);
 }
 if(input.id==='palette-position'){
  const index=Number(input.value);
  if(Number.isInteger(index)&&index>=0&&index<draft.colors.length){palettePosition=index;syncControls();}
  return;
 }
 if(input.dataset.sceneSelect){draft[input.dataset.sceneSelect]=input.value;if(input.dataset.sceneSelect==='noise_palette')render();editDraft();}
});
$('#play').onclick=()=>{if(!state)return;const on=!(state.groups.pc||state.groups.door);send({op:'groups',pc:on,door:on},true);};
function applyFooter() {
 if(view==='schedule'&&scheduleForecast?.result?.status==='ok'&&scheduleForecastExpired()){
  syncControls();
  return;
 }
 const command=footerCommand();
 if(!command)return;
 if(command.monitorOffer){
  screenOfferInFlight={scope:screenBinding().scope,offer:command.monitorOffer};
  screenBindingIssue=null;
  if(!send(command,true)){screenOfferInFlight=null;syncControls();}
  return;
 }
 if(command.op==='apply_active_brightness'){applyActiveBrightness();return;}
 if(command.op==='apply_scene'){applyEditorScene();return;}
 if(command.op==='native_action'){
  if(command.id!==saveConnectionBinding){send(command,true);return;}
  const request=++connectionSaveSequence;
  const pending={request,deadline:performance.now()+connectionSaveTimeoutMs,timer:null};
  connectionSave=pending;
  command.request=request;
  if(!send(command,true)){
   finishConnectionSave(request);
   syncControls();
  }else if(connectionSave===pending)pending.timer=setTimeout(()=>expireConnectionSave(request),connectionSaveTimeoutMs);
  return;
 }
 if(view==='settings'){applySettings();return;}
 if(command.op==='apply_fields'&&view==='devices'){
  // The host validates submitted text fields before applying the device draft.
  deviceEnabledApplying=currentGenericStages().length?null:deviceEnabledEdit();
  deviceEnabledIssue=null;
 }
 sendDraftAction(command.op);
}
$('#footer-apply').onclick=applyFooter;
$('#discard-source-changes').onclick=()=>discardSourceEdits();
$('#source-leave-stay').onclick=stayInSources;
$('#source-leave-discard').onclick=()=>discardSourceEdits(closeSourceLeave()?.next);
$('#source-leave').addEventListener('cancel',event=>{event.preventDefault();stayInSources();});
$('#scene-undo').onclick=undoSceneChange;
$('#open-active').onclick=openActiveScene;
$('.brand').onclick=event=>{event.preventDefault();changeView('library');};
$('#sun-icon').innerHTML=icon('sun');
$('#draft-stay').onclick=stayInDraft;
$('#draft-switch').addEventListener('cancel',event=>{event.preventDefault();stayInDraft();});
$('#draft-discard').onclick=()=>{
 if(busy())return;
 const id=closeDraftSwitch(),entry=resolveSceneTarget(id);
 if(entry)loadEntry(entry,null,typeof id==='string'?id:null);
};
$('#draft-save').onclick=()=>{
 if(busy())return;
 if(selectedId){saveDraft(draftName,selectedId,closeDraftSwitch());return;}
 $('#draft-switch').close();
 nameDialog('save-switch');
};
$('#name-form').onsubmit=event=>{
 event.preventDefault();if(busy())return;
 const name=$('#scene-name').value.trim();if(!name||name.length>48||/[\u0000-\u001f\u007f]/.test(name)){$('#scene-name').setCustomValidity(ui('Введите название до 48 символов без управляющих знаков','Use up to 48 characters without control characters.'));$('#scene-name').reportValidity();return;}
 const id=['save','rename'].includes(dialogMode)?selectedId:null;
 const editCreatedFrom=['new','clone'].includes(dialogMode)?view:null;
 if(saveDraft(name,id,dialogMode==='save-switch'?draftSwitchId:null,editCreatedFrom)){draftSwitchId=null;$('#name-dialog').close();restoreFocus(dialogReturn);}
};
$('#scene-name').oninput=()=>$('#scene-name').setCustomValidity('');
$('#cancel-name').onclick=()=>{$('#name-dialog').close();draftSwitchId=null;restoreFocus(dialogReturn);};
$('#name-dialog').addEventListener('cancel',()=>{draftSwitchId=null;restoreFocus(dialogReturn);});
const removal=document.createElement('dialog');removal.id='remove-dialog';removal.setAttribute('aria-labelledby','remove-title');removal.innerHTML=`<form id="remove-form"><h2 id="remove-title">${ui('Удалить сцену','Delete scene')}</h2><p id="remove-description"></p><div class="dialog-actions"><button type="button" class="button" id="cancel-remove">${ui('Отмена','Cancel')}</button><button type="submit" class="button primary" data-mutation>${ui('Удалить','Delete')}</button></div></form>`;document.body.append(removal);
$('#cancel-remove').onclick=()=>{removal.close();restoreFocus(dialogReturn);};removal.addEventListener('cancel',()=>restoreFocus(dialogReturn));$('#remove-form').onsubmit=event=>{event.preventDefault();if(send({op:'delete_scene',id:removal.dataset.id},true)){removal.close();restoreFocus(dialogReturn);}};
document.addEventListener('pointerdown',event=>{
 pointerGesture=true;
 const lcdCard=event.target?.closest?.('#lcd-placement-card');
 if(lcdCard){beginLcdPlacementDrag(event,lcdCard);return;}
 const node=event.target?.closest?.('[data-placement-device], #placement-frame, [data-placement-corner]');
 if(!node||event.button!==0||placementDrag||busy()||!state?.draftMapRevision)return;
 if(node.dataset.placementDevice)selectPlacement(node.dataset.placementDevice);
 const object=selectedPlacement(),corner=node.dataset.placementCorner;
 if(!object?.bounds||(corner&&!placementScalable()))return;
 const {width,height}=state.canvasPlacement;
 const [left,top,right,bottom]=object.bounds;
 const stage=$('#placement-leds');
 showPlacementProblem(null);
 placementDrag={node,device:object.id,pointer:event.pointerId,x:event.clientX,y:event.clientY,
  cellX:stage.clientWidth/width,cellY:stage.clientHeight/height,revision:state.draftMapRevision,
  minX:-left,maxX:width-1-right,minY:-top,maxY:height-1-bottom,corner,
  bounds:object.bounds,entries:currentPlacementPreview()?.entries,canvas:state.canvasPlacement,
  vectorX:(right-left)/2*(corner?.includes('w')?-1:1),vectorY:(bottom-top)/2*(corner?.includes('n')?-1:1)};
 node.setPointerCapture(event.pointerId);
},true);
document.addEventListener('pointermove',event=>{
 if(lcdPlacementDrag){updateLcdPlacementDrag(event);return;}
 if(placementDrag?.pointer!==event.pointerId)return;
 const change=placementGesture(placementDrag,event.clientX,event.clientY);
 const {node,cellX,cellY}=placementDrag;
 if(node.dataset.placementDevice)node.style.translate=change.problem?'':`${change.dx*cellX}px ${change.dy*cellY}px`;
 paintPlacement(change);
 showPlacementProblem(change.problem);
});
function finishPlacementDrag(event) {
 if(!placementDrag||(event&&placementDrag.pointer!==event.pointerId))return;
 const drag=placementDrag;
 placementDrag=null;
 drag.node.style.translate='';
 if(drag.node.hasPointerCapture?.(drag.pointer))drag.node.releasePointerCapture(drag.pointer);
 const change=event?.type==='pointerup'&&drag.revision===state?.draftMapRevision&&!busy()
  ? placementGesture(drag,event.clientX,event.clientY):null;
 showPlacementProblem(change?.problem??null);
 let sent=false;
 if(change&&!change.problem){
  if(drag.corner&&change.percent!==100)
   sent=send({op:'scale_canvas_device',device:drag.device,revision:drag.revision,percent:change.percent},true);
  else if(!drag.corner)sent=movePlacement(drag.device,drag.revision,change.dx,change.dy);
 }
 if(!sent)paintPlacement();
 syncPlacementPreview();
}
document.addEventListener('pointerup',event=>{pointerGesture=false;finishLcdPlacementDrag(event);finishPlacementDrag(event);releaseGesture();},true);
document.addEventListener('pointercancel',event=>{pointerGesture=false;finishLcdPlacementDrag(event);finishPlacementDrag(event);releaseGesture();},true);
document.addEventListener('lostpointercapture',event=>{finishLcdPlacementDrag(event);finishPlacementDrag(event);});
document.addEventListener('focusin',event=>{
 const device=event?.target?.dataset?.placementDevice;
 if(device)selectPlacement(device);
 syncDeviceAnnouncement();syncOutputRetries();requestAnimationFrame(syncCardMotion);
});
for(const name of ['pointerover','pointerout','focusout','visibilitychange']){
 document.addEventListener(name,()=>{
  if(name==='visibilitychange'){syncEditorPreview();queueCardPoster();}
  requestAnimationFrame(syncCardMotion);
 });
}
reducedCardMotion?.addEventListener('change',syncCardMotion);
document.addEventListener('keydown',event=>{
 const more=event.target.closest?.('#scene-more');
 if(event.key==='Escape'&&more?.open&&!event.defaultPrevented){
  event.preventDefault();
  more.open=false;
  sceneMoreOpen=false;
  $('#scene-more-trigger').focus();
  return;
 }
 if(event.key==='Escape'&&placementDrag){
  event.preventDefault();
  finishPlacementDrag();
  return;
 }
 const node=event.target;
 if(event.key==='Escape'&&lcdPlacementDrag){event.preventDefault();finishLcdPlacementDrag();return;}
 const delta={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]}[event.key];
 if(node?.id==='lcd-placement-card'&&Array.isArray(delta)){
  event.preventDefault();
  if(lcdPlacementDrag||event.isComposing||busy())return;
  const field=renderedOutputEditor?.fields.find(field=>field.key==='card_position');
  const origin=field&&lcdPlacementPosition(field);
  if(origin){
   const step=event.shiftKey?10:1;
   commitLcdPlacement(clampLcdPosition(origin[0]+delta[0]*step,origin[1]+delta[1]*step),lcdPlacementTarget());
  }
  return;
 }
 const device=node?.dataset?.placementDevice??(node?.id==='placement-frame'?placementSelection:null);
 const corner=node?.dataset?.placementCorner;
 if((device||corner)&&Array.isArray(delta)){
  event.preventDefault();
  if(placementDrag||event.isComposing||busy())return;
  if(device)movePlacement(device,state.draftMapRevision,...delta);
  else if(placementScalable())scalePlacement({device:placementSelection,revision:state.draftMapRevision},
   (event.key==='ArrowRight'||event.key==='ArrowUp')?125:80);
  return;
 }
 if((event.key===' '||event.key==='Spacebar')&&event.target.closest('button'))keyGesture=true;
 if(event.key!=='Escape'||event.defaultPrevented||event.isComposing||!deviceInspection||
  view!=='devices'||!event.target.closest('#device-properties'))return;
 event.preventDefault();
 restoreFocus(deviceFocusKey(deviceInspection.id));
},true);
document.addEventListener('keyup',()=>{keyGesture=false;releaseGesture();},true);
document.addEventListener('compositionstart',()=>{composing=true;},true);
document.addEventListener('compositionend',()=>{composing=false;releaseGesture();},true);
window.addEventListener('blur',()=>{stopCardMotion();finishLcdPlacementDrag();finishPlacementDrag();pointerGesture=false;keyGesture=false;composing=false;releaseGesture();});
window.addEventListener('resize',()=>{if(placementOpen&&!placementDrag)paintPlacement();});
document.addEventListener('toggle',event=>{
 if(event.target.id==='advanced-scene')advancedOpen=event.target.open;
 if(event.target.id==='device-look-details'&&event.target.isConnected)deviceLookOpen=event.target.open;
 if(event.target.id==='scene-more'&&event.target.isConnected)sceneMoreOpen=event.target.open;
},true);
window.addEventListener('pagehide',()=>flushPreview(true));
window.addEventListener('beforeunload',()=>flushPreview(true));
if(english){
 document.documentElement.lang='en';
 document.querySelectorAll('[data-en]').forEach(node=>{node.textContent=node.dataset.en;});
 document.querySelectorAll('[data-en-aria-label]').forEach(node=>node.setAttribute('aria-label',node.dataset.enAriaLabel));
 document.querySelectorAll('[data-en-title]').forEach(node=>{node.title=node.dataset.enTitle;});
 $('nav').setAttribute('aria-label','Main navigation');
 $('.brand').setAttribute('aria-label','Prismestra, scene library');
 $('#appearance-toggle').setAttribute('aria-label','Appearance');
 $('#appearance-toggle').title='Appearance';
 $('#appearance-toggle span').textContent='Appearance';
}
render();send({op:'snapshot'});
