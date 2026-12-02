//! Application-owned read subscriptions; the optional resolver is an explicit code capability.
//! Native factories are resolved only after explicit Start and scope preflight.
use super::*;
use crate::app::sensor_bindings::Resolved;
pub(super) const START: i32 = 1150;
pub(super) const STOP: i32 = 1151;
pub(super) const STATE: i32 = 1152;
pub(super) const MODULE: i32 = 1153;
pub(super) struct Active {
    pub(super) scope: Scope,
    pub(super) routes: Vec<Resolved>,
}
impl Active {
    fn matches(&self, catalog: &Catalog, scope: &Scope, inputs: &[String]) -> bool {
        self.scope == *scope
            && catalog
                .prepare(scope, inputs)
                .is_ok_and(|routes| routes == self.routes)
    }
}
impl App {
    pub(super) fn build_source_bindings(&mut self, parent: HWND) -> Result<(), String> {
        let language = self.language;
        for (id, text) in [
            (START, language.text("Читать для LCD", "Start readings")),
            (STOP, language.text("Остановить", "Stop readings")),
            (MODULE, language.text("Файл…", "Browse…")),
        ] {
            self.control(parent, id, "BUTTON", text, BS_PUSHBUTTON as u32)?;
        }
        self.control(
            parent,
            STATE,
            "EDIT",
            "",
            (ES_MULTILINE | ES_READONLY) as u32 | WS_VSCROLL,
        )?;
        Ok(())
    }
    pub(super) fn source_bindings_layout(&self, w: i32, _h: i32) {
        let right = CONTENT_LEFT + 250;
        let width = w - right - 24;
        self.pos(START, right, 366, 250, 32);
        self.pos(STOP, right + 260, 366, (width - 260).max(110), 32);
        self.pos(STATE, right, 412, width, 112);
        if let Some(slot) = match self.sources.draft.family {
            Family::Amd => Some(3),
            Family::FanControl => Some(1),
            Family::Ddr5 => Some(5),
            _ => None,
        } {
            self.pos(FIELD + slot, right + 208, 308 + slot * 30, width - 320, 26);
            self.pos(MODULE, right + width - 104, 308 + slot * 30, 104, 26);
        }
        self.refresh_source_binding_state();
    }
    pub(super) fn refresh_source_binding_state(&self) {
        if !self.widgets.contains_key(&STATE) {
            return;
        }
        let active = self.sources.lighting_active.as_ref();
        let running = self.sources.lighting.is_some();
        let previewing = self.preview_owner.is_some();
        let language = self.language;
        let mut text = if previewing {
            language.text(
                "Предыдущий профиль продолжает работу. Примените подключения, чтобы управлять чтением для нового профиля.",
                "The previous profile is still active. Apply Connections to control sensor readings for the new profile.",
            ).into()
        } else if let Some(active) = active {
            let same = self.source_scope_inputs().is_ok_and(|(scope, inputs)| {
                active.matches(&self.sources.catalog, &scope, &inputs)
            });
            if same {
                let count = active.routes.len();
                match language {
                    Language::En => format!(
                        "Active inputs: {count}. Readings use the saved bindings and supply LCD panels and logical temperatures."
                    ),
                    Language::Ru => format!(
                        "Активных входов: {count}. Чтение использует сохранённые привязки и передаёт показания на LCD и в логические температуры."
                    ),
                }
            } else {
                language.text(
                    "Активные привязки отличаются от сохранённых. Чтобы применить изменения, перезапустите чтение.",
                    "Restart readings to use the latest saved bindings.",
                ).into()
            }
        } else if self.sources.resolver.is_none() && !self.sources.native_allowed {
            language.text(
                "Чтение датчиков недоступно в режиме предпросмотра. Профиль и привязки можно сохранить.",
                "Sensor readings are unavailable in preview. You can still save the profile and bindings.",
            ).into()
        } else {
            language.text(
                "Чтение не запущено. Будут использованы только явные привязки текущего профиля.",
                "Readings are stopped. Start readings to use the sensors bound to this profile.",
            ).into()
        };
        let visible_active = active.filter(|_| !previewing);
        if visible_active.is_some_and(|a| {
            a.routes.iter().any(|r| {
                matches!(
                    r.target,
                    crate::app::sensor_bindings::Target::FanControl { .. }
                )
            })
        }) {
            text.push_str(language.text(
                "\r\nFanControl возвращает данные из кэша. Время физического замера неизвестно.",
                "\r\nFanControl returns cached values. The physical measurement time is unknown.",
            ));
        }
        if let Some(active) = visible_active {
            let selected =
                usize::try_from(unsafe { SendMessageW(self.h(LIST), LB_GETCURSEL, 0, 0) })
                    .ok()
                    .and_then(|i| self.sources.inputs.get(i));
            let route = selected
                .and_then(|input| active.routes.iter().find(|r| r.input == *input))
                .or_else(|| active.routes.first());
            if let Some(route) = route {
                let registry = self
                    .sources
                    .registry
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let status = registry
                    .status()
                    .into_iter()
                    .find(|s| s.target == route.target);
                let label = route.input.chars().take(80).collect::<String>();
                let details = status
                    .map(|s| {
                        let value =
                            reading_label(language, s.worker.reading, crate::clock::monotonic_ms());
                        let error = s
                            .worker
                            .error
                            .as_deref()
                            .map(|e| {
                                format!(
                                    " · {}",
                                    e.chars()
                                        .filter(|c| !c.is_control())
                                        .take(160)
                                        .collect::<String>()
                                )
                            })
                            .unwrap_or_default();
                        let consumers = language.text("потребителей", "consumers");
                        format!("{label}: {value} · {consumers} {}{error}", s.consumers)
                    })
                    .unwrap_or_else(|| {
                        let unavailable =
                            language.text("чтение ещё недоступно", "readings are unavailable");
                        format!("{label}: {unavailable}")
                    });
                text.push_str("\r\n");
                text.push_str(&details);
            }
        }

        let mut format_rect = RECT::default();
        unsafe {
            SendMessageW(
                self.h(STATE),
                EM_GETRECT,
                0,
                (&mut format_rect as *mut RECT) as isize,
            );
        }
        let text = self.wrap_control_text(
            STATE,
            &text,
            (format_rect.right - format_rect.left - px(8, self.dpi)).max(1),
        );
        if self.text(STATE) != text {
            let first = unsafe { SendMessageW(self.h(STATE), EM_GETFIRSTVISIBLELINE, 0, 0) };
            let (mut start, mut end) = (0u32, 0u32);
            unsafe {
                SendMessageW(
                    self.h(STATE),
                    EM_GETSEL,
                    (&mut start as *mut u32) as usize,
                    (&mut end as *mut u32) as isize,
                );
            }
            self.set_text(STATE, &text);
            // Live age updates must not reset the user's scroll/copy selection.
            unsafe {
                SendMessageW(self.h(STATE), EM_SETSEL, start as usize, end as isize);
                let current = SendMessageW(self.h(STATE), EM_GETFIRSTVISIBLELINE, 0, 0);
                SendMessageW(self.h(STATE), EM_LINESCROLL, 0, first - current);
            }
        }
        unsafe {
            EnableWindow(
                self.h(START),
                i32::from(
                    !running
                        && !previewing
                        && (self.sources.resolver.is_some() || self.sources.native_allowed)
                        && !self.shutdown.active()
                        && self.runtime.temperature_input_ready(),
                ),
            );
            EnableWindow(
                self.h(STOP),
                i32::from(running && !previewing && !self.shutdown.active()),
            );
        }
    }
    pub(in crate::ui::windows) fn start_bound_sources(&mut self) -> Result<(), String> {
        let language = self.language;
        if self.shutdown.active()
            || self.pending_open.is_some()
            || self.preview_owner.is_some()
            || !self.runtime.temperature_input_ready()
        {
            return Err(language
                .text(
                    "Дождитесь завершения перехода профиля или обновления устройств.",
                    "Wait for the profile change or device refresh to finish.",
                )
                .into());
        }
        let (scope, inputs) = self.source_scope_inputs()?;
        if inputs.is_empty() {
            return Err(language
                .text(
                    "В этом профиле нет внешних температурных входов.",
                    "This profile has no external temperature inputs.",
                )
                .into());
        }
        let routes = self.sources.catalog.prepare(&scope, &inputs)?;

        if self.sources.lighting.is_some() {
            return Err(language
                .text(
                    "Чтение этого профиля уже запущено.",
                    "Readings are already running for this profile.",
                )
                .into());
        }
        if self.sources.resolver.is_none() && self.sources.native_allowed {
            self.sources.resolver = Some(Box::new(
                crate::app::sensor_sessions::NativeResolver::explicit_user_start(),
            ));
        }
        let resolver = self.sources.resolver.as_deref_mut().ok_or(language.text(
            "Чтение датчиков не разрешено.",
            "Sensor readings are unavailable.",
        ))?;
        let registry = self.sources.registry.clone();
        let subscription = self.runtime.with(|r, now| {
            r.validate_registry_input(&scope, &routes.iter().map(|r| r.input.clone()).collect())?;
            let subscription = Arc::new(
                registry
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .subscribe(scope.clone(), routes.clone(), resolver)?,
            );
            if let Err(error) = r.bind_registry_input(registry.clone(), subscription.clone(), now) {
                subscription.revoke();
                registry.lock().unwrap_or_else(|e| e.into_inner()).poll();
                return Err(error);
            }
            Ok(subscription)
        })?;
        self.sources.lighting = Some(subscription);
        self.sources.lighting_active = Some(Active { scope, routes });
        self.status = language
            .text(
                "Чтение привязанных источников запущено. Для смены привязок перезапустите чтение.",
                "Readings started. Restart readings to switch bindings.",
            )
            .into();

        Ok(())
    }
    pub(super) fn source_bindings_command(&mut self, id: i32, notice: u16) -> Result<bool, String> {
        if ![START, STOP].contains(&id) {
            return Ok(false);
        }
        if !self.source_routes_mode() || notice != BN_CLICKED as u16 {
            return Ok(true);
        }
        if self.preview_owner.is_some() {
            return Err(self
                .language
                .text(
                    "Примените подключения, чтобы управлять чтением для нового профиля.",
                    "Apply Connections to control sensor readings for the new profile.",
                )
                .into());
        }
        match id {
            START => self.start_bound_sources()?,
            STOP => {
                self.sources.release_lighting();
                self.runtime.with(|r, _| self.sources.poll(r))?;

                self.status = self.language.text(
                    "Остановка запрошена. Другие подписчики продолжают получать показания.",
                    "Stopping readings for this profile. Other subscribers continue receiving readings.",
                ).into();
            }
            _ => unreachable!(),
        }
        self.refresh_source_binding_state();
        Ok(true)
    }
}
pub(super) fn module_dialog(hwnd: HWND, state: &State) -> Result<(), String> {
    let language = state.language;
    let draft = {
        let slot = state
            .app
            .try_borrow()
            .map_err(|_| language.text("Редактор занят", "The editor is busy"))?;
        let a = slot
            .as_ref()
            .ok_or(language.text("Редактор не открыт", "The editor is closed"))?;
        if a.shutdown.active()
            || a.page != Page::Sources
            || a.source_routes_mode()
            || a.source_discovery_mode()
            || !matches!(
                a.read_source_draft().family,
                Family::Amd | Family::Ddr5 | Family::FanControl
            )
        {
            return Err(language
                .text(
                    "Откройте форму AMD, DDR5 или FanControl.",
                    "Open an AMD, DDR5, or FanControl sensor form.",
                )
                .into());
        }
        a.read_source_draft()
    };
    let Some(path) = file_dialog(
        hwnd,
        language,
        false,
        if draft.family == Family::FanControl {
            language.text(
                "Приложения (*.exe)\0*.exe\0Все файлы\0*.*\0\0",
                "Applications (*.exe)\0*.exe\0All files\0*.*\0\0",
            )
        } else {
            language.text(
                "Модули PawnIO (*.bin)\0*.bin\0Все файлы\0*.*\0\0",
                "PawnIO modules (*.bin)\0*.bin\0All files\0*.*\0\0",
            )
        },
        if draft.family == Family::FanControl {
            "exe"
        } else {
            "bin"
        },
    )?
    else {
        return Ok(());
    };
    let edited = if draft.family == Family::FanControl {
        let mut next = draft.clone();
        next.values[1] = path
            .to_str()
            .ok_or(language.text(
                "Путь FanControl не поддерживается",
                "The FanControl path is unsupported",
            ))?
            .into();
        next
    } else {
        crate::app::sensor_modules::select(&draft, &path)?
    };
    let mut slot = state
        .app
        .try_borrow_mut()
        .map_err(|_| language.text("Редактор занят", "The editor is busy"))?;
    let a = slot
        .as_mut()
        .ok_or(language.text("Редактор не открыт", "The editor is closed"))?;
    if a.shutdown.active()
        || a.page != Page::Sources
        || a.source_routes_mode()
        || a.source_discovery_mode()
        || a.read_source_draft() != draft
    {
        return Err(language
            .text(
                "Форма изменилась. Выберите модуль для текущей формы.",
                "The form changed. Select a module for the current form.",
            )
            .into());
    }
    a.sources.draft = edited;
    a.fill_source_draft();
    a.status = if draft.family == Family::FanControl {
        language
            .text(
                "Путь сервера выбран. Он будет проверен при запуске чтения.",
                "Server path selected. Prismestra verifies it when readings start.",
            )
            .into()
    } else {
        language
            .text(
                "Размер и SHA-256 модуля проверены. Сохраните датчик.",
                "Module size and SHA-256 verified. Save the sensor.",
            )
            .into()
    };
    Ok(())
}
