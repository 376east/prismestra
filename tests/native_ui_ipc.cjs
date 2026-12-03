const fs=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict'),path=require('node:path');
const source=fs.readFileSync(path.join(__dirname,'..','src','ui','windows','web','app.js'),'utf8');
const outputMapSource=fs.readFileSync(path.join(__dirname,'..','src','ui','windows','web','output-map.js'),'utf8');
const argbChannelScript=new vm.Script(fs.readFileSync(path.join(__dirname,'..','src','ui','windows','web','argb-channel.js'),'utf8'));
const nodes=new Map(),commands=[],events={},rafQueue=[];
class Node {
 constructor(){this.tagName='INPUT';this.validity={valid:true};this.dataset={};this.style={};this.width=104;this.height=72;this.value='';this.disabled=false;this.innerHTML='';this.textContent='';this.attributes=new Map();}
 getAttribute(name){return this.attributes.get(name)??null;}
 setAttribute(name,value){this.attributes.set(name,String(value));}
 removeAttribute(name){this.attributes.delete(name);}
 get title(){return this.getAttribute('title')??'';}
 set title(value){this.setAttribute('title',value);}
 focus(){document.activeElement=this;}select(){}hasAttribute(name){return name==='data-target'&&this.dataset.target!==undefined||this.attributes.has(name);}before(){}append(){}addEventListener(){}setCustomValidity(){}reportValidity(){}showModal(){this.open=true;}close(){this.open=false;}getContext(){return {fillRect(){},clearRect(){},createImageData:(w,h)=>({data:new Uint8ClampedArray(w*h*4)}),putImageData:pixels=>{this.lastPixels=pixels;}};}
}
const find=s=>{if(!nodes.has(s))nodes.set(s,new Node());return nodes.get(s);};
const main=find('#main');let mainMarkup='';Object.defineProperty(main,'innerHTML',{get:()=>mainMarkup,set:markup=>{mainMarkup=markup;for(const match of markup.matchAll(/<input id="(field-\d+)" data-field="([^"]*)" value="([^"]*)"/g)){const field=new Node();field.id=match[1];field.dataset.field=match[2];field.value=match[3];nodes.set('#'+match[1],field);}for(const match of markup.matchAll(/<input id="(native-field-\d+)" data-native-field="([^"]*)" data-native-kind="([^"]*)"[^>]*type="([^"]*)"[^>]*value="([^"]*)"/g)){const field=new Node();field.id=match[1];field.dataset.nativeField=match[2];field.dataset.nativeKind=match[3];field.type=match[4];field.value=match[5];nodes.set('#'+match[1],field);}if(markup.includes('data-local-discard')){const button=new Node();button.dataset.action='discard-page-fields';button.dataset.localDiscard='';nodes.set('local-discard',button);}for(const match of markup.matchAll(/<canvas data-library-preview="([^"]*)"/g)){const canvas=new Node();canvas.dataset.libraryPreview=match[1];nodes.set('library-canvas-'+match[1],canvas);}}});
const document={querySelector:find,querySelectorAll:selector=>[...nodes.values()].filter(n=>selector==='[data-output-retry]'?n.dataset.outputRetry!==undefined:selector==='[data-local-discard]'?n.dataset.localDiscard!==undefined:selector==='[data-library-preview]'?n.dataset.libraryPreview!==undefined:selector==='[data-native-kind="secret"]'?n.dataset.nativeKind==='secret':selector==='[data-native-control]'?(n.dataset.nativeField!==undefined||n.dataset.nativeAction!==undefined):n.dataset.action),getElementById:id=>find('#'+id),createElement:()=>new Node(),body:new Node(),activeElement:null,addEventListener:(name,fn)=>events[name]=fn};
const context=vm.createContext({document,window:{addEventListener:(name,fn)=>events[name]=fn,ipc:{postMessage:v=>commands.push(JSON.parse(v))}},requestAnimationFrame:fn=>rafQueue.push(fn),CSS:{escape:s=>s},structuredClone,TextEncoder,performance,setTimeout:()=>1,clearTimeout(){},console});
vm.runInContext(source,context);
const nativeClick=events.click;
const nativeChange=events.change;
assert.equal(commands[0].op,'snapshot');
const exportMarkup=vm.runInContext('renderProfileSettings()',context);
assert.match(exportMarkup,/<button[^>]*data-action="export"[^>]*aria-describedby="profile-export-scope">Экспортировать профиль и медиа \(ZIP\)…<\/button>/);
assert.match(exportMarkup,/<p id="profile-export-scope"[^>]*>[^<]*Библиотека сцен и локальные привязки хранятся отдельно\.<\/p>/);
const scene={effect:'noise_map',colors:[0xff0000,0x00ff00],brightness:80,speed:30,fps:48,temperature:0,tint:0,noise:{frequency:.055,amplitude:1,lacunarity:.75,persistence:.5,octaves:2,motion:1,motion_speed:1},noise_palette:'custom',rainbow_width:10};
const initial={scene, draftScene:{...scene,brightness:65},library:[{id:'saved',name:'Живая сцена',scene}],devices:[],groups:{pc:true,door:false},native:true,pending:false,dirty:false,status:'Готово',error:null,profilePath:'C:\\sample.json',editor:null};
context.payload={kind:'snapshot',state:initial};vm.runInContext('window.prismestraReceive(payload)',context);
const navigationIcons=vm.runInContext('Object.keys(pages).map(key => glyphs[key])',context);
assert.ok(navigationIcons.every(Boolean),'each navigation item has its own glyph definition');
assert.equal(new Set(navigationIcons).size,navigationIcons.length,'navigation glyphs are distinct');
assert.match(find('nav').innerHTML,/aria-label="Сцены"[^>]*aria-current="page"/);
assert.equal(vm.runInContext('draft.brightness',context),65,'restores backend draft once');
vm.runInContext('draft.noise.frequency=.123;draft.brightness=55',context);
context.payload={kind:'snapshot',state:structuredClone(initial)};vm.runInContext('window.prismestraReceive(payload)',context);
assert.equal(vm.runInContext('draft.brightness',context),55,'snapshot preserves user draft');
context.payload={kind:'status',state:{scene:{...scene,brightness:90},groups:{pc:true,door:true},native:true,pending:false,status:'Применено',error:null,preview:{width:2,height:1,colors:[0xff0000,0x00ff00]}}};vm.runInContext('window.prismestraReceive(payload)',context);
assert.equal(vm.runInContext('draft.brightness',context),55,'status preserves user draft');
assert.equal(vm.runInContext('draft.noise.frequency',context),.123,'unmodified nested fields survive');
vm.runInContext("changeView('editor')",context);assert.ok(nodes.get('#main').innerHTML.includes('data-param="noise.frequency"'));
vm.runInContext("send({op:'apply_scene',scene:clone(draft)},true)",context);assert.equal(commands.at(-1).op,'apply_scene');assert.equal(commands.at(-1).scene.brightness,55);assert.equal(commands.at(-1).scene.noise.frequency,.123);
vm.runInContext("send({op:'delete_scene',id:'saved'},true)",context);assert.equal(commands.at(-1).op,'apply_scene','pending blocks mutations');
context.payload={kind:'error',message:'Проверочная ошибка'};vm.runInContext('window.prismestraReceive(payload)',context);assert.equal(nodes.get('#native-error').hidden,false);assert.ok(nodes.get('#native-error').innerHTML.includes('Проверочная ошибка'));
assert.ok(!/localStorage|fetch\(|XMLHttpRequest|WebSocket/.test(source),'project has no browser storage or networking');

// Recovery operations remain usable while the provider reports pending/fault.
vm.runInContext('state.pending=true;state.error="Provider fault";state.editor={page:"devices",index:0,targets:["Device"],fields:[],dirty:false};commandPending=true',context);
for(const [action,op] of [['revert-document','revert_document'],['retry-document','retry_document'],['classic','classic']]){
 const control=new Node();control.dataset.action=action;context.control=control;assert.equal(vm.runInContext('controlDisabled(control)',context),false,action+' remains enabled');
 context.op=op;vm.runInContext('send({op,page:"devices"},true)',context);assert.equal(commands.at(-1).op,op);
}
// A pending provider must not discard the latest debounced preview.
vm.runInContext('draft.brightness=37;requestPreview();flushPreview()',context);assert.equal(commands.at(-1).op,'preview_scene');assert.equal(commands.at(-1).scene.brightness,37);
vm.runInContext('state.pending=false;commandPending=false;draft.brightness=41;requestPreview();send({op:"save"},true)',context);assert.equal(commands.at(-2).op,'preview_scene');assert.equal(commands.at(-2).scene.brightness,41);assert.equal(commands.at(-1).op,'save');
vm.runInContext('draft.brightness=42;requestPreview()',context);events.pagehide();assert.equal(commands.at(-1).scene.brightness,42);assert.equal(commands.at(-1).op,'preview_scene');
// Full snapshots refresh devices/forms while preserving a valid focused edit on the same target.
context.payload={kind:'snapshot',state:{...structuredClone(initial),editor:{page:'devices',index:0,targets:['Device'],fields:[{key:'label',label:'Name',value:'Server',choices:[],hint:'',file:false}],dirty:true}}};
vm.runInContext('view="devices";window.prismestraReceive(payload)',context);
const field=find('#field-0');field.id='field-0';field.dataset.field='label';field.value='Still typing';field.selectionStart=3;field.selectionEnd=3;document.activeElement=field;events.input({target:field});
context.payload.state.devices=[{id:'one',label:'Updated device',role:'canvas',driver:{type:'stub'},leds:10,rate_hz:48,enabled:true}];
vm.runInContext('window.prismestraReceive(payload)',context);assert.notEqual(find('#field-0'),field,'snapshot replaces form nodes');assert.equal(find('#field-0').value,'Still typing');assert.ok(find('#main').innerHTML.includes('Updated device'));
document.activeElement=find('#field-0');
vm.runInContext('formStages.clear();send({op:"revert_document"},true);window.prismestraReceive(payload)',context);assert.equal(find('#field-0').value,'Server','explicit revert accepts backend field value');
console.log('PASS: fault recovery, latest preview during pending, synchronous flush before save/unload, focused edit plus refreshed device snapshot');
console.log('PASS: snapshot IPC, draft restore/preservation, native preview painting, full-scene command, pending guard, persistent error, no project storage/network');

// Closing captures the newest draft before debounce and locks until explicit cancellation/error.
vm.runInContext('state.pending=false;commandPending=false;draft.brightness=73;requestPreview();window.prismestraReceive({kind:"flush",id:91})',context);
assert.equal(commands.at(-1).op,'close_ready');assert.equal(commands.at(-1).id,91);assert.equal(commands.at(-1).scene.brightness,73);assert.equal(vm.runInContext('previewTimer',context),null);assert.equal(vm.runInContext('busy()',context),true);
for(const action of ['revert-document','retry-document','classic']){context.control={dataset:{action}};assert.equal(vm.runInContext('controlDisabled(control)',context),true,'closing also freezes recovery controls');}
const closeCommandCount=commands.length;vm.runInContext('send({op:"revert_document"},true);flushPreview(true)',context);assert.equal(commands.length,closeCommandCount,'no IPC edits after close_ready');
context.payload={kind:'snapshot',state:{...structuredClone(initial),pending:false}};vm.runInContext('window.prismestraReceive(payload)',context);assert.equal(vm.runInContext('closing',context),true,'snapshot cannot unlock closing');
vm.runInContext('window.prismestraReceive({kind:"status",state:{pending:false}})',context);assert.equal(vm.runInContext('closing',context),true,'status cannot unlock closing');
vm.runInContext('window.prismestraReceive({kind:"close_cancelled"})',context);assert.equal(vm.runInContext('busy()',context),false,'cancel unlocks editing');
vm.runInContext('draft.brightness=74;requestPreview();window.prismestraReceive({kind:"flush",id:92});window.prismestraReceive({kind:"error",message:"Close failed"})',context);assert.equal(vm.runInContext('closing',context),false,'error unlocks closing');assert.equal(vm.runInContext('busy()',context),false);
assert.equal(commands.at(-1).scene.brightness,74,'second flush uses latest scene');
console.log('PASS: close handshake flushes latest draft, cancels debounce, locks mutations, ignores ordinary unlocks, explicit cancel/error unlocks');

// Advanced forms render backend metadata, keep secrets blank, and dispatch actual ID types.
const form={page:'connections',fields:[{id:101,label:'Server',kind:'text',value:'Backend',choices:[],enabled:true},{id:102,label:'Token',kind:'secret',value:'NEVER_ECHO_THIS',choices:[],enabled:true},{id:'mode',label:'Mode',kind:'select',value:'second',choices:[{label:'First',value:'first'},{label:'Second',value:'second'}],enabled:true},{id:'enabled',label:'Enabled',kind:'checkbox',value:'true',choices:[],enabled:true}],actions:[{id:201,label:'Reconnect',enabled:true},{id:202,label:'Unavailable',enabled:false}],notes:['Backend real status']};
context.payload={kind:'snapshot',state:{...structuredClone(initial),pending:true,nativeForm:form}};
vm.runInContext('view="connections";window.prismestraReceive(payload)',context);
assert.ok(!find('#main').innerHTML.includes('NEVER_ECHO_THIS'));assert.ok(find('#main').innerHTML.includes('type="password" autocomplete="off" value=""'));assert.ok(find('#main').innerHTML.includes('Backend real status'));assert.ok(!find('#main').innerHTML.includes('Расширенные настройки'));
const nativeField=find('#native-field-0');nativeField.value='Typing';nativeField.selectionStart=2;nativeField.selectionEnd=2;document.activeElement=nativeField;events.input({target:nativeField});
context.payload={kind:'status',state:{pending:true,nativeForm:{...structuredClone(form),notes:['Updated real status']}}};
vm.runInContext('window.prismestraReceive(payload)',context);assert.notEqual(find('#native-field-0'),nativeField);assert.equal(find('#native-field-0').value,'Typing');assert.ok(find('#main').innerHTML.includes('Updated real status'));
const beforeTextBlur=commands.length;events.change({target:find('#native-field-0')});assert.equal(commands.length,beforeTextBlur,'text blur is local only');vm.runInContext('send({op:"native_action",id:201},true)',context);assert.equal(commands.at(-1).op,'native_action');assert.equal(commands.at(-1).fields[0].id,101);assert.equal(commands.at(-1).fields[0].value,'Typing');
vm.runInContext('window.prismestraReceive({kind:"status",state:{pending:false}})',context);assert.equal(vm.runInContext('commandPending',context),true,'periodic status cannot acknowledge native action');
const beforeBlockedAction=commands.length;vm.runInContext('send({op:"native_action",id:"201"},true)',context);assert.equal(commands.length,beforeBlockedAction,'native commands serialize until snapshot');
context.payload={kind:'snapshot',state:{...structuredClone(initial),pending:true,nativeForm:structuredClone(form)}};vm.runInContext('window.prismestraReceive(payload)',context);
const button={dataset:{nativeAction:'201'},disabled:false,hasAttribute:()=>false};events.click({target:{closest:()=>button}});assert.equal(commands.at(-1).op,'native_action');assert.equal(commands.at(-1).id,201,'numeric backend id stays numeric despite DOM dataset');
vm.runInContext('window.prismestraReceive(payload)',context);const blockedCount=commands.length;vm.runInContext('send({op:"native_action",id:"202"},true)',context);assert.equal(commands.length,blockedCount,'disabled metadata action stays blocked');
const secret=find('#native-field-1');secret.value='typed-private-token';const beforeSecretBlur=commands.length;events.input({target:secret});events.change({target:secret});assert.equal(commands.length,beforeSecretBlur);vm.runInContext('send({op:"native_action",id:201},true)',context);assert.equal(commands.at(-1).op,'native_action');assert.equal(commands.at(-1).fields[0].id,102);assert.equal(commands.at(-1).fields[0].value,'typed-private-token');assert.equal(secret.value,'','secret cleared after dispatch');
console.log('PASS: metadata forms, no secret echo, typed secrets dispatched once, async notes/focused edit preservation, authoritative enabled and numeric IDs, action serialization');

// Page RPC rejection rolls back, while dirty generic forms cannot silently lose context.
context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeForm:structuredClone(form)}};vm.runInContext('window.prismestraReceive(payload);view="connections";render();changeView("sources")',context);assert.equal(vm.runInContext('view',context),'sources');assert.equal(vm.runInContext('pendingView.previous',context),'connections');
vm.runInContext('window.prismestraReceive({kind:"error",message:"Save connection first"})',context);assert.equal(vm.runInContext('view',context),'connections');assert.equal(vm.runInContext('pendingView',context),null);assert.ok(find('#main').innerHTML.includes('Backend real status'));
vm.runInContext('changeView("schedule");window.prismestraReceive(payload)',context);assert.equal(vm.runInContext('pendingView',context),null,'snapshot acknowledges requested view');
vm.runInContext('view="devices";state.editor={page:"devices",index:0,targets:["Device"],fields:[],dirty:true};render()',context);const beforeDirtyNavigation=commands.length;vm.runInContext('changeView("sources")',context);assert.equal(vm.runInContext('view',context),'devices');assert.equal(commands.length,beforeDirtyNavigation);assert.ok(find('#native-error').innerHTML.includes('Примените или отмените'));
// Additional controls use details, keeping basic controls visible and open state across render.
vm.runInContext('state.editor.dirty=false;view="editor";advancedOpen=false;render()',context);let markup=find('#main').innerHTML;assert.ok(markup.indexOf('data-param="brightness"')<markup.indexOf('<details id="advanced-scene"'));assert.ok(markup.indexOf('data-param="speed"')<markup.indexOf('<details id="advanced-scene"'));assert.ok(markup.indexOf('data-param="fps"')>markup.indexOf('<details id="advanced-scene"'));assert.ok(markup.includes('Основной свет'));assert.ok(markup.includes('Дополнительный свет'));assert.ok(!markup.includes('Дверная лента'));events.toggle({target:{id:'advanced-scene',open:true}});vm.runInContext('render()',context);assert.ok(find('#main').innerHTML.includes('<details id="advanced-scene" open>'));
// Palette structure edits reuse scene preview and leave the authoritative profile alone.
const paletteScene={...structuredClone(scene),colors:[0x081426,0x154760,0x2db6ae,0xe3b769,0xf2d9a2]};
context.paletteScene=paletteScene;
vm.runInContext('draft=clone(paletteScene);palettePosition=0;render()',context);
const paletteAction=action=>events.click({target:{closest:()=>({dataset:{action},disabled:false,hasAttribute:name=>name==='data-mutation'})}});
const paletteControl=action=>{context.paletteControl={dataset:{action}};return vm.runInContext('controlDisabled(paletteControl)',context);};
const beforePalette=commands.length;
assert.ok(find('#main').innerHTML.includes('id="palette-position"'));
assert.equal(paletteControl('move-palette-earlier'),true);
events.change({target:Object.assign(new Node(),{id:'palette-position',value:'1',dataset:{}})});
paletteAction('insert-palette-color');
vm.runInContext('flushPreview()',context);
assert.deepEqual(commands.at(-1).scene,{...paletteScene,colors:[0x081426,0x154760,0x154760,0x2db6ae,0xe3b769,0xf2d9a2]});
assert.equal(vm.runInContext('palettePosition',context),2);
events.change({target:Object.assign(new Node(),{id:'palette-position',value:'3',dataset:{}})});
paletteAction('move-palette-earlier');
vm.runInContext('flushPreview()',context);
assert.deepEqual(commands.at(-1).scene,{...paletteScene,colors:[0x081426,0x154760,0x2db6ae,0x154760,0xe3b769,0xf2d9a2]});
assert.equal(vm.runInContext('palettePosition',context),2);
assert.ok(commands.slice(beforePalette).every(command=>command.op==='preview_scene'));
assert.deepEqual(JSON.parse(vm.runInContext('JSON.stringify(state.scene)',context)),scene);
assert.deepEqual(JSON.parse(vm.runInContext('JSON.stringify(state.library[0].scene)',context)),scene);
vm.runInContext('send({op:"save_scene",name:"Palette copy",scene:clone(draft)},true)',context);
assert.equal(commands.at(-1).op,'save_scene');
assert.equal(commands.at(-1).id,undefined,'copy has no existing catalog ID');
assert.deepEqual(commands.at(-1).scene,{...paletteScene,colors:[0x081426,0x154760,0x2db6ae,0x154760,0xe3b769,0xf2d9a2]});
vm.runInContext('commandPending=false;awaitingCommandAck=false',context);
vm.runInContext('draft.colors=Array.from({length:8},(_,index)=>index);palettePosition=7;render()',context);
assert.equal(paletteControl('insert-palette-color'),true);
assert.equal(paletteControl('move-palette-later'),true);
paletteAction('insert-palette-color');paletteAction('move-palette-later');
assert.equal(vm.runInContext('draft.colors.length',context),8);
vm.runInContext('draft=clone(paletteScene);draft.colors=[0x081426];render()',context);
assert.equal(vm.runInContext('palettePosition',context),0,'position clamps when opening a shorter palette');
assert.equal(paletteControl('move-palette-earlier'),true);assert.equal(paletteControl('move-palette-later'),true);
events.change({target:Object.assign(new Node(),{id:'noise-palette',dataset:{sceneSelect:'noise_palette'},value:'rainbow'})});
assert.ok(!find('#main').innerHTML.includes('id="palette-position"'));
assert.ok(!find('#main').innerHTML.includes('id="palette-color-0"'));
assert.ok(find('#main').innerHTML.includes('id="noise-palette"'));
paletteAction('insert-palette-color');assert.equal(vm.runInContext('draft.colors.length',context),1);
events.change({target:Object.assign(new Node(),{id:'noise-palette',dataset:{sceneSelect:'noise_palette'},value:'custom'})});
assert.ok(find('#main').innerHTML.includes('id="palette-position"'));
assert.ok(find('#main').innerHTML.includes('id="palette-color-0"'));
vm.runInContext('draft.effect="rainbow_wave";render()',context);
assert.ok(!find('#main').innerHTML.includes('id="palette-position"'));
assert.ok(!find('#main').innerHTML.includes('id="palette-color-0"'));
assert.equal(vm.runInContext('palette(draft)',context),'','generated rainbow has no palette fallback');
vm.runInContext('draft=clone(paletteScene);draft.effect="breathing";state.pending=true;render()',context);
assert.equal(paletteControl('insert-palette-color'),true);
paletteAction('insert-palette-color');assert.equal(vm.runInContext('draft.colors.length',context),5);
vm.runInContext('state.pending=false;draft=null;previewQueued=false',context);
console.log('PASS: palette insertion and reorder preview ordered RGB, scene untouched, palette mode and bounds respected');

const rainbowFrame={width:2,height:1,colors:[0x123456,0x098765]};
const breathingFrame={width:2,height:1,colors:[0x090101,0x180303]};
const footerArt=find('#player-art');
context.payload={kind:'snapshot',state:{...structuredClone(initial),scene:{...scene,effect:'rainbow_wave'},footerPreview:rainbowFrame}};
vm.runInContext('window.prismestraReceive(payload)',context);
assert.equal(footerArt.hidden,false,'a generated effect shows a frame even without a palette');
assert.deepEqual([...footerArt.lastPixels.data],[0x12,0x34,0x56,255,9,0x87,0x65,255]);
const rainbowPaint=footerArt.lastPixels;
context.payload={kind:'status',state:{preview:{width:1,height:1,colors:[0xffffff]}}};
vm.runInContext('window.prismestraReceive(payload)',context);
assert.equal(footerArt.lastPixels,rainbowPaint,'draft preview never paints the footer');
context.payload={kind:'status',state:{scene:{...scene,effect:'breathing'},footerPreview:breathingFrame}};
vm.runInContext('window.prismestraReceive(payload)',context);
assert.deepEqual([...footerArt.lastPixels.data],[9,1,1,255,24,3,3,255]);
context.payload={kind:'status',state:{scene:{...scene,effect:'breathing',brightness:25}}};
vm.runInContext('window.prismestraReceive(payload)',context);
assert.equal(footerArt.hidden,true,'the old frame cannot remain visible with a changed scene');
console.log('PASS: footer frames follow the applied scene, independently of the palette and draft frame');

// Built-in templates are available beside existing entries and edit as unsaved copies.
const plumDawn={id:'builtin:plum-dawn',name:'Сливовый рассвет',builtIn:true,scene:{...structuredClone(scene),speed:24,colors:[0x243467,0x7452a4,0xcc9dd5,0xfdb87d]}};
context.payload={kind:'snapshot',state:{...structuredClone(initial),draftScene:null,draftOrigin:null,library:[plumDawn,...structuredClone(initial.library)]}};
vm.runInContext('draft=null;view="library";window.prismestraReceive(payload)',context);
let builtInMarkup=find('#main').innerHTML;
assert.ok(builtInMarkup.includes('Сливовый рассвет'));
assert.ok(builtInMarkup.includes('Шаблон'));
assert.ok(!builtInMarkup.includes('data-remove="builtin:plum-dawn"'));
assert.ok(builtInMarkup.includes('data-remove="saved"'));
const beforeBuiltIn=commands.length;
const presetClick=dataset=>events.click({target:{closest:()=>({dataset,disabled:false,hasAttribute:()=>true})}});
presetClick({edit:plumDawn.id});
assert.equal(commands.at(-1).op,'preview_scene');
assert.equal(commands.at(-1).origin.id,null);
assert.deepEqual(commands.at(-1).scene,plumDawn.scene);
assert.deepEqual(commands[beforeBuiltIn],{op:'editor_preview_visible',visible:true});
assert.ok(commands.slice(beforeBuiltIn+1).every(command=>command.op==='preview_scene'));
assert.ok(!find('#main').innerHTML.includes('data-action="rename"'));
vm.runInContext('draft.speed=35;requestPreview();flushPreview();saveDraft("My plum scene")',context);
assert.equal(commands.at(-1).op,'save_scene');
assert.equal(commands.at(-1).id,null,'saving a template creates a personal entry');
assert.equal(commands.at(-1).scene.speed,35);
assert.equal(vm.runInContext('state.library[0].scene.speed',context),24);
assert.deepEqual(JSON.parse(vm.runInContext('JSON.stringify(state.library[1].scene)',context)),scene);
vm.runInContext('commandPending=false;awaitingCommandAck=false;savedSceneRequest=null;draft=null;draftOrigin=null;selectedId=null',context);
console.log('PASS: built-in template preview and copy leave the preset and the legacy catalog entry untouched');

// Native library frames go through the same pixel painter; missing frames keep a palette fallback.
context.payload={kind:'snapshot',state:{...structuredClone(initial),library:[{id:'saved',name:'Native frame',scene,preview:{width:2,height:1,colors:[0xff0000,0x00ff00]}},{id:'fallback',name:'No cached frame',scene}]}};vm.runInContext('view="library";window.prismestraReceive(payload)',context);
assert.ok(find('#main').innerHTML.includes('data-library-preview="saved"'));assert.ok(find('#main').innerHTML.includes('Палитра сцены'));const artwork=find('library-canvas-saved');assert.equal(artwork.width,2);assert.equal(artwork.height,1);assert.deepEqual([...artwork.lastPixels.data],[255,0,0,255,0,255,0,255]);assert.ok(find('#main').innerHTML.includes('параметры RGB'));
console.log('PASS: page rollback/ack and dirty guard, universal RGB/profile copy, basic/advanced controls with retained details, native library preview pixels');
// Text staging prevents blur RPC/first-click loss; invalid edits survive full snapshots and errors.
const editorState={...structuredClone(initial),editor:{page:'devices',index:0,targets:['One','Two'],fields:[{key:'port',label:'Port',value:'8080',choices:[],hint:'',file:false},{key:'name',label:'Name',value:'Device',choices:[],hint:'',file:false},{key:'mode',label:'Mode',value:'a',choices:[{label:'A',value:'a'},{label:'B',value:'b'}],hint:'',file:false}],dirty:false},nativeAux:{page:'devices',fields:[],actions:[{id:410,label:'Add device',enabled:true}],notes:['Aux state']}};
context.payload={kind:'snapshot',state:structuredClone(editorState)};vm.runInContext('formStages.clear();view="devices";window.prismestraReceive(payload)',context);
const invalidPort=find('#field-0');invalidPort.value='not-a-number';invalidPort.validity={valid:false};const stagedName=find('#field-1');stagedName.value='Unfocused text';
const beforeStaging=commands.length;events.input({target:invalidPort});events.input({target:stagedName});events.change({target:invalidPort});assert.equal(commands.length,beforeStaging,'text input and blur never post RPC');assert.equal(vm.runInContext('currentGenericStages().length',context),2);
const target=new Node();target.dataset.target='';target.value='1';events.change({target});assert.equal(target.value,'0','target switch restores selected target while local text is dirty');assert.equal(commands.length,beforeStaging);
events.pointerdown({});const originalMarkup=find('#main').innerHTML;context.metadata={kind:'status',state:{nativeAux:{...structuredClone(editorState.nativeAux),notes:['Background update']}}};vm.runInContext('window.prismestraReceive(metadata)',context);assert.equal(find('#main').innerHTML,originalMarkup,'background full render deferred during pointer gesture');assert.equal(vm.runInContext('renderQueued',context),true);
events.pointerup({});find('#footer-apply').onclick();assert.equal(commands.length,beforeStaging+1,'first click sends exactly one batch');assert.equal(commands.at(-1).op,'apply_fields');assert.deepEqual(commands.at(-1).fields,[{key:'port',value:'not-a-number'},{key:'name',value:'Unfocused text'}]);while(rafQueue.length)rafQueue.shift()();
vm.runInContext('window.prismestraReceive({kind:"error",message:"Invalid port"});window.prismestraReceive(payload)',context);assert.equal(find('#field-0').value,'not-a-number','invalid text retained after backend validation error');assert.equal(find('#field-1').value,'Unfocused text','nonfocused stage retained across snapshot');assert.ok(find('#native-error').innerHTML.includes('Отменить незавершённый ввод'));
// Choices include the outstanding generic text atomically, then acknowledge only submitted stages.
const mode=new Node();mode.tagName='SELECT';mode.dataset.field='mode';mode.value='b';events.change({target:mode});assert.equal(commands.at(-1).op,'set_field');assert.equal(commands.at(-1).fields[0].value,'not-a-number');vm.runInContext('window.prismestraReceive({kind:"error",message:"Still invalid"})',context);
document.activeElement=find('#field-0');
const beforeClose=commands.length;
vm.runInContext('window.prismestraReceive({kind:"flush",id:500})',context);
assert.equal(commands.length,beforeClose+1,'close sends only the draft receipt and never applies fields');
assert.equal(commands.at(-1).op,'close_ready');
assert.equal(commands.at(-1).form_dirty,true,'close handshake reports unblurred form input');
assert.ok(commands.at(-1).scene,'scene draft accompanies the dirty-form receipt');
assert.ok(!JSON.stringify(commands.at(-1)).includes(document.activeElement.value),'close receipt excludes staged field values');
vm.runInContext('window.prismestraReceive({kind:"close_cancelled"})',context);
assert.equal(vm.runInContext('closing',context),false);
assert.equal(vm.runInContext('stagedDirty()',context),true,'returning to edits preserves the staged form');
vm.runInContext('const previousSceneFile=window.sceneFile;window.sceneFile={blockClose:()=>true};window.prismestraReceive({kind:"flush",id:501});window.sceneFile=previousSceneFile',context);
assert.deepEqual(commands.at(-1),{op:'close_ready',id:501,scene:null,blocked:true},'an active scene-file operation cannot be discarded as a form');
const discard={dataset:{action:'discard-fields'},disabled:false,hasAttribute:()=>false};events.click({target:{closest:()=>discard}});assert.equal(vm.runInContext('stagedDirty()',context),false);assert.equal(find('#field-0').value,'8080','explicit discard renders backend values');
// Empty device profiles expose actual native auxiliary Add actions and blank select placeholders.
const aux={page:'devices',fields:[{id:411,label:'Name',kind:'text',value:'',choices:[],enabled:true},{id:412,label:'Driver',kind:'select',value:'missing',choices:[{label:'First driver',value:'first'}],enabled:true}],actions:[{id:410,label:'Add device',enabled:true}],notes:['No configured devices']};context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeAux:aux,editor:{page:'devices',index:0,targets:[],fields:[],dirty:false}}};vm.runInContext('window.prismestraReceive(payload)',context);assert.ok(find('#main').innerHTML.includes('Add device'));assert.ok(!find('#main').innerHTML.includes('Расширенные настройки'));assert.ok(find('#main').innerHTML.includes('<option value="" disabled selected>Выберите…</option>'));
const auxName=find('#native-field-0');auxName.value='New device';events.input({target:auxName});const add={dataset:{nativeAction:'410'},disabled:false,hasAttribute:()=>false};events.click({target:{closest:()=>add}});assert.equal(commands.at(-1).op,'native_action');assert.equal(commands.at(-1).id,410);assert.deepEqual(commands.at(-1).fields,[{id:411,value:'New device'}]);vm.runInContext('window.prismestraReceive(payload)',context);
// Metadata recovery skips invalid and disabled text payloads and clears only after acknowledgment.
{
 const form={page:'sources',dirty:true,fields:[
  {id:1120,label:'Sensor identifier',kind:'text',value:'GPU',choices:[],enabled:true},
 ],actions:[{id:1107,label:'Discard changes',enabled:true}],notes:['40 °C']};
 const snapshot=nativeForm=>{
  context.payload={kind:'snapshot',state:{...initial,nativeForm}};
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 vm.runInContext('formStages.clear();view="sources";pendingView=null;draft.brightness=32',context);
 snapshot(form);
 const input=find('#native-field-0');
 input.value='GPU temp';
 events.input({target:input});
 vm.runInContext('changeView("devices")',context);
 assert.equal(find('#source-leave').open,true);
 assert.equal(document.activeElement,find('#source-leave-stay'));
 find('#source-leave-discard').onclick();
 assert.deepEqual(commands.at(-1),{op:'native_action',id:1107});
 snapshot(form);
 assert.equal(find('#native-field-0').value,'GPU temp','an old dirty snapshot must preserve the staged input');
 assert.equal(vm.runInContext('view',context),'sources');
 vm.runInContext('window.prismestraReceive({kind:"error",message:"Temporary source reset failure"});changeView("devices")',context);
 assert.equal(find('#native-field-0').value,'GPU temp','a rejected reset must preserve the staged input');
 find('#source-leave-discard').onclick();
 snapshot({...form,dirty:false});
 assert.deepEqual(commands.at(-1),{op:'page',page:'devices'});
 assert.equal(vm.runInContext('currentPageStaged()',context),false);
 assert.equal(vm.runInContext('draft.brightness',context),32);
 vm.runInContext('pendingView=null',context);
}
console.log('PASS: source discard follows a confirmed clean form, preserves text on failure and keeps the scene draft');

const recoveryForm={page:'schedule',dirty:true,fields:[{id:401,label:'Time',kind:'text',value:'10:00',choices:[],enabled:true}],actions:[{id:408,label:'Reset schedule',enabled:true}],notes:[]};context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeForm:recoveryForm}};vm.runInContext('view="schedule";window.prismestraReceive(payload)',context);const time=find('#native-field-0');time.value='bad-time';events.input({target:time});const beforeScheduleNavigation=commands.length;vm.runInContext('changeView("sources")',context);assert.equal(vm.runInContext('view',context),'schedule');assert.equal(commands.length,beforeScheduleNavigation);
vm.runInContext('send({op:"native_action",id:408},true)',context);assert.equal(commands.at(-1).fields,undefined);assert.equal(commands.at(-1).editor_fields,undefined);assert.equal(vm.runInContext('stagedDirty()',context),true,'reset waits for ack before discarding local stage');vm.runInContext('window.prismestraReceive(payload)',context);assert.equal(vm.runInContext('stagedDirty()',context),false);
const retryForm={...structuredClone(recoveryForm),fields:[{...recoveryForm.fields[0],enabled:true}],actions:[{id:409,label:'Retry',enabled:true}]};context.payload={kind:'snapshot',state:{...structuredClone(initial),pending:true,nativeForm:retryForm}};vm.runInContext('window.prismestraReceive(payload)',context);find('#native-field-0').value='invalid';events.input({target:find('#native-field-0')});context.metadata={kind:'status',state:{nativeForm:{...retryForm,fields:[{...retryForm.fields[0],enabled:false}]}}};vm.runInContext('window.prismestraReceive(metadata);send({op:"native_action",id:409},true)',context);assert.deepEqual(commands.at(-1).fields,[],'disabled fault fields cannot block retry');assert.equal(vm.runInContext('stagedDirty()',context),true,'unsent disabled text is retained');vm.runInContext('window.prismestraReceive(payload)',context);
// Composition and keyboard gestures also defer asynchronous replacement until the next frame.
events.compositionstart({});const beforeComposition=find('#main').innerHTML;context.metadata={kind:'status',state:{nativeForm:{...retryForm,notes:['Composition update']}}};vm.runInContext('window.prismestraReceive(metadata)',context);assert.equal(find('#main').innerHTML,beforeComposition);events.compositionend({});while(rafQueue.length)rafQueue.shift()();assert.ok(find('#main').innerHTML.includes('Composition update'));
events.keydown({key:' ',target:{closest:()=>({})}});context.metadata={kind:'status',state:{nativeForm:{...structuredClone(retryForm),notes:['Keyboard update']}}};vm.runInContext('window.prismestraReceive(metadata)',context);assert.ok(!find('#main').innerHTML.includes('Keyboard update'));events.keyup({});while(rafQueue.length)rafQueue.shift()();assert.ok(find('#main').innerHTML.includes('Keyboard update'));
console.log('PASS: local invalid/nonfocused text staging, first-click atomic apply, choice batches, unblurred-close dirty, explicit discard, empty-profile Aux Add, select placeholder, recovery/disabled-field payloads, pointer/IME/keyboard render deferral');

// Text-only Schedule drafts can be cancelled immediately while backend Reset remains disabled.
const cleanSchedule={...structuredClone(recoveryForm),dirty:false,actions:[{id:408,label:'Reset schedule',enabled:false}]};context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeForm:cleanSchedule}};vm.runInContext('formStages.clear();view="schedule";window.prismestraReceive(payload)',context);const localDiscard=find('local-discard');assert.equal(localDiscard.hidden,true);const cleanTime=find('#native-field-0');cleanTime.value='11:35';const unchangedMarkup=find('#main').innerHTML;const beforeLocalCancel=commands.length;events.input({target:cleanTime});assert.equal(find('local-discard'),localDiscard,'input never rebuilds discard button');assert.equal(find('#main').innerHTML,unchangedMarkup,'availability update does not rebuild form');assert.equal(localDiscard.hidden,false);assert.equal(localDiscard.disabled,false);assert.equal(vm.runInContext('state.nativeForm.dirty',context),false);context.control={dataset:{nativeAction:'408'}};assert.equal(vm.runInContext('nativeControlDisabled(control)',context),true,'backend Reset remains disabled');
vm.runInContext('formStages.set("other-page",{kind:"native",page:"sources",id:999,value:"Keep me"})',context);events.click({target:{closest:()=>localDiscard}});assert.equal(commands.length,beforeLocalCancel,'local cancellation performs no backend operation');assert.equal(vm.runInContext('currentPageStaged()',context),false);assert.equal(vm.runInContext('formStages.get("other-page").value',context),'Keep me','other page edits preserved');assert.equal(find('#native-field-0').value,'10:00');assert.equal(find('local-discard').hidden,true);assert.equal(vm.runInContext('state.nativeForm.dirty',context),false);
console.log('PASS: Schedule text-only draft has immediate local discard without rerender/RPC; current page clears, other page and backend stay untouched');

// Binding Save can consume text typed in WebView before the native form is dirty.
const bindingForm={...structuredClone(form),actions:[{id:1811,label:'Save binding',enabled:false,accepts_staged_text:true}]};
context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeForm:bindingForm}};
vm.runInContext('formStages.clear();view="connections";window.prismestraReceive(payload)',context);
context.control={dataset:{nativeAction:'1811'}};
const bindingSaveDisabled=()=>vm.runInContext('nativeControlDisabled(control)',context);
assert.equal(bindingSaveDisabled(),true);
const endpointField=find('#native-field-0');
const beforeBindingEdit=commands.length;
endpointField.value='192.0.2.27:4048';
events.input({target:endpointField});
events.change({target:endpointField});
assert.equal(commands.length,beforeBindingEdit);
assert.equal(bindingSaveDisabled(),false);
context.payload={kind:'status',state:{nativeForm:{...bindingForm,actions:[{id:1811,label:'Save binding',enabled:false}]}}};
vm.runInContext('window.prismestraReceive(payload)',context);
assert.equal(bindingSaveDisabled(),true,'an unavailable host may not save locally staged input');
context.payload={kind:'status',state:{nativeForm:bindingForm}};
vm.runInContext('window.prismestraReceive(payload); send({op:"native_action",id:1811},true)',context);
assert.equal(commands.length,beforeBindingEdit+1);
assert.deepEqual(commands.at(-1),{op:'native_action',id:1811,fields:[{id:101,value:'192.0.2.27:4048'}],editor_fields:[]});
assert.equal(bindingSaveDisabled(),true,'the save remains locked until the native acknowledgement');
console.log('PASS: first click saves staged connection text only when the host can accept it');

{
 const actions=[
  {id:1811,label:'Сохранить',enabled:false,accepts_staged_text:true},
  {id:1812,label:'Отменить правки',enabled:true},
  {id:1818,label:'Применить',enabled:true},
 ];
 const wledForm={page:'connections',fields:[
  {id:1806,label:'WLED DDP',kind:'text',enabled:true,value:'',choices:[]},
  {id:1808,label:'WLED identity',kind:'text',enabled:true,value:'',choices:[]},
  {id:1810,label:'WLED HTTP',kind:'text',enabled:true,value:'',choices:[]},
 ],actions,notes:[]};
 const snapshot = (nativeForm=wledForm) => {
  context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeForm}};
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 const click = dataset => events.click({target:{closest:()=>({dataset,hasAttribute:()=>false})}});
 const type = value => {
  const field=find('#native-field-0');
  field.value=value;
  events.input({target:field});
 };
 vm.runInContext('formStages.clear();view="connections";pendingView=null',context);
 snapshot();
 const before=commands.length;
 type('127.0.0.1:4048');
 click({nativeAction:'1818'});
 assert.equal(commands.length,before,'Apply must not stage unsaved DDP text in the native draft');
 click({action:'discard-page-fields'});
 assert.equal(find('#native-field-0').value,'');
 assert.equal(commands.length,before,'discarding WebView-only input stays local');
 type('127.0.0.1:4048');
 click({nativeAction:'1811'});
 assert.deepEqual(commands.at(-1),{op:'native_action',id:1811,fields:[{id:1806,value:'127.0.0.1:4048'}],editor_fields:[]});
 click({nativeAction:'1818'});
 assert.equal(commands.length,before+1,'Apply waits for the Save acknowledgement');
 snapshot({...wledForm,fields:[{...wledForm.fields[0],value:'127.0.0.1:4048'},...wledForm.fields.slice(1)]});
 click({nativeAction:'1818'});
 assert.deepEqual(commands.at(-1),{op:'native_action',id:1818,fields:[],editor_fields:[]});
 snapshot({...wledForm,actions:actions.map(action=>({...action,enabled:action.id!==1818}))});
 type('127.0.0.1:4049');
 click({nativeAction:'1812'});
 assert.deepEqual(commands.at(-1),{op:'native_action',id:1812});
 snapshot();
 assert.equal(find('#native-field-0').value,'');
 console.log('PASS: manual WLED saves before Apply, never stages on Apply, and can discard local or native edits');
}

// Apply uses the native confirmation route. A cancelled dialog leaves the
// applied snapshot intact, and Apply can be requested again after the reply.
{
 const strip={id:'surplife-strip',label:'Desk strip',driver:{type:'surplife_e1_pixels'},role:'canvas',leds:120,rate_hz:10,enabled:true};
 const neighbor={id:'neighbor',label:'Neighbor',driver:{type:'open_rgb'},role:'canvas',leds:12,rate_hz:25,enabled:true};
 const apply={id:1818,label:'Apply',enabled:true};
 const connections={...structuredClone(initial),devices:[strip,neighbor],nativeForm:{page:'connections',fields:[],actions:[apply],notes:[]}};
 context.payload={kind:'snapshot',state:connections};
 vm.runInContext('formStages.clear();view="connections";window.prismestraReceive(payload)',context);
 const button={dataset:{nativeAction:'1818'},disabled:false,hasAttribute:()=>false};
 const click=()=>events.click({target:{closest:()=>button}});
 const before=commands.length;
 click();
 click();
 const command={op:'native_action',id:1818,fields:[],editor_fields:[]};
 assert.deepEqual(commands.slice(before),[command]);
 context.payload={kind:'snapshot',state:connections};
 vm.runInContext('window.prismestraReceive(payload)',context);
 assert.equal(vm.runInContext('state.devices[0].leds',context),120);
 click();
 assert.deepEqual(commands.slice(before),[command,command]);
 context.payload={kind:'snapshot',state:{...connections,devices:[{...strip,leds:153},neighbor]}};
 vm.runInContext('window.prismestraReceive(payload)',context);
 assert.equal(vm.runInContext('state.devices[0].leds',context),153);
 assert.equal(vm.runInContext('state.devices[1].leds',context),12);
 console.log('PASS: Connections Apply requests one native action at a time and can retry after a cancelled layout review');
}

{
 const field={id:1806,label:'WLED endpoint',kind:'text',enabled:true,value:'',choices:[]};
 const save={id:1811,label:'Save binding',enabled:false,accepts_staged_text:true};
 const activate={id:1818,label:'Apply bindings',enabled:true};
 const form={page:'connections',dirty:false,needsApply:false,fields:[field],actions:[save,activate],notes:[]};
 const snapshot=(nativeForm,connectionBindingSaved)=>{
  context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeForm}};
  if(connectionBindingSaved!==undefined)context.payload.connectionBindingSaved=connectionBindingSaved;
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 const footer=find('#footer-apply');
 vm.runInContext('formStages.clear();view="connections";pendingView=null',context);
 snapshot(form);
 assert.equal(footer.disabled,true,'a clean binding does not light the footer');
 const input=find('#native-field-0');
 input.value='192.0.2.27:4048';
 events.input({target:input});
 assert.equal(footer.disabled,false);
 const start=commands.length;
 footer.onclick();
 footer.onclick();
 const {request}=commands.at(-1);
 const staged={op:'native_action',id:1811,request,fields:[{id:1806,value:input.value}],editor_fields:[]};
 assert.deepEqual(commands.slice(start),[staged]);
 snapshot(form);
 snapshot({...form,needsApply:true},request+1);
 vm.runInContext('window.prismestraReceive({kind:"error",message:"Unrelated editor notification"})',context);
 assert.deepEqual(commands.slice(start),[staged]);
 assert.equal(find('#native-field-0').value,input.value,'background snapshots keep staged text');
 assert.equal(footer.disabled,true,'only a matching result releases the save command');
 context.payload={kind:'connection_binding_save_failed',request,message:'Binding cannot be saved'};
 vm.runInContext('window.prismestraReceive(payload)',context);
 assert.deepEqual(commands.slice(start),[staged]);
 assert.equal(find('#native-field-0').value,input.value,'save errors leave the input available');
 assert.equal(footer.disabled,false,'failed binding saves can be retried');
 footer.onclick();
 const retry=commands.at(-1);
 assert.deepEqual(retry,{...staged,request:request+1});
 snapshot(form);
 snapshot({...form,needsApply:true,fields:[{...field,value:input.value}]},retry.request);
 assert.deepEqual(commands.slice(start),[staged,retry,{op:'native_action',id:1818,fields:[],editor_fields:[]}]);
 snapshot(form);
 assert.equal(footer.disabled,true);
 const sameAddress={...form,dirty:true,actions:[{...save,enabled:true},{...activate,enabled:false}]};
 snapshot(sameAddress);
 const beforeDiscovery=commands.length;
 footer.onclick();
 const discoverySave=commands.at(-1);
 assert.deepEqual(commands.slice(beforeDiscovery),[{op:'native_action',id:1811,request:retry.request+1,fields:[],editor_fields:[]}]);
 snapshot({...form,needsApply:true},discoverySave.request);
 assert.deepEqual(commands.at(-1),{op:'native_action',id:1818,fields:[],editor_fields:[]});
 snapshot(form);
 assert.equal(footer.disabled,true,'after the detected map is applied the same binding stays clean');

 const originalTimers={setTimeout:context.setTimeout,clearTimeout:context.clearTimeout,performance:context.performance};
 const timeoutMs=vm.runInContext('connectionSaveTimeoutMs',context);
 const deadlines=new Map(),cancelled=new Set();
 let clock=0;
 context.performance={now:()=>clock};
 context.setTimeout=(callback,delay)=>{
  if(delay!==timeoutMs)return originalTimers.setTimeout(callback,delay);
  const id=deadlines.size+2;
  deadlines.set(id,callback);
  return id;
 };
 context.clearTimeout=id=>{if(deadlines.has(id))cancelled.add(id);};
 const edit=value=>{
  const input=find('#native-field-0');
  input.value=value;
  events.input({target:input});
 };
 try {
  const oversized='я'.repeat(33_000);
  edit(oversized);
  const beforeOversize=commands.length;
  footer.onclick();
  assert.equal(commands.length,beforeOversize,'the UTF-8 limit is checked before posting');
  assert.equal(footer.disabled,false);
  assert.equal(find('#native-field-0').value,oversized);
  assert.equal(deadlines.size,0);
  assert.match(find('#native-error').innerHTML,/Слишком много данных/);
  assert.doesNotMatch(find('#native-error').innerHTML,/retry-document/);

  const next=vm.runInContext('connectionSaveSequence+1',context);
  const envelope={...staged,request:next,fields:[{id:1806,value:''}]};
  const boundary='x'.repeat(65_536-Buffer.byteLength(JSON.stringify(envelope)));
  edit(boundary);
  footer.onclick();
  assert.equal(Buffer.byteLength(JSON.stringify(commands.at(-1))),65_536,'accept the exact transport limit');
  const expired=commands.at(-1);
  const firstTimer=deadlines.get(2);
  assert.equal(footer.disabled,true);
  clock+=timeoutMs;
  firstTimer();
  assert.equal(footer.disabled,false);
  assert.equal(find('#native-field-0').value,boundary);
  assert.match(find('#native-error').innerHTML,/Сохранение привязки не подтверждено/);
  assert.doesNotMatch(find('#native-error').innerHTML,/retry-document/);
  const savedForm={...form,needsApply:true,fields:[{...field,value:boundary}]};
  snapshot(savedForm,expired.request);
  assert.equal(find('#native-field-0').value,boundary);
  assert.deepEqual(commands.slice(beforeOversize),[expired]);

  edit('192.0.2.28:4048');
  footer.onclick();
  const current=commands.at(-1);
  firstTimer();
  snapshot(savedForm,expired.request);
  assert.equal(footer.disabled,true,'an old timer and receipt cannot interrupt the current request');
  assert.equal(find('#native-field-0').value,'192.0.2.28:4048');
  clock+=timeoutMs;
  snapshot(savedForm,current.request);
  assert.equal(footer.disabled,false,'an ACK at the deadline expires even if the timer has not run');
  assert.deepEqual(commands.slice(beforeOversize),[expired,current]);

  footer.onclick();
  const accepted=commands.at(-1);
  snapshot({...savedForm,fields:[{...field,value:'192.0.2.28:4048'}]},accepted.request);
  assert.equal(cancelled.has(4),true,'a timely ACK cancels its own deadline');
  deadlines.get(4)();
  assert.deepEqual(commands.slice(beforeOversize),[expired,current,accepted,{op:'native_action',id:1818,fields:[],editor_fields:[]}]);
  snapshot(form);
 } finally {
  Object.assign(context,originalTimers);
 }
}
console.log('PASS: the common Apply saves a connection before requesting its existing activation workflow');

{
 const footer=find('#footer-apply');
 const snapshot=extra=>{
  context.payload={kind:'snapshot',state:{...structuredClone(initial),...extra}};
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 const startAt=page=>vm.runInContext(`formStages.clear();pendingView=null;view="${page}"`,context);
 const device={id:'fixture',label:'Fixture',enabled:true,leds:8,role:'ambient'};
 for(const page of ['devices','ambient','temperatures']){
  startAt(page);
  const editor={page,index:0,deviceId:device.id,targets:[device.label],fields:[],dirty:false};
  snapshot({editor,devices:[device]});
  assert.equal(footer.disabled,true,`${page} does not apply the scene draft`);
  snapshot({editor:{...editor,dirty:true},devices:[device]});
  assert.equal(footer.textContent,'Применить');
  assert.equal(footer.disabled,false);
  const before=commands.length;
  footer.onclick();
  assert.deepEqual(commands.slice(before),[{op:'apply_fields',fields:[]}]);
  snapshot({editor,devices:[device]});
  assert.equal(footer.disabled,true);
 }
 for(const [page,id] of [['schedule',407],['sources',1104]]){
  startAt(page);
  const fields=[{id:page==='schedule'?403:1102,label:'Value',kind:'text',value:'old',enabled:true,choices:[]}];
  const nativeForm={page,dirty:false,fields,actions:[{id,enabled:true,label:'Save'}],notes:[]};
  snapshot({nativeForm});
  assert.equal(footer.disabled,true);
  const input=find('#native-field-0');
  input.value='new';
  events.input({target:input});
  assert.equal(footer.disabled,false);
  const before=commands.length;
  footer.onclick();
  assert.deepEqual(commands.slice(before),[{op:'native_action',id,fields:[{id:fields[0].id,value:'new'}],editor_fields:[]}]);
  snapshot({nativeForm:{...nativeForm,fields:[{...fields[0],value:'new'}]}});
  assert.equal(footer.disabled,true);
  snapshot({nativeForm:{...nativeForm,dirty:true}});
  assert.equal(footer.disabled,false,'native selections can also mark the form dirty');
 }
 startAt('connections');
 snapshot({});
}
console.log('PASS: the common Apply uses the active document or native form rather than an unrelated scene draft');

{
 const device={id:'sky',label:'SkyDimo',role:'ambient',enabled:false,leds:3};
 const source={key:'screen_source',label:'Источник',value:'',choices:[
  {value:'',label:'Выберите источник…'},{value:'screen-1',label:'screen-1'},
  {value:'@scene_edges',label:'Края общей сцены'},
 ]};
 const enabled={key:'enabled',label:'Включено',value:'false',choices:[{value:'true',label:'Да'},{value:'false',label:'Нет'}]};
 const snapshot=(selected,active,dirty)=>{
  context.payload={kind:'snapshot',state:{...initial,devices:[device],draftDevices:[device],
   editor:{page:'devices',index:0,deviceId:device.id,targets:[device.label],dirty,fields:[{...source,value:selected},{...enabled,value:active}]}}};
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 const select=(key,value)=>events.change({target:Object.assign(new Node(),{tagName:'SELECT',dataset:{field:key},value})});
 vm.runInContext('formStages.clear();view="devices";pendingView=null',context);
 snapshot('','false',true);
 assert.match(mainMarkup,/data-field="screen_source".*Выберите источник….*data-field="enabled"[^>]*data-enable-blocked disabled/s);
 assert.match(mainMarkup,/Для захвата монитора примените его привязку в «Подключениях»/);
 select('screen_source','screen-1');
 assert.deepEqual(commands.at(-1),{op:'set_field',key:'screen_source',value:'screen-1',fields:[]});
 snapshot('screen-1','false',true);
 assert.doesNotMatch(mainMarkup,/data-field="enabled"[^>]*data-enable-blocked disabled/);
 select('enabled','true');
 assert.deepEqual(commands.at(-1),{op:'set_field',key:'enabled',value:'true',fields:[]});
 snapshot('screen-1','true',true);
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 vm.runInContext('window.prismestraReceive({kind:"error",message:"Enabled ambient route has no local monitor binding"})',context);
 assert.match(find('#native-error').innerHTML,/нет активной привязки монитора.*выключенной подсветкой.*Подключения.*найдите монитор/);
 assert.doesNotMatch(find('#native-error').innerHTML,/retry-document/);
 select('enabled','false');
 snapshot('screen-1','false',true);
 find('#footer-apply').onclick();
 snapshot('screen-1','false',false);
 assert.match(mainMarkup,/value="screen-1" selected/,'a disabled draft can be applied before configuring the monitor');
 const navigate=page=>events.click({target:{closest:()=>({dataset:{view:page},hasAttribute:()=>false})}});
 navigate('connections');
 assert.deepEqual(commands.at(-1),{op:'page',page:'connections'});
 const target={id:1801,label:'Устройство или источник',kind:'select',enabled:true,value:'0',
  choices:[{value:'0',label:'SkyDimo · sky'},{value:'1',label:'Экран · screen-1'}]};
 const monitor={id:1803,label:'Найденный монитор',kind:'select',enabled:true,value:'',
  choices:[{value:'0',label:'DISPLAY1'}]};
 const scan={id:1802,label:'Найти',enabled:true};
 const save={id:1811,label:'Сохранить',enabled:false,accepts_staged_text:true};
 const apply={id:1818,label:'Применить',enabled:true};
 const connections=(fields,needsApply=false,saved,ready=false)=>{
  context.payload={kind:'snapshot',state:{...initial,devices:[device],
   nativeForm:{page:'connections',dirty:ready,needsApply,fields,actions:[scan,{...save,enabled:ready},apply],notes:[]}}};
  if(saved!==undefined)context.payload.connectionBindingSaved=saved;
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 const selectNative=(id,value)=>events.change({target:Object.assign(new Node(),
  {tagName:'SELECT',dataset:{nativeField:String(id)},value})});
 connections([target]);
 selectNative(target.id,'1');
 assert.equal(commands.at(-1).id,target.id);
 assert.equal(commands.at(-1).value,'1');
 const selected={...target,value:'1'};
 connections([selected]);
 events.click({target:{closest:()=>({dataset:{nativeAction:String(scan.id)},hasAttribute:()=>false})}});
 assert.equal(commands.at(-1).id,scan.id);
 connections([selected,monitor]);
 selectNative(monitor.id,'0');
 assert.equal(commands.at(-1).id,monitor.id);
 const found={...monitor,value:'0'};
 connections([selected,found],false,undefined,true);
 find('#footer-apply').onclick();
 const saveCommand=commands.at(-1);
 assert.equal(saveCommand.id,save.id);
 connections([selected,found],true,saveCommand.request);
 assert.equal(commands.at(-1).id,apply.id);
 connections([selected,found]);
 assert.equal(find('#footer-apply').disabled,true);

 navigate('devices');
 assert.deepEqual(commands.at(-1),{op:'page',page:'devices'});
 snapshot('screen-1','false',false);
 select('enabled','true');
 snapshot('screen-1','true',true);
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 snapshot('screen-1','true',false);
 assert.match(mainMarkup,/value="screen-1" selected/);
 assert.match(mainMarkup,/data-field="enabled"[^>]*\bchecked\b/);

 select('screen_source','@scene_edges');
 assert.deepEqual(commands.at(-1),{op:'set_field',key:'screen_source',value:'@scene_edges',fields:[]});
 snapshot('@scene_edges','false',true);
 assert.match(mainMarkup,/края общей сцены без захвата монитора/);
 select('enabled','true');
 snapshot('@scene_edges','true',true);
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 snapshot('@scene_edges','true',false);
 assert.match(mainMarkup,/value="@scene_edges" selected/);
 vm.runInContext('view="connections"',context);
}
console.log('PASS: SkyDimo distinguishes monitor binding recovery from shared scene edges');

{
 const device={id:'sky',label:'SkyDimo',role:'ambient',enabled:false,leds:77};
 const disabledField={key:'enabled',label:'Включено',value:'false',
  choices:[{value:'true',label:'Да'},{value:'false',label:'Нет'}]};
 const source={key:'screen_source',label:'Источник',value:'screen-1',
  choices:[{value:'screen-1',label:'screen-1'},{value:'@scene_edges',label:'Края общей сцены'}]};
 const suggested={source:'screen-1',status:'suggested',label:'Example Monitor <1>',offer:'1'.repeat(64)};
 const snapshot=(screenBinding,{sourceValue='screen-1',enabled='false',dirty=false,pending=false}={})=>{
  context.payload={kind:'snapshot',state:{...initial,pending,profileRevision:'monitor-profile',devices:[device],
   editor:{page:'devices',index:0,deviceId:device.id,targets:[device.label],dirty,screenBinding,
    fields:[{...source,value:sourceValue},{...disabledField,value:enabled},{key:'name',label:'Имя',value:device.label}]}}};
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 const error=message=>vm.runInContext(
  'window.prismestraReceive('+JSON.stringify({kind:'error',message})+')',context);
 const footer=find('#footer-apply');
 const status=find('#screen-binding-status');
 const fault=find('#screen-binding-error');
 vm.runInContext('formStages.clear();view="devices";pendingView=null',context);
 snapshot(suggested);
 assert.match(status.textContent,/Предлагаемый монитор: Example Monitor <1>/);
 assert.doesNotMatch(mainMarkup,/1{64}|Example Monitor <1>/,'neither the opaque token nor an HTML label belongs in markup');
 assert.match(mainMarkup,/data-field="enabled"[^>]*data-enable-blocked disabled/);
 assert.equal(footer.disabled,false,'a suggestion can be applied even after a disabled route has already been saved');
 const name=find('#field-2');
 name.value='Renamed SkyDimo';
 events.input({target:name});
 footer.onclick();
 const first={op:'apply_fields',monitorOffer:suggested.offer,fields:[{key:'name',value:'Renamed SkyDimo'}]};
 assert.deepEqual(commands.at(-1),first);
 error('Turn off the screen output before applying a suggested monitor.');
 assert.match(fault.textContent,/выключите экранную подсветку/);
 snapshot(suggested);
 assert.equal(footer.disabled,false,'a fresh disabled output can retry the same valid suggestion');
 footer.onclick();
 assert.deepEqual(commands.at(-1),first);
 const beforeStale=commands.length;
 snapshot(suggested);
 footer.onclick();
 assert.equal(commands.length,beforeStale,'an intermediate snapshot cannot send a second Apply');
 assert.equal(find('#field-2').value,'Renamed SkyDimo');
 error('Screen monitor suggestion changed. Review the current source and try again.');
 assert.match(fault.textContent,/Предложение монитора изменилось/);
 assert.deepEqual(commands.at(-1),{op:'snapshot'},'the host needs an explicit refresh after rejecting the old offer');
 snapshot(suggested);
 assert.equal(find('#field-2').value,'Renamed SkyDimo','the stale offer rejection retains the edit');
 const latest={...suggested,label:'Replacement monitor',offer:'2'.repeat(64)};
 snapshot(latest);
 assert.match(status.textContent,/Предлагаемый монитор: Replacement monitor/);
 footer.onclick();
 assert.deepEqual(commands.at(-1),{...first,monitorOffer:latest.offer});
 snapshot(latest,{pending:true});
 snapshot(latest);
 assert.equal(find('#field-2').value,'Renamed SkyDimo','canceling the native switch preserves staged input');
 assert.equal(footer.disabled,false);
 footer.onclick();
 assert.deepEqual(commands.at(-1),{...first,monitorOffer:latest.offer});
 snapshot({source:suggested.source,status:'applied',label:latest.label});
 assert.equal(fault.hidden,true);
 assert.match(status.textContent,/Активная привязка: Replacement monitor/);
 assert.doesNotMatch(mainMarkup,/data-field="enabled"[^>]*data-enable-blocked disabled/);
 assert.equal(footer.disabled,true,'the applied monitor no longer authorizes another binding write');
 snapshot({source:suggested.source,status:'applied',label:latest.label},{enabled:'true',dirty:true});
 footer.onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]},'the separate enable uses the normal Apply');
 snapshot({source:suggested.source,status:'applied',label:latest.label},{enabled:'true'});
 assert.match(status.textContent,/Активная привязка: Replacement monitor/);
 for(const [binding,options] of [
  [{source:suggested.source,status:'unavailable'},{}],
  [{source:suggested.source,status:'choiceRequired'},{}],
  [suggested,{sourceValue:'@scene_edges'}],
  [{...suggested,source:'other-source'},{}],
  [null,{}],
  [suggested,{enabled:'true'}],
 ]) {
  snapshot(binding,{...options,dirty:true});
  footer.onclick();
  assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 }
 snapshot(null);
 vm.runInContext('view="connections"',context);
}
console.log('PASS: proposed monitor applies while off, rejects stale offers, and unlocks normal output Apply after confirmation');

// First-time portable setup uses the existing native action bridge.
const portableAction={id:1822,label:'Настроить локальный OpenRGB…',enabled:true};
context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeForm:{page:'connections',fields:[],actions:[portableAction],notes:[]}}};
vm.runInContext('formStages.clear();window.prismestraReceive(payload)',context);
assert.match(find('#main').innerHTML,/data-native-action="1822"[^>]*>Настроить локальный OpenRGB…<\/button>/);
const portableButton={dataset:{nativeAction:'1822'},disabled:false,hasAttribute:()=>false};
events.click({target:{closest:()=>portableButton}});
assert.deepEqual(commands.at(-1),{op:'native_action',id:1822,fields:[],editor_fields:[]});
context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeForm:{page:'connections',fields:[],actions:[],notes:[]}}};
vm.runInContext('window.prismestraReceive(payload)',context);
assert.doesNotMatch(find('#main').innerHTML,/data-native-action="1822"/);
console.log('PASS: portable OpenRGB setup appears and dispatches through the native action bridge');

const helperNotice='Настройки OpenRGB закреплены за задачей. Для смены EXE попросите администратора проверить новый файл и обновить пин в задаче. Затем подтвердите файл через --reauthorize-portable-openrgb. Инструкция в managed-openrgb.md.';
const linkedForm={page:'connections',fields:[],actions:[],notes:[],notice:helperNotice};
context.payload={kind:'status',state:{nativeForm:linkedForm}};
const beforeHelperHint=commands.length;
vm.runInContext('window.prismestraReceive(payload)',context);
assert.match(find('#main').innerHTML,/<p class="parameter-note" role="status">[^<]*администратора[^<]*--reauthorize-portable-openrgb[^<]*<\/p><div class="native-form">/);
assert.doesNotMatch(find('#main').innerHTML,/data-native-action="1822"/);
assert.equal(commands.length,beforeHelperHint,'helper notice is read-only');
context.payload={kind:'status',state:{nativeForm:{...linkedForm,notice:undefined}}};
vm.runInContext('window.prismestraReceive(payload)',context);
assert.doesNotMatch(find('#main').innerHTML,/--reauthorize-portable-openrgb/);
console.log('PASS: linked portable OpenRGB explains the block and its safe next step above the form');

// The selected LCD can have a different index from its binding.
const connectionDevices=['first-lcd','selected-lcd'].map(id=>({
 id,label:'LCD',role:'lcd',driver:{type:'tt_lcd'},leds:0,rate_hz:30,enabled:false
}));
const connectionEditor={page:'lcd',index:0,targets:['LCD','LCD'],fields:[],dirty:false,deviceId:'selected-lcd'};
context.payload={kind:'snapshot',state:{...structuredClone(initial),devices:connectionDevices,editor:connectionEditor}};
vm.runInContext('formStages.clear();view="lcd";window.prismestraReceive(payload)',context);
assert.ok(find('#main').innerHTML.includes('data-connection-device="selected-lcd"'));
const repairButton=new Node();
repairButton.dataset={view:'connections',connectionDevice:'selected-lcd'};
events.click({target:{closest:()=>repairButton}});
assert.deepEqual(commands.at(-1),{op:'page',page:'connections',device:'selected-lcd'});

{
 const devices=connectionDevices;
 const profileRevision='two-lcds';
 const selected={...connectionEditor,index:1,deviceId:'selected-lcd'};
 const snapshot=(editor,nativeForm)=>vm.runInContext(
  'window.prismestraReceive('+JSON.stringify({kind:'snapshot',state:{...initial,profileRevision,devices,editor,nativeForm}})+')',context);
 const refuse=()=>vm.runInContext('window.prismestraReceive({kind:"error",message:"Busy fixture"})',context);
 const press=(dataset,id)=>events.click({target:{closest:()=>({dataset,id,hasAttribute:()=>false})}});
 const form=value=>({page:'connections',fields:[{id:1801,value,kind:'select',enabled:true,label:'Target',choices:[]}],actions:[],notes:[]});
 vm.runInContext('pendingView=null;formStages.clear();view="lcd"',context);
 snapshot(selected);
 for(const origin of ['lcd-connection-heading','lcd-connection-properties']){
  assert.match(mainMarkup,new RegExp('id="'+origin+'"[^>]*data-connection-device="selected-lcd"'));
  press({view:'connections',connectionDevice:'selected-lcd'},origin);
  const outbound={op:'page',page:'connections',device:'selected-lcd'};
  assert.deepEqual(commands.at(-1),outbound);
  snapshot(null,form('0'));
  assert.equal(vm.runInContext('pendingView?.next',context),'connections');
  refuse();
  assert.equal(vm.runInContext('view',context),'lcd');
  assert.match(find('#native-error').innerHTML,/data-action="retry-lcd-route"/);
  assert.doesNotMatch(find('#native-error').innerHTML,/retry-document/);
  press({action:'retry-lcd-route'},'retry-lcd-route');
  assert.deepEqual(commands.at(-1),outbound);
  snapshot(null,form('1'));
  assert.match(mainMarkup,/data-view="lcd">К LCD/);
  press({view:'lcd'});
  const inbound={op:'page',page:'lcd',device:'selected-lcd'};
  assert.deepEqual(commands.at(-1),inbound);
  document.activeElement=find('#main h1');
  snapshot({...selected,index:0,deviceId:'first-lcd'});
  assert.equal(vm.runInContext('pendingView?.next',context),'lcd');
  snapshot(selected);
  assert.equal(document.activeElement,find('#'+origin),'return restores the exact entry button');
  assert.equal(vm.runInContext('state.editor.deviceId',context),'selected-lcd');
 }
}
console.log('PASS: both LCD connection entry points retry and return by logical ID, with focus restored after acknowledgement');
vm.runInContext('window.prismestraReceive({kind:"error",message:"Target unavailable"})',context);
assert.equal(vm.runInContext('view',context),'lcd','a rejected target restores the source page');
context.payload.state.editor.deviceId='draft-only';
vm.runInContext('window.prismestraReceive(payload)',context);
assert.ok(!find('#main').innerHTML.includes('data-connection-device'),'draft-only outputs cannot edit applied bindings');
context.payload.state.editor.deviceId='selected-lcd';
context.payload.state.editor.dirty=true;
vm.runInContext('window.prismestraReceive(payload)',context);
const beforeRepair=commands.length;
events.click({target:{closest:()=>repairButton}});
assert.equal(commands.length,beforeRepair,'targeted navigation keeps unsaved editor changes protected');
console.log('PASS: repair opens the selected logical output and preserves navigation guards');

// Command errors survive failed-followup snapshots/status, and clear only on a new command's successful ack.
context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeAux:structuredClone(aux),editor:{page:'devices',index:0,targets:[],fields:[],dirty:false}}};vm.runInContext('formStages.clear();view="devices";window.prismestraReceive(payload)',context);const errorName=find('#native-field-0');errorName.value='UI test light';events.input({target:errorName});vm.runInContext('send({op:"native_action",id:410},true);window.prismestraReceive({kind:"error",message:"fixedLEDcount"});window.prismestraReceive(payload)',context);assert.equal(find('#native-error').hidden,false);assert.ok(find('#native-error').innerHTML.includes('fixedLEDcount'));assert.ok(find('#native-error').innerHTML.includes('discard-fields'),'failed command keeps local discard while text remains staged');
vm.runInContext('window.prismestraReceive({kind:"status",state:{error:null,pending:false}})',context);assert.equal(find('#native-error').hidden,false,'periodic success cannot dismiss validation error');
vm.runInContext('send({op:"native_action",id:410},true);window.prismestraReceive(payload)',context);assert.equal(find('#native-error').hidden,true,'new successful command snapshot clears old command error');assert.equal(find('#native-error').innerHTML,'','stale notice actions are removed');assert.equal(vm.runInContext('stagedDirty()',context),false);
context.payload={kind:'snapshot',state:{...structuredClone(initial),nativeAux:structuredClone(aux),error:'Provider still unavailable'}};vm.runInContext('send({op:"native_action",id:410},true);window.prismestraReceive(payload)',context);assert.equal(find('#native-error').hidden,false);assert.ok(find('#native-error').innerHTML.includes('Provider still unavailable'),'successful ack cannot hide an actual backend error');
console.log('PASS: failed snapshot/status retain command error; causal successful ack removes stale error/actions; current backend error remains');

// The cards show applied outputs, whereas the properties selector edits the draft.
const appliedDevices = ['first','second','third'].map(id=>({
 id,label:id,role:'canvas',driver:{type:'stub'},leds:10,rate_hz:48,enabled:true
}));
context.payload={kind:'snapshot',state:{
 ...structuredClone(initial),devices:appliedDevices,draftDevices:appliedDevices.slice(1),
 editor:{page:'devices',index:0,targets:['second','third'],fields:[],dirty:true}
}};
vm.runInContext('formStages.clear();view="devices";window.prismestraReceive(payload)',context);
const secondButtonMarkup=find('#main').innerHTML.match(/<button[^>]*aria-label="Свойства: second"[^>]*>/)[0];
const secondButton=new Node();
for(const [,name,value] of secondButtonMarkup.matchAll(/data-(device-index|device-id)="([^"]+)"/g)){
 secondButton.dataset[name==='device-index'?'deviceIndex':'deviceId']=value;
}
const beforeDeviceSelection=commands.length;
events.click({target:{closest:()=>secondButton}});
assert.equal(commands.length,beforeDeviceSelection+1);
assert.deepEqual(commands.at(-1),{op:'select_device',id:'second'},
 'Open the same output after an earlier device was removed in the draft');
vm.runInContext('window.prismestraReceive(payload)',context);
const objectSelector=new Node();objectSelector.dataset.target='';objectSelector.value='1';
events.change({target:objectSelector});
assert.deepEqual(commands.at(-1),{op:'select_item',index:1},'Native draft dropdown still selects by its own index');
vm.runInContext('window.prismestraReceive(payload);pendingView={previous:"library",next:"devices"}',context);
const beforePendingPage=commands.length;
events.click({target:{closest:()=>secondButton}});
assert.equal(commands.length,beforePendingPage,'Do not send a card selection before native navigation is acknowledged');
vm.runInContext('pendingView=null',context);
console.log('PASS: device cards select by logical identity and the draft dropdown still uses indices');

// Duplicate names must remain distinguishable on the cards, like in the native target selector.
{
 const [working, blocked] = ['rgb-left','rgb-right'].map(id=>({
  id,label:'ARGB',role:'canvas',driver:{type:'open_rgb'},leds:32,rate_hz:30,enabled:true
 }));
 const lcd = {id:'usb-lcd',label:'LCD',role:'lcd',driver:{type:'tt_lcd'},leds:0,rate_hz:30,enabled:true};
 const activity = {
  labels:{[working.id]:'Кадры отправлены',[blocked.id]:'Недоступно',[lcd.id]:'Недоступно'},
  reasons:{[blocked.id]:'endpointLeaseBusy'}
 };
 const snapshot = (devices,selected,detail) => {
  context.payload={kind:'snapshot',state:{
   ...structuredClone(initial),devices,draftDevices:devices,detail,deviceActivity:activity,
   editor:{page:'devices',deviceId:selected.id,index:devices.indexOf(selected),
    targets:devices.map(({label,id})=>`${label} (${id})`),fields:[],dirty:false}
  }};
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 const selectCard = device => {
  const button=find(`[data-device-id="${device.id}"]`);
  button.dataset.deviceId=device.id;
  button.focus();
  events.click({target:{closest:()=>button}});
  assert.deepEqual(commands.at(-1),{op:'select_device',id:device.id});
  return button;
 };
 vm.runInContext('formStages.clear();view="devices";pendingView=null',context);
 snapshot([working,blocked,lcd],working,'Отправлено обновлений: 5');
 assert.match(mainMarkup,/<h2>ARGB · 1<\/h2>/);
 assert.match(mainMarkup,/<h2>ARGB · 2<\/h2>/);
 assert.match(mainMarkup,/aria-label="Свойства: ARGB · 2" aria-describedby="device-status-rgb-right"/);
 assert.match(mainMarkup,/aria-label="Свойства: LCD" aria-describedby="device-status-usb-lcd"/);
 const conflictCard=selectCard(blocked);
 snapshot([blocked,working,lcd],blocked,'Ожидает повтора');
 assert.equal(document.activeElement,conflictCard);
 assert.match(mainMarkup,/data-output-status="rgb-right">Подключение занято другим выходом Prismestra/);
 assert.match(mainMarkup,/data-connection-device="rgb-right"/);
 vm.runInContext('deviceInspection=null',context);
 console.log('PASS: same-name cards identify their outputs; selection, reason and connection target survive a reordered snapshot');
}

// Runtime detail is scoped to the selected LCD. Its existing connection action uses the same ID.
{
 const [missing,neighbor]=['missing-lcd','neighbor-lcd'].map(id=>({
  id,label:'LCD',role:'lcd',driver:{type:'tt_lcd'},leds:0,rate_hz:30,enabled:true
 }));
 const guidance='Windows не находит LCD по сохранённому подключению. Проверьте питание и USB-кабель экрана. Если экран подключён, откройте его подключение и проверьте привязку.';
 const snapshot = (devices,selected,detail) => {
  context.payload={kind:'snapshot',state:{
   ...structuredClone(initial),devices,draftDevices:devices,detail,
   editor:{page:'devices',deviceId:selected?.id,index:selected?devices.indexOf(selected):0,
    targets:devices.map(({label,id})=>`${label} (${id})`),fields:[],dirty:false}
  }};
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 vm.runInContext('formStages.clear();view="devices";pendingView=null',context);
 snapshot([missing,neighbor],missing,'Подключается');
 context.payload={kind:'status',state:{detail:guidance}};
 vm.runInContext('window.prismestraReceive(payload)',context);
 assert.equal(find('#native-runtime-detail').textContent,guidance);
 snapshot([neighbor,missing],missing,guidance);
 assert.match(mainMarkup,/data-connection-device="missing-lcd"/);
 const repair=new Node();
 repair.dataset={view:'connections',connectionDevice:missing.id};
 const beforeRepair=commands.length;
 events.click({target:{closest:()=>repair}});
 assert.deepEqual(commands.slice(beforeRepair),[{op:'page',page:'connections',device:missing.id}]);
 vm.runInContext('window.prismestraReceive({kind:"error",message:"Fixture return to Devices"})',context);
 snapshot([neighbor,missing],neighbor,'Отправлено обновлений: 5');
 assert.equal(find('#native-runtime-detail').textContent,'Отправлено обновлений: 5');
 assert.match(mainMarkup,/data-connection-device="neighbor-lcd"/);
 assert.doesNotMatch(mainMarkup,/Windows не находит LCD/);
 snapshot([],undefined,'Добавьте устройство из списка поддерживаемых протоколов.');
 assert.doesNotMatch(find('nav').innerHTML,/data-view="lcd"/);
 assert.doesNotMatch(mainMarkup,/data-connection-device|data-view="lcd"|Windows не находит LCD/);
 console.log('PASS: missing LCD guidance refreshes in place, opens only its binding, and stays hidden without LCD');
}

// A retry belongs to one saved row, request and profile scope.
{
 const button=new Node(), status=new Node(), help=new Node(), disabled=new Map();
 button.dataset.outputRetry='rgb';
 button.parentElement={querySelector:selector=>selector==='[data-retry-help]'?help:status};
 button.setAttribute=(name,value)=>disabled.set(name,value);
 nodes.set('openrgb-retry-test',button);
 const device={id:'rgb',label:'OpenRGB',role:'canvas',leds:2,rate_hz:25,enabled:true};
 const stateForScope=(scope,ticket,index=0)=>({
  ...initial,devices:[device],draftDevices:[device],
  editor:{page:'devices',index,targets:[device.label],fields:[],dirty:false},
  deviceActivity:{retryScope:scope,retryTickets:{rgb:ticket},reasons:{rgb:'endpointLeaseBusy'}},
 });
 const receive=message=>{context.payload=message;vm.runInContext('window.prismestraReceive(payload)',context);};
 const click=()=>events.click({target:{closest:()=>button}});
 receive({kind:'snapshot',state:stateForScope('before','first',1)});
 assert(button.hidden);
 assert(help.hidden);
 assert.match(mainMarkup,/data-output-status="rgb">Подключение занято другим выходом Prismestra/);
 const beforeSelection=commands.length;
 click();
 assert.equal(commands.length,beforeSelection);
 receive({kind:'snapshot',state:stateForScope('before','first')});
 assert(!button.hidden);
 assert.equal(help.hidden,false);
 assert.match(help.textContent,/другим выходом Prismestra/);
 button.focus();
 const start=commands.length;
 click();click();
 const first=commands.at(-1);
 assert.deepEqual(first,{op:'retry_output',id:'rgb',ticket:'first',request:first.request});
 assert.equal(commands.length,start+1);
 assert.equal(status.textContent,'Подключаемся…');
 assert(help.hidden);
 assert.equal(disabled.get('aria-disabled'),'true');
 const reply=(id,request,scope,message)=>receive({kind:'output_retry',id,request,scope,status:'failed',message});
 reply('wled',first.request,'before','wrong row');
 reply('rgb',first.request,'older','wrong profile');
 assert.equal(status.textContent,'Подключаемся…');
 reply('rgb',first.request,'before','Identity changed');
 assert.equal(status.textContent,'Identity changed');
 click();
 assert.equal(commands.length,start+1,'a failure alone does not re-enable the last ticket');
 receive({kind:'status',state:{deviceActivity:{retryScope:'before',retryTickets:{},reasons:{}}}});
 assert(help.hidden);
 assert.equal(vm.runInContext('deviceStatus(state.devices[0])',context),'Нет данных о состоянии');
 receive({kind:'status',state:{deviceActivity:{retryScope:'before',retryTickets:{wled:'first'}}}});
 click();
 assert.equal(commands.length,start+1,'a ticket for another output cannot re-enable the selected one');
 receive({kind:'status',state:{deviceActivity:{retryScope:'before',retryTickets:{rgb:'first'}}}});
 assert.equal(disabled.get('aria-disabled'),'false','the host republished the selected output ticket');
 click();click();
 const republished=commands.at(-1);
 assert.deepEqual(republished,{op:'retry_output',id:'rgb',ticket:'first',request:republished.request});
 assert.equal(commands.length,start+2,'exactly one new attempt uses the republished ticket');
 assert.notEqual(republished.request,first.request);
 reply('rgb',first.request,'before','late rejection');
 assert.equal(status.textContent,'Подключаемся…','the previous request cannot settle the new one');
 receive({kind:'snapshot',state:stateForScope('after','next')});
 click();
 assert.equal(status.textContent,'Подключаемся…');
 reply('rgb',first.request,'before','late response');
 reply('rgb',first.request,'after','wrong request');
 assert.equal(status.textContent,'Подключаемся…');
 assert.equal(document.activeElement,button);
 receive({kind:'snapshot',state:initial});
 nodes.delete('openrgb-retry-test');
}
console.log('PASS: targeted OpenRGB retry, duplicate click suppression, isolated row error and stale replies');

// An active device inspection announces transitions once and follows its logical ID.
{
 const wled = {id:'desk rgb',label:'WLED',role:'canvas',leds:32,rate_hz:30,enabled:true};
 const other = appliedDevices[0];
 const deviceSnapshot = {
  ...initial, devices:[other,wled], draftDevices:[other,wled],
  editor:{page:'devices',index:0,targets:[other.label,wled.label],fields:[],dirty:false},
  deviceActivity:{labels:{[wled.id]:'Недоступно',[other.id]:'Выключено'}},
};
 const updateDeviceStatus = (selected, unrelated) => {
  context.payload={kind:'status',state:{deviceActivity:{labels:{[wled.id]:selected,[other.id]:unrelated}}}};
  vm.runInContext('window.prismestraReceive(payload)',context);
};
 context.payload={kind:'snapshot',state:deviceSnapshot};
 vm.runInContext('window.prismestraReceive(payload)',context);
 assert.match(mainMarkup,/id="device-status-desk%20rgb" data-output-status="desk rgb"/);
 assert.match(mainMarkup,/aria-label="Свойства: WLED" aria-describedby="device-status-desk%20rgb"/);
 assert.match(mainMarkup,/<p class="parameter-note" id="native-runtime-detail">/);
 const live = find('#device-status-announcement');
 const announcements = [];
 let liveText = live.textContent;
 Object.defineProperty(live,'textContent',{
  get:()=>liveText,
  set:value=>{liveText=value; if(value)announcements.push(value);},
 });
 const inspectedRow = find('[data-device-id="desk rgb"]');
 inspectedRow.dataset.deviceId=wled.id;
 inspectedRow.focus();
 events.click({target:{closest:()=>inspectedRow}});
 assert.deepEqual(commands.at(-1),{op:'select_device',id:wled.id});
 context.payload={kind:'snapshot',state:{...deviceSnapshot,editor:{...deviceSnapshot.editor,index:1}}};
 vm.runInContext('window.prismestraReceive(payload)',context);
 assert.deepEqual(announcements,[],'Activation and the initial state are silent');
 updateDeviceStatus('Подключается','Недоступно');
 updateDeviceStatus('Подключается','Выключено');
 const properties = new Node();
 properties.closest = selector=>selector==='#device-properties'?properties:null;
 properties.focus();
 events.focusin();
 updateDeviceStatus('Кадры отправлены','Выключено');
 assert.deepEqual(announcements,['WLED. Подключается.','WLED. Отправлено на устройство.']);
 const escapeProperties = () => events.keydown({key:'Escape',target:properties,preventDefault(){}});
 escapeProperties();
 assert.equal(document.activeElement,inspectedRow);
 properties.focus();
 events.focusin();
 inspectedRow.disabled=true; // The selector mock keeps detached nodes; the browser test removes the row.
 escapeProperties();
 assert.equal(document.activeElement,find('h1'));
 events.focusin();
 updateDeviceStatus('Недоступно','Выключено');
 assert.equal(announcements.length,2,'Status changes outside the inspection stay silent');
 vm.runInContext('deviceInspection=null',context);
 const removedText='WLED больше не в списке устройств.';
 context.withoutOutput={...deviceSnapshot,devices:[other],draftDevices:[other]};
 context.withOutput=deviceSnapshot;
 context.repeatedRemovalFixture={id:wled.id,text:removedText};
 for(let i=0;i<2;i++){
  vm.runInContext('view="devices";state=withoutOutput;deviceRemovalAnnouncement=repeatedRemovalFixture;syncDeviceAnnouncement()',context);
  assert.equal(announcements.at(-1),removedText);
  vm.runInContext('state=withOutput;syncDeviceAnnouncement()',context);
  assert.equal(live.textContent,'','a returning device resets the announcement');
 }
 assert.deepEqual(announcements.slice(2),[removedText,removedText]);
 console.log('PASS: selected device status changes only, spoken description, and logical focus return');
}

const candidateFixtures = require('./fixtures/device-candidates.json');
const [foundRgb, foundLcd] = candidateFixtures.proposal.deviceCandidates;
const foundState = {
 ...initial,
 editor: {page: 'devices', index: 0, targets: [], fields: [], dirty: false},
 ...candidateFixtures.proposal,
};
const receiveDeviceState = (kind, state) => {
 context.payload = {kind, state};
 vm.runInContext('window.prismestraReceive(payload)', context);
};
const hasCandidate = id => mainMarkup.includes(`data-candidate-id="${id}"`);
receiveDeviceState('snapshot', foundState);
assert.ok(hasCandidate(foundRgb.id) && hasCandidate(foundLcd.id), 'same-label candidates keep separate IDs');
const discoveryAnnouncement = find('#device-discovery-announcement');
assert.equal(discoveryAnnouncement.textContent, 'Найдено устройств: 2.');
receiveDeviceState('status', {detail: 'Keep current candidates'});
assert.ok(hasCandidate(foundRgb.id) && hasCandidate(foundLcd.id));
receiveDeviceState('snapshot', {...foundState, devices: [{...foundRgb, leds: 1}], editor: {
 page: 'devices', index: 1, targets: ['Fixture'], fields: [], dirty: false,
}});
assert.ok(!hasCandidate(foundRgb.id) && hasCandidate(foundLcd.id), 'applied ID replaces a matching candidate');
assert.ok(mainMarkup.includes('<option value="" disabled selected>Выберите устройство…</option>'));
receiveDeviceState('status', candidateFixtures.cancelled);
assert.ok(!hasCandidate(foundLcd.id), 'empty metadata removes stale candidate rows');
assert.equal(discoveryAnnouncement.textContent, '');
receiveDeviceState('status', candidateFixtures.replacement);
assert.ok(hasCandidate(candidateFixtures.replacement.deviceCandidates[0].id));
assert.equal(discoveryAnnouncement.textContent, 'Найдено устройство: Fixture.');
console.log('PASS: candidate identity, applied precedence, metadata replacement, empty device selection');

{
 const fusion={id:'manual-fusion',label:'Fusion',role:'canvas',driver:{type:'fusion2'},leds:8,rate_hz:25,enabled:false};
 const incumbent={...fusion,id:'live-rgb',label:'Live RGB',enabled:true};
 const fields=[{key:'enabled',label:'Включено',value:'false',choices:[{value:'true',label:'Да'},{value:'false',label:'Нет'}]}];
 const snapshot=(deviceBinding,devices,draftDevices,dirty=false)=>receiveDeviceState('snapshot',{...initial,
  devices,draftDevices,deviceCandidates:[fusion],
  editor:{page:'devices',index:draftDevices.indexOf(fusion),deviceId:fusion.id,targets:draftDevices.map(d=>d.label),fields,dirty,deviceBinding},
 });
 const click=dataset=>events.click({target:{closest:()=>({dataset,hasAttribute:()=>false})}});
 vm.runInContext('formStages.clear();view="devices";pendingView=null',context);
 snapshot('draftOnly',[incumbent],[incumbent,fusion],true);
 assert.match(mainMarkup,/data-device-id="manual-fusion"/);
 assert.match(mainMarkup,/device-status-manual-fusion">В черновике/);
 assert.doesNotMatch(mainMarkup,/data-candidate-id="manual-fusion"|data-output-status="manual-fusion"|data-connection-device="manual-fusion"/);
 assert.match(mainMarkup,/Сначала примените добавление/);
 assert.match(mainMarkup,/data-field="enabled"[^>]*data-enable-blocked disabled/);
 click({deviceId:fusion.id});
 assert.deepEqual(commands.at(-1),{op:'select_device',id:fusion.id});
 snapshot('draftOnly',[incumbent],[incumbent],true);
 assert.doesNotMatch(mainMarkup,/data-device-id="manual-fusion"/);

 snapshot('unbound',[incumbent,fusion],[incumbent,fusion]);
 assert.match(mainMarkup,/data-connection-device="manual-fusion"[^>]*>Настроить привязку/);
 assert.match(mainMarkup,/data-field="enabled"[^>]*data-enable-blocked disabled/);
 click({view:'connections',connectionDevice:fusion.id});
 assert.deepEqual(commands.at(-1),{op:'page',page:'connections',device:fusion.id});
 vm.runInContext('view="devices";pendingView=null',context);
 snapshot('bound',[incumbent,fusion],[incumbent,fusion]);
 assert.doesNotMatch(mainMarkup,/id="device-binding-hint"/);
 assert.match(mainMarkup,/type="checkbox"[^>]*data-field="enabled"/);
}
console.log('PASS: draft, unbound and bound device states target the correct logical device');

{
 const target={id:'blocked-sdk',label:'OpenRGB fixture',role:'canvas',driver:{type:'open_rgb'},enabled:true};
 const neighbor={...target,id:'neighbor-sdk',label:'Independent fixture'};
 const devices=[target,neighbor];
 const fields=[{key:'enabled',label:'Включено',value:'true',choices:[{value:'true',label:'Да'},{value:'false',label:'Нет'}]}];
 const snapshot=(index=0,draftEnabled=true,deviceBinding='bound',installedProfile=true)=>receiveDeviceState('snapshot',{...initial,
  installedProfile,devices,draftDevices:devices.map((device,i)=>i===index?{...device,enabled:draftEnabled}:device),
  deviceActivity:{labels:{[target.id]:'Недоступно',[neighbor.id]:'Кадры отправлены'}},
  editor:{page:'devices',index,deviceId:devices[index].id,targets:devices.map(d=>d.label),
   fields:[{...fields[0],value:String(draftEnabled)}],dirty:!draftEnabled,deviceBinding},
 });
 const help=find('#unavailable-output-help');
 const guide=find('#output-owner-guide');
 const status=(label,reason)=>receiveDeviceState('status',{deviceActivity:{
  labels:{[target.id]:label,[neighbor.id]:'Кадры отправлены'},
  reasons:reason?{[target.id]:reason}:{},
 }});
 vm.runInContext('formStages.clear();view="devices";pendingView=null',context);
 snapshot();
 assert.match(mainMarkup,/data-field="enabled" aria-describedby="unavailable-output-help device-enabled-draft device-enabled-error"/);
 assert.equal(help.hidden,false);
 assert.match(help.textContent,/^Если этим выходом управляет другая программа, .*Привязка сохранится\./);
 assert.match(help.textContent,/после перезапуска.*«Настройки» → «Профиль».*«Сохранить активный профиль»\.$/);
 assert.doesNotMatch(help.textContent,/SignalRGB|Armoury Crate/,'the availability hint does not identify an owner');
 assert.equal(guide.hidden,false);
 const guideMarkup=mainMarkup.match(/<details id="output-owner-guide" hidden>([\s\S]*?)<\/details>/)?.[1];
 assert.match(guideMarkup,/<summary>Управление подсветкой из другой программы<\/summary>/);
 assert.doesNotMatch(guideMarkup,/data-action|<button|href=/,'help opens locally and has no command or navigation handler');
 snapshot(0,true,'bound',false);
 assert.doesNotMatch(help.textContent,/Сохранить активный профиль/);
 snapshot();
 status('Ожидает повтора','endpointLeaseBusy');
 assert.equal(help.hidden,true);
 assert.equal(guide.hidden,true);
 status('Ожидает повтора');
 assert.equal(help.hidden,false);
 status('Кадры отправлены');
 assert.equal(help.hidden,true);
 snapshot(1);
 assert.equal(help.hidden,true);
 assert.equal(guide.hidden,true);
 snapshot(0,false);
 assert.equal(help.hidden,true);
 snapshot(0,true,'unbound');
 assert.equal(help.hidden,true);
}
console.log('PASS: conditional occupancy guidance follows only the selected enabled OpenRGB output');

{
 const output={id:'checkbox-fixture',label:'Fixture',role:'canvas',enabled:true};
 const fields=value=>[{key:'enabled',label:'Включено',value:String(value),choices:[
  {value:'true',label:'Да'},{value:'false',label:'Нет'},
 ]},{key:'rate',label:'Частота',value:'48',choices:[]}];
 const snapshot=(applied,staged,dirty)=>receiveDeviceState('snapshot',{...initial,profileRevision:'checkbox-profile',
  devices:[{...output,enabled:applied}],draftDevices:[{...output,enabled:staged}],
  editor:{page:'devices',deviceId:output.id,index:0,targets:[output.label],fields:fields(staged),dirty}});
 vm.runInContext('view="devices";pendingView=null;formStages.clear()',context);
 snapshot(true,true,false);
 const checkbox=Object.assign(new Node(),{type:'checkbox',checked:false,dataset:{field:'enabled'}});
 events.input({target:checkbox});
 assert.equal(vm.runInContext('currentGenericStages().length',context),0,'boolean edits are not staged as text');
 events.change({target:checkbox});
 assert.deepEqual(commands.at(-1),{op:'set_field',key:'enabled',value:'false',fields:[]});
 snapshot(true,false,true);
 assert.match(find('#device-enabled-draft').textContent,/Не применено/);
 assert.equal(vm.runInContext('state.devices[0].enabled',context),true);
 assert.match(find('#footer-apply').getAttribute('aria-label'),/изменения устройств/);
 const rate=find('#field-1');
 rate.value='invalid';
 events.input({target:rate});
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[{key:'rate',value:'invalid'}]});
 vm.runInContext('window.prismestraReceive({kind:"error",message:"Введите корректное число"})',context);
 assert.match(find('#native-error').innerHTML,/Введите корректное число/);
 assert.equal(find('#device-enabled-error').hidden,true);
 assert.equal(rate.value,'invalid');
 assert.match(find('#device-enabled-draft').textContent,/Не применено/);
 assert.equal(vm.runInContext('state.editor.fields[0].value',context),'false');
 rate.value='48';
 events.input({target:rate});
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 vm.runInContext('window.prismestraReceive({kind:"error",message:"Fixture output rejection"})',context);
 assert.match(find('#device-enabled-error').textContent,/Не удалось применить состояние выхода/);
 assert.equal(vm.runInContext('state.devices[0].enabled',context),true);
 find('#footer-apply').onclick();
 snapshot(false,false,false);
 assert.equal(find('#device-enabled-error').hidden,true);
 assert.equal(find('#device-enabled-draft').hidden,true);
}
console.log('PASS: the device checkbox stages one boolean, shows scoped failure, and updates only on Apply');

{
 const legacy={id:'legacy',label:'Лента',role:'canvas',driver:{type:'door_ble'},leds:153,enabled:false};
 const e1={...legacy,id:'e1',driver:{type:'surplife_e1_pixels'},leds:120};
 const devices=[legacy,e1];
 const enabled={key:'enabled',label:'Включено',value:'false',choices:[{value:'true',label:'Да'},{value:'false',label:'Нет'}]};
 const showDevice=(deviceBinding,index)=>receiveDeviceState('snapshot',{...initial,
  devices:deviceBinding==='draftOnly'?[legacy]:devices,draftDevices:devices,
  editor:{page:'devices',index,deviceId:devices[index].id,targets:devices.map(({label})=>label),
   fields:[enabled],dirty:deviceBinding==='draftOnly',deviceBinding}
 });
 const click=dataset=>events.click({target:{closest:()=>({dataset,hasAttribute:()=>false})}});
 vm.runInContext('view="devices";pendingView=null',context);
 showDevice('draftOnly',1);
 assert.match(mainMarkup,/Surplife BLE, ручной MAC/);
 assert.match(mainMarkup,/Surplife E1, проверка числа LED/);
 assert.match(mainMarkup,/Сначала примените добавление[^<]*известный MAC/);
 assert.doesNotMatch(mainMarkup,/data-connection-device="e1"|option value="true"/);
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 showDevice('unbound',0);
 assert.match(mainMarkup,/Введите известный MAC-адрес контроллера вручную/);
 assert.doesNotMatch(mainMarkup,/прочитать число точек/);
 showDevice('unbound',1);
 assert.match(mainMarkup,/проверить адрес и прочитать число точек/);
 click({view:'connections',connectionDevice:e1.id});
 assert.deepEqual(commands.at(-1),{op:'page',page:'connections',device:e1.id});
 const showConnection=(value)=>receiveDeviceState('snapshot',{...initial,devices,
  nativeForm:{page:'connections',fields:[
   {id:1801,kind:'select',value,label:'Подключение для',enabled:true,choices:[]},
   {id:1806,kind:'text',value:'',label:'MAC Bluetooth-контроллера',enabled:true}
  ],actions:[],notes:[]}});
 showConnection('1');
 assert.match(mainMarkup,/data-native-field="1806"[^>]*aria-describedby="ble-connection-help"/);
 assert.match(mainMarkup,/id="ble-connection-help"[^>]*>[^<]*прочитать число точек/);
 showConnection('0');
 assert.match(mainMarkup,/id="ble-connection-help"[^>]*>[^<]*вручную/);
 showConnection('');
 assert.doesNotMatch(mainMarkup,/ble-connection-help/);
 showConnection('2');
 assert.doesNotMatch(mainMarkup,/ble-connection-help/,'monitor targets cannot inherit the BLE hint');
}
console.log('PASS: BLE binding guidance distinguishes manual MAC and E1 capability checks using the selected applied device');

{
 const empty = {...foundState, devices: [], deviceCandidates: [], startupDiscoveryRetry: true};
 vm.runInContext('view="library"',context);
 receiveDeviceState('snapshot', empty);
 assert.ok(mainMarkup.includes('data-action="retry-startup-discovery"'));
 receiveDeviceState('status',{startupDiscoveryRetry:false});
 assert.ok(!mainMarkup.includes('data-action="retry-startup-discovery"'),'running search hides the action');
 receiveDeviceState('status',{startupDiscoveryRetry:true});
 assert.ok(mainMarkup.includes('data-action="retry-startup-discovery"'),'an empty result allows a fresh user action');
 vm.runInContext('view="devices"',context);
 receiveDeviceState('snapshot', empty);
 assert.ok(mainMarkup.includes('data-action="retry-startup-discovery"'));
 const retry = {dataset:{action:'retry-startup-discovery'},disabled:false,hasAttribute:()=>true};
 const clickRetry = () => events.click({target:{closest:()=>retry}});
 const before = commands.length;
 vm.runInContext('formStages.set("pending",{kind:"native",page:"devices",id:714,value:"Keep"})',context);
 clickRetry();
 assert.equal(commands.length,before,'unapplied edits protect the profile from a rescan');
 vm.runInContext('formStages.clear()',context);
 clickRetry();
 clickRetry();
 assert.deepEqual(commands.slice(before),[{op:'retry_startup_discovery'}]);
 receiveDeviceState('status',{startupDiscoveryRetry:false,pending:true,deviceCandidates:[foundRgb]});
 assert.ok(hasCandidate(foundRgb.id));
 assert.match(mainMarkup,/Настраивается автоматически/,'the late proposal is still being applied');
 assert.ok(!mainMarkup.includes('data-action="retry-startup-discovery"'));
 receiveDeviceState('snapshot',{...empty,startupDiscoveryRetry:false,devices:[{...foundRgb,leds:1}]});
 assert.ok(!hasCandidate(foundRgb.id),'committed device replaces the late proposal');
 assert.match(mainMarkup,new RegExp(`data-device-id="${foundRgb.id}"`));
 console.log('PASS: one rescan from an empty profile; late candidate becomes an applied device');
}
{
 const applied={...foundRgb,leds:1};
 const mixed={...initial,devices:[applied],draftDevices:[applied],startupDiscoveryRetry:true};
 vm.runInContext('view="library";pendingView=null',context);
 receiveDeviceState('snapshot',mixed);
 assert.doesNotMatch(mainMarkup,/data-action="retry-startup-discovery"/);
 vm.runInContext('view="devices";pendingView=null',context);
 receiveDeviceState('snapshot',mixed);
 assert.match(mainMarkup,/data-action="retry-startup-discovery"/);
 assert.match(mainMarkup,/data-device-id=/);
 receiveDeviceState('status',{startupDiscoveryRetry:false});
 assert.doesNotMatch(mainMarkup,/data-action="retry-startup-discovery"/,'a running scan cannot be started again');
}
{
 const empty={...foundState,pending:false,devices:[],draftDevices:[],deviceCandidates:[],startupDiscoveryRetry:false};
 const summary=find('#startup-empty-search');
 vm.runInContext('view="library";pendingView=null',context);
 receiveDeviceState('snapshot',empty);
 assert.equal(summary.hidden,true);
 receiveDeviceState('status',{startupEmptySearchResult:'continuing',startupDiscoveryRetry:true});
 assert.equal(summary.hidden,false);
 assert.match(summary.textContent,/пока не найдены.*продолжится в фоне/);
 receiveDeviceState('status',{startupDiscoveryRetry:false});
 assert.equal(summary.hidden,false,'a later scan keeps the first result visible');
 vm.runInContext('view="devices";pendingView=null',context);
 receiveDeviceState('snapshot',{...empty,startupStatus:'searching',startupEmptySearchResult:'continuing'});
 assert.match(summary.textContent,/Ищем поддерживаемые устройства.*автоматически/);
 assert.doesNotMatch(mainMarkup,/Добавьте устройство в свойствах профиля|id="device-properties"/);
 receiveDeviceState('status',{startupStatus:'searchingMore'});
 assert.match(summary.textContent,/Ищем поддерживаемые устройства.*автоматически/);
 receiveDeviceState('status',{startupStatus:'applying',pending:true,deviceCandidates:[foundRgb]});
 assert.equal(summary.hidden,true);
 assert.match(mainMarkup,/Настраивается автоматически/);
 receiveDeviceState('snapshot',{...empty,startupEmptySearchResult:'continuing'});
 assert.equal(summary.hidden,false);
 receiveDeviceState('status',{deviceCandidates:[foundLcd],pending:true});
 assert.equal(summary.hidden,true,'the late proposal replaces the empty result during auto-apply');
 receiveDeviceState('snapshot',{...empty,startupEmptySearchResult:'complete',startupDiscoveryRetry:true});
 assert.equal(summary.hidden,false);
 assert.match(summary.textContent,/Автопоиск завершён.*не найдены/);
 console.log('PASS: a provisional empty result persists between scans and yields to a late candidate or completion');
}
{
 const applied={...foundRgb,leds:1};
 const partial={...initial,devices:[applied],draftDevices:[applied],startupDiscoveryRetry:false,
  nativeAux:{page:'devices',fields:[{id:714,label:'Тип',kind:'select',enabled:true,value:'openrgb',choices:[]}],actions:[],notes:[]},
  editor:{page:'devices',index:0,deviceId:applied.id,targets:[applied.label],fields:[],dirty:false}};
 const hint=/OpenRGB не определил тип.*«Добавить устройство».*«Подключениях»/;
 const guidance=find('#startup-discovery-help');
 vm.runInContext('view="devices";pendingView=null',context);
 receiveDeviceState('snapshot',partial);
 assert.equal(guidance.hidden,true);
 receiveDeviceState('status',{startupDiscoveryUnknownController:true});
 assert.equal(guidance.hidden,false);
 assert.match(mainMarkup,hint);
 assert.match(mainMarkup,/data-device-id=/,'Already applied outputs stay available');
 assert.doesNotMatch(mainMarkup,/data-action="retry-startup-discovery"/);
 const add=new Node();
 add.dataset={action:'focus-device-setup'};
 const before=commands.length;
 events.click({target:{closest:()=>add}});
 assert.equal(document.activeElement,find('[data-native-field="714"]'));
 assert.equal(commands.length,before,'Manual setup starts locally without targeting the working output');
 vm.runInContext('view="devices";pendingView=null',context);
 receiveDeviceState('snapshot',{...partial,startupDiscoveryUnknownController:true});
 assert.equal(guidance.hidden,false);
 receiveDeviceState('status',{startupDiscoveryUnknownController:false});
 assert.equal(guidance.hidden,true,'A new scan or profile can clear stale guidance');
 console.log('PASS: partial startup discovery explains an unknown OpenRGB type and leads to manual setup');
}
{
 const pending={...foundState,pending:true,deviceCandidates:[foundRgb],nativeAux:{
  page:'devices',fields:[{id:714,label:'Семейство',kind:'select',enabled:true,value:'openrgb',choices:[]}],actions:[],notes:[],
 }};
 const before=commands.length;
 receiveDeviceState('snapshot',pending);
 assert.match(mainMarkup,/Prismestra добавляет найденное устройство в профиль/);
 assert.match(mainMarkup,/Настраивается автоматически/);
 assert.doesNotMatch(mainMarkup,/data-action="apply-document"|id="native-target"/);
 receiveDeviceState('status',{pending:false,error:'Таймаут подключения'});
 assert.ok(hasCandidate(foundRgb.id),'the stale discovery row is still present');
 assert.doesNotMatch(mainMarkup,/Настраивается автоматически|Prismestra добавляет/);
 assert.match(mainMarkup,/<button[^>]*data-action="focus-device-setup" data-mutation\s*>Добавить устройство/);
 assert.match(mainMarkup,/id="native-target"/);
 receiveDeviceState('snapshot',{...pending,pending:false});
 assert.doesNotMatch(mainMarkup,/Настраивается автоматически|Prismestra добавляет/);
 assert.match(mainMarkup,/data-action="focus-device-setup"/);
 receiveDeviceState('status',{pending:true});
 assert.match(mainMarkup,/Настраивается автоматически/,'a fresh active transition can show progress again');
 assert.equal(commands.length,before,'candidate arrival must not issue a command');
 receiveDeviceState('snapshot',{...pending,editor:{...pending.editor,dirty:true}});
 assert.match(mainMarkup,/id="native-target"/,'existing edits keep their form');
 receiveDeviceState('snapshot',{...pending,pending:false,deviceCandidates:[],error:'Подключение не применилось'});
 assert.doesNotMatch(mainMarkup,/Настраивается автоматически/,'cancelled discovery restores the empty state');
 assert.match(mainMarkup,/<button[^>]*data-action="focus-device-setup" data-mutation\s*>Добавить устройство/,
  'a failed setup enables manual device setup');
 receiveDeviceState('snapshot',{...pending,pending:false,deviceCandidates:[],devices:[{...foundRgb,leds:1}],
  editor:{page:'devices',index:0,targets:[foundRgb.label],fields:[],dirty:false}});
 assert.match(mainMarkup,/id="native-target"/,'properties return after the output is applied');
 assert.doesNotMatch(mainMarkup,/Настраивается автоматически/);
}
console.log('PASS: first discovered output presents automatic setup until it becomes configurable');

vm.runInContext('view="devices";state.editor={page:"devices",index:0,targets:["Strip"],fields:[],dirty:false};state.detail="Ошибка RGB: <test>";render()',context);
assert.ok(find('#main').innerHTML.includes('Ошибка RGB: &lt;test&gt;'));

// Map replies, connection changes and focus all belong to the current logical output.
const mapEvents = {};
const mapNodes = new Map();
const mapNode = id => {
 if (!mapNodes.has(id)) mapNodes.set(id, new Node());
 return mapNodes.get(id);
};
const mapDocument = {
 get activeElement() { return document.activeElement; },
 getElementById: mapNode,
 createElement: () => {
  const node = new Node();
  node.cells = [];
  node.insertCell = () => {
   const cell = new Node();
   node.cells.push(cell);
   return cell;
  };
  return node;
 },
};
const mapDialog = mapNode('output-map');
mapDialog.addEventListener = (event, handler) => { mapEvents[event] = handler; };
const mapTable = mapNode('output-map-table');
mapTable.tBodies = [{replaceChildren(...rows) { this.rows = rows; }}];
mapNode('native-target').after = (...buttons) => {
 for (const button of buttons) mapNodes.set(button.id, button);
};
const mapWindow = {};
vm.runInNewContext(outputMapSource, {window: mapWindow, document: mapDocument, ui: ru=>ru, english:false});
const map = mapWindow.outputMap;
const strip = {id: 'strip', role: 'canvas', leds: 1};
const other = {...strip, id: 'other'};
const mapState = {
 profilePath: 'fixture',
 editor: {page: 'devices', index: 1},
 devices: [other, strip],
 draftDevices: [other, strip],
 draftMapRevision: '12',
 mapConnection: {device: 'strip', state: 'ready'},
};
const mapRequests = [];
const mountMap = (state = mapState) => map.mount(state, command => !!mapRequests.push(command), () => []);
const reply = (command, extra = {}) => ({
 request: command.request, device: command.device, source: command.source,
 revision: command.revision, availability: 'ready',
 preview: {device: command.device, label: 'Strip', width: 1, height: 1, total: 1, offset: 0,
  entries: [{led: 0, x: 0, y: 0, color: 0xff0000}]},
 ...extra,
});
mountMap();
mapNode('draft-output-map-open').onclick();
const draftRequest = mapRequests.at(-1);
assert.equal(draftRequest.device, 'strip');
map.receive(reply(draftRequest, {revision: '11'}));
map.receive(reply(draftRequest, {device: 'other'}));
assert.equal(mapTable.hidden, true);
map.receive(reply(draftRequest));
assert.equal(mapTable.hidden, false);
assert.equal(mapNode('output-map-mode').hidden, false);
map.update({...mapState, mapConnection: {device: 'other', state: 'offline'}});
assert.equal(mapNode('output-map-connection').hidden, true);
mapState.mapConnection.state = 'offline';
map.update(mapState);
assert.equal(mapNode('output-map-connection').textContent, 'Выход отключён.');
assert.equal(mapTable.hidden, false, 'offline transport leaves draft rows visible');
mapNode('output-map-applied').onclick();
assert.equal(mapNode('output-map-mode').hidden, true);
assert.equal(document.activeElement, mapNode('output-map-refresh'));
assert.equal(mapRequests.length, 1, 'offline return does not request a buffered frame');
map.receive(reply(draftRequest));
assert.equal(mapTable.hidden, true);
mapState.mapConnection.state = 'ready';
map.update(mapState);
const appliedRequest = mapRequests.at(-1);
assert.equal(appliedRequest.source, 'applied');
assert.equal(appliedRequest.offset, 0);
map.receive(reply(appliedRequest));
assert.equal(mapTable.hidden, false);
mapState.mapConnection.state = 'offline';
map.update(mapState);
map.receive(reply(appliedRequest));
assert.equal(mapTable.hidden, true, 'late applied reply cannot restore an offline frame');
const originalOpener = mapNode('draft-output-map-open');
mountMap();
mapEvents.cancel({preventDefault() {}});
assert.equal(mapDialog.open, false);
assert.notEqual(mapNode('draft-output-map-open'), originalOpener);
assert.equal(document.activeElement, mapNode('draft-output-map-open'));
assert.ok(mapRequests.every(command => command.op === 'preview_output' && command.device === 'strip'));
console.log('PASS: one map output, draft revision, offline draft, return and reconnect, stale replies, focus after remount');

const multiStrip = {...strip, leds: 25};
const requestPage = () => mapRequests.at(-1);
const rows = () => mapTable.tBodies[0].rows;
const position = row => row.cells.slice(0, 3).map(cell => cell.textContent);
const nextPage = mapNode('output-map-next');
const replyPage = (command, y) => reply(command, {
 preview: {
  device: command.device, label: 'Strip', width: 25, height: 6, total: multiStrip.leds,
  offset: command.offset,
  entries: Array.from({length: Math.min(24, multiStrip.leds - command.offset)}, (_, i) => ({
   led: command.offset + i, x: command.offset + i, y, color: 0xff0000,
  })),
 },
});

// A delayed second draft page must not survive the change to a new geometry.
{
 const state = {
  ...mapState, devices: [other, multiStrip], draftDevices: [other, multiStrip],
  mapConnection: {device: multiStrip.id, state: 'ready'},
 };
 const openDraft = () => {
  mountMap(state);
  mapNode('draft-output-map-open').onclick();
 };

 openDraft();
 const initial = requestPage();
 assert.equal(initial.offset, 0);
 assert.equal(initial.revision, '12');
 map.receive(replyPage(initial, 0));
 assert.equal(rows().length, 24);
 assert.equal(nextPage.disabled, false);
 nextPage.onclick();
 const pending = requestPage();
 assert.equal(pending.offset, 24);
 assert.equal(pending.revision, '12');

 state.draftMapRevision = '13';
 map.update(state);
 assert.equal(mapNode('output-map-refresh').disabled, true);
 map.receive(replyPage(pending, 0));
 assert.equal(mapTable.hidden, true, 'the obsolete second page stays hidden');
 assert.equal(rows().length, 24, 'a stale reply cannot replace the first-page rows');

 mapEvents.cancel({preventDefault() {}});
 openDraft();
 const reopened = requestPage();
 assert.equal(reopened.offset, 0);
 assert.equal(reopened.revision, '13');
 assert.notEqual(reopened.request, pending.request);
 map.receive(replyPage(pending, 0));
 assert.equal(mapTable.hidden, true, 'the stale page also stays hidden after reopening');
 map.receive(replyPage(reopened, 5));
 assert.equal(mapTable.hidden, false);
 assert.deepEqual(position(rows()[0]), [0, 0, 5]);

 nextPage.onclick();
 const secondPage = requestPage();
 assert.equal(secondPage.offset, 24);
 assert.equal(secondPage.revision, '13');
 map.receive(replyPage(secondPage, 5));
 assert.equal(mapTable.hidden, false);
 assert.equal(rows().length, 1);
 assert.deepEqual(position(rows()[0]), [24, 24, 5]);
 assert.equal(nextPage.disabled, true);
 mapEvents.cancel({preventDefault() {}});
 console.log('PASS: stale LED page at offset 24 is rejected, reopen loads revision 13 and new coordinates');
}

// An applied map must not accept page two from before a disconnect.
{
 const state = {
  ...mapState, devices: [other, multiStrip], draftDevices: [other, multiStrip],
  mapConnection: {device: multiStrip.id, state: 'ready'},
 };

 mountMap(state);
 mapNode('output-map-open').onclick();
 const initial = requestPage();
 assert.equal(initial.offset, 0);
 assert.equal(initial.source, 'applied');
 map.receive(replyPage(initial, 0));
 assert.equal(rows().length, 24);
 assert.equal(nextPage.disabled, false);
 nextPage.onclick();
 const pending = requestPage();
 assert.equal(pending.offset, 24);
 const stale = replyPage(pending, 0);

 const beforeDisconnect = mapRequests.length;
 state.mapConnection.state = 'offline';
 map.update(state);
 assert.equal(mapRequests.length, beforeDisconnect, 'offline must not request a frame');
 assert.equal(mapNode('output-map-status').textContent, 'Выход отключён.');
 map.receive(stale);
 assert.equal(mapTable.hidden, true, 'offline must reject the old second page');

 state.mapConnection.state = 'ready';
 map.update(state);
 assert.equal(mapRequests.length, beforeDisconnect + 1);
 const fresh = requestPage();
 assert.equal(fresh.device, pending.device);
 assert.equal(fresh.source, 'applied');
 assert.equal(fresh.offset, 0);
 assert.notEqual(fresh.request, pending.request);
 map.receive(stale);
 assert.equal(mapTable.hidden, true, 'the old second page stays hidden before the fresh frame');
 map.receive(replyPage(fresh, 5));
 assert.equal(mapTable.hidden, false);
 const firstRows = rows();
 assert.equal(firstRows.length, 24);
 assert.deepEqual(position(firstRows[0]), [0, 0, 5]);
 map.receive(stale);
 assert.equal(rows(), firstRows, 'the old second page cannot replace the fresh first page');

 nextPage.onclick();
 const second = requestPage();
 assert.equal(second.offset, 24);
 assert.notEqual(second.request, pending.request);
 map.receive(replyPage(second, 5));
 assert.equal(mapTable.hidden, false);
 assert.equal(rows().length, 1);
 assert.deepEqual(position(rows()[0]), [24, 24, 5]);
 assert.equal(nextPage.disabled, true);
 mapEvents.cancel({preventDefault() {}});
 console.log('PASS: applied LED map rejects old page after reconnect and displays fresh pages');
}

// Profiles can share a logical output ID while using different LED coordinates.
{
 const profileA = {
  ...mapState, profilePath: 'profile-a',
  mapConnection: {device: strip.id, state: 'ready'},
 };
 const profileB = {...profileA, profilePath: 'profile-b'};
 const withPosition = (command, x, y) => reply(command, {
  preview: {
   device: command.device, label: strip.id, width: 4, height: 6, total: 1, offset: 0,
   entries: [{led: 0, x, y, color: 0xff0000}],
  },
 });
 const refresh = mapNode('output-map-refresh');
 const tableBody = mapTable.tBodies[0];
 mountMap(profileA);
 mapNode('output-map-open').onclick();
 const pendingA = mapRequests.at(-1);
 assert.equal(pendingA.source, 'applied');
 assert.equal(pendingA.device, strip.id);
 const staleA = withPosition(pendingA, 0, 0);

 const beforeSwitch = mapRequests.length;
 map.update(profileB);
 assert.equal(mapDialog.open, true);
 assert.equal(mapRequests.length, beforeSwitch, 'switching profiles must not request from an invalidated dialog');
 assert.equal(refresh.disabled, true, 'profile path invalidates the map even when the output ID is unchanged');
 assert.equal(mapNode('output-map-back').disabled, true);
 assert.equal(mapNode('output-map-next').disabled, true);
 map.receive(staleA);
 assert.equal(mapTable.hidden, true, 'the old profile reply cannot render in the invalidated dialog');

 mapEvents.cancel({preventDefault() {}});
 mountMap(profileB);
 mapNode('output-map-open').onclick();
 const freshB = mapRequests.at(-1);
 assert.equal(freshB.device, pendingA.device);
 assert.equal(freshB.source, 'applied');
 assert.equal(freshB.offset, 0);
 assert.notEqual(freshB.request, pendingA.request);
 map.receive(staleA);
 assert.equal(mapTable.hidden, true, 'the old profile reply cannot render after reopening');
 map.receive(withPosition(freshB, 3, 5));
 assert.equal(mapTable.hidden, false);
 const freshRows = tableBody.rows;
 assert.equal(freshRows.length, 1);
 assert.deepEqual(freshRows[0].cells.slice(0, 3).map(cell => cell.textContent), [0, 3, 5]);
 map.receive(staleA);
 assert.equal(tableBody.rows, freshRows, 'the old profile reply cannot replace the fresh row');
 mapEvents.cancel({preventDefault() {}});
 console.log('PASS: applied LED map rejects old profile with the same output ID and shows fresh coordinates');
}

// Invalidating the map must move focus off the newly disabled Refresh button.
{
 const profileA = {
  ...mapState, profilePath: 'profile-a',
  mapConnection: {device: strip.id, state: 'ready'},
 };
 const profileB = {...profileA, profilePath: 'profile-b'};
 mountMap(profileA);
 mapNode('output-map-open').onclick();
 const refresh = mapNode('output-map-refresh');
 refresh.focus();
 assert.equal(mapDocument.activeElement, refresh);
 assert.equal(refresh.disabled, false);

 map.update(profileB);
 assert.equal(mapDialog.open, true);
 assert.equal(refresh.disabled, true);
 assert.equal(mapDocument.activeElement, mapNode('output-map-close'),
  'invalidated map must move focus from Refresh to Close');

 const targetA = mapNode('native-target');
 const targetB = new Node();
 targetB.after = targetA.after;
 mapNodes.set('native-target', targetB);
 mountMap(profileB);
 let cancelled = false;
 mapEvents.cancel({preventDefault() { cancelled = true; }});
 assert.equal(cancelled, true);
 assert.equal(mapDialog.open, false);
 assert.equal(mapDocument.activeElement, targetB,
  'Escape must focus the current target after the previous opener was invalidated');
 console.log('PASS: stale LED map moves focus to Close and Escape returns to the current target');
}
context.payload={kind:'status',state:{detail:'RGB: передано кадров 153'}};
vm.runInContext('window.prismestraReceive(payload)',context);
assert.equal(find('#native-runtime-detail').textContent,'RGB: передано кадров 153');
console.log('PASS: selected output diagnostics are escaped and update from runtime status messages');

// Audit regression: selecting B must preserve the unsaved draft of A until the user decides.
const entryA={id:'scene-a',name:'A',scene:{...scene,colors:[0x112233]}};
const entryB={id:'scene-b',name:'B',scene:{...scene,colors:[0x445566]}};
const draftState={...initial,editor:null,draftScene:null,library:[entryA,entryB]};
const evaluate=expression=>vm.runInContext(expression,context);
function restoreDraft(snapshot){
 context.payload={kind:'snapshot',state:structuredClone(snapshot)};
 evaluate('draft=null;view="library";window.prismestraReceive(payload)');
}
function selectScene(id){
 events.click({target:{closest:()=>({dataset:{edit:id},disabled:false,hasAttribute:()=>true})}});
}
{
 const canvasPlacement={width:10,height:10,devicePreview:true,objects:[
  {id:'b',label:'RGB',bounds:[5,5,7,5]},{id:'a',label:'RGB',bounds:[1,1,3,1]}
 ]};
 const effects=[{id:'noise_map',name:'Шум',perDevice:true},{id:'breathing',name:'Дыхание',perDevice:true},
  {id:'audio_level',name:'Музыка',perDevice:false,audio:true}];
 const active={...scene,noise_palette:'rainbow'};
 const base={...draftState,scene:active,canvasPlacement,sceneDeviceLooks:true,effects,draftMapRevision:'7',
  draftScene:active,editor:{page:'devices',dirty:false}};
 const update=(id,value)=>events.change({target:Object.assign(new Node(),{id,value})});
 const click=action=>events.click({target:{closest:()=>({dataset:{action},hasAttribute:()=>false})}});
 restoreDraft(base);
 evaluate('view="editor";placementOpen=true;placementSelection="b";render()');
 assert.match(evaluate('renderDeviceLookPanel(placementDevices())'),/Вид устройства/);
 assert.match(evaluate('renderPlacementPicker(placementDevices())'),/value="b" selected>RGB · 2/);
 assert.doesNotMatch(evaluate('renderDeviceLook()'),/value="audio_level"/);
 update('device-look-effect','audio_level');
 assert.equal(evaluate('draft.device_looks'),undefined);
 click('device-look-custom-colors');
 events.input({target:Object.assign(new Node(),{dataset:{deviceLookColor:'0'},value:'#007700'})});
 update('placement-picker','a');
 click('device-look-custom-colors');
 events.input({target:Object.assign(new Node(),{dataset:{deviceLookColor:'0'},value:'#a12211'})});
 update('device-look-effect','breathing');
 evaluate('flushPreview()');
 const preview=commands.findLast(command=>command.op==='preview_scene');
 assert.deepEqual(Object.keys(preview.scene.device_looks),['a','b']);
 assert.deepEqual(Object.keys(preview.scene.device_looks.a),['effect','colors']);
 assert.deepEqual(preview.scene.device_looks,{
  a:{effect:'breathing',colors:[0xa12211,0x00ff00]},b:{colors:[0x007700,0x00ff00]}
 });
 assert.deepEqual(preview.scene.colors,active.colors,'device palettes never edit the shared scene');
 assert.equal(evaluate('state.scene.device_looks'),undefined);
 evaluate('saveDraft("RGB by device")');
 const save=commands.at(-1);
 assert.equal(save.op,'save_scene');
 assert.equal(save.id,null);
 assert.deepEqual(save.scene,preview.scene,'the same full scene is saved');
 const nativeScene=Object.fromEntries(Object.entries(save.scene).sort(([a],[b])=>a.localeCompare(b)));
 nativeScene.device_looks={
  b:{colors:[...save.scene.device_looks.b.colors]},
  a:{colors:[...save.scene.device_looks.a.colors],effect:'breathing'}
 };
 assert.notEqual(JSON.stringify(nativeScene),JSON.stringify(save.scene));
 assert.deepEqual(nativeScene,save.scene);
 const saved={id:'device-look',name:'RGB by device',scene:nativeScene};
 receiveDeviceState('snapshot',{...base,library:[{...saved,id:entryA.id},entryB]});
 assert.equal(evaluate('!!savedSceneRequest'),true,'a pre-existing entry cannot acknowledge a new copy');
 const wrongPalette={...nativeScene,device_looks:{...nativeScene.device_looks,
  a:{...nativeScene.device_looks.a,colors:[...nativeScene.device_looks.a.colors].reverse()}}};
 receiveDeviceState('snapshot',{...base,library:[...base.library,{...saved,scene:wrongPalette}]});
 assert.equal(evaluate('!!savedSceneRequest'),true,'palette array order is significant');
 receiveDeviceState('snapshot',{...base,library:[...base.library,saved]});
 assert.equal(evaluate('busy()'),false,'a native snapshot with reordered object keys acknowledges the save');
 assert.equal(evaluate('selectedId'),saved.id);
 assert.equal(evaluate('unsavedDraft()'),false,'matching acknowledgement settles the draft');
 assert.equal(commands.filter(command=>command.op==='save_scene'&&command.name===saved.name).length,1);
 evaluate('changeView("library")');
 selectScene(entryB.id);
 assert.equal(evaluate('view'), 'editor');
 assert.equal(evaluate('selectedId'),entryB.id);
 assert.equal(find('#draft-switch').open??false,false);
 evaluate('changeView("library")');
 selectScene(saved.id);
 assert.equal(evaluate('selectedId'),saved.id);
 evaluate('placementOpen=true;placementSelection="a";render()');
 assert.match(evaluate('renderDeviceLook()'),/value="breathing" selected/);
 assert.match(evaluate('renderDeviceLook()'),/value="#a12211"/);
 evaluate('applyEditorScene()');
 const apply=commands.at(-1);
 assert.equal(apply.op,'apply_scene');
 assert.deepEqual(apply.scene,save.scene);
 evaluate(`window.prismestraReceive({kind:"scene_activation",request:${apply.request},status:"applied",output:"active_rgb"})`);
 receiveDeviceState('snapshot',{...base,scene:apply.scene,library:[...base.library,saved]});
 evaluate('placementOpen=true;placementSelection="a";render()');
 assert.equal(evaluate('changed()'),false);
 click('device-look-inherit-colors');
 assert.deepEqual(JSON.parse(evaluate('JSON.stringify(draft.device_looks.a)')),{effect:'breathing'});
 click('device-look-reset');
 assert.equal(evaluate('Object.hasOwn(draft.device_looks,"a")'),false);
 update('placement-picker','b');
 click('device-look-reset');
 assert.equal(evaluate('Object.hasOwn(draft,"device_looks")'),false);
 evaluate('placementOpen=false;syncPlacementPreview()');
 restoreDraft(draftState);
}
console.log('PASS: per-device scene effects and colors inherit, save, reopen and apply through the existing scene IPC');

restoreDraft(draftState);
selectScene(entryA.id);
evaluate('draft.colors[0]=0xaabbcc;editDraft();flushPreview();changeView("library")');
assert.deepEqual(commands.at(-1),{op:'editor_preview_visible',visible:false});
const draftA=commands.at(-2);
assert.equal(draftA.origin.id,entryA.id);
assert.equal(draftA.origin.scene.colors[0],0x112233);
const beforeSwitch=commands.length;
selectScene(entryB.id);
assert.equal(find('#draft-switch').open,true);
assert.equal(commands.length,beforeSwitch);
assert.equal(evaluate('draft.colors[0]'),0xaabbcc);
find('#draft-stay').onclick();
assert.equal(evaluate('view'),'editor');
assert.equal(evaluate('draft.colors[0]'),0xaabbcc);
evaluate('changeView("library")');
selectScene(entryA.id);
assert.equal(find('#draft-switch').open,false,'reopening A resumes its draft');
assert.equal(evaluate('draft.colors[0]'),0xaabbcc);

// Even if the same edits were applied live, they are still unsaved in the library.
context.payload={kind:'status',state:{scene:draftA.scene,pending:false}};
evaluate('window.prismestraReceive(payload);changeView("library")');
selectScene(entryB.id);
find('#draft-save').onclick();
assert.equal(commands.at(-1).op,'save_scene');
assert.equal(commands.at(-1).id,entryA.id);
assert.equal(commands.at(-1).scene.colors[0],0xaabbcc);
evaluate('window.prismestraReceive({kind:"status",state:{pending:false}})');
assert.equal(evaluate('busy()'),true,'periodic output status does not acknowledge saving');
context.payload={kind:'snapshot',state:{...draftState,scene:draftA.scene}};
evaluate('window.prismestraReceive(payload)');
assert.equal(evaluate('busy()'),true,'an unrelated snapshot without the saved entry does not unlock the switch');
evaluate('window.prismestraReceive({kind:"draft_error",message:"Could not autosave preview"})');
assert.equal(evaluate('busy()'),true,'preview autosave errors do not cancel the pending catalog save');
assert.equal(evaluate('selectedId'),entryA.id);
evaluate('window.prismestraReceive({kind:"error",message:"Cannot write catalog"})');
assert.equal(evaluate('selectedId'),entryA.id);
assert.equal(evaluate('draft.colors[0]'),0xaabbcc);
selectScene(entryB.id);
find('#draft-save').onclick();
context.payload={kind:'snapshot',state:{...draftState,library:[{...entryA,scene:draftA.scene},entryB]}};
evaluate('window.prismestraReceive(payload)');
assert.equal(evaluate('selectedId'),entryB.id);
assert.equal(commands.at(-1).op,'preview_scene');
assert.equal(commands.at(-1).origin.id,entryB.id);
assert.ok(!commands.slice(beforeSwitch).some(command=>command.op==='apply_scene'));

restoreDraft({...draftState,draftScene:draftA.scene,draftOrigin:draftA.origin});
assert.equal(evaluate('draftName'),'A');
assert.equal(evaluate('selectedId'),entryA.id);
selectScene(entryB.id);
find('#draft-discard').onclick();
assert.equal(evaluate('selectedId'),entryB.id);
assert.equal(commands.at(-1).scene.colors[0],0x445566);

restoreDraft({...draftState,draftScene:draftA.scene});
assert.equal(evaluate('draftName'),'Восстановленный черновик');
selectScene(entryB.id);
find('#draft-save').onclick();
assert.equal(find('#name-dialog').open,true);
find('#scene-name').value='Recovered';
find('#name-form').onsubmit({preventDefault(){}});
assert.equal(commands.at(-1).id,null,'legacy draft saves as a new entry');
assert.equal(evaluate('draft.colors[0]'),0xaabbcc);
context.payload={kind:'snapshot',state:{...draftState,library:[entryA,entryB,{id:'restored',name:'Recovered',scene:draftA.scene}]}};
evaluate('window.prismestraReceive(payload)');
assert.equal(evaluate('selectedId'),entryB.id);

{
 const ready={...draftState,scene:entryB.scene,activeSceneId:entryB.id,draftScene:entryA.scene,draftOrigin:entryA};
 const openActive=()=>find('#open-active').onclick();
 restoreDraft(ready);
 openActive();
 assert.equal(evaluate('selectedId'),entryB.id);
 evaluate('changeView("library")');
 restoreDraft({...ready,draftScene:draftA.scene,draftOrigin:draftA.origin});
 const before=commands.length;
 openActive();
 assert.equal(find('#draft-switch').open,true);
 assert.equal(commands.length,before);
 find('#draft-stay').onclick();
 assert.equal(evaluate('draft.colors[0]'),0xaabbcc);
 evaluate('changeView("library")');
 openActive();
 find('#draft-save').onclick();
 assert.equal(commands.at(-1).op,'save_scene');
 assert.equal(commands.at(-1).id,entryA.id);
 context.payload={kind:'snapshot',state:{...ready,library:[{...entryA,scene:draftA.scene},entryB]}};
 evaluate('window.prismestraReceive(payload)');
 assert.equal(evaluate('selectedId'),entryB.id);
 assert.ok(!commands.slice(before).some(command=>command.op==='apply_scene'));

 // Active brightness can differ from the saved copy without turning opening into a write.
 restoreDraft({...ready,scene:{...entryB.scene,brightness:17}});
 openActive();
 assert.equal(evaluate('draft.brightness'),17);
 assert.equal(evaluate('draftDisplayName'),'B');
 assert.equal(evaluate('selectedId'),null);
 assert.equal(evaluate('unsavedDraft()'),false);
}
console.log('PASS: footer opens the applied scene, protects another draft, and shows its current brightness');

restoreDraft({...draftState,draftScene:draftA.scene,draftOrigin:draftA.origin,library:[{...entryA,name:'Reused ID'},entryB]});
assert.equal(evaluate('selectedId'),null,'reused source ID does not silently reattach');
assert.equal(evaluate('draftName'),'A');
assert.equal(evaluate('draft.colors[0]'),0xaabbcc);
evaluate('window.prismestraReceive({kind:"flush",id:93})');
assert.equal(commands.at(-1).origin.id,null);
assert.equal(commands.at(-1).origin.name,'A');
console.log('PASS: scene draft guard, all three choices, acknowledged save and error recovery, named/legacy restore, stale source detachment');

const navFixture = (devices = [], extra = {}) => ({
 ...structuredClone(initial), devices, draftDevices: devices, deviceCandidates: [],
 schedule: {enabled: false, paused: false}, ...extra,
});
const navHas = page => find('nav').innerHTML.includes(`data-view="${page}"`);
const viewNow = () => vm.runInContext('view', context);
const openView = page => vm.runInContext('changeView('+JSON.stringify(page)+')', context);
const navLcd = {id: 'lcd', label: 'LCD', role: 'lcd', enabled: true, leds: 0};
const navAmbient = {id: 'ambient', label: 'Screen strip', role: 'ambient', enabled: false, leds: 10};
vm.runInContext('window.prismestraReceive({kind:"close_cancelled"})', context);
vm.runInContext('formStages.clear();view="library";pendingView=null', context);
receiveDeviceState('snapshot', navFixture([], {deviceCandidates: [navLcd, navAmbient]}));
assert.ok(navHas('devices') && navHas('settings'));
assert.ok(['lcd','ambient','connections','temperatures','sources','schedule'].every(page => !navHas(page)));
const beforeHiddenOutput = commands.length;
openView('lcd');
assert.equal(commands.length, beforeHiddenOutput, 'Unapplied discovery does not open the LCD editor');
openView('devices');
receiveDeviceState('snapshot', navFixture([], {editor: {page:'devices',index:0,targets:[],fields:[],dirty:false}, nativeAux:{
 page:'devices',fields:[{id:714,label:'Семейство',kind:'select',enabled:true,value:'lcd',choices:[]}],actions:[],notes:[],
}}));
assert.ok(mainMarkup.includes('data-action="focus-device-setup"'));
assert.ok(mainMarkup.includes('data-view="connections"'));
openView('connections');
assert.deepEqual(commands.at(-1), {op:'page',page:'connections'});
receiveDeviceState('snapshot', navFixture([navLcd, navAmbient], {deviceActivity:{labels:{lcd:'Нет связи'}}}));
assert.ok(navHas('lcd') && navHas('ambient'), 'Configured disabled and unreachable outputs stay discoverable');
openView('lcd');
receiveDeviceState('snapshot', navFixture([navLcd, navAmbient], {editor:{page:'lcd',index:0,targets:['LCD'],fields:[],dirty:false}}));
assert.equal(viewNow(), 'lcd');
assert.ok(mainMarkup.includes('Проверить подключение') && mainMarkup.includes('Температуры'));
receiveDeviceState('snapshot', navFixture([navAmbient], {pending:true}));
assert.equal(viewNow(), 'lcd', 'Wait for configuration to settle before leaving the page');
receiveDeviceState('status', {pending:false});
assert.deepEqual(commands.at(-1), {op:'page',page:'devices'});
assert.equal(viewNow(), 'devices');
assert.ok(!navHas('lcd') && navHas('ambient'));
receiveDeviceState('snapshot', navFixture([navAmbient], {schedule:{enabled:true,paused:true}}));
openView('settings');
assert.deepEqual(commands.at(-1), {op:'page',page:'settings'});
receiveDeviceState('snapshot', navFixture([navAmbient], {schedule:{enabled:true,paused:true}}));
assert.ok(mainMarkup.includes('Диагностика') && mainMarkup.includes('Расписание на паузе'));
openView('schedule');
assert.deepEqual(commands.at(-1), {op:'page',page:'schedule'});
assert.ok(find('nav').innerHTML.includes('data-view="settings" class="active"'));
console.log('PASS: hidden output links, discovery access, configured offline routes, removal fallback, settings and schedule');

{
 const timers=new Map(), stubSet=context.setTimeout, stubClear=context.clearTimeout;
 let timerId=0, clock=Date.parse('2026-12-03T01:59:40+03:00');
 context.Date=class extends Date {static now(){return clock;}};
 context.setTimeout=(fn,delay)=>{timers.set(++timerId,{fn,delay});return timerId;};
 context.clearTimeout=id=>timers.delete(id);
 const run=delay=>{
  const [id,{fn}]=[...timers].find(([,timer])=>timer.delay===delay);
  timers.delete(id);fn();
 };
 const form={page:'schedule',dirty:true,notes:[],fields:[
  {id:403,label:'Primary lighting',kind:'text',value:'10:00',enabled:true,choices:[]},
 ],actions:[{id:407,label:'Apply',enabled:true}]};
 const base={...initial,profileRevision:'schedule-fixture',schedulePreview:true,groups:{pc:true,door:true},nativeForm:form};
 vm.runInContext('view="schedule";pendingView=null;sceneActivation=null;pendingProfileFile=null;formStages.clear()',context);
 receiveDeviceState('snapshot',base);
 assert.match(mainMarkup,/id="schedule-impact"/);
 assert.equal(find('#footer-apply').disabled,true);
 run(150);
 const old=commands.at(-1);
 assert.equal(old.op,'preview_schedule');
 assert.deepEqual(old.fields,[]);
 const time=find('#native-field-0');
 time.value='10:15';events.input({target:time});
 run(150);
 const current=commands.at(-1);
 assert.deepEqual(current,{op:'preview_schedule',request:old.request+1,profileRevision:'schedule-fixture',fields:[{id:403,value:'10:15'}]});
 const reply=(request,profileRevision='schedule-fixture',immediate=[{group:'pc',on:false},{group:'door',on:false}])=>{
  context.payload={kind:'schedule_preview',status:'ok',request,profileRevision,immediate,next:{timeLocal:'10:15',timezone:'Europe/Moscow',changes:[{group:'pc',on:true}]}};
  vm.runInContext('window.prismestraReceive(payload)',context);
 };
 reply(old.request);reply(current.request,'other-profile');
 assert.equal(find('#schedule-impact-now').textContent,'');
 reply(current.request);
 assert.match(find('#schedule-impact-now').textContent,/выключатся основной и дополнительный свет/);
 assert.match(find('#schedule-impact-next').textContent,/10:15 \(Europe\/Moscow\)/);
 assert.equal(find('#footer-apply').disabled,false);
 const beforeBoundary=commands.length;
 clock+=80_000;
 find('#footer-apply').onclick();
 assert.equal(commands.length,beforeBoundary,'a click after a clock jump only starts a new forecast');
 assert.equal(find('#schedule-impact-next').textContent,'');
 run(150);
 const refreshed=commands.at(-1);
 assert.equal(refreshed.op,'preview_schedule');
 reply(current.request);
 assert.equal(find('#footer-apply').disabled,true);
 reply(refreshed.request);
 assert.equal(find('#footer-apply').disabled,false);
 time.value='10:30';events.input({target:time});
 assert.equal(find('#schedule-impact-now').textContent,'');
 run(150);run(4000);
 reply(commands.at(-1).request);
 assert.match(find('#schedule-impact-status').textContent,/недоступен/);
 assert.equal(find('#footer-apply').disabled,false,'a missing preview never prevents an ordinary Apply');
 find('#footer-apply').onclick();
 assert.equal(commands.at(-1).op,'native_action');
 assert.equal(commands.at(-1).id,407);
 assert.deepEqual(commands.at(-1).fields,[{id:403,value:'10:30'}]);
 receiveDeviceState('snapshot',{...base,nativeForm:{...form,dirty:false}});
 assert.equal(find('#schedule-impact').hidden,true);
 context.setTimeout=stubSet;context.clearTimeout=stubClear;delete context.Date;
}
console.log('PASS: schedule forecast correlates staged fields, ignores old replies and restores ordinary Apply if the preview times out');

{
 vm.runInContext('formStages.clear();view="library";pendingView=null',context);
 const lcdOnly=navFixture([navLcd]);
 receiveDeviceState('snapshot',lcdOnly);
 assert.match(mainMarkup,/В профиле только LCD.*отдельно от RGB-сцен/);
 assert.match(mainMarkup,/<button class="button primary" data-view="lcd">Настроить LCD<\/button>/);
 openView('lcd');
 assert.deepEqual(commands.at(-1),{op:'page',page:'lcd'});
 receiveDeviceState('snapshot',navFixture([navLcd],{editor:{page:'lcd',index:0,targets:['LCD'],fields:[],dirty:false}}));
 assert.equal(viewNow(),'lcd');
 openView('library');
 receiveDeviceState('snapshot',navFixture([navLcd,navAmbient]));
 assert.doesNotMatch(mainMarkup,/В профиле только LCD|data-view="lcd">Настроить LCD/);
 console.log('PASS: an LCD-only profile offers its settings from the startup library');
}

vm.runInContext('formStages.clear();view="devices";pendingView=null', context);
receiveDeviceState('snapshot', navFixture([], {status:'Ищу поддерживаемые устройства…'}));
assert.ok(find('#player-status').textContent.includes('Ищу поддерживаемые устройства'));
assert.ok(navHas('devices') && !navHas('lcd') && !navHas('ambient'));
receiveDeviceState('status', {status:'Автопоиск завершён'});
assert.ok(!navHas('lcd') && !navHas('ambient'));
for (const output of [navLcd, navAmbient]) {
 const role=output.role;
 const editorFor = (id, index=0) => ({
  page:role,index,deviceId:id,targets:['Same label','Same label'],
  fields:[{key:'label',label:'Label',value:'Original',choices:[]}],dirty:false,
 });
 receiveDeviceState('snapshot', navFixture([output]));
 openView(role);
 receiveDeviceState('snapshot', navFixture([output], {editor:editorFor(output.id)}));
 const editing=find('#field-0');
 editing.value='Keep this input';
 events.input({target:editing});
 receiveDeviceState('status', {deviceActivity:{labels:{[output.id]:'Недоступно'}}});
 assert.equal(find('#field-0').value,'Keep this input','Transport loss keeps the active form');
 assert.ok(navHas(role));
 const replacement={...output,id:output.id+'-other'};
 events.compositionstart({});
 receiveDeviceState('snapshot', navFixture([replacement], {editor:editorFor(replacement.id)}));
 editing.value='Keep this composed input';
 events.input({target:editing});
 events.compositionend({});
 while(rafQueue.length)rafQueue.shift()();
 assert.ok(mainMarkup.includes('Незавершённый ввод сохранён'));
 assert.ok(!mainMarkup.includes('id="field-0"'),'Do not offer replacement fields while the original input is retained');
 const beforeRepair=commands.length;
 vm.runInContext('send({op:"apply_fields"},true)',context);
 assert.equal(commands.length,beforeRepair,'Pending fields cannot be sent to a replacement at the same index');
 receiveDeviceState('snapshot', navFixture([replacement,output], {editor:editorFor(output.id,1)}));
 assert.equal(find('#field-0').value,'Keep this composed input','Original ID restores input after a reorder');
 receiveDeviceState('snapshot', navFixture([], {editor:null}));
 assert.equal(viewNow(),role,'Explicit removal cannot navigate away from unsaved input');
 assert.ok(!navHas(role));
 vm.runInContext('discardPageFields()',context);
 assert.equal(viewNow(),'devices','Explicit discard lets the normal empty-page fallback run');
 receiveDeviceState('snapshot',navFixture([]));
}
console.log('PASS: startup waiting, detached output input, no wrong-target mutation, reconnect and explicit discard');

vm.runInContext('formStages.clear();view="settings";pendingView=null',context);
const settingsState = navFixture();
receiveDeviceState('snapshot',settingsState);
const scheduleOpener = new Node();
scheduleOpener.dataset.view = 'schedule';
scheduleOpener.closest = selector => selector === '.settings-links' ? new Node() : null;
const scheduleLink = find('#main .settings-links [data-view="schedule"]');
const scheduleForm = {...settingsState,nativeForm:{page:'schedule',fields:[],actions:[],notes:[]}};
const returnFromSchedule = () => {
 events.click({target:{closest:()=>scheduleOpener}});
 receiveDeviceState('snapshot',scheduleForm);
 openView('settings');
 assert.equal(viewNow(),'settings');
 assert.notEqual(document.activeElement,scheduleLink,'Wait for the Settings snapshot before restoring focus');
};
returnFromSchedule();
document.activeElement=find('#main h1');
receiveDeviceState('status',{pending:false});
assert.notEqual(document.activeElement,scheduleLink);
receiveDeviceState('snapshot',settingsState);
assert.equal(document.activeElement,scheduleLink,'Restore the initiating Settings link after acknowledgement');
returnFromSchedule();
const appearanceButton=find('#appearance-toggle');
appearanceButton.id='appearance-toggle';
document.activeElement=appearanceButton;
receiveDeviceState('snapshot',settingsState);
assert.equal(document.activeElement,appearanceButton,'An asynchronous return does not steal focus moved by the user');
console.log('PASS: Settings return focus waits for acknowledgement and respects user focus');

// The provider catalog drives all scene labels and remains practical for a large effect list.
{
 const metadata=[{id:'noise_map',name:'Карта шума'},{id:'breathing',name:'Дыхание'},
  ...Array.from({length:78},(_,i)=>({id:'extra_'+i,name:'Движение '+i}))];
 metadata.at(-1).name='Край <света>';
 const extraScene={...scene,effect:metadata.at(-1).id};
 vm.runInContext('view="library";draft=null;search="";libraryEffect=""',context);
 receiveDeviceState('snapshot',{...initial,scene:extraScene,effects:metadata,
  library:[{id:'extra',name:'Край',scene:extraScene},{id:'noise',name:'Шум',scene}]});
 assert.equal(find('#player-name').textContent,'Край <света>');
 assert.equal(vm.runInContext('effects.extra_77',context),'Край <света>','the portable scene dialog reads the same labels');
 assert.match(mainMarkup,/<option value="extra_77"[^>]*>Край &lt;света&gt;<\/option>/);
 assert.doesNotMatch(mainMarkup,/<option value="breathing"/,'library filter only lists effects present in its scenes');
 events.change({target:{id:'library-effect',value:'extra_77'}});
 assert.match(mainMarkup,/data-edit="extra"/);
 assert.doesNotMatch(mainMarkup,/data-edit="noise"/);

 vm.runInContext('view="editor";draft.speed=1;render()',context);
 assert.match(mainMarkup,/<label for="scene-effect">Эффект<\/label>/);
 const effectOptions=Array.from(mainMarkup.matchAll(/<option value="((?:noise_map|breathing|extra_\d+))"/g),match=>match[1]);
 assert.deepEqual(effectOptions,metadata.map(effect=>effect.id));
 const select=find('#scene-effect'),advanced=find('#advanced-scene');
 select.id='scene-effect';select.value='breathing';select.focus();advanced.open=true;
 const previousMarkup=mainMarkup,beforeChoice=commands.length;
 events.change({target:select});
 assert.equal(mainMarkup,previousMarkup,'selection leaves the native picker and stage mounted');
 assert.equal(document.activeElement,select);
 assert.equal(commands.length,beforeChoice,'changing the effect is a draft edit');
 assert.equal(vm.runInContext('draft.speed',context),10,'the effect-specific speed limit applies');
 const parameters=find('#scene-effect-parameters').innerHTML;
 assert.match(parameters,/<details id="advanced-scene" open>/);
 assert.doesNotMatch(parameters,/data-param="noise.frequency"/);
 vm.runInContext('flushPreview()',context);
 assert.equal(commands.at(-1).op,'preview_scene');
 assert.equal(commands.at(-1).scene.effect,'breathing');
 assert.equal(vm.runInContext('state.scene.effect',context),'extra_77');
}
console.log('PASS: 80 effect choices in provider order, shared escaped labels and filtering, focused draft-only effect preview');

{
 const camera={...scene,effect:'camera_color'};
 const effects=[{id:'camera_color',name:'Цвет камеры',reactive:'camera',directColor:true}];
 vm.runInContext('view="editor";draft=null',context);
 const before=commands.filter(command=>command.op==='apply_scene').length;
 receiveDeviceState('snapshot',{...initial,scene:camera,draftScene:null,effects,native:true,captureAuthorized:false});
 assert.equal(find('#footer-apply').disabled,false,'a restored effect can be applied without editing it');
 assert.equal(commands.filter(command=>command.op==='apply_scene').length,before,'restore cannot apply the input');
 find('#footer-apply').onclick();
 assert.equal(commands.at(-1).op,'apply_scene');
 assert.equal(commands.at(-1).scene.effect,'camera_color');
 const request=commands.at(-1).request;
 assert.ok(Number.isInteger(request));
 receiveDeviceState('snapshot',{...initial,scene:camera,draftScene:null,effects,native:true,captureAuthorized:true});
 const status=find('.scene-status');
 assert.equal(status.textContent,'Применяем сцену…','a snapshot alone does not confirm the requested Apply');
 const reply=request=>vm.runInContext(
  'window.prismestraReceive('+JSON.stringify({kind:'scene_activation',request,status:'applied',output:'no_active_rgb'})+')',context);
 reply(request+1);
 assert.equal(status.textContent,'Применяем сцену…','stale scene replies do not confirm Apply');
 reply(request);
 assert.equal(status.textContent,'Сцена применена. Нет активных RGB-выходов.');
 assert.equal(find('#footer-apply').disabled,true,'an applied unchanged scene needs no second click');
}
console.log('PASS: restored capture is inert and can be explicitly applied without editing the effect');

{
 const current={...scene,effect:'breathing',brightness:68};
 const original={...initial,scene:current,draftScene:null,library:[],profileRevision:'scene-check-profile'};
 vm.runInContext('view="editor";draft=null;pendingView=null;sceneActivation=null;editorSceneResult=null',context);
 receiveDeviceState('snapshot',original);
 const status=find('.scene-status'),check=find('#editor-output-devices'),back=find('#return-editor-output-draft');
 const click=action=>events.click({target:{closest:()=>({dataset:{action},hasAttribute:()=>true})}});
 const reply=(request,result,details)=>vm.runInContext(
  'window.prismestraReceive('+JSON.stringify({kind:'scene_activation',request,status:result,...details})+')',context);
 vm.runInContext('draft.brightness=71',context);
 find('#footer-apply').onclick();
 const rejected=commands.at(-1);
 assert.equal(rejected.op,'apply_scene');
 reply(rejected.request,'failed',{message:'Выбранный профиль изменился.'});
 assert.equal(status.textContent,'Не удалось применить сцену. Выбранный профиль изменился.');
 assert.equal(check.hidden,true);
 assert.equal(vm.runInContext('draft.brightness',context),71);
 find('#footer-apply').onclick();
 const applied=commands.at(-1);
 reply(rejected.request,'applied',{output:'no_active_rgb'});
 assert.equal(check.hidden,true);
 reply(applied.request,'applied',{output:'no_active_rgb'});
 assert.equal(check.hidden,false);
 // Match the source again to exercise the normally auto-following Current scene.
 vm.runInContext('setDraftOrigin({id:null,name:null,scene:draft})',context);
 const beforeCheck=commands.length;
 click('check-editor-outputs');
 assert.equal(viewNow(),'devices');
 assert.equal(commands.at(-1).op,'page');
 assert.equal(commands.at(-1).page,'devices');
 receiveDeviceState('snapshot',{...original,editor:{page:'devices',fields:[],targets:[],index:0,dirty:false}});
 receiveDeviceState('status',{scene:{...current,brightness:22}});
 assert.equal(back.hidden,false);
 click('return-editor-output-draft');
 assert.equal(viewNow(),'editor');
 assert.equal(vm.runInContext('draft.brightness',context),71);
 assert.equal(document.activeElement,check);
 assert.ok(commands.slice(beforeCheck).every(command=>['page','preview_scene','editor_preview_visible'].includes(command.op)));
 receiveDeviceState('snapshot',{...original,profileRevision:'other-profile'});
 assert.equal(check.hidden,true);
}
console.log('PASS: editor scene rejection, matching no-output acknowledgement and exact draft return without writes');

{
 const entry={id:'night',name:'Ночная',scene:{...scene,brightness:37},preview:{width:1,height:1,colors:[0x123456]}};
 const libraryState={...initial,draftScene:null,library:[entry]};
 vm.runInContext('view="library";draft=null;search="";libraryEffect=""',context);
 receiveDeviceState('snapshot',libraryState);
 assert.match(mainMarkup,/<button[^>]+data-apply="night"[^>]*>Применить сцену<\/button>/);
 assert.match(mainMarkup,/data-preview="night"/);
 assert.match(mainMarkup,/data-edit="night"/);
 const click=(key)=>events.click({target:{closest:()=>({
  dataset:{[key]:'night'},hasAttribute:name=>name==='data-mutation'&&key!=='preview',
 })}});
 const status=find('#scene-activation-night');
 const devices=find('#scene-devices-night');
 const before=commands.length;
 click('preview');
 assert.equal(viewNow(),'editor','artwork opens the scene editor');
 assert.equal(vm.runInContext('selectedId',context),entry.id);
 assert.ok(commands.slice(before).every(command=>['preview_scene','editor_preview_visible'].includes(command.op)));
 vm.runInContext("draft.brightness=65;changeView('library')",context);
 click('apply');click('apply');
 const apply=commands.at(-1);
 assert.deepEqual(apply,{op:'apply_scene',id:'night',scene:entry.scene,request:apply.request});
 assert.deepEqual(commands.slice(before).filter(command=>command.op==='apply_scene'),[apply]);
 assert.match(status.textContent,/Применяем/);
 assert.equal(devices.hidden,true);
 receiveDeviceState('snapshot',{...libraryState,scene:entry.scene});
 receiveDeviceState('status',{scene:entry.scene,pending:false});
 assert.match(status.textContent,/Применяем/,'snapshots and unrelated status cannot confirm even the same scene');
 const reply=(request,result,details)=>vm.runInContext(
  'window.prismestraReceive('+JSON.stringify({kind:'scene_activation',request,status:result,...details})+')',context);
 reply(apply.request+1,'applied',{output:'active_rgb'});
 assert.match(status.textContent,/Применяем/);
 reply(apply.request,'failed',{message:'Устройство недоступно.'});
 assert.match(status.textContent,/Не удалось применить.*Устройство недоступно/);
 assert.equal(devices.hidden,true);
 click('apply');
 const second=commands.at(-1);
 assert.notEqual(second.request,apply.request);
 vm.runInContext('window.prismestraReceive({kind:"error",message:"Ошибка другой команды"})',context);
 assert.equal(find('#native-error').hidden,false);
 assert.match(find('#native-error').innerHTML,/Ошибка другой команды/);
 assert.match(status.textContent,/Применяем/,'an unrelated error cannot settle the activation');
 click('apply');
 assert.equal(commands.at(-1),second,'an unrelated error cannot unlock another activation');
 reply(apply.request,'applied',{output:'active_rgb'});
 assert.match(status.textContent,/Применяем/);
 reply(second.request,'applied',{output:'no_active_rgb'});
 assert.equal(status.textContent,'Сцена «Ночная» применена. Нет активных RGB-выходов для этой сцены.');
 assert.equal(find('#native-error').hidden,false,'the scene result does not dismiss the unrelated error');
 assert.equal(devices.hidden,false);
 click('apply');
 reply(commands.at(-1).request,'applied',{output:'active_rgb'});
 assert.equal(status.textContent,'Сцена «Ночная» применена.');
 receiveDeviceState('status',{native:false});
 assert.equal(devices.hidden,true,'hardware status is not offered in preview');
 click('apply');
 reply(commands.at(-1).request,'applied',{output:'preview_only'});
 assert.equal(status.textContent,'Сцена «Ночная» применена. Режим предпросмотра.');
 assert.equal(viewNow(),'library');
 assert.equal(vm.runInContext('draft.brightness',context),65,'activation does not replace the editor draft');
}
console.log('PASS: scene activation survives an unrelated error, ignores stale replies, and settles only on matching rejection or success');

{
 const soft={...scene,effect:'noise',brightness:54};
 const breathing={...scene,effect:'breathing',brightness:68};
 const active={...initial,scene:soft,activeSceneId:'soft',profileRevision:'scene-ack-profile',
  lastSceneApplyRequest:0,library:[
   {id:'soft',name:'Soft light',scene:soft},{id:'breathing',name:'Breathing',scene:breathing},
  ]};
 vm.runInContext('view="library";draft=null;sceneActivation=null;previewQueued=false;pendingView=null',context);
 receiveDeviceState('snapshot',active);
 const clickApply=id=>events.click({target:{closest:()=>({dataset:{apply:id},hasAttribute:()=>true})}});
 const reply=request=>vm.runInContext(
  'window.prismestraReceive('+JSON.stringify({kind:'scene_activation',request,status:'applied',output:'active_rgb'})+')',context);
 const slider=Object.assign(find('#master-brightness'),{id:'master-brightness'});
 clickApply('breathing');
 const activation=commands.at(-1);
 assert.equal(activation.op,'apply_scene');
 assert.equal(activation.id,'breathing');
 reply(activation.request);
 assert.equal(slider.disabled,true,'the scene ACK cannot make brightness available on the previous snapshot');
 assert.match(find('#scene-undo-status').textContent,/Обновляем активную сцену/);
 receiveDeviceState('snapshot',active);
 receiveDeviceState('status',{scene:breathing,profileRevision:active.profileRevision});
 slider.value='71';
 events.input({target:slider});
 find('#footer-apply').onclick();
 assert.equal(slider.disabled,true,'neither an older snapshot nor a partial status supplies the active ID');
 assert.equal(commands.at(-1),activation);
 const fresh={...active,scene:breathing,activeSceneId:'breathing',lastSceneApplyRequest:activation.request};
 receiveDeviceState('snapshot',fresh);
 assert.equal(slider.disabled,false);
 assert.equal(slider.value,68);
 assert.doesNotMatch(find('#scene-undo-status').textContent,/Обновляем активную сцену/);
 slider.value='71';
 events.input({target:slider});
 find('#footer-apply').onclick();
 const brightness=commands.at(-1);
 assert.deepEqual(brightness,{op:'apply_active_brightness',request:brightness.request,brightness:71,
  expected_scene:breathing,expected_id:'breathing',profile_revision:active.profileRevision});
 reply(brightness.request);

 clickApply('soft');
 const next=commands.at(-1);
 receiveDeviceState('snapshot',{...active,lastSceneApplyRequest:next.request});
 assert.equal(slider.disabled,true,'a fresh snapshot does not replace the scene command ACK');
 reply(next.request);
 assert.equal(slider.disabled,false,'a fresh snapshot received before the ACK already satisfies the wait');
}
console.log('PASS: footer brightness waits for the full scene snapshot after Apply and targets the confirmed scene');

{
 const rainbow={...scene,effect:'rainbow_wave',brightness:71};
 const breathing={...scene,effect:'breathing',brightness:34};
 const active={...initial,scene:rainbow,activeSceneId:'rainbow',profileRevision:'footer-profile',
  draftScene:breathing,draftOrigin:{id:'other',name:'Breathing',scene:breathing},library:[
   {id:'rainbow',name:'Rainbow',scene:rainbow},{id:'other',name:'Breathing',scene:breathing},
  ]};
 vm.runInContext('view="library";draft=null;sceneActivation=null;previewQueued=false;pendingView=null',context);
 receiveDeviceState('snapshot',active);
 assert.equal(find('#master-brightness').value,71);
 assert.equal(find('#player-name').textContent,'Rainbow');
 assert.equal(find('#footer-apply').disabled,true,'a hidden editor draft does not arm library Apply');
 const before=commands.length;
 const slider=Object.assign(find('#master-brightness'),{id:'master-brightness',value:'60'});
 events.input({target:slider});
 assert.equal(commands.length,before,'moving the active slider does not send an editor draft');
 assert.equal(vm.runInContext('draft.brightness',context),34);
 find('#footer-apply').onclick();
 const command=commands.at(-1);
 assert.deepEqual(command,{op:'apply_active_brightness',request:command.request,brightness:60,
  expected_scene:rainbow,expected_id:'rainbow',profile_revision:'footer-profile'});
 const reply=(request,status)=>{
  context.brightnessReply={kind:'scene_activation',request,status,output:'active_rgb'};
  vm.runInContext('window.prismestraReceive(brightnessReply)',context);
 };
 receiveDeviceState('snapshot',active);
 reply(command.request+1,'applied');
 assert.equal(find('#footer-apply').disabled,true);
 reply(command.request,'failed');
 assert.equal(find('#master-brightness').value,60,'a rejected request leaves the input available to retry');
 assert.equal(vm.runInContext('state.scene.effect',context),'rainbow_wave');
 find('#footer-apply').onclick();
 reply(commands.at(-1).request,'applied');
 assert.equal(vm.runInContext('state.scene.brightness',context),60);
 assert.equal(find('#player-name').textContent,'Rainbow');
 receiveDeviceState('status',{dirty:true});
 assert.match(find('#player-status').textContent,/Яркость активной сцены применена.*Сохраните профиль отдельно/);
 receiveDeviceState('status',{dirty:false});
 assert.equal(find('#player-status').textContent,'Яркость активной сцены применена.');
 assert.equal(vm.runInContext('state.activeSceneId',context),'rainbow');
 assert.equal(vm.runInContext('draft.effect',context),'breathing');
 assert.equal(vm.runInContext('draft.brightness',context),34);
 assert.equal(find('#footer-apply').disabled,true);
 slider.value='50';
 events.input({target:slider});
 receiveDeviceState('status',{scene:breathing,activeSceneId:'other'});
 assert.equal(find('#master-brightness').value,34);
 assert.equal(find('#player-name').textContent,'Breathing');
 assert.doesNotMatch(find('#player-status').textContent,/Яркость активной сцены применена/);
 assert.equal(find('#footer-apply').disabled,true,'a changed active scene invalidates the old edit');

 const footerFrame={width:1,height:1,colors:[0]};
 const fullFrame={width:1,height:1,colors:[0x804020]};
 const restore={token:'undo-fixture',revision:'applied-2',kind:'brightness'};
 const dimmed={...active,activeSceneId:'rainbow',scene:{...rainbow,brightness:0},footerPreview:footerFrame,footerPreviewFull:fullFrame,sceneUndo:restore};
 receiveDeviceState('snapshot',dimmed);
 const undo=find('#scene-undo');
 const art=find('#player-art');
 let pixels=[];
 art.getContext=()=>({createImageData:()=>({data:new Uint8ClampedArray(4)}),
  putImageData:frame=>{pixels=Array.from(frame.data);}});
 slider.value='50';
 events.input({target:slider});
 assert.equal(find('#player-name').textContent,'Rainbow');
 assert.deepEqual(pixels,[64,32,16,255],'a staged increase is visible even from confirmed zero');
 assert.equal(undo.textContent,'Отменить правку яркости');
 const noCommand=commands.length;
 undo.focus();
 undo.onclick();
 assert.equal(document.activeElement,slider,'keyboard discard returns focus to the brightness slider');
 assert.equal(commands.length,noCommand,'discarding brightness makes no native call');
 assert.equal(slider.value,0);
 assert.deepEqual(pixels,[0,0,0,255]);
 assert.equal(undo.textContent,'Вернуть яркость');
 undo.onclick();
 const undoRequest=commands.at(-1);
 assert.deepEqual(undoRequest,{op:'undo_active_scene',request:undoRequest.request,token:'undo-fixture',expectedRevision:'applied-2'});
 receiveDeviceState('snapshot',dimmed);
 reply(undoRequest.request+1,'applied');
 undo.onclick();
 assert.equal(commands.at(-1).request,undoRequest.request,'an unrelated snapshot or reply does not clear a pending return');
 reply(undoRequest.request,'failed');
 assert.match(find('#scene-undo-status').textContent,/Не удалось вернуть/);
 undo.onclick();
 const retry=commands.at(-1);
 assert.equal(retry.request,undoRequest.request+1);
 reply(undoRequest.request,'applied');
 assert.equal(undo.hidden,false);
 reply(retry.request,'applied');
 assert.equal(undo.hidden,true,'the consumed token stays hidden before the next snapshot');
 assert.match(find('#scene-undo-status').textContent,/Предыдущая яркость восстановлена/);
 assert.equal(vm.runInContext('draft.effect',context),'breathing');
 receiveDeviceState('snapshot',{...active,sceneUndo:{token:'new-scene',revision:'applied-3',kind:'scene'}});
 assert.equal(undo.hidden,false);
 assert.equal(undo.textContent,'Вернуть сцену');
 undo.onclick();
 const sceneReturn=commands.at(-1);
 assert.equal(sceneReturn.token,'new-scene');
 receiveDeviceState('snapshot',{...active,scene:rainbow,activeSceneId:'rainbow',sceneUndo:null});
 reply(sceneReturn.request,'applied');
 assert.match(find('#scene-undo-status').textContent,/Предыдущая сцена восстановлена/);
 assert.equal(vm.runInContext('draft.effect',context),'breathing');
 art.getContext=Node.prototype.getContext;
}
console.log('PASS: library brightness targets the active scene, preserves another draft, and rejects stale replies');
console.log('PASS: footer previews brightness from zero, discards locally, and restores only with a matching scene request');

{
 const aliceDialog=find('#alice-dialog');
 aliceDialog.querySelector=find;
 const picker=find('#alice-lamp');
 const options=[];
 picker.replaceChildren=()=>{options.length=0;picker.value='';};
 picker.append=option=>options.push([option.value,option.textContent]);
 find('#alice-brightness').checkValidity=()=>true;
 const click=action=>events.click({target:{closest:()=>({dataset:{action},hasAttribute:()=>false})}});
 const reply=(sequence,state)=>{context.aliceReply={kind:'alice',sequence,state};vm.runInContext('window.prismestraReceive(aliceReply)',context);};
 const before=commands.length;
 click('alice-open');
 const open=commands.at(-1);
 assert.equal(open.request.action,'open');
 const ready={saved:true,needsLogin:false,lamps:['Дом · Рабочая · Настольная · ab','Дом · Мастерская · Настольная · cd'],ticket:'fixture-ticket',message:'Выберите лампу',busy:false};
 reply(open.sequence,ready);
 assert.equal(find('#alice-login').hidden,true,'cold open with a valid saved grant skips sign-in');
 assert.equal(find('#alice-choice').hidden,false);
 assert.deepEqual(commands.slice(before).map(command=>command.request.action),['open']);
 assert.deepEqual(options.slice(1),[['0',ready.lamps[0]],['1',ready.lamps[1]]]);
 click('alice-apply');
 assert.equal(commands.at(-1),open,'catalog entries are inert until a lamp is explicitly selected');
 picker.value='1';
 find('#alice-brightness').value='40';
 click('alice-apply');
 const apply=commands.at(-1);
 assert.deepEqual(apply.request,{action:'apply',ticket:'fixture-ticket',lamp:1,brightness:40});
 reply(apply.sequence,{...ready,ticket:'next-ticket'});
 assert.equal(picker.value,'1','the selected room and lamp stay selected after a command');
 click('alice-sign-out');
 const signOut=commands.at(-1);
 assert.equal(signOut.request.action,'sign_out');
 reply(signOut.sequence,{busy:true,saved:false,needsLogin:true,lamps:[],ticket:null,message:'Завершаем выход из Алисы…'});
 reply(open.sequence,ready);
 assert.equal(find('#alice-status').textContent,'Завершаем выход из Алисы…');
 assert.equal(find('#alice-login').hidden,true,'sign-in stays hidden while the old request drains');
 vm.runInContext('aliceRequest("status")',context);
 const finished=commands.at(-1);
 assert.equal(finished.request.action,'status');
 reply(finished.sequence,{busy:false,saved:false,needsLogin:true,lamps:[],ticket:null,message:'Вы вышли из Алисы в Prismestra.'});
 assert.equal(find('#alice-choice').hidden,true);
 reply(open.sequence,ready);
 assert.equal(find('#alice-choice').hidden,true,'a late catalog reply cannot restore signed-out controls');
 assert.equal(find('#alice-login').hidden,false);
 assert.equal(find('[data-action="alice-sign-out"]').hidden,true);
 assert.notEqual(open.sequence,signOut.sequence);
 click('alice-sign-in');
 const signIn=commands.at(-1);
 assert.equal(signIn.request.action,'sign_in');
 assert.equal(signIn.request.language,'ru');
 const waiting={busy:true,saved:false,needsLogin:true,lamps:[],ticket:null};
 const stages=['Ждём подтверждения в браузере. Войдите через Яндекс ID и вернитесь в Prismestra.','Ответ получен. Получаем доступ от Яндекса…','Загружаем доступные лампы…'];
 for(const message of stages){
  reply(commands.at(-1).sequence,{...waiting,message});
  assert.equal(find('#alice-status').textContent,message);
  assert.equal(find('#alice-login').hidden,true);
  assert.equal(find('#alice-apply').disabled,true);
  vm.runInContext('aliceRequest("status")',context);
 }
 reply(commands.at(-1).sequence,{...waiting,busy:false,message:'Вход отменён или доступ не разрешён. Начните вход заново.'});
 assert.equal(find('#alice-login').hidden,false);
 assert.match(find('#alice-status').textContent,/доступ не разрешён/);
 vm.runInContext('aliceRequest("open")',context);
 reply(commands.at(-1).sequence,{...waiting,saved:true,busy:false,needsLogin:false,message:'Не удалось загрузить список ламп. Повторите попытку.'});
 assert.equal(find('[data-action="alice-retry"]').hidden,false);
 click('alice-retry');
 assert.equal(commands.at(-1).request.action,'open');
 assert.equal(find('#alice-status').textContent,'Загружаем доступные лампы…');
 aliceDialog.close();
}
console.log('PASS: Alice uses saved access, distinguishes identical lamp names by room, and ignores a late reply after sign-out');

const aliceEmptyCatalog='Нет доступных ламп.';
const alicePartialBatch='Яндекс не подтвердил все команды. Часть ламп могла измениться. Автоматического повтора не будет.';
{
 const list=find('#alice-lamp-list');
 let markup='', selected=[];
 Object.defineProperty(list,'innerHTML',{configurable:true,get:()=>markup,set:value=>{markup=value;selected=[];}});
 list.querySelectorAll=()=>selected.map(value=>({value:String(value)}));
 const click=action=>events.click({target:{closest:()=>({dataset:{action},hasAttribute:()=>false})}});
 const reply=state=>{
  context.aliceReply={kind:'alice',sequence:commands.at(-1).sequence,state};
  vm.runInContext('window.prismestraReceive(aliceReply)',context);
 };
 const choose=(...indices)=>{selected=indices;vm.runInContext('aliceSelection()',context);};
 const ready={saved:true,needsLogin:false,lamps:['Дом · Кабинет · Лампа <A>','Дом · Кабинет · Лампа B','Дом · Кухня · Лампа'],
  lampCapabilities:[{power:true,brightness:true,color:true},{power:true,brightness:false,color:true},{power:false,brightness:true,color:false}],
  ticket:'batch-ticket',message:'Выберите лампы',busy:false};
 click('alice-open');
 const open=commands.at(-1);
 reply({...ready,ticket:null,lamps:[],lampCapabilities:[],message:aliceEmptyCatalog});
 assert.equal(find('#alice-status').textContent,aliceEmptyCatalog);
 assert.equal(find('#alice-choice').hidden,true);
 assert.equal(commands.at(-1),open,'an empty catalog never submits a command');
 reply(ready);
 assert.match(markup,/Лампа &lt;A&gt;/);
 assert.equal(find('#alice-single-lamp').hidden,true);
 assert.equal(find('#alice-batch-picker').hidden,false);
 assert.equal(find('#alice-color-actions').hidden,true);
 click('alice-turn-on');
 assert.equal(commands.at(-1),open,'opening the dialog does not select or control lights');
 choose(0,1);
 assert.equal(find('#alice-apply').hidden,true);
 assert.equal(find('#alice-turn-off').hidden,false);
 assert.equal(find('#alice-color-actions').hidden,false);
 click('alice-apply');
 assert.equal(commands.at(-1),open,'a hidden action cannot address an incompatible selection');
 find('#alice-color').value='#2a80ef';
 click('alice-apply-color');
 const color=commands.at(-1);
 assert.deepEqual(color.request,{action:'batch',ticket:'batch-ticket',lamps:[0,1],change:{kind:'color',rgb:0x2a80ef}});
 assert.equal(find('#alice-apply-color').disabled,true);
 click('alice-turn-off');
 assert.equal(commands.at(-1),color,'the same in-flight selection cannot submit another action');
 const beforePartial=commands.length;
 reply({...ready,ticket:'next-ticket',message:alicePartialBatch});
 assert.equal(find('#alice-status').textContent,alicePartialBatch);
 assert.equal(commands.length,beforePartial,'a partial result does not retry the batch');
 assert.equal(find('#alice-apply-color').disabled,false,'a fresh ticket retains the explicitly selected lights');
 click('alice-turn-off');
 const power=commands.at(-1);
 assert.deepEqual(power.request,{action:'batch',ticket:'next-ticket',lamps:[0,1],change:{kind:'power',on:false}});
 reply({...ready,ticket:'brightness-ticket'});
 choose(0,2);
 assert.equal(find('#alice-apply').hidden,false);
 assert.equal(find('#alice-color-actions').hidden,true);
 assert.equal(find('#alice-turn-off').hidden,true);
 find('#alice-brightness').value='65';
 click('alice-apply');
 assert.deepEqual(commands.at(-1).request,{action:'batch',ticket:'brightness-ticket',lamps:[0,2],change:{kind:'brightness',brightness:65}});
 reply({...ready,ticket:'another-ticket'});
 choose(1,2);
 assert.match(find('#alice-selection-note').textContent,/нет общего действия/);
 choose(...Array.from({length:17},(_,index)=>index));
 assert.match(find('#alice-selection-note').textContent,/до 16 ламп/);
 const overLimit=commands.length;
 click('alice-turn-on');
 assert.equal(commands.length,overLimit);
 choose(0,1);
 vm.runInContext('aliceRequest("status")',context);
 reply({...ready,ticket:'updated-ticket',lamps:[ready.lamps[1],ready.lamps[0],ready.lamps[2]],
  lampCapabilities:[ready.lampCapabilities[1],ready.lampCapabilities[0],ready.lampCapabilities[2]]});
 assert.deepEqual(selected,[],'a reordered catalog clears selections tied to indices');
 find('#alice-dialog').close();
}
console.log('PASS: Alice sends one explicit batch, intersects capabilities, and clears indices when the catalog changes');

{
 const light={id:'lamp-scene',name:'Кабинет',scene};
 const plain={id:'plain-scene',name:'Обычная',scene:{...scene,brightness:70}};
 const withLibrary={...initial,library:[light,plain],profileRevision:'1'};
 const bridge=message=>{context.aliceReply=message;vm.runInContext('window.prismestraReceive(aliceReply)',context);};
 const aliceReply=(state,sequence=commands.at(-1).sequence)=>bridge({kind:'alice',sequence,state});
 const click=dataset=>events.click({target:{closest:()=>({dataset,hasAttribute:()=>false})}});
 const dialog=find('#alice-dialog');
 dialog.querySelector=find;
 find('#alice-lamp').replaceChildren=()=>{};
 find('#alice-brightness').checkValidity=()=>true;
 vm.runInContext('view="library";search="";libraryEffect="";draft=null;selectedId=null',context);
 const startup=commands.length;
 receiveDeviceState('snapshot',withLibrary);
 assert.ok(!commands.slice(startup).some(command=>['apply_scene','alice','configure_scene_lamp'].includes(command.op)));
 assert.match(mainMarkup,/data-alice-scene="lamp-scene"[^>]*>Добавить лампу/);
 click({aliceScene:light.id});
 const pickerRequest=commands.at(-1);
 assert.deepEqual(pickerRequest,{op:'alice',sequence:pickerRequest.sequence,request:{action:'open'}});
 const ready={busy:false,saved:true,needsLogin:false,lamps:['Соседняя','Настольная'],ticket:'fixture-ticket',message:'Выберите лампу',
  lampCapabilities:[{power:true,brightness:false,color:true},{power:true,brightness:true,color:false}]};
 aliceReply(ready);
 assert.equal(find('#alice-batch-picker').hidden,true,'scenes always use a single light');
 find('#alice-lamp').value='0';
 click({action:'alice-bind'});
 assert.equal(commands.at(-1),pickerRequest,'scenes cannot bind lights without brightness');
 find('#alice-lamp').value='1';
 find('#alice-brightness').value='41';
 find('#alice-allow-power').checked=true;
 vm.runInContext('aliceSelection()',context);
 click({action:'alice-bind'});
 click({action:'alice-bind'});
 const configure=commands.at(-1);
 assert.deepEqual(configure,{op:'configure_scene_lamp',id:'lamp-scene',selection:{ticket:'fixture-ticket',lamp:1,brightness:41,allow_power_on:true}});
 assert.deepEqual(commands.slice(startup).filter(command=>command.op==='configure_scene_lamp'),[configure]);
 bridge({kind:'alice_binding',id:light.id});
 assert.equal(dialog.open,false);
 const bound={...light,aliceLamp:{label:'Настольная',brightness:41,allowPowerOn:true}};
 receiveDeviceState('snapshot',{...withLibrary,library:[bound,plain],lastSceneApplyRequest:50});
 assert.match(mainMarkup,/data-alice-scene="lamp-scene"[^>]*>Лампа · Настольная/);
 assert.match(mainMarkup,/data-alice-scene="plain-scene"[^>]*>Добавить лампу/);
 const beforePreview=commands.length;
 click({preview:light.id});
 assert.equal(commands.length,beforePreview);
 assert.match(mainMarkup,/data-alice-scene="lamp-scene"[^>]*>Лампа · Настольная/,'the editor shows the saved scene lamp');
 click({aliceScene:light.id});
 assert.equal(find('#alice-scene-scope').hidden,false);
 assert.equal(find('#alice-direct-actions').hidden,true);
 assert.equal(find('#alice-color-actions').hidden,true);
 assert.equal(find('#alice-bound-lamp').textContent,'Выбрана лампа «Настольная».');
 assert.deepEqual(commands.slice(beforePreview).map(command=>command.op),['alice'],'opening binding settings does not apply the scene');
 click({action:'alice-close'});
 vm.runInContext('loadEntry(state.library.find(entry=>entry.id==="plain-scene"))',context);
 assert.match(mainMarkup,/data-alice-scene="plain-scene"[^>]*>Добавить лампу/);
 assert.doesNotMatch(mainMarkup,/data-alice-scene="lamp-scene"/,'the plain scene does not inherit the previous binding');
 assert.match(vm.runInContext('selectedId=null;renderScene()',context),/Сохраните сцену в библиотеку/);
 click({apply:plain.id});
 const plainApply=commands.at(-1);
 assert.equal(plainApply.id,plain.id);
 assert.equal(plainApply.request,51,'a reloaded view resumes after the native request sequence');
 bridge({kind:'scene_activation',request:plainApply.request,status:'applied'});
 assert.doesNotMatch(find('#scene-activation-plain-scene').textContent,/ламп/i);
 click({apply:light.id});click({apply:light.id});
 const applied=commands.at(-1);
 assert.equal(applied.id,light.id);
 assert.equal(commands.slice(beforePreview).filter(command=>command.op==='apply_scene'&&command.id===light.id).length,1);
 bridge({kind:'scene_activation',request:applied.request,status:'applied',output:'no_active_rgb',lamp:'Применяем яркость лампы сцены…'});
 bridge({kind:'scene_lamp',request:plainApply.request,message:'Устаревший результат'});
 assert.match(find('#scene-activation-lamp-scene').textContent,/Отправляем разовую команду/);
 bridge({kind:'scene_lamp',request:applied.request,message:'Яндекс подтвердил команду лампе.'});
 assert.match(find('#scene-activation-lamp-scene').textContent,/Яндекс подтвердил/);
 assert.match(find('#scene-activation-lamp-scene').textContent,/Нет активных RGB-выходов/);
 vm.runInContext('loadEntry(state.library.find(entry=>entry.id==="lamp-scene"))',context);
 find('#footer-apply').onclick();
 assert.equal(commands.at(-1).id,light.id,'ordinary editor Apply uses the same saved scene identity');
 const editorApply=commands.at(-1);
 const confirmLamp=request=>bridge({kind:'scene_lamp',request,message:'Яндекс подтвердил команду лампе.'});
 const acceptScene=request=>bridge({kind:'scene_activation',request,status:'applied',lamp:'Применяем яркость лампы сцены…'});
 const lampStatus=find('#scene-activation-lamp-scene');
 const editorStatus=find('#editor-lamp-status');
 acceptScene(editorApply.request);
 const localStatus=find('.scene-status');
 assert.equal(localStatus.textContent,'Сцена применена.');
 assert.equal(editorStatus.textContent,'Отправляем разовую команду лампе сцены…');
 confirmLamp(editorApply.request);
 assert.equal(localStatus.textContent,'Сцена применена.','the lamp receipt leaves the local acknowledgement unchanged');
 assert.equal(editorStatus.textContent,'Яндекс подтвердил команду лампе.');
 const edited={...light,scene:{...scene,brightness:58},aliceLampStale:true};
 receiveDeviceState('snapshot',{...withLibrary,library:[edited,plain]});
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'editing a saved scene invalidates the old lamp confirmation');
 assert.doesNotMatch(editorStatus.textContent,/Яндекс подтвердил/);
 confirmLamp(editorApply.request);
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'late confirmation cannot revive an earlier revision');

 vm.runInContext('view="library"',context);
 receiveDeviceState('snapshot',{...withLibrary,library:[bound,plain]});
 click({apply:light.id});
 const beforeRemoval=commands.at(-1);
 acceptScene(beforeRemoval.request);
 confirmLamp(beforeRemoval.request);
 assert.match(lampStatus.textContent,/Яндекс подтвердил/);
 bridge({kind:'alice_binding',id:plain.id});
 bridge({kind:'alice_binding',id:light.id,error:'Не удалось сохранить'});
 assert.match(lampStatus.textContent,/Яндекс подтвердил/,'an unrelated or failed binding save leaves the receipt intact');
 bridge({kind:'alice_binding',id:light.id}); // Native success can arrive after the dialog closed.
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'successful binding change clears the result before the next snapshot');
 confirmLamp(beforeRemoval.request);
 receiveDeviceState('snapshot',withLibrary);
 assert.match(mainMarkup,/data-alice-scene="lamp-scene"[^>]*>Добавить лампу/);
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'unbinding and late confirmation leave the lamp status clear');

 receiveDeviceState('snapshot',{...withLibrary,library:[bound,plain]});
 confirmLamp(beforeRemoval.request);
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'restoring an identical binding does not revive a receipt');
 click({apply:light.id});
 const beforeReplacement=commands.at(-1);
 acceptScene(beforeReplacement.request);
 receiveDeviceState('snapshot',{...withLibrary,library:[{...bound,aliceLamp:{...bound.aliceLamp,brightness:22}},plain]});
 confirmLamp(beforeReplacement.request);
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'late result does not belong to the replacement binding');

 receiveDeviceState('snapshot',{...withLibrary,library:[bound,plain]});
 click({apply:light.id});
 const beforeSwitch=commands.at(-1);
 acceptScene(beforeSwitch.request);
 confirmLamp(beforeSwitch.request);
 receiveDeviceState('status',{scene:plain.scene});
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'an external scene switch clears the confirmation');
 confirmLamp(beforeSwitch.request);
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/);

 receiveDeviceState('snapshot',{...withLibrary,library:[bound,plain]});
 click({apply:light.id});
 const beforeProfile=commands.at(-1);
 acceptScene(beforeProfile.request);
 confirmLamp(beforeProfile.request);
 assert.match(lampStatus.textContent,/Яндекс подтвердил/);
 receiveDeviceState('snapshot',{...withLibrary,library:[bound,plain],profileRevision:'2'});
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'opening a profile with identical RGB clears the old confirmation');
 confirmLamp(beforeProfile.request);
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил/,'late reply from the previous profile is ignored');
 click({apply:light.id});
 const afterProfile=commands.at(-1);
 acceptScene(afterProfile.request);
 confirmLamp(afterProfile.request);
 assert.match(lampStatus.textContent,/Яндекс подтвердил/,'the new profile accepts its own receipt');

 const staleState={...withLibrary,library:[edited,plain],profileRevision:'2'};
 receiveDeviceState('snapshot',staleState);
 assert.match(mainMarkup,/data-alice-scene="lamp-scene"[^>]*>Привязка лампы устарела/);
 const beforeStale=commands.length;
 click({aliceScene:light.id});
 assert.equal(find('#alice-unbind').hidden,false);
 assert.equal(find('#alice-reconfigure').hidden,false);
 assert.equal(find('#alice-allow-power').checked,false);
 assert.equal(commands.length,beforeStale,'opening a stale binding does not contact Alice');
 aliceReply(ready,pickerRequest.sequence);
 assert.equal(find('#alice-choice').hidden,true,'an old picker reply cannot reopen selection before explicit reconnect');
 click({action:'alice-unbind'});
 assert.deepEqual(commands.slice(beforeStale),[{op:'configure_scene_lamp',id:light.id,selection:null}]);
 bridge({kind:'alice_binding',id:light.id});
 receiveDeviceState('snapshot',{...staleState,library:[{...edited,aliceLampStale:false},plain]});
 click({apply:light.id});
 const localApply=commands.at(-1);
 assert.deepEqual(localApply,{op:'apply_scene',id:light.id,scene:edited.scene,request:localApply.request});
 bridge({kind:'scene_activation',request:localApply.request,status:'applied'});
 assert.match(lampStatus.textContent,/Сцена «Кабинет» применена/);
 assert.doesNotMatch(lampStatus.textContent,/ламп/i);

 receiveDeviceState('snapshot',staleState);
 click({aliceScene:light.id});
 click({action:'alice-reconfigure'});
 const reconfigure=commands.at(-1);
 assert.deepEqual(reconfigure,{op:'alice',sequence:reconfigure.sequence,request:{action:'open'}});
 aliceReply({...ready,lamps:['Настольная'],lampCapabilities:[ready.lampCapabilities[1]],ticket:'new-fixture-ticket'});
 assert.equal(find('#alice-bind').disabled,true,'a fresh lamp choice is required');
 find('#alice-lamp').value='0';
 find('#alice-brightness').value='35';
 click({action:'alice-bind'});
 assert.deepEqual(commands.at(-1),{op:'configure_scene_lamp',id:light.id,selection:{ticket:'new-fixture-ticket',lamp:0,brightness:35,allow_power_on:false}});
 bridge({kind:'alice_binding',id:light.id});

 receiveDeviceState('snapshot',{...withLibrary,library:[bound,plain],profileRevision:'2'});
 click({apply:light.id});
 const sentBeforeExit=commands.at(-1);
 acceptScene(sentBeforeExit.request);
 click({action:'alice-open'});
 const catalog=commands.at(-1);
 aliceReply(ready);
 click({action:'alice-sign-out'});
 const logout=commands.at(-1);
 assert.equal(logout.request.action,'sign_out');
 const beforeExitReply=commands.length;
 aliceReply({busy:false,saved:false,needsLogin:true,lamps:[],ticket:null,message:'Вы вышли из Алисы.'});
 aliceReply(ready,catalog.sequence);
 confirmLamp(sentBeforeExit.request);
 assert.equal(commands.length,beforeExitReply,'neither sign-out nor late replies send an apply request');
 assert.equal(find('#alice-choice').hidden,true);
 assert.doesNotMatch(lampStatus.textContent,/Яндекс подтвердил|Отправляем разовую команду/);
 dialog.close();
 const beforeProfileOpen=commands.length;
 receiveDeviceState('snapshot',{...withLibrary,library:[bound,plain],profileRevision:'3'});
 assert.equal(commands.length,beforeProfileOpen,'opening a profile does not send an Alice or apply request');
 click({apply:light.id});
 const signedOutApply=commands.at(-1);
 bridge({kind:'scene_activation',request:signedOutApply.request,status:'applied',lamp:'Для лампы сцены войдите через Яндекс ID.'});
 assert.match(lampStatus.textContent,/применена.*войдите через Яндекс ID/);
}
console.log('PASS: scene lamp binding IPC, restart snapshot, ordinary Apply, duplicate guard, preview and asynchronous lamp result');

{
 const controller={id:'argb-controller',label:'Контроллер ARGB',role:'canvas',driver:{type:'openrgb'},leds:1,rate_hz:25,enabled:true};
 const editor={page:'devices',index:0,targets:[controller.label],fields:[],dirty:false};
 const snapshot={...initial,devices:[controller],draftDevices:[controller],editor};
 vm.runInContext('view="devices";pendingView=null',context);
 receiveDeviceState('snapshot',snapshot);
 assert.doesNotMatch(mainMarkup,/id="open-argb"/);
 receiveDeviceState('status',{argbDevice:controller.id});
 assert.match(mainMarkup,/id="open-argb"[^>]*>Каналы ARGB/);
 for(const id of ['channel','template','dots']){
  const field=find(`#argb-${id}`);
  field.replaceChildren=(...children)=>{field.children=children;};
 }
 const createElement=document.createElement;
 document.createElement=()=>Object.assign(createElement(),{style:{setProperty(){}}});
 const dialog=find('#argb-dialog'),channel=find('#argb-channel'),count=find('#argb-count');
 const save=find('#argb-save'),close=find('#argb-close'),status=find('#argb-status');
 const attributes=new Map();
 save.setAttribute=(name,value)=>attributes.set(name,value);
 save.getAttribute=name=>attributes.get(name);
 Object.defineProperty(count,'valueAsNumber',{get:()=>count.value===''?NaN:Number(count.value)});
 argbChannelScript.runInContext(context);
 const reply=message=>{context.argbReply=message;vm.runInContext('window.prismestraReceive(argbReply)',context);};
 const submit=()=>find('#argb-form').onsubmit({preventDefault(){}});
 const clickSave=()=>{
  assert.equal(save.hidden,false);
  save.focus();
  let blocked=false;
  save.onclick({preventDefault(){blocked=true;}});
  if(!blocked)submit();
 };
 const zone={id:'0',label:'Header A',mode:'manual',canSave:true,leds:8,min:1,max:64};
 const inventory=(request,revision,leds)=>reply({kind:'argb_channels',device:controller.id,request,status:'ready',writable:true,revision,channels:[{...zone,leds}]});
 events.click({target:{closest:()=>({
  dataset:{action:'open-argb'},hasAttribute:name=>name==='data-mutation',
 })}});
 assert.deepEqual(commands.at(-1),{op:'argb_channels',device:controller.id,request:1});
 assert.equal(find('#argb-label').textContent,controller.label);
 inventory(1,'first-inventory',8);
 channel.value='0';
 channel.onchange();
 assert.equal(save.hidden,false);
 count.value='27';
 count.oninput();
 clickSave();
 const firstSave=commands.at(-1);
 assert.deepEqual(firstSave,{op:'argb_channel_save',device:controller.id,request:2,revision:'first-inventory',zone:0,leds:27});
 const result={kind:'argb_channel_saved',device:controller.id,request:2,revision:'first-inventory'};
 const confirmed={...result,status:'saved',zone:0,leds:27,topology:'a'.repeat(64)};
 close.onclick();
 assert.equal(dialog.open,true,'a pending write cannot be dismissed');
 const beforePending=commands.length;
 clickSave();
 submit();
 assert.equal(commands.length,beforePending);
 for(const mismatch of [{request:1},{device:'other'},{revision:'older'},{zone:1},{leds:26},{topology:'invalid'}]){
  reply({...confirmed,...mismatch});
  assert.match(status.textContent,/Сохраняем/);
  assert.match(find('#argb-current').textContent,/8 LED/);
 }
 reply({...result,status:'failed',message:'Запрос устарел или запись недоступна.',refresh:true});
 assert.match(status.textContent,/устарел/);
 assert.equal(save.hidden,false,'a stale offer exposes an in-dialog recovery action');
 assert.match(save.textContent,/Обновить/);
 assert.equal(save.formNoValidate,true,'refresh does not depend on validity of the rejected count');
 assert.equal(count.readOnly,true);
 clickSave();
 assert.deepEqual(commands.at(-1),{op:'argb_channels',device:controller.id,request:3});
 reply({...confirmed});
 assert.match(status.textContent,/Загружаем/);
 reply({kind:'argb_channels',device:controller.id,request:3,status:'failed',message:'Контроллер недоступен.'});
 assert.match(status.textContent,/недоступен/);
 clickSave();
 assert.deepEqual(commands.at(-1),{op:'argb_channels',device:controller.id,request:4});
 inventory(4,'fresh-inventory',12);
 assert.equal(channel.value,'0');
 assert.equal(Number(count.value),12,'fresh channel count replaces the rejected edit');
 assert.match(save.textContent,/Сохранить/);
 assert.equal(save.formNoValidate,false);
 assert.equal(document.activeElement,count);
 count.value='27';
 count.oninput();
 clickSave();
 const retry=commands.at(-1);
 assert.deepEqual(retry,{...firstSave,request:5,revision:'fresh-inventory'});
 reply(confirmed);
 assert.match(status.textContent,/Сохраняем/);
 assert.match(find('#argb-current').textContent,/12 LED/);
 reply({...confirmed,request:retry.request,revision:retry.revision});
 assert.match(status.textContent,/Настройки канала сохранены/);
 assert.match(find('#argb-current').textContent,/27 LED/);
 assert.equal(save.getAttribute('aria-disabled'),'true');
 assert.equal(document.activeElement,close);
 const beforeSaved=commands.length;
 submit();
 assert.equal(commands.length,beforeSaved);
 close.onclick();
 assert.equal(dialog.open,false);
 document.createElement=createElement;
 receiveDeviceState('status',{argbDevice:null});
 assert.doesNotMatch(mainMarkup,/id="open-argb"/);
}
console.log('PASS: managed ARGB dialog recovers with fresh inventory and confirms only a matching readback');

{
 const controller={label:'<Controller 0/0>',channels:[{id:'0',label:'Header A',mode:'manual',leds:0,min:1,max:64},{id:'1',label:'Header B',mode:'manual',leds:0,min:1,max:120}]};
 vm.runInContext('view="devices";pendingView=null',context);
 receiveDeviceState('snapshot',{...initial,devices:[],draftDevices:[],argbDevice:null});
 for(const id of ['channel','template','dots']){
  const field=find(`#argb-${id}`);
  field.replaceChildren=(...children)=>{field.children=children;};
 }
 argbChannelScript.runInContext(context);
 receiveDeviceState('status',{unconfiguredArgb:[controller]});
 assert.match(mainMarkup,/&lt;Controller 0\/0&gt;/);
 assert.match(mainMarkup,/id="preview-argb-0"/);
 assert.doesNotMatch(mainMarkup,/data-output-status|id="open-argb"/);
 const before=commands.length;
 events.click({target:{closest:()=>({dataset:{action:'preview-argb',argbIndex:'0'},hasAttribute:()=>false})}});
 assert.equal(find('#argb-dialog').open,true);
 assert.equal(find('#argb-label').textContent,controller.label);
 assert.equal(find('#argb-read-only').hidden,false);
 assert.match(find('#argb-read-only').textContent,/активная привязка OpenRGB/);
 assert.equal(find('#argb-connections').hidden,false);
 const channel=find('#argb-channel');
 assert.deepEqual(channel.children.slice(1).map(item=>item.textContent),['Header A','Header B']);
 channel.value='1';
 channel.onchange();
 assert.equal(find('#argb-count').max,120);
 assert.equal(find('#argb-count').value,'');
 assert.equal(find('#argb-save').hidden,true);
 find('#argb-form').onsubmit({preventDefault(){}});
 assert.equal(commands.length,before,'the unbound preview sends no IPC');
 find('#argb-connections').onclick();
 assert.equal(find('#argb-dialog').open,false);
 assert.deepEqual(commands.slice(before),[{op:'page',page:'connections'}]);
 vm.runInContext('view="devices";pendingView=null',context);
 receiveDeviceState('snapshot',{...initial,native:false,devices:[],unconfiguredArgb:[{...controller,setupRef:'argb-discovery:'+'a'.repeat(32)}]});
 const beforeOffline=commands.length;
 events.click({target:{closest:()=>({dataset:{action:'preview-argb',argbIndex:'0'},hasAttribute:()=>false})}});
 assert.equal(find('#argb-connections').hidden,true);
 assert.equal(find('#argb-read-only').hidden,false);
 assert.equal(commands.length,beforeOffline,'a reference on a non-native snapshot remains local preview');
 find('#argb-close').onclick();
 receiveDeviceState('status',{unconfiguredArgb:[]});
 assert.doesNotMatch(mainMarkup,/id="preview-argb-0"/);
}
console.log('PASS: an unconfigured ARGB controller opens a local preview without a binding or IPC');

{
 const setupRef='argb-discovery:'+'a'.repeat(32), freshRef='argb-discovery:'+'b'.repeat(32);
 const zone={id:'0',label:'Header A',mode:'manual',leds:0,min:1,max:64};
 const controller={label:'Found ARGB controller',setupRef,channels:[zone]};
 vm.runInContext('view="devices";pendingView=null',context);
 receiveDeviceState('snapshot',{...initial,unconfiguredArgb:[controller],startupDiscoveryRetry:true});
 assert.match(mainMarkup,/Открыть настройки ARGB/);
 assert.ok(!mainMarkup.includes(setupRef),'opaque setup reference is not written into the card');
 const dialog=find('#argb-dialog'),channel=find('#argb-channel'),save=find('#argb-save');
 const status=find('#argb-status'),note=find('#argb-read-only'),discovery=find('#argb-discovery');
 const count=find('#argb-count');
 const createElement=document.createElement;
 document.createElement=()=>Object.assign(createElement(),{style:{setProperty(){}}});
 argbChannelScript.runInContext(context);
 const clickCard=()=>events.click({target:{closest:()=>({
  dataset:{action:'preview-argb',argbIndex:'0'},hasAttribute:()=>false
 })}});
 const reply=message=>{context.argbReply=message;vm.runInContext('window.prismestraReceive(argbReply)',context);};
 const submit=()=>find('#argb-form').onsubmit({preventDefault(){}});
 const inventory=(command,extras)=>reply({kind:'argb_channels',status:'ready',device:command.device,
   request:command.request,writable:false,revision:null,channels:[zone],...extras});
 clickCard();
 const first=commands.at(-1);
 assert.deepEqual(first,{op:'argb_channels',device:setupRef,request:1});
 inventory({...first,device:freshRef},{writable:true,revision:'foreign',channels:[{...zone,canSave:true}]});
 assert.match(status.textContent,/Загружаем/);
 reply({kind:'argb_channels',device:setupRef,request:first.request,status:'failed',message:'OpenRGB недоступен.'});
 assert.equal(channel.disabled,false,'the discovery inventory survives a failed first native read');
 channel.value='0';channel.onchange();
 assert.match(note.textContent,/предпросмотр по результатам поиска/);
 assert.match(status.textContent,/недоступен/);
 count.value='27';count.oninput();
 assert.equal(find('#argb-preview').hidden,false);
 submit();
 assert.deepEqual(commands.at(-1),{op:'argb_channels',device:setupRef,request:2});
 inventory(commands.at(-1),{reason:'backendUnavailable'});
 channel.value='0';channel.onchange();
 assert.match(note.textContent,/OpenRGB пока не готов к записи/);
 assert.match(save.textContent,/Обновить каналы/);
 count.value='27';count.oninput();submit();
 const refreshed=commands.at(-1);
 assert.deepEqual(refreshed,{op:'argb_channels',device:setupRef,request:3},'no write through a read-only list');
 inventory(refreshed,{writable:true,revision:'offer',channels:[{...zone,canSave:true}]});
 assert.equal(channel.value,'0');
 assert.equal(count.value,'');
 count.value='27';count.oninput();submit();
 const request=commands.at(-1);
 assert.deepEqual(request,{op:'argb_channel_save',device:setupRef,request:4,revision:'offer',zone:0,leds:27});
 const result={kind:'argb_channel_saved',device:setupRef,request:request.request,revision:'offer',zone:0,leds:27,topology:'c'.repeat(64)};
 reply({...result,status:'failed',message:'Запрос устарел.',refresh:true});
 assert.match(status.textContent,/устарел/);
 assert.equal(discovery.hidden,false);
 submit();
 const stale=commands.at(-1);
 inventory(stale,{reason:'inventoryChanged',channels:[zone,{...zone,id:'1',label:'Header B',leds:12}]});
 assert.match(note.textContent,/Раскладка контроллера изменилась/);
 channel.value='1';channel.onchange();
 assert.match(find('#argb-current').textContent,/12 LED/);
 assert.equal(save.hidden,true);
 const beforeStaleSubmit=commands.length;
 submit();
 assert.equal(commands.length,beforeStaleSubmit,'stale setupRef never starts another write');
 discovery.onclick();
 assert.equal(dialog.open,false);
 assert.equal(document.activeElement,find('[data-action="retry-startup-discovery"]'));
 receiveDeviceState('status',{unconfiguredArgb:[{...controller,setupRef:freshRef}]});
 clickCard();
 const replacement=commands.at(-1);
 assert.equal(replacement.device,freshRef);
 inventory(replacement,{writable:true,revision:'fresh',channels:[{...zone,canSave:true}]});
 channel.value='0';channel.onchange();
 count.value='27';count.oninput();submit();
 const write=commands.at(-1);
 assert.equal(write.op,'argb_channel_save');
 assert.equal(write.device,freshRef);
 assert.equal(write.revision,'fresh');
 reply({...result,request:write.request,revision:write.revision,status:'saved'});
 assert.match(status.textContent,/Сохраняем/);
 reply({...result,device:freshRef,request:write.request,revision:write.revision,leds:18,status:'saved'});
 assert.match(status.textContent,/Сохраняем/);
 reply({...result,device:freshRef,request:write.request,revision:write.revision,status:'saved'});
 assert.match(status.textContent,/Настройки канала сохранены/);
 assert.match(status.textContent,/«Каналы ARGB» в свойствах подключённого OpenRGB-устройства/);
 assert.match(find('#argb-current').textContent,/27 LED/);
 find('#argb-close').onclick();
 clickCard();
 const reopen=commands.at(-1);
 assert.deepEqual(reopen,{op:'argb_channels',device:freshRef,request:write.request+1});
 inventory(reopen,{reason:'inventoryChanged',channels:[{...zone,leds:27,canSave:false}]});
 channel.value='0';channel.onchange();
 assert.match(find('#argb-current').textContent,/27 LED/);
 assert.equal(save.hidden,true,'the saved count reopens without another write');
 const beforeReopenSubmit=commands.length;
 submit();assert.equal(commands.length,beforeReopenSubmit);
 find('#argb-close').onclick();
 clickCard();
 inventory(commands.at(-1),{reason:'unsupportedTopology'});
 channel.value='0';channel.onchange();
 assert.match(note.textContent,/только предпросмотр/);
 assert.equal(save.hidden,true);
 count.value='22';count.oninput();submit();
 assert.equal(commands.at(-1).op,'argb_channels');
 find('#argb-close').onclick();
 receiveDeviceState('status',{unconfiguredArgb:[]});
 document.createElement=createElement;
}
console.log('PASS: discovered ARGB uses the opaque setupRef, fresh permission and matching readback; stale layout returns to discovery');

{
 restoreDraft(draftState);
 const submitNew=()=>{
  evaluate('nameDialog("new")');
  find('#scene-name').value='New fixture';
  find('#name-form').onsubmit({preventDefault(){}});
  return commands.at(-1);
 };
 assert.deepEqual(submitNew(),{op:'save_scene',id:null,name:'New fixture',scene});
 evaluate('window.prismestraReceive(payload)');
 assert.equal(evaluate('view'),'library','an unrelated snapshot cannot open the editor');
 evaluate('window.prismestraReceive({kind:"error",message:"Cannot write catalog"})');
 assert.equal(evaluate('view'),'library');
 assert.equal(evaluate('busy()'),false);
 submitNew();
 const firstSave=commands.length;
 const created={id:'created',name:'New fixture',scene};
 context.payload={kind:'snapshot',state:{...draftState,library:[entryA,entryB,created]}};
 evaluate('window.prismestraReceive(payload)');
 assert.equal(evaluate('view'),'editor');
 assert.equal(evaluate('selectedId'),created.id);
 assert.equal(find('.scene-status').textContent,'Сохранено в библиотеку.');
 assert.equal(document.activeElement,find('#scene-effect'));
 assert.equal(commands.at(-1).origin.id,created.id);
 assert.equal(commands.slice(firstSave).some(command=>command.op==='apply_scene'),false);
}
console.log('PASS: new scene opens its editor and focuses the effect only after a confirmed save');

{
 const templateState={...draftState,library:[plumDawn]};
 restoreDraft(templateState);
 selectScene(plumDawn.id);
 evaluate('nameDialog("clone")');
 find('#scene-name').value='My plum template';
 find('#name-form').onsubmit({preventDefault(){}});
 assert.deepEqual(commands.at(-1),{op:'save_scene',id:null,name:'My plum template',scene:plumDawn.scene});

 context.payload={kind:'snapshot',state:templateState};
 evaluate('window.prismestraReceive(payload)');
 assert.equal(evaluate('selectedId'),null);
 assert.equal(evaluate('draftName'),plumDawn.name);

 const copy={id:'plum-copy',name:'My plum template',scene:plumDawn.scene};
 const beforeAck=commands.length;
 context.payload={kind:'snapshot',state:{...templateState,library:[plumDawn,copy]}};
 evaluate('window.prismestraReceive(payload)');
 assert.equal(evaluate('view'),'editor');
 assert.equal(evaluate('selectedId'),copy.id);
 assert.equal(document.activeElement,find('#scene-effect'));
 assert.equal(commands.at(-1).origin.id,copy.id);
 assert.equal(commands.slice(beforeAck).some(command=>command.op==='apply_scene'),false);
}
console.log('PASS: copying a built-in scene focuses the effect on the confirmed copy');

const lcdBackground = {
 page:'lcd', index:0, deviceId:navLcd.id, targets:['LCD'], dirty:false,
 fields:[{key:'media',label:'Фон LCD',value:'Выбран · 12345678',choices:[],hint:'',file:true}],
};
vm.runInContext('formStages.clear();view="lcd";pendingView=null',context);
receiveDeviceState('snapshot',navFixture([navLcd],{editor:lcdBackground}));
const backgroundInput=find('#field-0');
backgroundInput.value='';
events.input({target:backgroundInput});
find('#footer-apply').onclick();
assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[{key:'media',value:''}]});
console.log('PASS: clearing the LCD background sends an explicit empty field in Apply');

{
 const displays=['lcd-a','lcd-b'].map(id=>({id,label:id,role:'lcd',driver:{type:'tt_lcd'},enabled:true}));
 const editor=(deviceId,position='')=>({page:'lcd',deviceId,index:displays.findIndex(d=>d.id===deviceId),targets:displays.map(d=>d.id),dirty:false,
  fields:[{key:'overlay',label:'Overlay',value:'true',choices:[{value:'true',label:'Yes'}]},
   {key:'sources_json',label:'Readings',value:'[{"key":"gpu","label":"GPU"}]',choices:[]},
   {key:'card_position',label:'Position',value:position,choices:[]}]});
 const displayState=(deviceId,position='')=>({...initial,profileRevision:'lcd-placement',devices:displays,
  editor:editor(deviceId,position),lcdTemperature:{device:deviceId,availability:'allAdded',choices:[],assigned:[{key:'gpu',celsius:47.5}]}});
 const position=find('[data-field="card_position"]');
 position.dataset={field:'card_position'};
 const styles=new Map();
 find('#lcd-placement-card').style={getPropertyValue:key=>styles.get(key),setProperty:(key,value)=>styles.set(key,String(value))};
 find('#lcd-placement-sensor').contains=()=>false;
 vm.runInContext('view="lcd";pendingView=null;formStages.clear()',context);
 receiveDeviceState('snapshot',displayState('lcd-a'));
 const before=commands.length;
 vm.runInContext('commitLcdPlacement(clampLcdPosition(600,800),lcdPlacementTarget())',context);
 assert.equal(position.value,'292, 404');
 assert.equal(styles.get('--lcd-card-x'),'292');
 vm.runInContext(`stageText({tagName:'INPUT',dataset:{field:'sources_json'},value:'[{"key":"gpu","label":"Edited"}]'})`,context);
 assert.equal(commands.length,before,'position and caption are local until Apply');
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[
  {key:'sources_json',value:'[{"key":"gpu","label":"Edited"}]'},{key:'card_position',value:'292, 404'},
 ]});
 receiveDeviceState('snapshot',displayState('lcd-a','292, 404'));
 receiveDeviceState('snapshot',displayState('lcd-b'));
 assert.equal(styles.get('--lcd-card-x'),'146');
 vm.runInContext('commitLcdPlacement([0,0],["lcd-placement","lcd-a"])',context);
 assert.equal(styles.get('--lcd-card-x'),'146','an old placement gesture cannot edit another LCD');
 assert.equal(find('#footer-apply').disabled,true);
}
console.log('PASS: LCD card position and label apply together and stay scoped to the selected LCD');

{
 const library=Array.from({length:100},(_,i)=>({
  id:'search-'+i,name:i===99?'Ёлка 099':`Evening ${i}`,
  scene:{...scene,effect:i===99?'gradient_wave':'breathing'},
 }));
 const effects=[{id:'gradient_wave',name:'Градиентная волна'},{id:'breathing',name:'Дыхание'}];
 vm.runInContext('formStages.clear();view="library";pendingView=null;libraryEffect="";search=""',context);
 receiveDeviceState('snapshot',{...initial,library,effects});
 const beforeSearch=commands.length;
 const query=value=>{const input=find('#search');input.id='search';input.value=value;events.input({target:input});};
 for(const value of ['ГРАДИЕНТНАЯ волна','gradient_wave','елка gradient wave']){
  query(value);
  assert.match(mainMarkup,/data-preview="search-99"/,value);
  assert.doesNotMatch(mainMarkup,/data-preview="search-98"/,value);
 }
 query('evening 98');
 assert.match(mainMarkup,/data-preview="search-98"/);
 query('gradient wave');
 events.change({target:{id:'library-effect',value:'breathing'}});
 assert.match(mainMarkup,/Сцен не найдено/);
 assert.equal(commands.length,beforeSearch,'search and filtering stay local');
}
console.log('PASS: bilingual effect and scene search across 100 saved scenes without IPC');

{
 const assignments={key:'sources',label:'Показатели и подписи',value:'ram=RAM',choices:[],hint:'',file:false};
 const choice={key:'add_source',label:'Добавить показатель',value:'',choices:[{label:'Выберите источник…',value:''},{label:'a',value:'a'}],hint:'',file:false};
 const editor={...lcdBackground,fields:[assignments,choice]};
 vm.runInContext('formStages.clear();view="lcd";pendingView=null',context);
 receiveDeviceState('snapshot',navFixture([navLcd],{editor}));
 const sourceInput=find('#field-0');
 sourceInput.value='ram=Память';
 events.input({target:sourceInput});
 const select=new Node();
 select.tagName='SELECT';
 select.dataset.field='add_source';
 select.value='a';
 events.change({target:select});
 assert.deepEqual(commands.at(-1),{op:'set_field',key:'add_source',value:'a',fields:[{key:'sources',value:'ram=Память'}]});
 const fields=[{...assignments,value:'ram=Память; a=A'},{...choice,choices:[{label:'Все источники добавлены',value:''}]}];
 receiveDeviceState('snapshot',navFixture([navLcd],{editor:{...editor,fields,dirty:true}}));
 assert.equal(find('#field-0').value,'ram=Память; a=A');
 assert.match(mainMarkup,/data-field="add_source"[^>]*>\s*<option value="" selected>Все источники добавлены/);
}
console.log('PASS: LCD source choice preserves staged labels and refreshes the editable assignments');

{
 const readings=[{key:'gpu',label:'GPU; hot spot'},{key:'cpu',label:'CPU'}];
 const fields=[
  {key:'overlay',label:'Overlay',value:'true',choices:[],hint:'',file:false},
  {key:'sources',label:'Readings',value:'cpu=Legacy',choices:[],hint:'',file:false},
  {key:'sources_json',label:'Readings',value:JSON.stringify(readings,null,2),choices:[],hint:'',file:false},
 ];
 const inputs=readings.map(({key,label})=>Object.assign(new Node(),{dataset:{lcdLabel:key},value:label}));
 const selectAll=document.querySelectorAll;
 document.querySelectorAll=selector=>selector==='[data-lcd-label]'?inputs:selectAll(selector);
 try {
  vm.runInContext('formStages.clear();view="lcd";pendingView=null',context);
  receiveDeviceState('snapshot',navFixture([navLcd],{editor:{...lcdBackground,fields}}));
  assert.match(mainMarkup,/data-lcd-label="gpu"[^>]*value="GPU; hot spot"/);
  const [gpu,cpu]=inputs;
  const apply=find('#footer-apply');
  cpu.value='CPU; edited = Lab';
  events.input({target:cpu});
  assert.equal(apply.disabled,false);
  cpu.value=readings[1].label;
  events.input({target:cpu});
  assert.equal(apply.disabled,true,'reverting an edit keeps formatted source JSON clean');

  cpu.value='CPU; edited = Lab';
  events.input({target:cpu});
  const beforeApply=commands.length;
  apply.onclick();
  assert.deepEqual(commands.slice(beforeApply),[{
   op:'apply_fields',fields:[{key:'sources_json',value:JSON.stringify([
    {key:'gpu',label:gpu.value},{key:'cpu',label:'CPU; edited = Lab'},
   ])}],
  }]);
 } finally {
  document.querySelectorAll=selectAll;
 }
}
console.log('PASS: structured LCD labels preserve punctuation and use only the advertised IPC field');

{
 const readings=[{key:'gpu',label:'GPU'},{key:'cpu',label:'CPU'}];
 const overlay={key:'overlay',label:'Панель температур',value:'true',choices:[{value:'true',label:'Да'},{value:'false',label:'Нет'}]};
 const sources={key:'sources_json',label:'Показания',value:JSON.stringify(readings),choices:[]};
 const choice={key:'add_source',label:'Добавить показатель',value:'',choices:[{value:'',label:'Выберите источник…'},{value:'ram',label:'RAM'}]};
 let inputs=[];
 const selectAll=document.querySelectorAll;
 document.querySelectorAll=selector=>selector==='[data-lcd-label]'?inputs:selectAll(selector);
 const snapshot=(entries,dirty,choices=[choice])=>{
  inputs=entries.map(({key,label})=>Object.assign(new Node(),{dataset:{lcdLabel:key},value:label}));
  receiveDeviceState('snapshot',navFixture([navLcd],{editor:{...lcdBackground,dirty,fields:[overlay,{...sources,value:JSON.stringify(entries)},...choices]}}));
 };
 const select=(key,value)=>events.change({target:Object.assign(new Node(),{tagName:'SELECT',dataset:{lcdReplace:key},value})});
 const remove=key=>events.click({target:{closest:()=>({dataset:{lcdRemove:key},hasAttribute:()=>true})}});
 try {
  vm.runInContext('formStages.clear();view="lcd";pendingView=null',context);
  snapshot(readings,false);
  const beforeChanges=commands.length;
  assert.match(mainMarkup,/data-lcd-replace="cpu"/);
  inputs[1].value='Память; лаборатория';
  events.input({target:inputs[1]});
  select('cpu','ram');
  const replaced=[readings[0],{key:'ram',label:'Память; лаборатория'}];
  assert.deepEqual(commands.at(-1),{op:'set_field',key:'sources_json',value:JSON.stringify(replaced),fields:[]});
  snapshot(replaced,true);
  assert.match(find('#draft-feedback-message').textContent,/Показания в черновике: GPU, Память; лаборатория/);
  assert.equal(vm.runInContext('currentGenericStages().length',context),0,'the replacement acknowledges the staged label only once');
  inputs[0].value='';
  events.input({target:inputs[0]});
  remove('gpu');
  assert.deepEqual(commands.at(-1),{op:'set_field',key:'sources_json',value:JSON.stringify([replaced[1]]),fields:[]});
  snapshot([replaced[1]],true);
  remove('ram');
  assert.deepEqual(commands.at(-1),{op:'set_field',key:'sources_json',value:'[]',fields:[]});
  snapshot([],true);
  assert.match(find('#draft-feedback-message').textContent,/Выберите показатель или выключите панель/);
  assert.equal(find('#draft-feedback-reading').hidden,false);
  assert.equal(find('#draft-feedback-overlay').hidden,false);
  assert.ok(commands.slice(beforeChanges).every(command=>command.op==='set_field'),'row edits never apply the LCD or scene');
  const full=Array.from({length:32},(_,index)=>({key:'sensor-'+index,label:'Reading '+index}));
  snapshot(full,true,[{...choice,choices:[{value:'',label:'Достигнут предел показателей'}]},
   {key:'replace_source',label:'Заменить показание',value:'',choices:[{value:'sensor-32',label:'sensor-32'}]}]);
  assert.doesNotMatch(mainMarkup,/data-field="add_source"/,'the full panel cannot append a reading');
  assert.match(mainMarkup,/data-lcd-replace="sensor-0"[^>]*>\s*<option[^>]*>Заменить…<\/option>\s*<option value="sensor-32"/);
  select('sensor-0','sensor-32');
  assert.deepEqual(commands.at(-1),{op:'set_field',key:'sources_json',value:JSON.stringify([{key:'sensor-32',label:'Reading 0'},...full.slice(1)]),fields:[]});
 } finally {
  document.querySelectorAll=selectAll;
 }
}
console.log('PASS: LCD replaces and removes readings through the draft and explains an empty panel before Apply');

async function checkOutputStatusCopy() {
 const [selected,neighbor]=['private-output-id','private-neighbor-id'].map(id=>({
  id,label:'Private room',role:'canvas',driver:{type:'open_rgb',endpoint:'192.0.2.42:6742'},
  leds:56,rate_hz:48,enabled:true
 }));
 const privateError='Failed to open C:\\Users\\Fixture\\profile.json with token fixture-secret';
 const snapshot = devices => {
  const index=devices.indexOf(selected);
  receiveDeviceState('snapshot',{
   ...initial,devices,draftDevices:devices,detail:privateError,error:privateError,
   editor:{page:'devices',deviceId:selected.id,index,targets:devices.map(({label})=>label),fields:[],dirty:false},
   deviceActivity:{labels:{[selected.id]:'Кадры отправлены',[neighbor.id]:'Кадры отправлены'},
    framesSent:{[selected.id]:'7',[neighbor.id]:'100'}}
  });
 };
 const writes=[];
 let denied=false;
 context.navigator={clipboard:{writeText:async text=>{
  if(denied)throw new Error(privateError);
  writes.push(text);
 }}};
 const feedback=find('#output-copy-result');
 const click = async id => {
  const button=new Node();
  button.dataset={action:'copy-output-status',copyOutput:id};
  button.focus();
  events.click({target:{closest:()=>button}});
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(document.activeElement,button);
 };
 vm.runInContext('formStages.clear();view="devices";pendingView=null',context);
 snapshot([neighbor,selected]);
 assert.match(mainMarkup,/data-copy-output="private-output-id">Скопировать статус/);
 assert.doesNotMatch(mainMarkup,/data-copy-output="private-neighbor-id"/);
 const beforeCopy=commands.length;
 await click(neighbor.id);
 assert.deepEqual(writes,[],'stale or neighboring action cannot copy');
 await click(selected.id);
 assert.deepEqual(writes,['Транспорт: OpenRGB\nСостояние: Отправлено на устройство\nОтправлено обновлений: 7']);
 assert.equal(feedback.textContent,'Статус скопирован');
 snapshot([selected,neighbor]);
 receiveDeviceState('status',{deviceActivity:{labels:{[selected.id]:'Кадры отправлены'},
  framesSent:{[selected.id]:'18446744073709551615',[neighbor.id]:'100'}}});
 await click(selected.id);
 assert.match(writes.at(-1),/обновлений: 18446744073709551615$/);
 receiveDeviceState('status',{deviceActivity:{labels:{[selected.id]:'Кадры отправлены'},
  framesSent:{[selected.id]:'7\n'+privateError}}});
 await click(selected.id);
 assert.equal(writes.at(-1),'Транспорт: OpenRGB\nСостояние: Отправлено на устройство');
 receiveDeviceState('status',{deviceActivity:{labels:{[selected.id]:privateError},
  reasons:{[selected.id]:'endpointLeaseBusy'},framesSent:{[neighbor.id]:'100'}}});
 await click(selected.id);
 assert.equal(writes.at(-1),'Транспорт: OpenRGB\nСостояние: Подключение занято другим выходом Prismestra');
 receiveDeviceState('status',{deviceActivity:{labels:{[selected.id]:privateError}}});
 await click(selected.id);
 assert.equal(writes.at(-1),'Транспорт: OpenRGB\nСостояние: Нет данных о состоянии');
 assert.equal(commands.length,beforeCopy,'copy issues no host commands');
 const connecting={deviceActivity:{labels:{[selected.id]:'Подключается',[neighbor.id]:'Кадры отправлены'}}};
 receiveDeviceState('status',{profileRevision:'profile-A',startupStatus:'applied',...connecting});
 receiveDeviceState('status',{scene:{...scene,brightness:29}});
 assert.equal(vm.runInContext('deviceStatus(state.devices[0])',context),'Подключается',
  'the latest scene does not inherit the automatic startup result');
 receiveDeviceState('status',{profileRevision:'profile-B'});
 assert.equal(vm.runInContext('deviceStatus(state.devices[0])',context),'Подключается',
  'a new profile does not inherit the automatic startup result');
 await click(selected.id);
 assert.equal(writes.at(-1),'Транспорт: OpenRGB\nСостояние: Подключается');
 vm.runInContext('activateScene({...state.scene,brightness:37},null,true)',context);
 const {request,scene:submittedScene}=commands.at(-1);
 assert.equal(commands.at(-1).op,'apply_scene');
 const afterApply=commands.length;
 const applied=request=>vm.runInContext(
  'window.prismestraReceive('+JSON.stringify({kind:'scene_activation',request,status:'applied',output:'active_rgb'})+')',context);
 applied(request+1);
 await click(selected.id);
 assert.equal(writes.at(-1),'Транспорт: OpenRGB\nСостояние: Подключается');
 applied(request);
 await click(selected.id);
 assert.equal(writes.at(-1),'Транспорт: OpenRGB\nСостояние: Подключается','the receipt does not describe the previous scene');
 receiveDeviceState('status',{scene:submittedScene,...connecting});
 await click(selected.id);
 assert.equal(writes.at(-1),'Транспорт: OpenRGB\nСостояние: Подключается\nСцена принята приложением');
 assert.equal(vm.runInContext('deviceStatus(state.devices[0])',context),'Подключается · Сцена принята приложением');
 receiveDeviceState('status',{profileRevision:'profile-C',...connecting});
 await click(selected.id);
 assert.equal(writes.at(-1),'Транспорт: OpenRGB\nСостояние: Подключается');
 assert.equal(commands.length,afterApply,'copy and status updates issue no host commands');
 denied=true;
 await click(selected.id);
 assert.equal(feedback.textContent,'Не удалось скопировать статус');
 assert.equal(commands.length,afterApply,'clipboard denial issues no host commands');
 receiveDeviceState('snapshot',{...initial,draftDevices:[selected],
  editor:{page:'devices',deviceId:selected.id,index:0,targets:[selected.label],fields:[],dirty:true}});
 assert.doesNotMatch(mainMarkup,/data-copy-output/,'draft-only output has no runtime status to copy');
 console.log('PASS: selected runtime status copies only allowlisted text and its validated counter, with local clipboard feedback');

{
 const target={id:'journal-one',label:'Fixture <RGB>',role:'canvas',driver:{type:'open_rgb'},enabled:true};
 const other={...target,id:'journal-two',label:'Other fixture'};
 const lcd={...target,id:'journal-lcd',role:'lcd'};
 const devices=[target,other,lcd];
 const editor={page:'devices',deviceId:target.id,index:0,targets:devices.map(device=>device.label),fields:[],dirty:false};
 const fixture=navFixture(devices,{recoveryJournal:true,profileRevision:'journal-A',editor});
 evaluate('formStages.clear();view="devices";pendingView=null;commandPending=false');
 receiveDeviceState('snapshot',{...fixture,recoveryJournal:false});
 assert.doesNotMatch(mainMarkup,/open-recovery-journal/);
 receiveDeviceState('status',{recoveryJournal:true});
 assert.match(mainMarkup,/data-journal-device="journal-one"/);
 const click=(action,node)=>{
  const button=node??new Node();
  button.dataset.action=action;
  events.click({target:{closest:()=>button}});
 };
 const opener=new Node();
 opener.isConnected=true;
 opener.dataset={journalDevice:target.id};
 click('recovery-journal',opener);
 const first=commands.at(-1);
 assert.deepEqual(first,{op:'recovery_journal',request:first.request,device:target.id});
 assert.equal(find('#recovery-journal-dialog').open,true);
 function response(request,status,entries=[],truncated=false){
  evaluate('window.prismestraReceive('+JSON.stringify({kind:'recovery_journal',request,status,entries,truncated})+')');
 }
 const lost={deviceId:target.id,attribution:'verified',event:'frame_lost',occurredAtUtcMs:1735689600000,incidentId:'shared',
  fromGeneration:'7',generation:'7',buildVersion:'<0.2.4>',revision:'d'.repeat(40),raw:'private fixture text'};
 const resumed={...lost,event:'frame_resumed',occurredAtUtcMs:1735689601000,generation:'8'};
 response(first.request,'ok',[resumed,lost,{...resumed,deviceId:other.id}],true);
 const entries=find('#journal-entries');
 assert.match(entries.innerHTML,/Fixture &lt;RGB&gt;.*OpenRGB · <code>journal-one<\/code>/s);
 assert.match(entries.innerHTML,/Передача возобновилась.*Передача прервалась/s);
 assert.match(entries.innerHTML,/&lt;0\.2\.4&gt; · dddddddd/);
 assert.doesNotMatch(entries.innerHTML,/private fixture text|Other fixture|Парного события/);
 assert.match(find('#journal-status').textContent,/последняя доступная часть/);
 click('recovery-journal-refresh');
 const refreshing=commands.at(-1);
 click('recovery-journal-refresh');
 assert.equal(commands.at(-1).request,refreshing.request,'only one read per refresh');
 click('recovery-journal-all');
 const all=commands.at(-1);
 assert.deepEqual(all,{op:'recovery_journal',request:all.request});
 response(refreshing.request,'invalid_device');
 assert.match(find('#journal-status').textContent,/Читаем журнал/);
 response(all.request,'ok',[resumed,lost,{...resumed,deviceId:other.id}]);
 assert.match(entries.innerHTML,/Other fixture.*Парного события/s);
 assert.equal((entries.innerHTML.match(/class="journal-incident"/g)||[]).length,2);
 click('recovery-journal-refresh');
 response(commands.at(-1).request,'busy');
 assert.match(find('#journal-status').textContent,/Журнал занят/);
 click('recovery-journal-refresh');
 response(commands.at(-1).request,'ok');
 assert.match(find('#journal-status').textContent,/не найдено/);
 click('recovery-journal-close');
 click('recovery-journal',opener);
 const old=commands.at(-1);
 receiveDeviceState('status',{profileRevision:'journal-B'});
 assert.equal(find('#recovery-journal-dialog').open,false);
 assert.equal(document.activeElement,opener);
 const otherProfile={...target,label:'Profile B strip',driver:{type:'wled_ddp'}};
 receiveDeviceState('snapshot',navFixture([otherProfile],{
  recoveryJournal:true,profileRevision:'journal-B',editor:{...editor,targets:[otherProfile.label]}
 }));
 assert.match(mainMarkup,/Profile B strip/);
 click('recovery-journal',opener);
 const nextProfileRead=commands.at(-1);
 assert.equal(nextProfileRead.device,old.device);
 response(old.request,'ok',[lost]);
 assert.match(find('#journal-status').textContent,/Читаем журнал/);
 assert.equal(entries.innerHTML,'');
 response(nextProfileRead.request,'ok',[{...lost,attribution:undefined},{...lost,attribution:'legacy'}]);
 assert.match(find('#journal-status').textContent,/не найдено/);
 assert.equal(entries.innerHTML,'','a fresh reply cannot attribute ID-only entries to another binding');
 click('recovery-journal-refresh');
 response(commands.at(-1).request,'ok',[{...lost,incidentId:'new-profile'}]);
 assert.match(entries.innerHTML,/Profile B strip.*WLED/s);
 assert.doesNotMatch(entries.innerHTML,/Fixture &lt;RGB&gt;/);
 click('recovery-journal-close');

 const edited={id:'preview-B',name:'Room.json',format:'json'};
 const previousOutput={...edited,id:'applied-A'};
 const preview=navFixture([otherProfile],{recoveryJournal:true,profileRevision:'preview-B',
  editor:{...editor,targets:[otherProfile.label]},profileFiles:{edited,output:previousOutput,startup:null}});
 receiveDeviceState('snapshot',preview);
 const priorRead=commands.filter(command=>command.op==='recovery_journal').length;
 click('recovery-journal',opener);
 assert.match(find('#journal-status').textContent,/Подсветка использует другой профиль/);
 assert.equal(commands.filter(command=>command.op==='recovery_journal').length,priorRead);
 response(nextProfileRead.request,'ok',[lost]);
 assert.equal(entries.innerHTML,'','a verified event from the output profile must not show during a different preview');
 receiveDeviceState('status',{profileFiles:{edited,output:edited,startup:null}});
 const alignedRead=commands.at(-1);
 assert.equal(alignedRead.op,'recovery_journal');
 assert.equal(alignedRead.device,target.id);
 response(alignedRead.request,'ok',[{...lost,incidentId:'applied-b'}]);
 assert.match(entries.innerHTML,/Profile B strip.*WLED/s);
 click('recovery-journal-refresh');
 const pendingRead=commands.at(-1);
 receiveDeviceState('status',{profileFiles:{edited,output:previousOutput,startup:null}});
 response(pendingRead.request,'ok',[lost]);
 assert.equal(entries.innerHTML,'','changing the output owner invalidates an in-flight reply');
 assert.match(find('#journal-status').textContent,/Подсветка использует другой профиль/);
 click('recovery-journal-close');
 evaluate('view="settings";render()');
 assert.match(mainMarkup,/Диагностика.*id="open-recovery-journal"/s);
 evaluate('view="connections";render()');
 receiveDeviceState('snapshot',{...fixture,nativeForm:{page:'connections',fields:[{id:1801,value:'1',kind:'select',
  label:'Device',choices:[],enabled:true}],actions:[],notes:[]}});
 assert.match(mainMarkup,/data-journal-device="journal-two"/);
 receiveDeviceState('snapshot',navFixture());
 console.log('PASS: recovery journal scopes reads, pairs events, handles empty and busy results, and ignores stale profiles');
}

{
 const canvasPlacement={width:13,height:11,objects:[{id:'strip',label:'Strip <1>',bounds:[1,1,2,1]}]};
 restoreDraft({...draftState,canvasPlacement});
 evaluate('view="editor";pendingView=null;commandPending=false;awaitingCommandAck=false;openPlacement()');
 assert.deepEqual(commands.at(-1),{op:'page',page:'devices'});
 context.payload={kind:'snapshot',state:{...draftState,canvasPlacement,draftMapRevision:'7',editor:{page:'devices',dirty:false}}};
 evaluate('window.prismestraReceive(payload)');
 assert.match(evaluate('renderPlacementObjects()'),/Strip &lt;1&gt;/);
 assert.match(evaluate('renderPlacementPicker(placementDevices())'),/value="strip" selected/);
 canvasPlacement.objects.push({id:'overlap',label:'Strip <1>',bounds:[1,1,2,1]});
 events.change({target:{id:'placement-picker',value:'overlap'}});
 assert.match(evaluate('renderPlacementPicker(placementDevices())'),/value="overlap" selected>Strip &lt;1&gt; · 1/);
 assert.match(evaluate('renderPlacementObjects()'),/aria-label="Strip &lt;1&gt; · 2"/);
 canvasPlacement.devicePreview=true;
 canvasPlacement.objects[0].bounds=[0,0,12,10];
 assert.match(evaluate('renderPlacementObjects()'),/class="placement-object" id="placement-strip"[^>]+left:50%;top:50%/);
 const canvas=find('#placement-leds');
 const dots=[];
 const paint={scale(){},strokeRect(){},beginPath(){},ellipse(x,y,r){dots.push({x,y,r});},fill(){},stroke(){}};
 Object.assign(canvas,{clientWidth:130,clientHeight:110,getContext:()=>paint});
 canvasPlacement.objects[1].bounds=[8,8,9,8];
 evaluate('syncPlacementPreview()');
 const firstPreview=commands.at(-1);
 assert.equal(firstPreview.device,'overlap');
 const reply=(command,points,total=points.length)=>{
  context.geometryReply={kind:'canvas_device_preview',device:command.device,request:command.request,
   revision:command.revision,availability:'ready',preview:{offset:command.offset,total,entries:points}};
  evaluate('window.prismestraReceive(geometryReply)');
 };
 reply(firstPreview,[{x:8,y:8,color:0xff6600}]);
 const otherPreview=commands.at(-1);
 assert.equal(otherPreview.device,'strip','geometry continues to the other mapped device');
 reply({...otherPreview,request:otherPreview.request+1},[{x:2,y:2}]);
 dots.length=0;
 reply(otherPreview,[{x:2,y:2,color:0x00ff00}]);
 assert.deepEqual(dots.map(dot=>[dot.x,dot.y]),[[2.5,2.5],[8.5,8.5]],'both devices are painted without dragging');
 const beforeClick=commands.length;
 events.click({clientX:25,clientY:25,target:{id:'stage',closest:()=>null,getBoundingClientRect:()=>({left:0,top:0,width:130,height:110})}});
 assert.equal(evaluate('placementSelection'),'strip');
 assert.equal(commands.length,beforeClick,'selecting a cached device sends no request');
 assert.match(evaluate('renderPlacementObjects()'),/id="placement-strip"[^>]*aria-pressed="true"/);
 assert.match(evaluate('renderPlacementControls(placementDevices())'),/id="placement-grow"[^>]*>Увеличить масштаб/);
 assert.equal((evaluate('renderPlacementObjects()').match(/data-placement-corner=/g)||[]).length,4);
 evaluate('placementPreview=null;syncPlacementPreview()');
 const page1=commands.at(-1),first24=Array.from({length:24},(_,led)=>({x:1+led%6,y:1+Math.floor(led/6),color:led,led}));
 reply(page1,first24,25);
 const page2=commands.at(-1);
 assert.equal(page2.device,'strip');assert.equal(page2.offset,24,'native pagination uses offset + entries with no next_offset');
 assert.equal(evaluate('currentPlacementPreview().availability'),'pending');
 reply(page2,[{x:7,y:3,led:24,color:0xff5500}],25);
 assert.equal(evaluate('currentPlacementPreview().entries.length'),25);
 assert.equal(evaluate('currentPlacementPreview().availability'),'ready');
 const scale=(points,pct,bounds)=>JSON.parse(evaluate(`JSON.stringify(scaledPlacement(${JSON.stringify(bounds)},${JSON.stringify(points)},${pct},state.canvasPlacement))`));
 const points=[{x:2,y:2,led:2,color:8},{x:3,y:2,led:0,color:9},{x:5,y:2,led:1,color:10}];
 assert.deepEqual(scale(points,200,[2,2,5,2]).entries.map(({x,led,color})=>[x,led,color]),[[1,2,8],[3,0,9],[7,1,10]],'half-cell rounding matches Rust and keeps LED order');
 assert.equal(scale(points,10,[2,2,5,2]).problem,'overlap');
 assert.equal(scale([{x:0,y:0},{x:3,y:0}],101,[0,0,3,0]).problem,'edge','native rejects outside before rounding');
 evaluate('clearTimeout(placementTimer);placementPreview.pending=null');
 canvas.clientWidth=0;
 const delta=(x,y)=>JSON.parse(evaluate(`JSON.stringify(placementDelta({x:100,y:100,cellX:10,cellY:20,minX:-1,maxX:3,minY:-2,maxY:1},${x},${y}))`));
 assert.deepEqual(delta(148,185),{dx:5,dy:4,problem:'edge'});
 assert.deepEqual(delta(78,55),{dx:-2,dy:-2,problem:'edge'});
 assert.deepEqual(delta(119,82),{dx:2,dy:-1,problem:null});
 canvasPlacement.objects[0].bounds=[1,1,2,1];
 evaluate('movePlacement("strip","7",1,0)');
 assert.deepEqual(commands.at(-1),{op:'move_canvas_device',device:'strip',revision:'7',dx:1,dy:0});
 context.payload.state.editor.dirty=true;
 evaluate('window.prismestraReceive(payload)');
 assert.equal(evaluate('pageHasEdits()'),true);
 evaluate('changeView("library")');
 assert.equal(evaluate('view'),'editor');
 assert.equal(evaluate('send({op:"save"},true)'),false);
 evaluate('draft.brightness=(state.scene.brightness+1)%100;syncControls()');
 const draftMessage=find('#draft-feedback-message');
 assert.match(draftMessage.textContent,/Раскладка не применена/);
 assert.equal(find('#footer-apply').disabled,false);
 assert.equal(find('#footer-apply').title,'Применить раскладку RGB');
 assert.equal(find('#draft-feedback-discard').hidden,false);
 assert.equal(find('#draft-feedback-overlay').hidden,true);
 const clickDraft=(action,id)=>events.click({target:{closest:()=>({id,dataset:{action},hasAttribute:()=>false})}});
 const beforeApply=commands.length;
 find('#footer-apply').onclick();
 assert.equal(commands.length,beforeApply+1,'the footer applies the layout without also applying the scene');
 assert.deepEqual(commands.at(-1),{op:'apply_document'});
 receiveDeviceState('snapshot',{...context.payload.state,pending:true});
 assert.match(draftMessage.textContent,/Раскладка не применена/);
 receiveDeviceState('status',{pending:false,error:null});
 assert.match(draftMessage.textContent,/Раскладка не применена/);
 receiveDeviceState('snapshot',{...draftState,canvasPlacement,editor:{page:'devices',dirty:false}});
 assert.equal(draftMessage.textContent,'');
 assert.equal(find('#footer-apply').title,'Применить сцену','the scene draft stays available after confirming the layout');
 assert.equal(find('#footer-apply').disabled,false);
 receiveDeviceState('snapshot',{...draftState,canvasPlacement,editor:{page:'devices',dirty:true}});
 evaluate('changeView("library")');
 find('#footer-apply').onclick();
 const fault={...draftState,canvasPlacement,pending:true,error:'Сбой подключения',status:'Не удалось применить: Сбой подключения',editor:{page:'devices',dirty:false}};
 receiveDeviceState('snapshot',fault);
 assert.match(draftMessage.textContent,/Сбой подключения/);
 assert.equal(find('#draft-feedback-retry').hidden,false);
 clickDraft('retry-document','draft-feedback-retry');
 assert.deepEqual(commands.at(-1),{op:'retry_document'});
 const beforeRetry=commands.length;
 clickDraft('retry-document','draft-feedback-retry');
 assert.equal(commands.length,beforeRetry);
 receiveDeviceState('snapshot',{...fault,error:null,status:'Повторная проверка подключений…'});
 assert.equal(find('#draft-feedback-retry').hidden,true);
 assert.match(draftMessage.textContent,/Сбой подключения/);
 receiveDeviceState('snapshot',{...draftState,canvasPlacement,editor:{page:'devices',dirty:false}});
 assert.equal(draftMessage.textContent,'');
 receiveDeviceState('snapshot',{...draftState,canvasPlacement,editor:{page:'devices',dirty:true}});
 evaluate('changeView("library")');
 find('#footer-apply').onclick();
 evaluate('window.prismestraReceive({kind:"error",message:"Ошибка применения раскладки"})');
 assert.match(draftMessage.textContent,/Ошибка применения раскладки/);
 assert.equal(find('#native-error').hidden,true,find('#native-error').innerHTML);
 clickDraft('revert-document');
 assert.deepEqual(commands.at(-1),{op:'revert_document'});
 assert.match(draftMessage.textContent,/Ошибка применения раскладки/);
 receiveDeviceState('snapshot',{...draftState,canvasPlacement,editor:{page:'devices',dirty:false}});
 assert.equal(draftMessage.textContent,'');
 evaluate('changeView("library")');
 assert.equal(evaluate('view'),'library');
}
console.log('PASS: scene placement uses the device draft and guards navigation and profile save until apply or revert');
}
function checkSearchRetryRecovery(testContext, label) {
 const receive=payload=>{
  testContext.payload=payload;
  vm.runInContext('window.prismestraReceive(payload)',testContext);
 };
 const click=action=>events.click({target:{closest:()=>({dataset:{action},hasAttribute:()=>true})}});
 vm.runInContext('formStages.clear();view="library";pendingView=null',testContext);
 receive({kind:'snapshot',state:{...structuredClone(initial),startupDiscoveryRetry:false}});
 receive({kind:'error',code:'startupDiscoveryRetry',message:'Search is busy'});
 const banner=find('#native-error');
 assert.ok(banner.innerHTML.includes(`id="startup-discovery-retry-error">${label}</button>`));
 assert.doesNotMatch(banner.innerHTML,/data-action="retry-document"/);
 const before=commands.length;
 click('retry-startup-discovery');
 assert.equal(commands.length,before,'unavailable discovery does not dispatch');
 receive({kind:'status',state:{startupDiscoveryRetry:true}});
 click('retry-startup-discovery');
 click('retry-startup-discovery');
 assert.deepEqual(commands.slice(before),[{op:'retry_startup_discovery'}]);
 receive({kind:'error',message:'Connection configuration requested recovery'});
 assert.match(banner.innerHTML,/data-action="retry-document"/);
 assert.doesNotMatch(banner.innerHTML,/id="startup-discovery-retry-error"/);
 click('retry-document');
 assert.deepEqual(commands.at(-1),{op:'retry_document'});
}
function checkEnglishApplicationLanguage() {
 checkSearchRetryRecovery(context,'Повторить поиск');
 document.documentElement={lang:'ru'};
 document.activeElement=null;
 const preview=vm.createContext({
  document,window:{addEventListener:(name,fn)=>events[name]=fn,
   ipc:{postMessage:value=>commands.push(JSON.parse(value))},location:{protocol:'http:',search:'?lang=ru'},prismestraLanguage:'en'},
  requestAnimationFrame:fn=>rafQueue.push(fn),CSS:{escape:value=>value},URLSearchParams,
  structuredClone,TextEncoder,performance,setTimeout:()=>1,clearTimeout(){},console
 });
 vm.runInContext(source,preview);
 preview.alicePartialBatch=alicePartialBatch;
 preview.aliceEmptyCatalog=aliceEmptyCatalog;
 assert.equal(vm.runInContext('aliceStatusText(aliceEmptyCatalog)',preview),'No lights are available.');
 assert.equal(vm.runInContext('aliceStatusText(alicePartialBatch)',preview),
  'Yandex didn’t confirm every command. Some lights may already have changed. Prismestra won’t retry automatically.');
 const receive=(kind,state)=> {
  preview.payload={kind,state};
  vm.runInContext('window.prismestraReceive(payload)',preview);
 };
 assert.equal(document.documentElement.lang,'en');
 assert.match(mainMarkup,/Connecting to Prismestra/);
 receive('snapshot',{...initial,startupStatus:'searching',status:'Ищу устройства'});
 assert.match(find('nav').innerHTML,/data-view="devices"[^>]*aria-label="Devices"/);
 assert.match(mainMarkup,/<h1>Scenes<\/h1>/);
 assert.match(find('#player-status').textContent,/Looking for supported devices/);
 events.click({target:{closest:()=>({dataset:{view:'devices'}})}});
 assert.deepEqual(commands.at(-1),{op:'page',page:'devices'});
 receive('snapshot',{...initial,editor:{page:'devices',index:0,targets:[],fields:[]},
  startupStatus:'empty',startupDiscoveryRetry:true,startupEmptySearchResult:'continuing'});
 assert.match(mainMarkup,/<h1>Devices<\/h1>/);
 assert.match(mainMarkup,/data-action="retry-startup-discovery"[^>]*>Find devices/);
 assert.match(find('#startup-empty-search').textContent,/continue in the background/);
 receive('status',{startupStatus:'unconfiguredArgb',startupEmptySearchResult:null,
  status:'Найдены контроллеры ARGB',unconfiguredArgb:[{label:'Empty ARGB',channels:[]}]});
 assert.match(find('#player-status').textContent,/Found ARGB controllers with no LEDs configured/);
 assert.match(mainMarkup,/aria-label="View ARGB channels: Empty ARGB">View ARGB channels/);
 assert.equal(find('#startup-empty-search').hidden,true);
 const retry={dataset:{action:'retry-startup-discovery'},hasAttribute:()=>true};
 events.click({target:{closest:()=>retry}});
 assert.deepEqual(commands.at(-1),{op:'retry_startup_discovery'});
 preview.payload={kind:'error',code:'startupDiscoveryRetry',message:'Сбой <details>'};
 vm.runInContext('window.prismestraReceive(payload)',preview);
 assert.match(find('#native-error').innerHTML,/Could not start device search.*Technical details.*Сбой &lt;details&gt;/);
 assert.doesNotMatch(find('#native-error').innerHTML,/data-action="retry-document"/);
 receive('status',{startupStatus:'failed',status:'Сбой SDK'});
 assert.match(find('#player-status').textContent,/Automatic setup could not finish/);
 assert.equal(find('#player-status').title,find('#player-status').textContent);
 receive('status',{startupStatus:null,status:'Сцена сохранена'});
 assert.equal(find('#player-status').textContent,'Scene saved');
 const device={id:'output1',label:'Личный RGB',role:'rgb',enabled:true,driver:{type:'open_rgb'},leds:8,rate_hz:30};
 receive('snapshot',{...initial,devices:[device],deviceActivity:{labels:{output1:'Кадры отправлены'}},
  editor:{page:'devices',index:0,targets:['Личный RGB'],fields:[]}});
 assert.match(mainMarkup,/Личный RGB.*Sent to device/s,'user labels are preserved and output activity is localized');
 events.click({target:{closest:()=>({dataset:{view:'settings'}})}});
 assert.deepEqual(commands.at(-1),{op:'page',page:'settings'});
 receive('snapshot',{...initial,preferredUiLanguage:'en'});
 assert.match(mainMarkup,/Application language.*value="en" lang="en" selected/s);
 const englishAliceStages=vm.runInContext(`[
  aliceStatusText('Ждём подтверждения в браузере. Войдите через Яндекс ID и вернитесь в Prismestra.'),
  aliceStatusText('Ответ получен. Получаем доступ от Яндекса…'),
  aliceStatusText('Загружаем доступные лампы…'),
  aliceStatusText('Не удалось получить доступ от Яндекса. Повторите вход.'),
  aliceStatusText('Не удалось загрузить список ламп. Повторите попытку.'),
  aliceStatusText('Вход отменён или доступ не разрешён. Начните вход заново.'),
  aliceStatusText('Результат команды не подтверждён. Автоматического повтора не будет. Последнее наблюдение перед командой: лампа была включена. Текущая доступность неизвестна.'),
  aliceStatusText('Результат команды не подтверждён. Автоматического повтора не будет. Последнее наблюдение перед командой: лампа была выключена. Текущая доступность неизвестна.'),
 ]`,preview);
 assert.deepEqual(Array.from(englishAliceStages),[
  'Waiting for your browser. Sign in with Yandex ID, then return to Prismestra.',
  'Browser response received. Getting access from Yandex…',
  'Loading available lights…',
  'Could not get access from Yandex. Sign in again.',
  'Could not load available lights. Try again.',
  'Sign-in was cancelled or access was denied. Start sign-in again.',
  'Yandex didn’t confirm the result. Prismestra won’t retry automatically. Before the command, the lamp was on. Check the lamp before trying again.',
  'Yandex didn’t confirm the result. Prismestra won’t retry automatically. Before the command, the lamp was off. Check the lamp before trying again.',
 ]);
 const select=find('#ui-language');
 select.id='ui-language';
 select.value='ru';
 const beforeLanguage=commands.length;
 events.change({target:select});
 events.change({target:select});
 assert.equal(commands.length,beforeLanguage,'changing a preference only stages it');
 assert.match(find('#ui-language-status').textContent,/Language is not saved yet.*full restart/);
 assert.equal(find('#footer-apply').disabled,false);
 find('#footer-apply').onclick();
 assert.match(find('#ui-language-status').textContent,/Saving language/);
 assert.deepEqual(commands.slice(beforeLanguage),[{op:'set_ui_language',language:'ru'}]);
 preview.payload={kind:'error',code:'uiLanguage',message:'Write failed'};
 vm.runInContext('window.prismestraReceive(payload)',preview);
 assert.equal(select.value,'ru','a failed write keeps the pending preference');
 assert.match(find('#native-error').innerHTML,/Could not save the application language/);
 assert.doesNotMatch(find('#native-error').innerHTML,/retry-document/);
 find('#footer-apply').onclick();
 receive('snapshot',{...initial,preferredUiLanguage:'ru'});
 assert.match(mainMarkup,/value="ru" lang="ru" selected/);
 assert.match(mainMarkup,/Exit Prismestra completely/);
 assert.equal(document.documentElement.lang,'en','the running shell keeps its language until reopen');
 assert.doesNotMatch(mainMarkup,/id="sign-in-startup"/,'portable profile has no startup setting');
 const installedSettings={...initial,installedProfile:true};
 const beforeStartup=commands.length;
 receive('snapshot',{...installedSettings,signInStartup:{enabled:null,pending:false,error:null}});
 assert.deepEqual(commands.slice(beforeStartup),[{op:'read_sign_in_startup'}]);
 assert.match(mainMarkup,/id="sign-in-startup"[^>]*disabled.*Checking sign-in startup/s);
 receive('snapshot',{...installedSettings,signInStartup:{enabled:false,pending:false,error:null}});
 const startup=find('#sign-in-startup');
 startup.id='sign-in-startup';
 startup.checked=true;
 const beforeStartupEdit=commands.length;
 events.change({target:startup});
 assert.equal(commands.length,beforeStartupEdit);
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'set_sign_in_startup',enabled:true});
 assert.equal(startup.checked,true,'keep the staged preference while waiting');
 assert.equal(startup.disabled,true);
 const beforePending=commands.length;
 receive('snapshot',{...installedSettings,signInStartup:{enabled:false,pending:true,error:null}});
 startup.checked=true;events.change({target:startup});
 assert.equal(commands.length,beforePending);
 receive('snapshot',{...installedSettings,signInStartup:{enabled:false,pending:false,error:'Approval <cancelled>'}});
 assert.match(mainMarkup,/Approval &lt;cancelled&gt;/);
 assert.match(mainMarkup,/id="sign-in-startup"[^>]*checked/);
 assert.equal(find('#footer-apply').disabled,false);
 find('#footer-apply').onclick();
 receive('snapshot',{...installedSettings,signInStartup:{enabled:true,pending:false,error:null}});
 assert.match(mainMarkup,/id="sign-in-startup"[^>]*checked/);
 startup.checked=false;events.change({target:startup});
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'set_sign_in_startup',enabled:false});
 receive('snapshot',{...installedSettings,signInStartup:{enabled:false,pending:false,error:null}});
 assert.doesNotMatch(mainMarkup,/id="sign-in-startup"[^>]*checked/);
 const readyPreferences={...installedSettings,preferredUiLanguage:'ru',signInStartup:{enabled:false,pending:false,error:null}};
 receive('snapshot',readyPreferences);
 select.value='en';events.change({target:select});
 startup.checked=true;events.change({target:startup});
 const beforePreferences=commands.length;
 find('#footer-apply').onclick();
 assert.deepEqual(commands.slice(beforePreferences),[{op:'set_sign_in_startup',enabled:true}]);
 receive('snapshot',{...readyPreferences,signInStartup:{enabled:false,pending:true,error:null}});
 assert.equal(find('#footer-apply').disabled,true);
 receive('snapshot',{...readyPreferences,signInStartup:{enabled:true,pending:false,error:null}});
 assert.deepEqual(commands.slice(beforePreferences),[{op:'set_sign_in_startup',enabled:true},{op:'set_ui_language',language:'en'}]);
 receive('snapshot',{...readyPreferences,preferredUiLanguage:'en',signInStartup:{enabled:true,pending:false,error:null}});
 assert.equal(find('#footer-apply').disabled,true);
 const sample={id:'builtin:blue-hour',builtIn:true,name:'Синий час',scene:initial.scene};
 vm.runInContext('view="library"',preview);
 receive('snapshot',{...initial,library:[sample,{...sample,id:'my-scene',builtIn:false,name:'Моя сцена'}]});
 assert.match(mainMarkup,/Blue hour.*Apply scene.*Моя сцена/s);
 events.click({target:{closest:()=>({dataset:{apply:sample.id},getAttribute:()=>null})}});
 const activate=commands.at(-1);
 assert.equal(activate.op,'apply_scene');
 preview.payload={kind:'scene_activation',request:activate.request,status:'applied',output:'no_active_rgb'};
 vm.runInContext('window.prismestraReceive(payload)',preview);
 assert.match(find('#scene-activation-'+sample.id).textContent,/applied.*No active RGB outputs/);
 checkSearchRetryRecovery(preview,'Retry search');
 checkOutputPageLanguage(preview,true);
 checkOutputPageLanguage(context,false);
 assert.equal(vm.runInContext("outputStatusLabel('Команда выключения отправлена')",preview),'Off command sent');
 assert.equal(vm.runInContext("outputStatusLabel('Команда выключения отправлена')",context),'Команда выключения отправлена');
 const installed={...initial,installedProfile:true};
 vm.runInContext('view="devices"',preview);
 receive('snapshot',{...installed,editor:{page:'devices',index:0,targets:[],fields:[],dirty:true}});
 const project=vm.runInContext('renderProfileSettings()',preview);
 assert.match(project,/data-action="save"[^>]*>Save active profile/);
 assert.match(project,/data-action="save-profile-copy"[^>]*>Save a JSON copy…/);
 assert.doesNotMatch(mainMarkup,/data-action="apply-document"/);
 const clicked=action=>events.click({target:{closest:()=>({dataset:{action},hasAttribute:()=>true})}});
 const beforeProfile=commands.length;
 clicked('save');
 clicked('save-profile-copy');
 assert.equal(commands.length,beforeProfile,'unapplied output edits block both profile writes');
 find('#footer-apply').onclick();
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 receive('snapshot',{...installed,editor:{page:'devices',index:0,targets:[],fields:[],dirty:false}});
 vm.runInContext('view="settings";render()',preview);
 clicked('save');
 assert.equal(commands.at(-1).op,'save');
 receive('snapshot',installed);
 vm.runInContext('view="settings";render()',preview);
 const beforeCopy=commands.length;
 clicked('save-profile-copy');
 assert.deepEqual(commands.slice(beforeCopy),[{op:'save_profile_copy'}],'copy must not flush the draft into installed data');
 receive('snapshot',installed);
 vm.runInContext('view="editor";draft.brightness=(state.scene.brightness+1)%100;syncControls()',preview);
 find('#footer-apply').onclick();
 assert.equal(commands.at(-1).op,'apply_scene');
 receive('snapshot',initial);
 assert.doesNotMatch(vm.runInContext('renderProfileSettings()',preview),/save-profile-copy/);
 const files={edited:{id:'edited',name:'Room.json',format:'json'},output:{id:'out',name:'Room.json',format:'json'},
  startup:{id:'startup',name:'Default.json',format:'json'}};
 vm.runInContext('sceneActivation=null;view="settings";render()',preview);
 receive('snapshot',{...installed,profileFiles:files});
 assert.match(mainMarkup,/Controls the outputs[^<]*Room\.json[^<]*a different file with the same name/);
 assert.match(mainMarkup,/On next launch[^<]*Default\.json/);
 assert.match(mainMarkup,/Go to Connections/);
 const result=message=>{preview.payload={kind:'profile_file_action',...message};vm.runInContext('window.prismestraReceive(payload)',preview);};
 clicked('export');
 const exportRequest=commands.at(-1);
 assert.deepEqual(exportRequest,{op:'export',request:1});
 receive('snapshot',{...installed,profileFiles:files});
 result({request:exportRequest.request,action:'save',outcome:'ok',file:{name:'wrong.json',format:'json'}});
 assert.match(find('#profile-operation-status').textContent,/Working on the profile/);
 const beforeAck=commands.length;
 clicked('export');assert.equal(commands.length,beforeAck);
 result({request:exportRequest.request,action:'export',outcome:'ok',file:{name:'Room.zip',format:'zip'}});
 assert.match(find('#profile-operation-status').textContent,/Room\.zip · ZIP/);
 clicked('open');
 const openRequest=commands.at(-1);
 assert.deepEqual(openRequest,{op:'open',request:2});
 result({request:openRequest.request,action:'open',outcome:'cancelled'});
 assert.match(find('#profile-operation-status').textContent,/Operation cancelled/);
 clicked('open');
 const refusedOpen=commands.at(-1);
 result({request:refusedOpen.request,action:'open',outcome:'error'});
 assert.match(find('#profile-operation-status').textContent,/could not|failed/i);
 clicked('open');
 const retriedOpen=commands.at(-1);
 assert.deepEqual(retriedOpen,{op:'open',request:refusedOpen.request+1});
 result({request:refusedOpen.request,action:'open',outcome:'cancelled'});
 assert.match(find('#profile-operation-status').textContent,/Working on the profile/);
 result({request:retriedOpen.request,action:'open',outcome:'ok',file:{name:'Preview.zip',format:'zip'}});
 assert.match(find('#profile-operation-status').textContent,/Preview\.zip · ZIP/);
 console.log('PASS: installed profile and copy are separate writes, with section Apply distinct from scene Apply');
 console.log('PASS: English native bootstrap, scenes, device status and application language persistence IPC');
 console.log('PASS: rejected discovery retries only discovery in Russian and English; other errors retain document recovery');
}
function checkOutputPageLanguage(target,isEnglish) {
 const receive=(kind,payload)=>{
  target.payload=kind==='error'?{kind,message:payload}:{kind,state:payload};
  vm.runInContext('window.prismestraReceive(payload)',target);
 };
 const selectPage=page=>vm.runInContext(`formStages.clear();pendingView=null;search="";libraryEffect="";view="${page}"`,target);
 const lcd={id:'lcd-lab',label:'Помпа <Lab>',role:'lcd',driver:{type:'tt_lcd'},leds:0,enabled:true};
 const screen={id:'screen-lab',label:'Лента',role:'ambient',driver:{type:'wled_ddp'},leds:8,enabled:true};
 const base={...initial,devices:[lcd,screen],library:[]};
 const ha={id:'ha-lab',label:'Lamp fixture',role:'canvas',driver:{type:'home_assistant'},leds:1,rate_hz:1,enabled:true};
 const legacy={id:'legacy-lab',label:'Legacy fixture',role:'ambient',driver:{type:'unsupported'},leds:7,enabled:false};
 const rgb={...screen,id:'rgb-lab',role:'canvas'};
 selectPage('devices');
 receive('snapshot',{...base,devices:[lcd,rgb,ha,legacy],deviceActivity:{labels:{[rgb.id]:'Кадры отправлены',[ha.id]:'Кадры отправлены'}},detail:'Отправлено обновлений: 2'});
 assert.match(mainMarkup,isEnglish?/USB HID · LCD media/:/USB HID · Медиа LCD/);
 assert.match(mainMarkup,isEnglish?/WLED \(DDP\) · RGB stream/:/WLED \(DDP\) · Поток RGB/);
 assert.match(mainMarkup,isEnglish?/RGB stream.*Sent to device/s:/Поток RGB.*Отправлено на устройство/s);
 assert.equal(find('#native-runtime-detail').textContent,isEnglish?'Updates sent: 2':'Отправлено обновлений: 2');
 assert.match(mainMarkup,isEnglish?/Home Assistant · Light commands.*Commands sent/s:/Home Assistant · Команды светильнику.*Команды отправлены/s);
 assert.match(mainMarkup,isEnglish?/Legacy fixture<\/h2><p>Unsupported<\/p>/:/Legacy fixture<\/h2><p>Не поддерживается<\/p>/);
 assert.doesNotMatch(mainMarkup,/(?:0|1|7) LED/);
 const candidates=[{id:'found-canvas',label:'Fixture Canvas',role:'canvas'},
  {id:'found-screen',label:'Fixture Ambient',role:'ambient'},{id:'found-unknown',label:'Fixture Unknown',role:'future'}];
 receive('snapshot',{...base,deviceCandidates:candidates});
 assert.match(mainMarkup,isEnglish?/Fixture Canvas<\/h2><p>Shared canvas/:/Fixture Canvas<\/h2><p>Общий холст/);
 assert.match(mainMarkup,isEnglish?/Fixture Ambient<\/h2><p>Screen lighting/:/Fixture Ambient<\/h2><p>Экранная подсветка/);
 assert.match(mainMarkup,isEnglish?/Fixture Unknown<\/h2><p>Lighting device/:/Fixture Unknown<\/h2><p>Устройство подсветки/);
 selectPage('connections');
 receive('snapshot',base);
 for(const message of isEnglish?[
  'The profile is open in preview. Close the other app that has this profile open, then restart Prismestra.',
  'Saved connections couldn’t be loaded. Check them in Connections or restore the profile and its bindings from the same backup.',
 ]:[
  'Профиль открыт в предпросмотре. Закройте другую программу, в которой открыт этот профиль, и перезапустите Prismestra.',
  'Не удалось загрузить сохранённые подключения. Проверьте привязки в «Подключениях» или восстановите профиль и привязки из одной резервной копии.',
 ]){
  receive('status',{startupStatus:'profileNeedsAttention',status:message});
  assert.equal(find('#startup-profile-repair').textContent,message);
 }
 const stopped=isEnglish
  ?'Lighting and LCD output stopped. Prismestra is still running. The LCD may keep its last image. Select Turn lights on to resume.'
  :'Передача на подсветку и LCD остановлена. Prismestra продолжает работу. На LCD может остаться последнее изображение. Нажмите «Включить свет», чтобы возобновить вывод.';
 receive('status',{startupStatus:null,status:stopped});
 assert.equal(find('#player-status').textContent,stopped);
 receive('status',{status:'Profile copy saved.'});
 assert.equal(find('#player-status').textContent,isEnglish?'Profile copy saved.':'Копия профиля сохранена.');
 assert.equal(find('#player-status').title,find('#player-status').textContent);
 const profileSwitch=isEnglish?'The previous profile is still active. Apply Connections to switch the outputs.':
  'Предыдущий профиль продолжает работу. Примените подключения, чтобы переключить вывод.';
 receive('status',{status:profileSwitch});
 assert.equal(find('#player-status').textContent,profileSwitch,'native localized guidance remains visible');
 assert.equal(find('#player-name').textContent,isEnglish?'Noise map':'Эффект сцены');
 selectPage('temperatures');
 receive('snapshot',{...base,detail:'Нет показаний',editor:{page:'temperatures',index:0,targets:[],fields:[]}});
 assert.equal(find('#native-runtime-detail').textContent,isEnglish?'No readings':'Нет показаний');
 receive('error','Недопустимое имя входа');
 assert.match(find('#native-error').innerHTML,isEnglish?/Enter a valid reading input name/:/Недопустимое имя входа/);
 receive('error','Sensor transport disconnected');
 assert.match(find('#native-error').innerHTML,isEnglish?/Could not complete the operation.*Technical details.*Sensor transport disconnected/i:
  /Не удалось выполнить операцию.*Технические подробности.*Sensor transport disconnected/s);
 target.payload=[
  'Яндекс не подтвердил команду. Автоматического повтора не будет.',
  'Результат команды не подтверждён. Автоматического повтора не будет. Текущая доступность неизвестна.',
 ];
 const ambiguous=isEnglish
  ?'Yandex didn’t confirm the result. Prismestra won’t retry automatically. Check the lamp before trying again.'
  :'Яндекс не подтвердил результат. Prismestra не повторит команду автоматически. Проверьте лампу перед повтором.';
 assert.deepEqual(Array.from(vm.runInContext('payload.map(aliceStatusText)',target)),[ambiguous,ambiguous]);
 receive('error','Binding does not match supported device driver');
 assert.match(find('#native-error').innerHTML,isEnglish?/binding does not match the device type/:/привязка не соответствует типу устройства/);
 assert.doesNotMatch(find('#native-error').innerHTML,/data-action="retry-document"/);
 receive('error','Этот протокол пока не поддерживается.');
 assert.match(find('#native-error').innerHTML,isEnglish?/Choose a supported device type/:/Выберите поддерживаемый тип устройства/);
 assert.doesNotMatch(find('#native-error').innerHTML,/data-action="retry-document"/);
 const sourcesHint='Слева ключ из раздела «Температуры», справа подпись на LCD. Разделяйте показатели точкой с запятой. В этом профиле можно ввести «ram=RAM; gpu=GPU».';
 const selectedFont={key:'font',label:'Шрифт панели',value:'Выбран · 12345678',hint:'Шрифт по умолчанию',file:true,choices:[]};
 selectPage('lcd');
 receive('snapshot',{...base,detail:'Анимация и панель температур. Передача выполняется в памяти, без доступа к помпе.',
  editor:{page:'lcd',index:0,deviceId:lcd.id,targets:[lcd.label],dirty:false,fields:[
   selectedFont,{key:'sources',label:'Показатели и подписи',value:'ram=Память <Lab>',hint:sourcesHint,choices:[]},
   {key:'add_source',label:'Добавить показатель',value:'',hint:'Выбор добавит показатель в черновик.',choices:[
    {label:'Выберите источник…',value:''},{label:'gpu',value:'gpu'}]},
  ]}});
 assert.match(mainMarkup,isEnglish?/Panel font.*Selected · 12345678.*Readings and labels.*ram=RAM; gpu=GPU.*Choose a source…/s:
  /Шрифт панели.*Выбран · 12345678.*Показатели и подписи.*ram=RAM; gpu=GPU.*Выберите источник…/s);
 assert.match(mainMarkup,/Помпа &lt;Lab&gt;.*ram=Память &lt;Lab&gt;/s);
 const field=find('#field-0');
 const footer=find('#footer-apply');
 assert.equal(footer.textContent,isEnglish?'Apply':'Применить');
 assert.equal(footer.disabled,true,'clean LCD settings keep footer apply disabled');
 const readings=Object.assign(new Node(),{dataset:{field:'sources'}});
 readings.value='ram=RAM';
 target.readings=readings;
 vm.runInContext('stageText(readings)',target);
 assert.equal(footer.disabled,false,'staged LCD changes enable the fixed footer');
 const beforeLcdApply=commands.length;
 vm.runInContext('applyFooter()',target);
 assert.deepEqual(commands.slice(beforeLcdApply),[{op:'apply_fields',fields:[{key:'sources',value:'ram=RAM'}]}]);
 receive('snapshot',{...base,editor:{page:'lcd',index:0,deviceId:lcd.id,targets:[lcd.label],dirty:false,fields:[
  selectedFont,{key:'sources',label:'Показатели и подписи',value:'ram=RAM',hint:sourcesHint,choices:[]},
  {key:'add_source',label:'Добавить показатель',value:'',choices:[{label:'gpu',value:'gpu'}]},
 ]}});
 assert.equal(footer.disabled,true,'acknowledged LCD changes disable the footer again');
 events.input({target:field});
 assert.equal(vm.runInContext('currentGenericStages().length',target),0,'display-only font text is not staged');
 const source=new Node();
 source.tagName='SELECT';
 source.dataset.field='add_source';
 source.value='gpu';
 events.change({target:source});
 assert.deepEqual(commands.at(-1),{op:'set_field',key:'add_source',value:'gpu',fields:[]});
 receive('error','Выберите хотя бы один показатель для панели температур.');
 assert.match(find('#native-error').innerHTML,isEnglish?/Select at least one reading/:/Выберите хотя бы один показатель/);
 const diagnostic='Предпросмотр недоступен: ошибка HID';
 receive('status',{detail:diagnostic});
 assert.equal(find('#native-runtime-detail').textContent,isEnglish?'LCD preview unavailable. Check the device connection.':diagnostic);
 if(isEnglish)assert.equal(find('#native-runtime-detail').title,diagnostic);

 const clickDraft=action=>(isEnglish?events.click:nativeClick)({target:{closest:()=>({dataset:{action},hasAttribute:()=>true})}});
 clickDraft('dismiss-error');
 const overlay={key:'overlay',label:'Панель температур',value:'true',choices:[{value:'true',label:'Да'},{value:'false',label:'Нет'}]};
 const emptyPanel={...base,nativeAux:{page:'lcd',fields:[],notes:[],actions:[
  {id:711,label:'Add TT LCD',enabled:true},{id:712,label:'Remove LCD',enabled:true},
 ]},editor:{page:'lcd',index:0,deviceId:lcd.id,targets:[lcd.label],dirty:true,fields:[
  {key:'enabled',label:'Воспроизводить',value:'true',choices:[{value:'true',label:'Да'},{value:'false',label:'Нет'}]},
  overlay,{key:'sources',label:'Показатели',value:'',choices:[]},
 ],}};
 receive('snapshot',emptyPanel);
 assert.match(mainMarkup,/id="native-target".*class="lcd-device-actions".*data-native-action="711".*data-native-action="712"/s);
 assert.equal((mainMarkup.match(/data-native-action="711"/g)||[]).length,1);
 assert.match(mainMarkup,isEnglish?/LCD output.*display may go blank/s:/Вывод на LCD.*Дисплей может погаснуть/s);
 assert.match(mainMarkup,/<details class="device-id-details">.*lcd-lab/s);
 vm.runInContext('applyFooter()',target);
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 receive('error','Выберите хотя бы один показатель для панели температур.');
 const draftMessage=find('#draft-feedback-message');
 assert.match(draftMessage.textContent,isEnglish?/turn off the temperature panel/i:/выключите панель температур/i);
 assert.equal(find('#native-error').hidden,true);
 assert.equal(find('#draft-feedback-overlay').hidden,false);
 assert.equal(find('#draft-feedback-reading').hidden,true);
 assert.doesNotMatch(mainMarkup,/data-action="retry-document"/);
 receive('snapshot',{...emptyPanel,editor:{...emptyPanel.editor,fields:[...emptyPanel.editor.fields,
  {key:'add_source',label:'Добавить показатель',value:'',choices:[{value:'ram',label:'RAM'}]},
 ]}});
 assert.equal(find('#draft-feedback-reading').hidden,false);
 const beforeFocus=commands.length;
 clickDraft('focus-lcd-reading');
 assert.equal(document.activeElement,find('[data-field="add_source"]'));
 assert.equal(commands.length,beforeFocus,'choosing a reading opens the existing field without mutating the draft');
 receive('snapshot',emptyPanel);
 clickDraft('disable-lcd-overlay');
 assert.deepEqual(commands.at(-1),{op:'set_field',key:'overlay',value:'false',fields:[]});
 const disabledPanel={...emptyPanel,editor:{...emptyPanel.editor,fields:emptyPanel.editor.fields.map(field=>field.key==='overlay'?{...field,value:'false'}:field)}};
 receive('snapshot',disabledPanel);
 assert.notEqual(draftMessage.textContent,'','editing the draft does not acknowledge the failed Apply');
 assert.equal(find('#draft-feedback-overlay').hidden,true);
 vm.runInContext('applyFooter()',target);
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 receive('snapshot',{...disabledPanel,pending:true});
 assert.notEqual(draftMessage.textContent,'');
 receive('snapshot',{...disabledPanel,editor:{...disabledPanel.editor,dirty:false}});
 assert.equal(draftMessage.textContent,'');

 const ready={device:lcd.id,availability:'ready',choices:[{key:'gpu',celsius:45.5}]};
 const live={...emptyPanel,lcdTemperature:ready};
 receive('snapshot',{...live,lcdTemperature:{...ready,device:'other-lcd'}});
 assert.doesNotMatch(mainMarkup,/id="lcd-fresh-reading"/);
 receive('snapshot',live);
 assert.match(mainMarkup,isEnglish?/gpu · 45\.5 °C/:/gpu · 45,5 °C/);
 const fresh=find('#lcd-fresh-reading');
 fresh.id='lcd-fresh-reading';
 fresh.options=[{value:''},{value:'gpu',textContent:'stale display text'}];
 receive('status',{lcdTemperature:{...ready,choices:[{key:'gpu',celsius:46.5}]}});
 assert.equal(fresh.options[1].textContent,isEnglish?'gpu · 46.5 °C':'gpu · 46,5 °C');
 const changeReading=isEnglish?events.change:nativeChange;
 const beforeReading=commands.length;
 fresh.value='expired';
 changeReading({target:fresh});
 assert.equal(commands.length,beforeReading);
 fresh.value='gpu';
 changeReading({target:fresh});
 assert.deepEqual(commands.at(-1),{op:'lcd_add_temperature',device:lcd.id,key:'gpu',fields:[]});
 assert.equal(commands.length,beforeReading+1,'choosing a reading stages the change without applying it');
 receive('snapshot',{...live,lcdTemperature:{...ready,availability:'allAdded',choices:[]},
  editor:{...live.editor,fields:[overlay,{...live.editor.fields[1],value:'gpu|GPU'}]}});
 vm.runInContext('applyFooter()',target);
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 receive('snapshot',{...emptyPanel,lcdTemperature:{...ready,availability:'noReadings',choices:[]}});
 assert.match(mainMarkup,isEnglish?/No fresh readings/:/Свежих показаний нет/);

 const firstUse={...disabledPanel,editor:{...disabledPanel.editor,dirty:false},lcdTemperature:{
  device:lcd.id,availability:'noSources',choices:[],assigned:[],sensors:[],scanState:'idle',
  scanAvailable:true,bindingPending:false,readingState:'idle',
 }};
 const sensorState=changes=>({...firstUse.lcdTemperature,...changes});
 receive('snapshot',firstUse);
 assert.match(mainMarkup,isEnglish?/Find sensors/:/Найти датчики/);
 clickDraft('lcd-find-sensors');
 assert.deepEqual(commands.at(-1),{op:'lcd_find_sensors',device:lcd.id});
 receive('snapshot',{...firstUse,lcdTemperature:sensorState({scanState:'scanning'})});
 assert.match(mainMarkup,isEnglish?/Searching for sensors/:/Ищем датчики/);
 assert.doesNotMatch(mainMarkup,/data-action="lcd-find-sensors"/);
 const supported={id:'known',label:'GPU <Lab>',selectable:true};
 const unsupported={id:'ignored',label:'Unsupported probe',selectable:false};
 receive('status',{lcdTemperature:sensorState({scanState:'ready'})});
 assert.match(mainMarkup,isEnglish?/No supported sensors found/:/Подходящие датчики не найдены/);
 receive('status',{lcdTemperature:sensorState({scanState:'ready',sensors:[unsupported]})});
 assert.match(mainMarkup,isEnglish?/Set up the discovered sensors in Sensors/:/нужна настройка в разделе «Датчики»/);
 receive('status',{lcdTemperature:sensorState({scanState:'failed'})});
 assert.match(mainMarkup,isEnglish?/Discovery failed/:/Поиск не завершился/);
 const found=sensorState({scanState:'ready',sensors:[supported,unsupported]});
 receive('status',{lcdTemperature:found});
 assert.match(mainMarkup,/GPU &lt;Lab&gt;/);
 assert.doesNotMatch(mainMarkup,/Unsupported probe/);
 const picked=Object.assign(find('#lcd-found-sensor'),{id:'lcd-found-sensor',value:'ignored'});
 const beforeBind=commands.length;
 changeReading({target:picked});
 assert.equal(commands.length,beforeBind);
 picked.value='known';
 changeReading({target:picked});
 assert.deepEqual(commands.at(-1),{op:'lcd_bind_sensor',device:lcd.id,sensor:'known',fields:[]});
 assert.equal(commands.length,beforeBind+1);
 const stagedReadings={key:'sources_json',label:'Показатели',value:JSON.stringify([{key:'gpu',label:'GPU'}]),choices:[]};
 const staged={...firstUse,editor:{...firstUse.editor,dirty:true,fields:[overlay,stagedReadings]},
  lcdTemperature:{...found,availability:'allAdded',bindingPending:true,assigned:[{key:'gpu',celsius:null}]}};
 receive('snapshot',staged);
 assert.match(mainMarkup,isEnglish?/Select Apply to start reading/:/«Применить», чтобы начать чтение/);
 assert.doesNotMatch(mainMarkup,/id="lcd-found-sensor"/);
 vm.runInContext('applyFooter()',target);
 assert.deepEqual(commands.at(-1),{op:'apply_fields',fields:[]});
 const started={...staged,editor:{...staged.editor,dirty:false},
  lcdTemperature:{...staged.lcdTemperature,bindingPending:false,readingState:'starting'}};
 receive('snapshot',started);
 assert.match(mainMarkup,isEnglish?/Waiting for the first sensor reading/:/Ожидаем первое показание датчика/);
 assert.match(mainMarkup,isEnglish?/No fresh reading/:/Нет свежего показания/);
 receive('status',{lcdTemperature:{...started.lcdTemperature,readingState:'unavailable'}});
 assert.match(mainMarkup,isEnglish?/No reading received/:/Показание не получено/);
 receive('status',{lcdTemperature:{...started.lcdTemperature,readingState:'idle',assigned:[{key:'gpu',celsius:46.5}]}});
 assert.match(mainMarkup,isEnglish?/46\.5 °C/:/46,5 °C/);

 selectPage('ambient');
 const ambientEditor={page:'ambient',index:0,deviceId:screen.id,targets:[screen.label],dirty:false,
  fields:[{key:'source',label:'Источник',value:'@scene_edges',choices:[
   {label:'desk-right',value:'desk-right'},{label:'Края общей сцены',value:'@scene_edges'}]},
   {key:'reverse',label:'Развернуть направление',value:'false',hint:'Разворачивает обход всего периметра сцены.'}]};
 const ambientAux={page:'ambient',fields:[],actions:[],notes:[]};
 receive('snapshot',{...base,editor:ambientEditor,nativeAux:ambientAux});
 assert.match(mainMarkup,isEnglish?/Source.*value="desk-right"[^>]*>desk-right.*value="@scene_edges" selected>Scene edges/s:
  /Источник.*value="desk-right"[^>]*>desk-right.*value="@scene_edges" selected>Края общей сцены/s);
 assert.match(mainMarkup,isEnglish?/Reverses the direction along the entire perimeter/:/Разворачивает обход всего периметра сцены/);
 assert.doesNotMatch(mainMarkup,/Check capture source|Проверить источник экрана/);
 const monitorEditor=structuredClone(ambientEditor);
 monitorEditor.fields[0].value='desk-right';
 monitorEditor.fields[1].hint='Зеркально разворачивает горизонтальную карту светодиодов.';
 receive('snapshot',{...base,editor:monitorEditor,nativeAux:{...ambientAux,actions:[{
  id:713,label:isEnglish?'Check capture source':'Проверить источник экрана',enabled:true,
 }]}});
 assert.match(mainMarkup,isEnglish?/Mirrors the horizontal LED mapping/:/Зеркально разворачивает горизонтальную карту светодиодов/);
 assert.match(mainMarkup,isEnglish?/Check capture source/:/Проверить источник экрана/);
 receive('status',{status:'Захват выбранного экрана запрошен; проверьте статус источника.'});
 assert.match(find('#player-status').textContent,isEnglish?/Capture requested/:/Захват выбранного экрана/);
 receive('status',{detail:'Базовая сцена · кадр монитора устарел'});
 assert.equal(find('#native-runtime-detail').textContent,isEnglish?'Using scene colors while screen capture is delayed.':'Используем цвета сцены, пока с экрана не поступает новое изображение.');
 receive('status',{detail:'Источник кадров — монитор'});
 assert.equal(find('#native-runtime-detail').textContent,isEnglish?'Frame source: Monitor':'Источник кадров — монитор');

 selectPage('sources');
 const providerForm={page:'sources',fields:[
  {id:1100,label:'Раздел датчиков',kind:'select',value:'2',enabled:true,choices:[{value:'2',label:'Обнаружение'}]},
  {id:1101,label:'Датчик или результат поиска',kind:'select',value:'',enabled:true,choices:[]},
 ],actions:[{id:1141,label:'Отменить поиск',enabled:true}],notes:['Provider status <probe>', 'Provider details']};
 receive('snapshot',{...base,nativeForm:providerForm});
 assert.doesNotMatch(mainMarkup,/data-native-field="1101"/);
 assert.match(mainMarkup,/role="status">Provider status &lt;probe&gt;<\/p>[\s\S]*class="native-form"/);
 assert.match(mainMarkup,isEnglish?/Results will appear after the search finishes/:/Результаты появятся после завершения поиска/);
 assert.match(mainMarkup,/data-native-action="1141"[\s\S]*Provider details/);
 receive('status',{nativeForm:{...providerForm,actions:[{...providerForm.actions[0],enabled:false}],notes:['Provider failure <probe>','Provider error details']}});
 assert.match(mainMarkup,/role="status">Provider failure &lt;probe&gt;<\/p>[\s\S]*class="native-form"/);
 assert.match(mainMarkup,isEnglish?/No search results. Select Find sensors when available/:/Нет результатов поиска/);

 const sensorForm={...providerForm,actions:[],fields:[
  {...providerForm.fields[0],value:'0',choices:[{value:'0',label:'Датчики'}]},
  {...providerForm.fields[1],value:'0',choices:[{value:'0',label:'gpu · v1'}]},
  {id:1102,label:'Имя датчика',kind:'text',value:'gpu',enabled:true,choices:[]},
  {id:1120,label:'Идентификатор',kind:'text',value:'GPU',enabled:true,choices:[]},
 ],notes:['40 °C','Provider details']};
 receive('snapshot',{...base,nativeForm:sensorForm});
 assert.match(mainMarkup,/data-native-field="1102"[^>]+value="gpu" readonly aria-describedby="sensor-name-help"/);
 const sensorMarkup=mainMarkup;
 receive('status',{nativeForm:{...sensorForm,notes:['42 °C','Provider details']}});
 assert.equal(find('#source-reading-status').textContent,'42 °C');
 assert.equal(mainMarkup,sensorMarkup,'reading-only updates do not replace the source form');
 const newSensor={...sensorForm,fields:sensorForm.fields.map(field=>
  [1101,1102].includes(field.id)?{...field,value:''}:field)};
 receive('status',{nativeForm:newSensor});
 assert.doesNotMatch(mainMarkup,/data-native-field="1102"[^>]+readonly/,'the new sensor name remains editable');

 const seeded=[['current','Моя сцена','noise_map'],['noise','Мягкий свет','noise_map'],
  ['rainbow','Радуга','rainbow_wave'],['breathing','Дыхание','breathing']];
 const library=seeded.map(([id,name,effect])=>({id,name,scene:{...scene,effect}}));
 library.push({id:'scene-1',name:'Мягкий свет',scene},{id:'scene-2',name:'Моя сцена',scene});
 selectPage('library');
 receive('snapshot',{...base,library});
 const translate=name=>isEnglish?name[0]:name[1];
 for(const names of [['Current scene','Моя сцена'],['Soft light','Мягкий свет'],['Rainbow','Радуга'],['Breathing','Дыхание']]){
  assert.ok(mainMarkup.includes('<h2>'+translate(names)+'</h2>'));
 }
 assert.match(mainMarkup,/data-preview="scene-1"[^>]+Мягкий свет/);
 assert.match(mainMarkup,/data-preview="scene-2"[^>]+Моя сцена/);
 vm.runInContext('loadEntry(state.library[1]);view="editor";render()',target);
 assert.ok(mainMarkup.includes('<h1>'+translate(['Soft light','Мягкий свет'])+'</h1>'));
 assert.match(mainMarkup,isEnglish?/Draft brightness/:/Яркость черновика/);
 assert.match(mainMarkup,isEnglish?/aria-label="Scene draft preview"/:/aria-label="Предпросмотр черновика сцены"/);
 assert.equal(vm.runInContext('draftOrigin.name',target),'Мягкий свет');
 console.log(`PASS: ${isEnglish?'English':'Russian'} LCD and screen lighting presentation, unchanged IPC values and seeded scene labels`);
}
function checkCatalogPosters() {
 const entries=['visible-one','visible-two','below-fold'].map(id=>({
  id,name:id,scene,preview:{width:1,height:1,colors:[0]},
 }));
 const frame={width:144,height:72,colors:Array(144*72).fill(0x446688)};
 let intersect, timeout, clock=0;
 context.performance={now:()=>clock};
 context.setTimeout=(callback,delay)=>{if(delay===5000)timeout=callback;return 1;};
 context.window.IntersectionObserver=class {
  constructor(callback){intersect=callback;}
  observe(){}
  disconnect(){}
 };
 context.payload={kind:'snapshot',state:{...initial,library:entries,cardPosterVersion:1}};
 const evaluate=script=>vm.runInContext(script,context);
 const flushRaf=()=>{while(rafQueue.length)rafQueue.shift()();};
 const posters=()=>commands.filter(command=>command.op==='card_preview'&&command.poster);
 const canvas=id=>find('library-canvas-'+id);
 const receive=(command,data)=>{context.payload={kind:'card_preview',...command,frame:data};evaluate('window.prismestraReceive(payload)');};
 evaluate('view="library";search="";libraryEffect="";pendingView=null;window.prismestraReceive(payload)');
 for(const {id} of entries)canvas(id).isConnected=true;
 const first=canvas('visible-one'),second=canvas('visible-two'),belowFold=canvas('below-fold');
 intersect([{target:first,isIntersecting:true},{target:second,isIntersecting:true},{target:belowFold,isIntersecting:false}]);
 flushRaf();
 let request=posters().at(-1);
 assert.deepEqual(posters().map(command=>command.id),['visible-one'],'only one visible poster is in flight');
 assert.equal(request.high_detail,true);
 assert.equal(first.width,1,'snapshot remains a lightweight fallback');
 receive({...request,request:request.request-1},frame);
 assert.equal(first.width,1,'an unrelated reply does not paint');
 receive(request,frame);flushRaf();
 assert.equal(first.width,144,'poster paints at full resolution before hover');
 assert.equal(first.height,72);
 assert.deepEqual(posters().map(command=>command.id),['visible-one','visible-two']);
 request=posters().at(-1);
 const changed={...entries[1],scene:{...scene,brightness:20}};
 context.payload={kind:'snapshot',state:{...initial,library:[entries[0],changed,entries[2]],cardPosterVersion:1}};
 for(const {id} of entries)canvas(id).isConnected=false;
 evaluate('window.prismestraReceive(payload)');
 for(const {id} of entries)canvas(id).isConnected=true;
 intersect([{target:canvas('visible-one'),isIntersecting:true},{target:canvas('visible-two'),isIntersecting:true}]);
 assert.equal(canvas('visible-one').width,144,'unchanged poster survives an unrelated snapshot');
 receive(request,frame);flushRaf();
 assert.equal(canvas('visible-two').width,1,'reply for a previous scene revision is discarded');
 assert.deepEqual(posters().map(command=>command.id),['visible-one','visible-two','visible-two']);
 receive(posters().at(-1),frame);flushRaf();
 assert.equal(canvas('visible-two').width,144);
 const scrolled=canvas('below-fold');
 intersect([{target:scrolled,isIntersecting:true}]);flushRaf();
 let count=posters().length;
 assert.equal(posters().at(-1).id,'below-fold');
 for(const delay of [5000,10000]){
  clock+=5000;timeout();flushRaf();
  assert.equal(posters().length,count,'timeout never immediately retries');
  intersect([{target:scrolled,isIntersecting:true}]);flushRaf();
  assert.equal(posters().length,count,'visibility cannot skip the retry backoff');
  clock+=delay;
  intersect([{target:scrolled,isIntersecting:true}]);flushRaf();
  assert.equal(posters().length,++count,'a later intersection retries the timed-out request');
 }
 receive(posters().at(-1),null);flushRaf();
 clock+=20000;
 intersect([{target:scrolled,isIntersecting:true}]);flushRaf();
 assert.equal(posters().length,count,'an explicit unsupported reply does not retry');
 console.log('PASS: visible card posters before hover, one request in flight, cached results and stale scene replies');
}
checkOutputStatusCopy().then(checkEnglishApplicationLanguage).then(checkCatalogPosters).catch(error=>{console.error(error);process.exitCode=1;});
