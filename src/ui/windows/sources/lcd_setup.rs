//! Explicit first-use LCD bindings. Discovery stays metadata-only.
use super::*;
use crate::app::{sensor_bindings::Target, sensors};

#[derive(Default)]
pub(super) struct Setup {
    draft: Option<DraftSensor>,
    publication: Option<PreparedScope>,
    publication_failed: bool,
    start: Option<(Scope, Instant)>,
    failed: bool,
}

pub(in crate::ui::windows) struct PreparedScope {
    scope: Scope,
    previous: Catalog,
    proposed: Catalog,
}

impl PreparedScope {
    fn publish_if_applied(
        &self,
        applied: Option<&Scope>,
        catalog: &Catalog,
        publish: impl FnOnce(Catalog) -> Result<(), String>,
    ) -> Result<bool, String> {
        if applied != Some(&self.scope) {
            return Ok(false);
        }
        if *catalog != self.previous {
            return Err("The sensor catalog changed during LCD Apply".into());
        }
        publish(self.proposed.clone())?;
        Ok(true)
    }
}

struct DraftSensor {
    device: String,
    key: String,
    source: String,
    target: Target,
    base: Scope,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::ui::windows) struct SensorChoice<'a> {
    id: &'a str,
    label: &'a str,
    selectable: bool,
}

impl Editor {
    pub(in crate::ui::windows) fn lcd_sensor_choices(&self) -> Vec<SensorChoice<'_>> {
        let discovered = self
            .inventory
            .iter()
            .flat_map(|inventory| &inventory.candidates);
        let mut choices: Vec<_> = discovered
            .map(|candidate| SensorChoice {
                id: &candidate.id,
                label: &candidate.label,
                selectable: self
                    .catalog
                    .sources
                    .iter()
                    .any(|source| source.id == candidate.id)
                    || candidate
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.target().is_ok()),
            })
            .collect();
        choices.extend(
            self.catalog
                .sources
                .iter()
                .filter(|source| {
                    self.inventory.as_ref().is_none_or(|inventory| {
                        !inventory
                            .candidates
                            .iter()
                            .any(|candidate| candidate.id == source.id)
                    })
                })
                .map(|source| SensorChoice {
                    id: &source.id,
                    label: &source.id,
                    selectable: true,
                }),
        );
        choices
    }

    pub(in crate::ui::windows) fn lcd_sensor_scan_state(&self) -> &'static str {
        self.scan_status.code()
    }

    fn resolve_lcd_sensor(&self, id: &str) -> Option<(String, Target, String)> {
        if let Some(source) = self.catalog.sources.iter().find(|source| source.id == id) {
            return Some((source.id.clone(), source.target.clone(), source.id.clone()));
        }
        let row = self
            .inventory
            .as_ref()?
            .candidates
            .iter()
            .find(|row| row.id == id)?;
        let target = row.draft.as_ref()?.target().ok()?;
        let existing = self
            .catalog
            .sources
            .iter()
            .find(|source| source.target == target);
        Some((
            existing.map_or_else(|| row.id.clone(), |source| source.id.clone()),
            target,
            row.label.clone(),
        ))
    }

    pub(in crate::ui::windows) fn lcd_sensor_pending(&self) -> bool {
        self.lcd_setup.draft.is_some() || self.lcd_setup.publication.is_some()
    }

    pub(in crate::ui::windows) fn lcd_sensor_reading_state(&self) -> &'static str {
        if self.lcd_setup.publication_failed || self.lcd_setup.failed {
            "unavailable"
        } else if self.lcd_setup.start.is_some() || self.lcd_setup.publication.is_some() {
            "starting"
        } else {
            "idle"
        }
    }

    pub(in crate::ui::windows) fn discard_lcd_sensor_draft(&mut self) {
        self.lcd_setup.draft = None;
    }
}

impl App {
    pub(in crate::ui::windows) fn begin_lcd_sensor_discovery(&mut self) -> Result<(), String> {
        if self.page != Page::Lcd
            || self
                .editor
                .as_ref()
                .and_then(|editor| editor.selected_output_id())
                .is_none()
        {
            return Err(self.language.text("Выберите LCD.", "Select an LCD.").into());
        }
        if self.preview_owner.is_some() {
            return Err(self
                .language
                .text(
                    "Поиск недоступен в режиме предпросмотра.",
                    "Discovery is unavailable in preview.",
                )
                .into());
        }
        self.begin_sensor_discovery()
    }

    pub(in crate::ui::windows) fn stage_lcd_sensor(
        &mut self,
        editor: &mut crate::ui::editor::Editor,
        device: &str,
        choice: &str,
    ) -> Result<(), String> {
        if self.preview_owner.is_some()
            || !self.sources.native_allowed && self.sources.resolver.is_none()
        {
            return Err(self
                .language
                .text(
                    "Чтение датчиков недоступно в предпросмотре.",
                    "Sensor readings are unavailable in preview.",
                )
                .into());
        }
        if self.sources.lcd_sensor_pending() {
            return Err(self
                .language
                .text(
                    "Сначала примените или отмените выбор датчика.",
                    "Apply or discard the selected sensor first.",
                )
                .into());
        }
        let (source, target, label) =
            self.sources
                .resolve_lcd_sensor(choice)
                .ok_or(self.language.text(
                    "Датчик недоступен. Повторите поиск или завершите его настройку в «Датчиках».",
                    "This sensor is unavailable. Search again or finish configuring it in Sensors.",
                ))?;
        let applied = self.runtime.document();
        let (scope, inputs) = self.source_scope_inputs()?;
        self.sources.catalog.prepare(&scope, &inputs).map_err(|_| self.language.text(
            "Проверьте привязки уже добавленных источников в «Датчиках», затем повторите выбор для LCD.",
            "Check the existing bindings in Sensors before selecting another source for LCD.",
        ).to_owned())?;
        if self
            .sources
            .catalog
            .routes
            .iter()
            .any(|route| route.scope == scope && route.source == source)
        {
            return Err(self.language.text(
                "Датчик уже привязан к профилю. Выберите его свежее показание или проверьте чтение в «Датчиках».",
                "This sensor is already bound to the profile. Select its fresh reading or check it in Sensors.",
            ).into());
        }
        let draft = stage(editor, applied, device, source, target, scope).map_err(|error| {
            format!(
                "{} {error}",
                self.language.text(
                    "Не удалось добавить датчик в черновик LCD.",
                    "Could not add the sensor to the LCD draft."
                )
            )
        })?;
        let caption = label.chars().take(128).collect::<String>();
        if !caption.trim().is_empty()
            && !caption.chars().any(char::is_control)
            && let Some(entry) = editor.document.lcd[editor.index]
                .config
                .sources
                .iter_mut()
                .find(|entry| entry.key == draft.key)
        {
            entry.label = caption;
        }
        self.sources.lcd_setup.failed = false;
        self.sources.lcd_setup.draft = Some(draft);
        Ok(())
    }

    // Called only by the explicit LCD Apply. New routes are for the proposed
    // digest; every old scope and its saved routes stay usable if Apply fails.
    pub(in crate::ui::windows) fn prepare_lcd_sensor_scope(
        &mut self,
        next: &mut Document,
    ) -> Result<Option<PreparedScope>, String> {
        let Some(draft) = &self.sources.lcd_setup.draft else {
            return Ok(None);
        };
        if !next.lcd.iter().any(|output| {
            output.device == draft.device
                && output
                    .config
                    .sources
                    .iter()
                    .any(|entry| entry.key == draft.key)
        }) {
            next.temperatures
                .sources
                .retain(|source| source.key != draft.key);
            self.sources.discard_lcd_sensor_draft();
            return Ok(None);
        }
        let (scope, inputs) = self.source_scope_inputs()?;
        let proposed = self.source_scope_for(next)?;
        if scope != draft.base {
            return Err(self
                .language
                .text(
                    "Профиль температур изменился. Выберите датчик заново.",
                    "The temperature profile changed. Choose the sensor again.",
                )
                .into());
        }
        let catalog = catalog_for_apply(&self.sources.catalog, &scope, &inputs, &proposed, draft)
            .map_err(|error| {
            format!(
                "{} {error}",
                self.language.text(
                    "Не удалось сохранить привязку датчика для LCD.",
                    "Could not save the LCD sensor binding."
                )
            )
        })?;
        Ok(Some(PreparedScope {
            scope: proposed,
            previous: self.sources.catalog.clone(),
            proposed: catalog,
        }))
    }

    pub(in crate::ui::windows) fn await_lcd_sensor_scope(&mut self, scope: PreparedScope) {
        self.sources.discard_lcd_sensor_draft();
        self.sources.lcd_setup.publication = Some(scope);
        self.sources.lcd_setup.publication_failed = false;
        self.sources.lcd_setup.failed = false;
    }

    pub(in crate::ui::windows) fn cancel_lcd_sensor_scope(&mut self) {
        self.sources.lcd_setup.publication = None;
    }

    pub(in crate::ui::windows) fn retry_lcd_sensor_publication(&mut self) -> bool {
        if !self.sources.lcd_setup.publication_failed {
            return false;
        }
        self.sources.lcd_setup.publication_failed = false;
        self.editor_dirty = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.document != *self.runtime.document());
        true
    }

    pub(in crate::ui::windows) fn guard_discard_lcd_publication(&self) -> Result<(), String> {
        if self.sources.lcd_setup.publication_failed {
            return Err(self.language.text(
                "Конфигурация LCD принята. Повторите «Применить», чтобы сохранить привязку датчика.",
                "The LCD configuration was accepted. Select Apply to save the sensor binding.",
            ).into());
        }
        Ok(())
    }

    pub(in crate::ui::windows) fn guard_lcd_profile_save(&self) -> Result<(), String> {
        if self.sources.lcd_setup.draft.is_some() || self.sources.lcd_setup.publication.is_some() {
            return Err(self
                .language
                .text(
                    "Сначала примените или отмените новую привязку датчика LCD.",
                    "Apply or discard the new LCD sensor binding before saving the profile.",
                )
                .into());
        }
        Ok(())
    }

    pub(in crate::ui::windows) fn poll_lcd_sensor_readings(&mut self) -> bool {
        if self.sources.lcd_setup.publication.is_some()
            && !self.sources.lcd_setup.publication_failed
        {
            if self.pending_open.is_some() || self.preview_owner.is_some() || self.shutdown.active()
            {
                self.cancel_lcd_sensor_scope();
                return true;
            }
            if self.runtime.pending_configuration() || self.runtime.configuration_error().is_some()
            {
                return false;
            }
            let prepared = self.sources.lcd_setup.publication.take().unwrap();
            let applied = self.source_scope_for(self.runtime.document()).ok();
            let saved = self.sources.catalog.clone();
            match prepared.publish_if_applied(applied.as_ref(), &saved, |catalog| {
                self.sources.save(catalog, self.language)
            }) {
                Ok(true) => self.sources.lcd_setup.start = Some((prepared.scope, Instant::now())),
                Ok(false) => return true,
                Err(error) => {
                    self.sources.lcd_setup.publication = Some(prepared);
                    self.sources.lcd_setup.publication_failed = true;
                    self.editor_dirty = true;
                    self.status = self
                        .language
                        .text(
                            "Не удалось сохранить привязку датчика. Повторите «Применить».",
                            "The sensor binding could not be saved. Select Apply to retry.",
                        )
                        .into();
                    self.detail = error;
                    return true;
                }
            }
        }
        let Some((scope, started)) = &self.sources.lcd_setup.start else {
            return false;
        };
        if self.pending_open.is_some() || self.preview_owner.is_some() || self.shutdown.active() {
            self.sources.lcd_setup.start = None;
            return true;
        }
        if self.runtime.configuration_error().is_some()
            || started.elapsed() > std::time::Duration::from_secs(30)
        {
            self.sources.lcd_setup.start = None;
            self.sources.lcd_setup.failed = true;
            return true;
        }
        if self.runtime.pending_configuration()
            || !self.runtime.temperature_input_ready()
            || self.sources.lighting.is_some()
        {
            return false;
        }
        if !self
            .source_scope_for(self.runtime.document())
            .is_ok_and(|current| &current == scope)
        {
            self.sources.lcd_setup.start = None;
            return true;
        }
        self.sources.lcd_setup.start = None;
        if let Err(error) = self.start_bound_sources() {
            self.sources.lcd_setup.failed = true;
            self.detail = error;
            self.status = self
                .language
                .text(
                    "Чтение для LCD не запустилось.",
                    "LCD sensor readings could not start.",
                )
                .into();
        }
        true
    }
}

fn stage(
    editor: &mut crate::ui::editor::Editor,
    applied: &Document,
    device: &str,
    source: String,
    target: Target,
    scope: Scope,
) -> Result<DraftSensor, String> {
    if editor.page != Page::Lcd
        || editor.selected_output_id() != Some(device)
        || editor.document.temperatures != applied.temperatures
    {
        return Err("The LCD or temperature profile changed. Choose the sensor again.".into());
    }
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| "Could not allocate a logical sensor input")?;
    let key = format!("sensor-{:032x}", u128::from_be_bytes(random));
    if editor.document.temperatures.sources.iter().any(|source| {
        source.key == key
            || matches!(&source.value, sensors::Value::Sensor { input } if input == &key)
    }) {
        return Err("The logical sensor input is already in use".into());
    }
    editor.document.temperatures.sources.push(sensors::Source {
        key: key.clone(),
        value: sensors::Value::Sensor { input: key.clone() },
    });
    editor.set("add_source", &key)?;
    editor.set("overlay", "true")?;
    editor.document.validate()?;
    Ok(DraftSensor {
        device: device.into(),
        key,
        source,
        target,
        base: scope,
    })
}

fn catalog_for_apply(
    catalog: &Catalog,
    old: &Scope,
    old_inputs: &[String],
    next: &Scope,
    draft: &DraftSensor,
) -> Result<Catalog, String> {
    let mut routes: Vec<_> = catalog
        .prepare(old, old_inputs)?
        .into_iter()
        .map(|route| (route.input, route.source_id))
        .collect();
    if catalog
        .sources
        .iter()
        .any(|source| source.id == draft.source && source.target != draft.target)
    {
        return Err("The selected sensor changed. Search again.".into());
    }
    let mut next_catalog = catalog.clone();
    next_catalog.set_source(&draft.source, draft.target.clone())?;
    routes.push((draft.key.clone(), draft.source.clone()));
    if next_catalog.routes.iter().any(|route| &route.scope == next) {
        let proposed_inputs: Vec<_> = routes.iter().map(|(input, _)| input.clone()).collect();
        let saved = next_catalog.prepare(next, &proposed_inputs)?;
        if !saved
            .iter()
            .map(|route| (&route.input, &route.source_id))
            .eq(routes.iter().map(|(input, source)| (input, source)))
        {
            return Err(
                "A different sensor binding already exists for the proposed profile".into(),
            );
        }
    } else {
        next_catalog.set_routes(next, &routes)?;
    }
    Ok(next_catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(device: u32) -> Target {
        Target::Nvidia {
            pci: crate::app::sensor_pci::Pci {
                device_id: (device << 16) | 0x10de,
                subsystem_id: 0,
                revision_id: 0,
                extended_device_id: 0,
            },
        }
    }

    #[test]
    fn rejected_lcd_apply_never_publishes_the_proposed_sensor_scope() {
        let (_fixture, file, _, _) = crate::app::installed::tests::fresh_profile();
        let catalog_path = file.with_file_name("lcd-cancelled-binding.json");
        let mut editor = crate::ui::editor::Editor {
            document: Document::load(&file).unwrap(),
            page: Page::Lcd,
            index: 0,
        };
        editor.add_lcd_device().unwrap();
        let device = editor.selected_output_id().unwrap().to_owned();
        let base = editor.document.clone();
        let old_scope = Scope::lighting("fixture", &base).unwrap();
        let foreign = Scope::lighting("unrelated", &base).unwrap();
        let mut original = Catalog::default();
        original.set_source("unrelated", target(0x5678)).unwrap();
        original
            .set_routes(&foreign, &[("other".into(), "unrelated".into())])
            .unwrap();
        original.save(&catalog_path).unwrap();
        let original_bytes = std::fs::read(&catalog_path).unwrap();
        let mut accepted = None;
        for attempt in 0..3 {
            editor.document = base.clone();
            let draft = stage(
                &mut editor,
                &base,
                &device,
                "gpu".into(),
                target(0x1234),
                old_scope.clone(),
            )
            .unwrap();
            let proposed_scope = Scope::lighting("fixture", &editor.document).unwrap();
            let proposed =
                catalog_for_apply(&original, &old_scope, &[], &proposed_scope, &draft).unwrap();
            let pending = PreparedScope {
                scope: proposed_scope,
                previous: original.clone(),
                proposed,
            };
            match attempt {
                // Synchronous rejection never arms the publication.
                0 => drop(pending),
                // An in-flight or unsuccessful LCD ACK leaves the previous digest active.
                1 => {
                    for observed in [None, Some(&old_scope)] {
                        assert!(
                            !pending
                                .publish_if_applied(observed, &original, |_| panic!(
                                    "sensor catalog was written before Apply was accepted"
                                ))
                                .unwrap()
                        );
                    }
                }
                _ => accepted = Some((pending, draft)),
            }
            assert_eq!(std::fs::read(&catalog_path).unwrap(), original_bytes);
        }
        let (pending, draft) = accepted.unwrap();
        assert!(
            pending
                .publish_if_applied(Some(&pending.scope), &original, |catalog| catalog
                    .save(&catalog_path))
                .unwrap()
        );
        let saved = Catalog::load(&catalog_path).unwrap();
        assert_eq!(
            saved.prepare(&pending.scope, &[draft.key]).unwrap()[0].source_id,
            "gpu"
        );
        assert_eq!(
            saved.prepare(&foreign, &["other".into()]).unwrap(),
            original.prepare(&foreign, &["other".into()]).unwrap()
        );
        assert_eq!(saved.routes.len(), 2);
    }

    #[test]
    fn lcd_setup_applies_an_explicit_sensor_without_losing_saved_scopes() {
        let (_fixture, file, _, _) = crate::app::installed::tests::fresh_profile();
        let mut editor = crate::ui::editor::Editor {
            document: Document::load(&file).unwrap(),
            page: Page::Lcd,
            index: 0,
        };
        editor.add_lcd_device().unwrap();
        let device = editor.selected_output_id().unwrap().to_owned();
        let clean = editor.document.clone();
        let pick = |editor: &mut crate::ui::editor::Editor, applied: &Document, scope: &Scope| {
            stage(
                editor,
                applied,
                &device,
                "gpu".into(),
                target(0x1234),
                scope.clone(),
            )
            .unwrap()
        };
        let clean_scope = Scope::lighting("fixture", &clean).unwrap();
        let first = pick(&mut editor, &clean, &clean_scope);
        assert_eq!(editor.page, Page::Lcd);
        assert!(editor.document.lcd[editor.index].config.overlay_enabled);
        assert!(clean.temperatures.sources.is_empty());
        let first_scope = Scope::lighting("fixture", &editor.document).unwrap();
        let initial = Catalog::default();
        let prepared =
            catalog_for_apply(&initial, &clean_scope, &[], &first_scope, &first).unwrap();
        assert!(initial.sources.is_empty() && initial.routes.is_empty());
        let path = file.with_file_name("lcd-fixture-catalog.json");
        assert!(!path.exists());
        prepared.save(&path).unwrap();
        assert_eq!(Catalog::load(&path).unwrap(), prepared);
        assert_eq!(
            prepared.prepare(&first_scope, &[first.key]).unwrap()[0].source_id,
            "gpu"
        );

        // A second profile and the previous temperature scope both keep their routes.
        editor.document = clean;
        editor.document.temperatures.sources.push(sensors::Source {
            key: "old".into(),
            value: sensors::Value::Sensor {
                input: "old".into(),
            },
        });
        let existing_doc = editor.document.clone();
        let old_scope = Scope::lighting("fixture", &existing_doc).unwrap();
        let separate = Scope::lighting("separate", &existing_doc).unwrap();
        let mut catalog = Catalog::default();
        catalog.set_source("old-reader", target(0x4321)).unwrap();
        for scope in [&old_scope, &separate] {
            catalog
                .set_routes(scope, &[("old".into(), "old-reader".into())])
                .unwrap();
        }
        let second = pick(&mut editor, &existing_doc, &old_scope);
        let next_scope = Scope::lighting("fixture", &editor.document).unwrap();
        let extended =
            catalog_for_apply(&catalog, &old_scope, &["old".into()], &next_scope, &second).unwrap();
        for scope in [&old_scope, &separate] {
            assert_eq!(
                extended.prepare(scope, &["old".into()]).unwrap(),
                catalog.prepare(scope, &["old".into()]).unwrap()
            );
        }
        let next = extended
            .prepare(&next_scope, &["old".into(), second.key.clone()])
            .unwrap();
        assert_eq!(
            next.iter()
                .map(|route| route.source_id.as_str())
                .collect::<Vec<_>>(),
            ["old-reader", "gpu"]
        );
        assert!(
            catalog_for_apply(
                &Catalog::default(),
                &old_scope,
                &["old".into()],
                &next_scope,
                &second
            )
            .is_err()
        );
        catalog.set_source("gpu", target(0x5678)).unwrap();
        assert!(
            catalog_for_apply(&catalog, &old_scope, &["old".into()], &next_scope, &second).is_err()
        );
    }
}
