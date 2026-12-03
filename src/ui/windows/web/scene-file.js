'use strict';

window.sceneFile = (() => {
  const byId = key => document.getElementById('scene-file-' + key);
  const dialog = byId('dialog');
  const controls = byId('controls');
  const status = byId('status');
  const decision = byId('decision');
  const stage = byId('canvas').parentElement;
  const positions = ['x','y','width','height'];
  const edges = [...byId('edges').querySelectorAll('input')];
  const copy = value => structuredClone(value);
  let file = null;
  let baseline = null;
  let fileName = '';
  let documentSourceName = '';
  let sourceDraft = null;
  let sourceName = '';
  let choosingOrigin = false;
  let pending = null;
  let leaveAction = null;
  let previewRequest = null;
  let sequence = 0;
  let previewTimer = null;
  let dispatch;
  let paint;
  const lcdLayout = byId('lcd-layout');
  const lcdCard = byId('lcd-layout-card');
  const lcdToggle = byId('lcd-layout-toggle');
  const lcdStatus = byId('lcd-layout-status');
  let layoutRequest = null;
  let sentLayout = null;
  let layoutAnimation = null;
  let cardPosition = {x:146,y:300};
  let cardDrag = null;

  function showFileError(node, summary, detail) {
    node.textContent = ui(detail,summary);
    node.title = english ? detail : '';
  }

  function hasUnsaved() {
    return file !== null && JSON.stringify(file) !== JSON.stringify(baseline);
  }

  function send(type, args = {}) {
    const request = sequence = (sequence + 1) >>> 0;
    return dispatch({op:'scene_file',request,operation:{type,...args}}) ? request : null;
  }

  function syncButtons() {
    const locked = pending !== null || leaveAction !== null;
    controls.hidden = !file || choosingOrigin;
    controls.disabled = controls.hidden || locked;
    byId('open').disabled = locked;
    byId('save').disabled = controls.disabled || !validDraft();
    byId('close').disabled = locked;
    byId('revert').hidden = controls.hidden;
    byId('revert').disabled = locked || !hasUnsaved();
    byId('add-color').disabled = !file || file.layers.length >= 8;
    const origin = byId('origin');
    origin.hidden = !file;
    if (file) {
      const name = fileName || documentSourceName || baseline.name;
      origin.textContent = fileName ? ui(`Открытый файл: ${name}`,`Open file: ${name}`)
        : ui(`Документ из сцены «${name}»`,`Document from “${name}”`);
      byId('continue').textContent = ui(`Продолжить работу с «${name}»`,`Continue with “${name}”`);
    }
    byId('origin-actions').hidden = !file;
    byId('continue').hidden = !choosingOrigin;
    byId('continue').disabled = locked;
    byId('create').disabled = locked;
    byId('create').textContent = ui(`Создать файл из сцены «${sourceName}»`,`Create a file from “${sourceName}”`);
  }

  function validDraft() {
    const region = file.outputs.lcd?.region;
    const validRegion = !region || (region.width > 0 && region.height > 0 &&
      region.x >= 0 && region.y >= 0 && region.x + region.width <= 10000 &&
      region.y + region.height <= 10000);
    return file.name.length > 0 && validRegion;
  }

  function setCanvas(key, pixels) {
    const canvas = byId(key);
    canvas.hidden = !pixels;
    if (pixels) paint(canvas,pixels);
  }

  function showFrame(frame) {
    stage.style.setProperty('--scene-frame-ratio', frame.canvas.width / frame.canvas.height);
    setCanvas('canvas',frame.canvas);
    setCanvas('lcd',frame.lcd);
    setCanvas('strip',frame.strip);
  }

  function inputLayer(layer, index) {
    const item = document.createElement('div');
    item.className = 'scene-file-layer';
    const title = document.createElement('p');
    const named = layer.content.type === 'color' ? ui('Цвет','Color') : effects[layer.content.settings.effect];
    title.textContent = named;
    item.append(title);
    if (layer.content.type === 'color') {
      const color = document.createElement('input');
      color.type = 'color';
      color.setAttribute('aria-label',ui('Цвет слоя ','Layer color ') + (index + 1));
      color.value = '#' + layer.content.rgb.toString(16).padStart(6,'0');
      color.oninput = () => {
        layer.content.rgb = parseInt(color.value.slice(1),16);
        changed();
      };
      item.append(color);
    }
    const opacity = document.createElement('input');
    opacity.type = 'range';
    opacity.min = '0';
    opacity.max = '100';
    opacity.value = layer.opacity;
    opacity.setAttribute('aria-label',ui('Непрозрачность слоя ','Layer opacity ') + (index + 1));
    opacity.oninput = () => {
      layer.opacity = Number(opacity.value);
      changed();
    };
    item.append(opacity);
    const remove = document.createElement('button');
    remove.type = 'button';
    remove.className = 'button';
    remove.textContent = ui('Убрать','Remove');
    remove.setAttribute('aria-label',ui('Убрать слой ','Remove layer ') + (index + 1));
    remove.disabled = file.layers.length < 2;
    remove.onclick = () => {
      file.layers.splice(index,1);
      drawLayers();
      byId('add-color').focus();
      changed();
    };
    item.append(remove);
    return item;
  }

  function drawLayers() {
    byId('layers').replaceChildren(...file.layers.map(inputLayer));
  }

  function syncOutputs() {
    const lcd = file.outputs.lcd;
    lcdToggle.hidden = !lcd;
    if (!lcd) stopLcdLayout();
    byId('lcd-mode').value = !lcd ? 'off' : lcd.region ? 'crop' : 'full';
    byId('region').hidden = !lcd?.region;
    if (lcd?.region) {
      for (const key of positions) byId(key).value = lcd.region[key]/100;
    }
    const strip = file.outputs.strip;
    for (const edge of edges) edge.checked = strip?.edges.includes(edge.value) ?? false;
    byId('reverse').checked = strip?.reverse ?? false;
    byId('reverse').disabled = !strip;
    byId('lcd-note').textContent = lcd ? ui('Логический выход: ','Logical output: ')+lcd.target : ui('Выход выключен','Output off');
    byId('strip-note').textContent = strip ? ui('Логический выход: ','Logical output: ')+strip.target : ui('Кромки не выбраны','No edges selected');
    drawOutline();
  }

  function drawOutline() {
    const region = file.outputs.lcd?.region;
    const outline = byId('outline');
    outline.hidden = !region || !validDraft();
    if (outline.hidden) return;
    Object.assign(outline.style,{
      left:region.x/100+'%',top:region.y/100+'%',width:region.width/100+'%',height:region.height/100+'%'
    });
  }

  function showDocument() {
    byId('name').value = file.name;
    drawLayers();
    syncOutputs();
    syncButtons();
  }

  function refresh() {
    clearTimeout(previewTimer);
    if (!dialog.open || pending || choosingOrigin || !file || !validDraft()) return;
    previewRequest = send('preview',{file});
  }

  function changed() {
    previewRequest = null;
    clearTimeout(previewTimer);
    status.title = '';
    status.textContent = validDraft() ? '' : ui('Проверьте название и границы области LCD.','Check the scene name and the LCD region.');
    drawOutline();
    syncButtons();
    if (validDraft()) previewTimer = setTimeout(refresh,100);
  }

  function requestFile(type,args={},afterSave=null) {
    if (pending) return false;
    const request = send(type,args);
    if (request === null) {
      status.textContent = ui('Не удалось связаться с редактором.','Could not contact the editor.');
      return false;
    }
    pending = {type,request,afterSave};
    status.textContent = '';
    status.title = '';
    syncButtons();
    return true;
  }

  function requestLeave(action) {
    if (pending) {
      status.textContent = ui('Дождитесь завершения операции с файлом.','Wait for the file operation to finish.');
      return;
    }
    if (!hasUnsaved()) {
      leave(action);
      return;
    }
    if (leaveAction) return;
    leaveAction = action;
    byId('decision-message').textContent = action==='open'
      ? ui('Сохранить правки перед открытием другого файла сцены?','Save changes before opening another scene file?')
      : action==='from_effect'
        ? ui('Сохранить правки текущего файла перед созданием нового?','Save the current file changes before creating a new file?')
        : ui('Сохранить правки перед закрытием файла сцены?','Save changes before closing the scene file?');
    byId('decision-save').disabled = !validDraft();
    decision.hidden = false;
    syncButtons();
    byId('decision-stay').focus();
  }

  function clearDecision() {
    leaveAction = null;
    decision.hidden = true;
    syncButtons();
  }

  function leave(action) {
    if (action==='open') {
      requestFile('open');
      return;
    }
    if (action==='from_effect') {
      if (requestFile(action,{scene:sourceDraft})) previewRequest = null;
      return;
    }
    clearTimeout(previewTimer);
    previewRequest = null;
    stopLcdLayout(false);
    send('stop');
    dialog.close();
    byId('launch')?.focus({preventScroll:true});
  }

  function receive(message) {
    if (!dialog.open) return;
    if (message.kind === 'scene_file_lcd_frame') {
      if (!lcdLayout.hidden && message.request === layoutRequest) {
        if (message.error) showFileError(lcdStatus,'Could not render the LCD preview.',message.error);
        else setCanvas('lcd-layout-canvas',message.frame);
      }
      return;
    }
    if (message.kind === 'scene_file_frame') {
      if (message.request === previewRequest) showFrame(message.frame);
      return;
    }
    const data = message.data;
    if (message.request === pending?.request) {
      const {type,afterSave} = pending;
      pending = null;
      const receiptName = data?.file?.name ? ' '+data.file.name+(data.file.format==='json'?' · JSON':'') : '';
      if (message.error) showFileError(status,'Could not complete the scene file operation.',message.error);
      else if (data?.document) {
        stopLcdLayout();
        file = data.document;
        baseline = copy(file);
        fileName = type==='open' ? data?.file?.name || baseline.name : '';
        documentSourceName = type==='from_effect' ? sourceName : '';
        choosingOrigin = false;
        previewRequest = message.request;
        showDocument();
        showFrame(data.frame);
        if (type==='open') status.textContent = ui('Файл сцены открыт в предпросмотре.','Scene file opened in preview.')+receiptName;
      } else if (data?.saved) {
        baseline = copy(file);
        fileName = data?.file?.name || fileName;
        status.textContent = ui('Файл сцены сохранён.','Scene file saved.')+receiptName;
        if (afterSave) {
          leave(afterSave);
          return;
        }
      } else if (data?.cancelled) {
        status.textContent = type==='open'?ui('Открытие отменено.','Open cancelled.'):ui('Сохранение отменено.','Save cancelled.');
      }
      syncButtons();
      if (type==='open'||type==='save') byId(type).focus({preventScroll:true});
      else if (type==='from_effect') byId(data?.document?'name':choosingOrigin?'continue':file?'create':'open').focus({preventScroll:true});
      if (previewRequest === null) refresh();
    } else if (message.request === previewRequest) {
      if (message.error) showFileError(status,'Could not complete the scene file operation.',message.error);
      else if (data?.frame) showFrame(data.frame);
    }
  }

  function open(draft, name, sendCommand, renderPixels) {
    if (!draft || dialog.open) return;
    dispatch = sendCommand;
    paint = renderPixels;
    sourceDraft = copy(draft);
    sourceName = name;
    choosingOrigin = file !== null;
    status.textContent = '';
    status.title = '';
    syncButtons();
    dialog.showModal();
    if (choosingOrigin) byId('continue').focus();
    else leave('from_effect');
  }

  function stopLcdLayout(notify = true) {
    if (lcdLayout.hidden) return;
    lcdLayout.hidden = true;
    lcdToggle.setAttribute('aria-expanded','false');
    layoutRequest = null;
    sentLayout = null;
    clearTimeout(layoutAnimation);
    layoutAnimation = null;
    cardPosition = {x:146,y:300};
    cardDrag = null;
    if (notify) send('stop_lcd_layout');
  }

  function paintCardPosition() {
    lcdCard.style.left = cardPosition.x / 4.8 + '%';
    lcdCard.style.top = cardPosition.y / 4.8 + '%';
    lcdStatus.title = '';
    lcdStatus.textContent = `X ${cardPosition.x} · Y ${cardPosition.y}`;
  }

  function queueLcdLayout() {
    layoutRequest = null;
    if (layoutAnimation === null) layoutAnimation = setTimeout(() => {
      layoutAnimation = null;
      layoutRequest = send('lcd_layout',cardPosition);
      if (layoutRequest === null) lcdStatus.textContent = ui('Не удалось открыть предпросмотр LCD.','Could not open the LCD preview.');
      else sentLayout = {request:layoutRequest,...cardPosition};
    }, 32);
  }

  function positionCard(x,y) {
    cardPosition = {x:Math.max(0,Math.min(292,Math.round(x))),y:Math.max(0,Math.min(404,Math.round(y)))};
    paintCardPosition();
    queueLcdLayout();
  }

  function finishCardDrag(event, cancelled) {
    if (cardDrag?.id !== event.pointerId) return;
    const {x,y} = cardDrag;
    cardDrag = null;
    if (!cancelled) return;
    clearTimeout(layoutAnimation);
    layoutAnimation = null;
    cardPosition = {x,y};
    paintCardPosition();
    if (sentLayout?.x === x && sentLayout.y === y) {
      layoutRequest = sentLayout.request;
    } else {
      setCanvas('lcd-layout-canvas',null);
      queueLcdLayout();
    }
  }

  lcdToggle.onclick = () => {
    if (!lcdLayout.hidden) return stopLcdLayout();
    lcdLayout.hidden = false;
    lcdToggle.setAttribute('aria-expanded','true');
    setCanvas('lcd-layout-canvas',null);
    positionCard(cardPosition.x,cardPosition.y);
    lcdCard.focus();
  };
  lcdCard.onkeydown = event => {
    const delta = {ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]}[event.key];
    if (!delta) return;
    event.preventDefault();
    if (cardDrag) return;
    const step = event.shiftKey ? 10 : 1;
    positionCard(cardPosition.x+delta[0]*step,cardPosition.y+delta[1]*step);
  };
  lcdCard.onpointerdown = event => {
    if (event.button !== 0 || cardDrag) return;
    const side = byId('lcd-layout-stage').getBoundingClientRect().width;
    cardDrag = {id:event.pointerId,clientX:event.clientX,clientY:event.clientY,scale:480/side,...cardPosition};
    lcdCard.setPointerCapture(event.pointerId);
  };
  lcdCard.onpointermove = event => {
    if (cardDrag?.id !== event.pointerId) return;
    positionCard(cardDrag.x+(event.clientX-cardDrag.clientX)*cardDrag.scale,cardDrag.y+(event.clientY-cardDrag.clientY)*cardDrag.scale);
  };
  lcdCard.onpointerup = event => finishCardDrag(event,false);
  lcdCard.onpointercancel = event => finishCardDrag(event,true);
  lcdCard.onlostpointercapture = event => finishCardDrag(event,true);

  byId('open').onclick = () => requestLeave('open');
  byId('continue').onclick = () => {
    choosingOrigin = false;
    showDocument();
    refresh();
    byId('name').focus({preventScroll:true});
  };
  byId('create').onclick = () => requestLeave('from_effect');
  byId('save').onclick = () => { if (file && validDraft()) requestFile('save',{file}); };
  byId('close').onclick = () => requestLeave('close');
  byId('decision-stay').onclick = () => {
    const action = leaveAction;
    clearDecision();
    if (action) byId(action==='from_effect'?'create':action).focus({preventScroll:true});
  };
  byId('decision-save').onclick = () => {
    if (leaveAction && validDraft() && requestFile('save',{file},leaveAction)) clearDecision();
  };
  byId('decision-discard').onclick = () => {
    const action = leaveAction;
    clearDecision();
    if (action==='close') file = copy(baseline);
    if (action) leave(action);
  };
  dialog.addEventListener('cancel',event=>{
    event.preventDefault();
    if (leaveAction) byId('decision-stay').onclick();
    else requestLeave('close');
  });
  byId('revert').onclick = () => {
    file = copy(baseline);
    showDocument();
    changed();
  };
  byId('name').oninput = () => {
    file.name = byId('name').value.trim();
    changed();
  };
  byId('add-color').onclick = () => {
    file.layers.push({opacity:35,content:{type:'color',rgb:0x172432}});
    drawLayers();
    changed();
  };
  byId('lcd-mode').onchange = () => {
    const previous = file.outputs.lcd;
    const mode = byId('lcd-mode').value;
    file.outputs.lcd = mode === 'off' ? null : {
      target:previous?.target ?? 'scene-lcd',
      region:mode === 'crop' ? (previous?.region ?? {x:2500,y:2500,width:5000,height:5000}) : null
    };
    syncOutputs();
    changed();
  };
  for (const key of positions) byId(key).oninput = () => {
    const value = Number(byId(key).value);
    file.outputs.lcd.region[key] = Math.round(value*100);
    changed();
  };
  for (const edge of edges) edge.onchange = () => {
    const previous = file.outputs.strip;
    const remaining = (previous?.edges ?? []).filter(value=>value !== edge.value);
    if (edge.checked) remaining.push(edge.value);
    file.outputs.strip = remaining.length ? {
      target:previous?.target ?? 'scene-strip',edges:remaining,reverse:previous?.reverse ?? false
    } : null;
    syncOutputs();
    changed();
  };
  byId('reverse').onchange = () => {
    file.outputs.strip.reverse = byId('reverse').checked;
    changed();
  };

  return {open,receive,blockClose:()=>{
    if (!dialog.open || (!pending && !hasUnsaved())) return false;
    requestLeave('close');
    return true;
  }};
})();
