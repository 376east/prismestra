//! Installed startup restores saved routes and builds the first physical map off the UI thread.
use super::*;
use crate::app::{
    first_run::{
        self, DiscoveryDiagnostic, Plan, Worker,
        startup::{
            CancellationChecks, Coordinator, EmptySearchResult, Phase, progressive_discovery,
        },
    },
    runtime::IntentReceipt,
};
use crate::devices::{Device, Role};
use std::thread::JoinHandle;

mod inventory_receipt;

pub(super) use crate::app::first_run::startup::CancellationReason;

#[derive(serde::Serialize)]
pub(super) struct DeviceCandidate<'a> {
    id: &'a str,
    role: Role,
    label: &'a str,
}

impl<'a> From<&'a Device> for DeviceCandidate<'a> {
    fn from(device: &'a Device) -> Self {
        Self {
            id: &device.id,
            role: device.role,
            label: &device.label,
        }
    }
}

fn new_devices<'a>(
    current: &'a [Device],
    proposal: Option<&'a [Device]>,
) -> impl Iterator<Item = &'a Device> {
    proposal
        .into_iter()
        .flatten()
        .filter(|candidate| !current.iter().any(|device| device.id == candidate.id))
}

struct Applying {
    revision: u64,
    plan: Plan,
    previous_document: Document,
    path: PathBuf,
    context: u64,
    started: Instant,
}

pub(super) struct Startup {
    coordinator: Coordinator,
    report: Vec<u8>,
    reported_phase: Option<Phase>,
    reported_intent: Option<IntentReceipt>,
    process_creation_filetime: Option<String>,
    status_label: Option<(&'static str, String)>,
    discovery_issues: Vec<String>,
    discovery_diagnostics: Vec<DiscoveryDiagnostic>,
    unconfigured_argb: Vec<crate::transport::openrgb::UnconfiguredArgb>,
    unknown_openrgb_controller: bool,
    inventory_receipt: inventory_receipt::Receipt,
    handover: Option<JoinHandle<Result<(), String>>>,
    worker: Worker,
    observing_sensor_draft: bool,
    applying: Option<Applying>,
    restoring: Option<u64>,
}

impl Startup {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            coordinator: Coordinator::new(enabled, Instant::now()),
            report: Vec::new(),
            reported_phase: None,
            reported_intent: None,
            process_creation_filetime: enabled
                .then(resident::current_creation_filetime)
                .flatten()
                .map(|time| time.to_string()),
            status_label: None,
            discovery_issues: Vec::new(),
            discovery_diagnostics: Vec::new(),
            unconfigured_argb: Vec::new(),
            unknown_openrgb_controller: false,
            inventory_receipt: inventory_receipt::Receipt::new(enabled),
            handover: None,
            worker: Worker::default(),
            observing_sensor_draft: false,
            applying: None,
            restoring: None,
        }
    }
    pub(super) fn cancel(&mut self, reason: CancellationReason) {
        self.coordinator.cancel(reason);
        // An edit cancels auto-apply. The same profile can still preview the
        // channel metadata already returned by discovery.
        if !matches!(
            reason,
            CancellationReason::ProfileDirty | CancellationReason::EditorDirty
        ) {
            self.unconfigured_argb.clear();
        }
        self.cancel_work();
    }

    pub(super) fn profile_open_requested(&mut self, portable: bool) {
        if self.coordinator.profile_open_requested(portable) || self.observing_sensor_draft {
            self.unconfigured_argb.clear();
            self.cancel_work();
        }
    }

    fn cancel_work(&mut self) {
        self.observing_sensor_draft = false;
        self.discovery_diagnostics.clear();
        self.unknown_openrgb_controller = false;
        self.worker.cancel();
    }

    pub(super) fn drained(&self) -> bool {
        self.worker.is_idle() && self.handover.as_ref().is_none_or(|job| job.is_finished())
    }
    pub(super) fn configuring(&self) -> bool {
        self.applying.is_some() || self.restoring.is_some()
    }

    fn cancel_before_plan(
        &mut self,
        reason: CancellationReason,
        sensor_only: bool,
        observation_conflict: Option<CancellationReason>,
    ) {
        if matches!(
            reason,
            CancellationReason::ProfileDirty | CancellationReason::EditorDirty
        ) && sensor_only
            && self.worker.scanning_without_plan()
        {
            if let Some(conflict) = observation_conflict {
                self.cancel(conflict);
            } else {
                // Discarding the editor draft cannot re-enable writes for this pass.
                self.coordinator.cancel(reason);
                self.observing_sensor_draft = true;
            }
        } else {
            self.cancel(reason);
        }
    }

    fn poll_sensor_draft_observation(&mut self, context: u64) -> bool {
        let inventory = self.worker.poll_inventory();
        if self.worker.is_idle() {
            self.observing_sensor_draft = false;
        }
        if let Some(inventory) = inventory {
            self.observe_inventory(&inventory, context);
            return true;
        }
        false
    }

    fn observe_inventory(&mut self, inventory: &first_run::Discovery, context: u64) {
        self.refresh_argb_preview(
            &inventory.unconfigured_argb,
            inventory.openrgb_inventory_complete,
        );
        if let Some(metadata) = &inventory.sdk_metadata {
            self.inventory_receipt.observe(
                inventory_receipt::Context {
                    revision: context,
                    attempt: self.coordinator.attempts(),
                    phase: self.coordinator.phase(),
                    cancellation_reason: self.coordinator.cancellation_reason(),
                    utc_seconds: wall(),
                },
                metadata,
                inventory.openrgb_inventory_complete,
                &self.unconfigured_argb,
            );
        }
    }

    fn needs_report(&self, intent: IntentReceipt) -> bool {
        self.coordinator.installed()
            && (self.coordinator.active()
                || self.reported_phase != Some(self.coordinator.phase())
                || self.reported_intent != Some(intent))
    }
    fn refresh_argb_preview(
        &mut self,
        reports: &[crate::transport::openrgb::UnconfiguredArgb],
        complete: bool,
    ) {
        // Other probes and interim or unreadable SDK inventories cannot prove
        // that a controller from the previous complete inventory has gone.
        if complete || self.unconfigured_argb.is_empty() {
            let previous = std::mem::take(&mut self.unconfigured_argb);
            self.unconfigured_argb
                .extend(reports.iter().cloned().map(|mut report| {
                    report.setup_ref = previous
                        .iter()
                        .find(|known| {
                            known.identity == report.identity && known.topology == report.topology
                        })
                        .and_then(|known| known.setup_ref.clone())
                        .or_else(discovery_setup_ref);
                    report
                }));
        }
    }

    fn unconfigured_argb_for(
        &self,
        path: Option<&Path>,
        context: u64,
    ) -> &[crate::transport::openrgb::UnconfiguredArgb] {
        if !self.coordinator.matches_context(path, context) {
            return &[];
        }
        &self.unconfigured_argb
    }
}

fn discovery_setup_ref() -> Option<String> {
    use std::fmt::Write as _;
    let mut random = [0; 16];
    getrandom::fill(&mut random).ok()?;
    let mut reference = String::from("argb-discovery:");
    for byte in random {
        write!(reference, "{byte:02x}").expect("writing to a String");
    }
    Some(reference)
}

fn sensor_only_draft(applied: &Document, editor: Option<&crate::ui::editor::Editor>) -> bool {
    editor.is_some_and(|editor| {
        let draft = &editor.document;
        editor.page == Page::Temperatures
            && draft.temperatures != applied.temperatures
            && draft.version == applied.version
            && draft.lighting == applied.lighting
            && draft.ambient == applied.ambient
            && draft.lcd == applied.lcd
    })
}

impl App {
    pub(super) fn startup_unconfigured_argb(
        &self,
    ) -> &[crate::transport::openrgb::UnconfiguredArgb] {
        self.first_run
            .unconfigured_argb_for(self.path.as_deref(), self.context_revision)
    }

    fn set_first_run_status(&mut self, label: &'static str, message: impl Into<String>) {
        self.status = message.into();
        self.first_run.status_label = Some((label, self.status.clone()));
    }

    fn show_profile_repair(&mut self, message: impl Into<String>) -> bool {
        self.first_run.cancel(CancellationReason::Error);
        self.set_first_run_status("profileNeedsAttention", message);
        true
    }

    pub(super) fn first_run_status_label(&self) -> Option<&'static str> {
        // Other routes also write the shared status line.
        self.first_run
            .status_label
            .as_ref()
            .filter(|(_, message)| message == &self.status)
            .map(|(label, _)| *label)
    }

    pub(super) fn native_startup_status(&self) -> Option<&'static str> {
        if !matches!(
            self.first_run_status_label(),
            Some("unconfiguredArgb" | "noNewDevices" | "complete")
        ) {
            return None;
        }
        let reports = self.startup_unconfigured_argb();
        if reports.is_empty() {
            return None;
        }
        let has_output = reports
            .iter()
            .any(|report| report.channels.iter().any(|zone| zone.leds > 0));
        Some(if has_output {
            self.language.text(
                "ARGB: добавьте OpenRGB в «Устройствах», затем найдите выход с LED в «Подключениях».",
                "ARGB: Add OpenRGB in Devices, then find the output with LEDs in Connections.",
            )
        } else {
            self.language.text(
                "ARGB: эти контроллеры пока не имеют выхода с настроенными LED.",
                "ARGB: These controllers have no output with configured LEDs yet.",
            )
        })
    }

    pub(super) fn startup_empty_search_result(&self) -> Option<EmptySearchResult> {
        if !self
            .first_run
            .coordinator
            .matches_context(self.path.as_deref(), self.context_revision)
            || !self.runtime.document().lighting.setup.devices.is_empty()
            || !self.first_run.unconfigured_argb.is_empty()
        {
            return None;
        }
        self.first_run.coordinator.empty_search_result()
    }

    pub(super) fn startup_discovery_unknown_controller(&self) -> bool {
        self.first_run.unknown_openrgb_controller
            && self
                .first_run
                .coordinator
                .matches_context(self.path.as_deref(), self.context_revision)
    }

    pub(super) fn startup_discovery_diagnostics(&self) -> &[DiscoveryDiagnostic] {
        if !self
            .first_run
            .coordinator
            .matches_context(self.path.as_deref(), self.context_revision)
        {
            return &[];
        }
        &self.first_run.discovery_diagnostics
    }

    pub(super) fn can_retry_startup_discovery(&self) -> bool {
        self.first_run.coordinator.can_retry_current_profile(
            self.path.as_deref(),
            self.dirty || self.editor_dirty,
            Instant::now(),
        ) && !self.first_run.configuring()
            && self.first_run.drained()
            && self.native_lighting.is_some()
            && !self.shutdown.active()
            && self.pending_open.is_none()
            && !self.runtime.pending_configuration()
            && !self.connection_switching()
            && self.guard_connections_close().is_ok()
            && self.connections.scan.is_idle()
    }

    pub(super) fn retry_startup_discovery(&mut self) -> Result<(), String> {
        if !self.can_retry_startup_discovery() {
            return Err("Повторный поиск сейчас недоступен.".into());
        }
        self.first_run.coordinator.retry_search(
            self.runtime.document(),
            self.path.as_deref().ok_or("Нет пути профиля")?,
            self.context_revision,
            Instant::now(),
        );
        self.first_run.discovery_issues.clear();
        self.first_run.discovery_diagnostics.clear();
        self.first_run.unknown_openrgb_controller = false;
        self.set_first_run_status("searching", "Ищу поддерживаемые устройства…");
        Ok(())
    }

    fn startup_cancellation_checks(
        &self,
        path_changed: bool,
        context_changed: bool,
    ) -> CancellationChecks {
        CancellationChecks {
            profile_dirty: self.dirty,
            editor_dirty: self.editor_dirty,
            profile_open_pending: self.pending_open.is_some(),
            path_changed,
            context_changed,
            connection_switching: self.connection_switching(),
            connection_scan_active: !self.connections.scan.is_idle(),
        }
    }

    fn tracked_startup_cancel_reason(&self) -> Option<CancellationReason> {
        let coordinator = &self.first_run.coordinator;
        self.startup_cancellation_checks(
            coordinator.path_changed(self.path.as_deref()),
            coordinator.context_changed(self.context_revision),
        )
        .reason(
            || coordinator.document_changed(self.runtime.document()),
            || self.guard_connections_close().is_err(),
        )
    }

    fn tracked_observation_cancel_reason(&self) -> Option<CancellationReason> {
        let coordinator = &self.first_run.coordinator;
        self.startup_cancellation_checks(
            coordinator.path_changed(self.path.as_deref()),
            coordinator.context_changed(self.context_revision),
        )
        .observation_reason(
            || coordinator.document_changed(self.runtime.document()),
            || self.guard_connections_close().is_err(),
        )
        .or_else(|| {
            self.runtime
                .pending_configuration()
                .then_some(CancellationReason::DocumentChanged)
        })
    }

    fn pending_plan_cancel_reason(&self, pending: &Applying) -> Option<CancellationReason> {
        self.startup_cancellation_checks(
            self.path.as_ref() != Some(&pending.path),
            pending.context != self.context_revision,
        )
        .reason(
            || {
                self.runtime.document() != &pending.previous_document
                    && self.runtime.document() != &pending.plan.document
            },
            || self.guard_connections_close().is_err(),
        )
    }

    pub(super) fn newly_found_devices(&self) -> impl Iterator<Item = &Device> {
        let proposal = self.first_run.applying.as_ref().filter(|pending| {
            self.first_run.coordinator.active()
                && !self.shutdown.active()
                && self.pending_plan_cancel_reason(pending).is_none()
        });
        new_devices(
            &self.runtime.project().setup.devices,
            proposal.map(|pending| pending.plan.document.lighting.setup.devices.as_slice()),
        )
    }

    pub(super) fn startup_output_labels(&mut self) {
        self.set_text(PC_ON, "Подсветка ПК");
        self.set_text(DOOR_ON, "Дополнительный свет");
        self.set_text(SCHED_ON, "Включить расписание подсветки");
        self.set_text(APPLY_SCHED, "Применить к устройствам");
    }
    pub(super) fn poll_first_run(&mut self) -> bool {
        let changed = match self.advance_first_run() {
            Ok(changed) => changed,
            Err(error) => {
                self.first_run.cancel(CancellationReason::Error);
                self.set_first_run_status("failed", format!("Автонастройка: {error}"));
                true
            }
        };
        let intent = self.runtime.intent_receipt();
        if self.first_run.needs_report(intent) {
            let report = serde_json::to_vec_pretty(&serde_json::json!({
                "version": 1, "phase": self.first_run.coordinator.phase(),
                "process_id": std::process::id(),
                "process_creation_filetime": self.first_run.process_creation_filetime,
                "sdk_inventory_run": self.first_run.inventory_receipt.run(),
                "cancellation_reason": self.first_run.coordinator.cancellation_reason(),
                "intent": intent,
                "attempt": self.first_run.coordinator.attempts(),
                "early_manual_starts": self.first_run.coordinator.early_manual_starts(),
                "native_outputs": self.native_lighting.is_some(),
                "devices": self.runtime.document().lighting.setup.devices.len(),
                "discovery_issues": self.first_run.discovery_issues,
                "backend_detail": self.runtime.read(|runtime| runtime.managed_backend_detail().map(str::to_owned)),
                "detail": self.status,
            }));
            if let Ok(bytes) = report
                && bytes != self.first_run.report
                && crate::storage::atomic_write(
                    &self.state_dir.join("first-run-status.json"),
                    &bytes,
                    32 * 1024,
                )
                .is_ok()
            {
                self.first_run.report = bytes;
                self.first_run.reported_phase = Some(self.first_run.coordinator.phase());
                self.first_run.reported_intent = Some(intent);
            }
        }
        self.first_run.inventory_receipt.persist(&self.state_dir);
        changed
    }

    fn advance_first_run(&mut self) -> Result<bool, String> {
        if self.first_run.observing_sensor_draft {
            if self.shutdown.active() {
                self.first_run.cancel(CancellationReason::Shutdown);
                return Ok(true);
            }
            if let Some(reason) = self.tracked_observation_cancel_reason() {
                self.first_run.cancel(reason);
                return Ok(true);
            }
            if self.editor_dirty
                && !sensor_only_draft(self.runtime.document(), self.editor.as_ref())
            {
                self.first_run.cancel(CancellationReason::ProfileDirty);
                return Ok(true);
            }
            return Ok(self
                .first_run
                .poll_sensor_draft_observation(self.context_revision));
        }
        // Always reap cancellation, including when the editor is closed or Stop was selected.
        if !self.first_run.coordinator.active() || self.shutdown.active() {
            self.first_run.worker.cancel();
            let _ = self.first_run.worker.poll();
            let _ = self.first_run.worker.poll_inventory();
            return Ok(false);
        }
        if self.first_run.coordinator.begin_handover(
            self.runtime.document(),
            self.path.as_deref(),
            self.context_revision,
        ) {
            let root = self
                .state_dir
                .parent()
                .ok_or("Нет папки профиля")?
                .to_path_buf();
            self.first_run.handover = Some(
                std::thread::Builder::new()
                    .name("installed-handover".into())
                    .spawn(move || {
                        if let Some(old) =
                            crate::app::installed_migration::active_process_for_migration(&root)?
                        {
                            resident::handover_legacy(
                                old.pid,
                                &old.executable,
                                old.creation_filetime,
                            )?;
                        }
                        crate::app::installed_migration::wait_for_migrated_backend(&root)
                    })
                    .map_err(|e| e.to_string())?,
            );
            self.set_first_run_status(
                "restoring",
                "Восстанавливаю сохранённую сцену и подключения…",
            );
            return Ok(true);
        }
        if let Some(job) = &self.first_run.handover {
            if !job.is_finished() {
                return Ok(false);
            }
            self.first_run
                .handover
                .take()
                .unwrap()
                .join()
                .map_err(|_| "Не удалось завершить перенос сессии")??;
            if let Some(reason) = self.tracked_startup_cancel_reason() {
                self.first_run.cancel(reason);
                self.set_first_run_status(
                    "cancelled",
                    "Автовключение отменено: вы изменили профиль. Правки остаются в редакторе.",
                );
                return Ok(true);
            }
            // The bootstrap deliberately loaded migrated live sessions in preview until drain.
            if self.native_lighting.is_none() {
                if first_run::recovery_is_pending(&self.state_dir) {
                    let tip = self.language.text(
                        "Профиль открыт в предпросмотре. Закройте другую программу, в которой открыт этот профиль, и перезапустите Prismestra.",
                        "The profile is open in preview. Close the other app that has this profile open, then restart Prismestra.",
                    );
                    return Ok(self.show_profile_repair(tip));
                }
                let restored = self
                    .path
                    .as_deref()
                    .ok_or_else(|| "Не найден путь стартового профиля".to_owned())
                    .and_then(|path| {
                        SavedPair::read(&self.state_dir, path, self.runtime.document())
                    })
                    .and_then(|saved| {
                        if self
                            .saved_pair
                            .as_ref()
                            .is_some_and(|initial| initial.baseline != saved.baseline)
                        {
                            return Err("Стартовые файлы изменились после загрузки профиля".into());
                        }
                        saved
                            .local
                            .as_ref()
                            .ok_or("Сохранённый файл привязок требует исправления")?
                            .validate(self.runtime.document())?;
                        Ok(saved)
                    });
                let saved = match restored {
                    Ok(saved) => saved,
                    Err(error) => {
                        eprintln!("Prismestra saved output restore: {error}");
                        let tip = self.language.text(
                            "Не удалось загрузить сохранённые подключения. Проверьте привязки в «Подключениях» или восстановите профиль и привязки из одной резервной копии.",
                            "Saved connections couldn’t be loaded. Check them in Connections or restore the profile and its bindings from the same backup.",
                        );
                        return Ok(self.show_profile_repair(tip));
                    }
                };
                let local = saved.local.clone().expect("pair validated");
                self.saved_pair = Some(saved);
                let document = self.runtime.document().clone();
                let outputs = local.prepare(&document, &self.asset_root)?;
                self.first_run.restoring = Some(self.runtime.with(|runtime, _| {
                    runtime.request_startup_outputs_for(
                        &self.state_dir,
                        None,
                        &local,
                        document,
                        outputs,
                    )
                })?);
                self.first_run.coordinator.begin_restore();
                self.native_lighting = Some(local);
            }
            self.first_run
                .coordinator
                .update_document(self.runtime.document(), self.context_revision);
        }
        if let Some(revision) = self.first_run.restoring {
            if self.runtime.pending_configuration() {
                return Ok(false);
            }
            if self.runtime.output_revision() != revision {
                return Err("Не удалось восстановить подключения сохранённой сцены".into());
            }
            self.first_run.restoring = None;
            self.first_run.coordinator.restored();
            self.was_pending = false;
            self.startup_output_labels();
            if !self.source_scope_inputs()?.1.is_empty() {
                self.start_bound_sources()?;
            }
            self.set_first_run_status(
                "restored",
                "Сохранённые подключения восстановлены. Статусы передачи доступны в устройствах.",
            );
            return Ok(true);
        }
        if self.first_run.applying.is_none()
            && let Some(reason) = self.tracked_startup_cancel_reason()
        {
            let sensor_only = self.editor_dirty
                && !self.runtime.pending_configuration()
                && sensor_only_draft(self.runtime.document(), self.editor.as_ref());
            let conflict = if sensor_only {
                self.tracked_observation_cancel_reason()
            } else {
                None
            };
            self.first_run
                .cancel_before_plan(reason, sensor_only, conflict);
            self.set_first_run_status(
                "cancelled",
                "Автонастройка остановлена: сохраняю ваши текущие правки.",
            );
            return Ok(true);
        }
        if let Some(pending) = &self.first_run.applying {
            if let Some(reason) = self.pending_plan_cancel_reason(pending) {
                let pending = self.first_run.applying.take().unwrap();
                if self.path.as_ref() == Some(&pending.path)
                    && self.runtime.output_revision() == pending.revision
                {
                    self.native_lighting = Some(pending.plan.local);
                    self.dirty = true;
                }
                self.first_run.cancel(reason);
                self.set_first_run_status("cancelled", "Автонастройка остановлена. Ваши правки остаются в редакторе; профиль не перезаписан.");
                return Ok(true);
            }
            if self.runtime.pending_configuration() {
                if let Some(error) = self.runtime.configuration_error() {
                    let error = error.to_owned();
                    self.runtime.cancel_configuration()?;
                    self.first_run.applying = None;
                    return Err(error);
                }
                return Ok(false);
            }
            if self.runtime.output_revision() != pending.revision {
                return Err(self
                    .runtime
                    .configuration_error()
                    .unwrap_or("Подключения не применились")
                    .to_owned());
            }
            let opened = match self.connection_candidate_ready(&pending.plan.local) {
                Ok(true) => Ok(()),
                Ok(false) if pending.started.elapsed() < std::time::Duration::from_secs(45) => {
                    return Ok(false);
                }
                Ok(false) => Err("Новые устройства не открылись за время проверки.".into()),
                Err(error) => Err(error),
            };
            let applied = self.first_run.applying.take().unwrap();
            let baseline = opened
                .and_then(|()| first_run::persist(&self.state_dir, &applied.path, &applied.plan));
            let baseline = match baseline {
                Ok(baseline) => baseline,
                Err(error) => {
                    self.restore_before_first_run_apply(applied)?;
                    return Err(error);
                }
            };
            if let Some(baseline) = baseline {
                self.saved_pair = Some(SavedPair {
                    baseline,
                    document: applied.plan.document.clone(),
                    local: Some(applied.plan.local.clone()),
                });
            }
            self.native_lighting = Some(applied.plan.local);
            let scan_idle = self.first_run.worker.is_idle();
            self.first_run.coordinator.plan_applied(scan_idle);
            self.startup_output_labels();
            self.context_revision = self.context_revision.wrapping_add(1);
            self.first_run
                .coordinator
                .update_document(self.runtime.document(), self.context_revision);
            self.was_pending = false;
            self.dirty = false;
            self.reset_editor_preserving_device(0);
            self.sync();
            if self.page == Page::Connections {
                self.open_connections()?;
            }
            self.refresh_connections();
            self.set_first_run_status("applied", format!(
                "На карте устройств: {}. Карта и сцена сохранены; проверяйте статусы передачи.{}",
                self.runtime.document().lighting.setup.devices.len(),
                if applied.plan.issues.is_empty() {
                    String::new()
                } else {
                    format!(" {}", applied.plan.issues.join("; "))
                }
            ));
            self.first_run
                .coordinator
                .schedule_next_search(Instant::now(), self.first_run.worker.is_idle());
            return Ok(true);
        }
        if let Some(result) = self.first_run.worker.poll() {
            let mut plan = result?;
            self.first_run.discovery_issues = plan.issues.clone();
            self.first_run.discovery_diagnostics = std::mem::take(&mut plan.diagnostics);
            self.first_run.unknown_openrgb_controller = plan.unknown_openrgb_controller;
            if !plan.changed {
                if !self.first_run.worker.is_idle() {
                    self.first_run.coordinator.waiting_for_inventory();
                    self.set_first_run_status(
                        "searchingMore",
                        "Ищу остальные поддерживаемые устройства…",
                    );
                    return Ok(true);
                }
                let empty = self.runtime.document().lighting.setup.devices.is_empty();
                let needs_argb_setup = empty && !self.first_run.unconfigured_argb.is_empty();
                let message = if needs_argb_setup {
                    "Найдены контроллеры ARGB без настроенных LED. Откройте «Каналы ARGB» на вкладке «Устройства».".into()
                } else if empty {
                    format!(
                        "Поддерживаемые устройства пока не найдены. {}",
                        plan.issues.join("; ")
                    )
                } else if plan.issues.is_empty() {
                    "Подключения восстановлены; новых устройств не найдено.".into()
                } else {
                    format!("Поиск устройств: {}", plan.issues.join("; "))
                };
                let label = if needs_argb_setup {
                    "unconfiguredArgb"
                } else if empty {
                    "empty"
                } else {
                    "noNewDevices"
                };
                self.set_first_run_status(label, message);
                self.first_run
                    .coordinator
                    .record_search_result(empty, Instant::now());
                return Ok(true);
            }
            let outputs = plan.local.prepare(&plan.document, &self.asset_root)?;
            let previous_document = self.runtime.document().clone();
            let path = self.path.clone().ok_or("Нет пути профиля")?;
            let journal = journal_path(&self.state_dir, Some(&path), &plan.document);
            let revision = self.runtime.with(|runtime, _| {
                runtime.request_startup_outputs_at(
                    &self.state_dir,
                    self.native_lighting.as_ref(),
                    &plan.local,
                    plan.document.clone(),
                    outputs,
                    Some(journal),
                )
            })?;
            self.first_run.applying = Some(Applying {
                revision,
                plan,
                previous_document,
                path,
                context: self.context_revision,
                started: Instant::now(),
            });
            self.first_run.coordinator.begin_apply();
            self.set_first_run_status("applying", "Устройства найдены. Подключаю к общей сцене…");
            return Ok(true);
        }
        let endpoint = crate::app::installed::BUNDLED_ENDPOINT;
        if let Some(inventory) = self.first_run.worker.poll_inventory() {
            self.first_run
                .observe_inventory(&inventory, self.context_revision);
            let local = self
                .native_lighting
                .clone()
                .ok_or("Не загружены локальные подключения")?;
            let document = self.runtime.document().clone();
            let path = self.path.as_ref().ok_or("Нет пути профиля")?;
            let baseline = first_run::baseline(&self.state_dir, path, &document, &local)?;
            self.first_run.worker.prepare(
                document,
                local,
                self.asset_root.clone(),
                endpoint,
                inventory,
                baseline,
            )?;
            return Ok(false);
        }
        if !self.first_run.worker.is_idle() {
            return Ok(self.first_run.worker.take_empty_sdk_observation()
                && self.runtime.document().lighting.setup.devices.is_empty()
                && self.first_run.coordinator.record_empty_sdk_inventory());
        }
        if self.first_run.coordinator.complete_search() {
            self.set_first_run_status(
                "complete",
                format!(
                    "Автопоиск завершён. Устройств на карте: {}. {}",
                    self.runtime.document().lighting.setup.devices.len(),
                    self.first_run.discovery_issues.join("; ")
                ),
            );
            return Ok(true);
        }
        if !self.first_run.coordinator.search_due(Instant::now()) {
            return Ok(false);
        }
        let local = self
            .native_lighting
            .as_ref()
            .ok_or("Не загружены локальные подключения")?;
        let document = self.runtime.document();
        let progressive = progressive_discovery(document);
        let guard = self
            .runtime
            .with(|runtime, _| runtime.managed_discovery_guard(&self.state_dir, endpoint));
        self.first_run
            .worker
            .start(endpoint, guard, local, progressive)?;
        self.first_run.coordinator.record_search_started();
        self.set_first_run_status(
            "searching",
            "Ищу поддерживаемые устройства. Сцена включится автоматически…",
        );
        Ok(true)
    }

    fn restore_before_first_run_apply(&mut self, applied: Applying) -> Result<(), String> {
        let local = self
            .native_lighting
            .as_ref()
            .ok_or("Не загружены прежние подключения")?;
        let outputs = local.prepare(&applied.previous_document, &self.asset_root)?;
        let journal = journal_path(
            &self.state_dir,
            Some(&applied.path),
            &applied.previous_document,
        );
        self.runtime.with(|runtime, _| {
            runtime.request_startup_outputs_at(
                &self.state_dir,
                Some(&applied.plan.local),
                local,
                applied.previous_document,
                outputs,
                Some(journal),
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::Driver;

    #[test]
    fn sdk_receipt_separates_a_partial_board_read_from_a_complete_absence() {
        use crate::app::{
            device_setup,
            lighting_bindings::discovery::{Target, openrgb_autodiscovery_factory},
        };

        let (_fixture, profile, state, _) = crate::app::installed::tests::fresh_profile();
        let document = Document::load(&profile).unwrap();
        let (endpoint, calls, server) =
            crate::transport::openrgb::tests::motherboard_receipt_fixture();
        let target = Target::Device(
            device_setup::preset("openrgb-controller")
                .unwrap()
                .device("fixture")
                .unwrap(),
        );
        let read = openrgb_autodiscovery_factory(endpoint);
        let mut startup = Startup::new(true);
        startup
            .coordinator
            .retry_search(&document, &profile, 1, Instant::now());

        let mut original_reference = None;
        for expected_complete in [true, false, true, true] {
            let inventory =
                first_run::Discovery::from(read(target.clone(), Default::default()).unwrap());
            assert_eq!(inventory.openrgb_inventory_complete, expected_complete);
            startup.observe_inventory(&inventory, 1);
            if original_reference.is_none() {
                original_reference = startup.unconfigured_argb[0].setup_ref.clone();
            }
            if !expected_complete {
                assert_eq!(startup.unconfigured_argb[0].setup_ref, original_reference);
                startup.observe_inventory(&inventory, 1); // A later probe can share this SDK snapshot.
            }
        }
        server.join().unwrap();
        assert!(
            calls
                .lock()
                .unwrap()
                .iter()
                .all(|call| matches!(call.1, 0 | 1 | 40 | 52))
        );
        startup.inventory_receipt.persist(&state);
        let bytes = std::fs::read(state.join(inventory_receipt::FILE_NAME)).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        for private in [
            "PRIVATE-",
            "OTHER-",
            "Fixture",
            "Header A",
            "setupRef",
            "identity",
            "topology",
            "127.0.0.1",
        ] {
            assert!(!text.contains(private), "receipt contains {private}");
        }
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let snapshots = value["snapshots"].as_array().unwrap();
        assert_eq!(snapshots.len(), 4);
        assert_eq!(
            snapshots[0]["motherboards"][0]["channels"],
            serde_json::json!([
                {"zone":1,"leds":0,"manual":true,"led_c":false},
                {"zone":2,"leds":8,"manual":true,"led_c":false},
                {"zone":3,"leds":1,"manual":false,"led_c":true},
            ])
        );
        assert_eq!(snapshots[1]["complete"], false);
        assert_eq!(snapshots[1]["unreadable"], 1);
        assert_eq!(snapshots[1]["motherboards"], serde_json::json!([]));
        assert_eq!(
            snapshots[1]["visible_motherboards"],
            snapshots[0]["visible_motherboards"]
        );
        assert_eq!(
            snapshots[2]["motherboards"][0]["alias"],
            snapshots[0]["motherboards"][0]["alias"]
        );
        assert_eq!(snapshots[2]["motherboards"][0]["map_revision"], 2);
        assert_eq!(snapshots[2]["argb_preview_count"], 0);
        assert_eq!(snapshots[3]["complete"], true);
        assert_eq!(snapshots[3]["unreadable"], 0);
        assert_eq!(snapshots[3]["motherboards"], serde_json::json!([]));
        assert_eq!(value["provider_continuity"], "unknown");
    }

    #[test]
    fn sensor_draft_keeps_the_running_sdk_read_without_admitting_a_plan() {
        use crate::app::{
            device_setup,
            first_run::{Discovery, openrgb_peer::Peer},
            lighting_bindings::discovery::{Target, openrgb_autodiscovery_factory},
            sensors::{Source, Value},
        };
        use std::{sync::mpsc, time::Duration};

        let (_fixture, profile, state, _) = crate::app::installed::tests::fresh_profile();
        let mut applied = Document::load(&profile).unwrap();
        applied.temperatures.sources.push(Source {
            key: "old-sensor".into(),
            value: Value::Sensor {
                input: "test-input".into(),
            },
        });
        applied.save(&profile).unwrap();
        let local = state.join("lighting-local.json");
        let before_profile = std::fs::read(&profile).unwrap();
        let before_local = std::fs::read(&local).unwrap();
        let peer = Peer::new(false);
        let endpoint = peer.endpoint;
        let (release, waiting) = mpsc::channel();
        let mut startup = Startup::new(true);
        startup
            .coordinator
            .retry_search(&applied, &profile, 1, Instant::now());
        startup.coordinator.record_search_started();
        startup.worker.start_fixture_scan(move |cancel| {
            waiting.recv().map_err(|error| error.to_string())?;
            let target =
                Target::Device(device_setup::preset("openrgb-controller")?.device("fixture")?);
            let inventory = openrgb_autodiscovery_factory(endpoint)(target, cancel)?;
            assert_eq!(inventory.candidates.len(), 1);
            let discovery = Discovery::from(inventory);
            assert!(discovery.openrgb_inventory_complete);
            Ok(discovery)
        });

        let mut editor = crate::ui::editor::Editor {
            document: applied.clone(),
            page: Page::Temperatures,
            index: 0,
        };
        editor.set("key", "new-sensor").unwrap();
        let sensor_only = sensor_only_draft(&applied, Some(&editor));
        assert!(sensor_only);
        editor.document.lighting.scene.brightness = (applied.lighting.scene.brightness + 1) % 101;
        assert!(!sensor_only_draft(&applied, Some(&editor)));
        editor.document.lighting.scene.brightness = applied.lighting.scene.brightness;
        startup.cancel_before_plan(CancellationReason::ProfileDirty, sensor_only, None);
        assert!(startup.observing_sensor_draft);
        assert_eq!(startup.coordinator.phase(), Phase::Cancelled);
        assert!(!startup.coordinator.active());
        assert!(!startup.configuring());
        release.send(()).unwrap();

        let until = Instant::now() + Duration::from_secs(3);
        loop {
            if startup.poll_sensor_draft_observation(1) {
                break;
            }
            assert!(
                startup.observing_sensor_draft && Instant::now() < until,
                "SDK6 read did not return"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(startup.drained());
        assert!(!startup.observing_sensor_draft);
        assert!(!startup.coordinator.active());
        assert!(startup.worker.poll().is_none());
        assert!(startup.applying.is_none());
        assert_eq!(editor.document.temperatures.sources[0].key, "new-sensor");
        let calls = peer.calls.lock().unwrap();
        assert!(calls.iter().any(|call| call.1 == 1));
        assert!(calls.iter().all(|call| matches!(call.1, 0 | 1 | 40 | 52)));
        assert_eq!(std::fs::read(&profile).unwrap(), before_profile);
        assert_eq!(std::fs::read(&local).unwrap(), before_local);
    }

    #[test]
    fn sensor_draft_does_not_keep_observation_for_stale_or_conflicting_context() {
        let (_fixture, profile, _, _) = crate::app::installed::tests::fresh_profile();
        let applied = Document::load(&profile).unwrap();
        for (context_changed, connection_edits, expected) in [
            (true, false, CancellationReason::ContextChanged),
            (false, true, CancellationReason::ConnectionEdits),
        ] {
            let checks = CancellationChecks {
                profile_dirty: true,
                editor_dirty: true,
                profile_open_pending: false,
                path_changed: false,
                context_changed,
                connection_switching: false,
                connection_scan_active: false,
            };
            assert_eq!(
                checks.reason(|| false, || connection_edits),
                Some(CancellationReason::ProfileDirty)
            );
            let conflict = checks.observation_reason(|| false, || connection_edits);
            assert_eq!(conflict, Some(expected));
            let mut startup = Startup::new(true);
            startup
                .coordinator
                .retry_search(&applied, &profile, 1, Instant::now());
            startup
                .worker
                .start_fixture_scan(|_| Ok(Default::default()));
            startup.cancel_before_plan(CancellationReason::ProfileDirty, true, conflict);
            assert!(!startup.observing_sensor_draft);
            assert_eq!(startup.coordinator.phase(), Phase::Cancelled);
            assert_eq!(startup.coordinator.cancellation_reason(), Some(expected));
            assert!(startup.worker.poll_inventory().is_none());
            assert!(startup.worker.poll().is_none());
        }
    }

    #[test]
    fn cancelled_startup_reports_new_intent_without_losing_the_first_reason() {
        let (_fixture, profile, _, _) = crate::app::installed::tests::fresh_profile();
        let mut runtime = Runtime::new(Document::load(&profile).unwrap(), None).unwrap();
        let mut startup = Startup::new(true);
        assert_eq!(
            startup
                .process_creation_filetime
                .as_deref()
                .and_then(|time| time.parse().ok()),
            resident::current_creation_filetime()
        );
        assert!(startup.process_creation_filetime.is_some());
        startup.cancel(CancellationReason::ConnectionScan);
        startup.cancel(CancellationReason::Shutdown);
        assert_eq!(
            serde_json::to_value(startup.coordinator.cancellation_reason()).unwrap(),
            "connection_scan"
        );
        assert!(startup.needs_report(runtime.intent_receipt()));

        startup.reported_phase = Some(Phase::Cancelled);
        startup.reported_intent = Some(runtime.intent_receipt());
        assert!(!startup.needs_report(runtime.intent_receipt()));
        runtime.set_group(Target::Door, false).unwrap();
        assert!(startup.needs_report(runtime.intent_receipt()));

        startup
            .coordinator
            .retry_search(runtime.document(), &profile, 1, Instant::now());
        assert_eq!(startup.coordinator.cancellation_reason(), None);
    }

    #[test]
    fn argb_preview_survives_an_incomplete_rescan_and_same_profile_edits() {
        use crate::transport::openrgb::{UnconfiguredArgb, ZoneChannel};

        let (_fixture, profile, _, _) = crate::app::installed::tests::fresh_profile();
        let saved_profile = std::fs::read(&profile).unwrap();
        let document = Document::load(&profile).unwrap();
        assert!(document.lighting.setup.devices.is_empty());
        let controller = UnconfiguredArgb {
            label: "B650 EAGLE AX".into(),
            setup_ref: None,
            identity: "a".repeat(64),
            topology: "b".repeat(64),
            channels: vec![ZoneChannel {
                id: "0".into(),
                label: "ARGB 1".into(),
                leds: 0,
                mode: "manual",
                min: 1,
                max: 120,
                empty_manual: true,
            }],
        };
        for reason in [
            CancellationReason::ProfileDirty,
            CancellationReason::EditorDirty,
        ] {
            let mut startup = Startup::new(true);
            startup
                .coordinator
                .retry_search(&document, &profile, 1, Instant::now());
            startup.refresh_argb_preview(std::slice::from_ref(&controller), true);
            let displayed = startup.unconfigured_argb_for(Some(&profile), 1)[0].clone();
            let dto = serde_json::to_value(&displayed).unwrap();
            assert!(
                dto["setupRef"]
                    .as_str()
                    .unwrap()
                    .starts_with("argb-discovery:")
            );
            assert!(dto.get("identity").is_none());
            assert!(dto.get("topology").is_none());
            startup.refresh_argb_preview(std::slice::from_ref(&controller), true);
            assert_eq!(
                startup.unconfigured_argb_for(Some(&profile), 1),
                std::slice::from_ref(&displayed)
            );
            startup
                .coordinator
                .record_search_result(true, Instant::now());
            startup.coordinator.record_search_started();
            startup.refresh_argb_preview(&[], false);
            assert_eq!(
                startup.unconfigured_argb_for(Some(&profile), 1),
                std::slice::from_ref(&displayed)
            );

            startup.cancel(reason);

            assert_eq!(startup.coordinator.phase(), Phase::Cancelled);
            assert_eq!(startup.coordinator.cancellation_reason(), Some(reason));
            assert_eq!(
                startup.unconfigured_argb_for(Some(&profile), 1),
                std::slice::from_ref(&displayed)
            );
            assert!(startup.unconfigured_argb_for(Some(&profile), 2).is_empty());
            assert!(startup.unconfigured_argb_for(None, 1).is_empty());
            assert_eq!(std::fs::read(&profile).unwrap(), saved_profile);

            startup.refresh_argb_preview(&[], true);
            assert!(startup.unconfigured_argb_for(Some(&profile), 1).is_empty());

            startup.refresh_argb_preview(std::slice::from_ref(&controller), false);
            let rediscovered = &startup.unconfigured_argb_for(Some(&profile), 1)[0];
            assert_eq!(rediscovered.channels, controller.channels);
            assert_ne!(rediscovered.setup_ref, displayed.setup_ref);
            startup.cancel(CancellationReason::Shutdown);
            assert!(startup.unconfigured_argb_for(Some(&profile), 1).is_empty());
        }
    }

    #[test]
    fn discovery_dto_follows_only_the_current_proposal() {
        fn device(id: &str, role: Role, driver: Driver, leds: usize) -> Device {
            Device {
                id: id.into(),
                label: "Fixture".into(),
                role,
                driver,
                leds,
                enabled: true,
                rate_hz: 25,
            }
        }

        let rgb = device(
            "auto-rgb-0000000000000000000000000000000000000001",
            Role::Canvas,
            Driver::OpenRgb,
            3,
        );
        let lcd = device(
            "auto-lcd-0000000000000000000000000000000000000002",
            Role::Lcd,
            Driver::TtLcd,
            0,
        );
        let replacement = device(
            "auto-rgb-0000000000000000000000000000000000000003",
            Role::Canvas,
            Driver::OpenRgb,
            3,
        );
        let initial = [rgb.clone(), lcd.clone()];
        let saved = [rgb];
        let replaced = [replacement];
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/device-candidates.json"
        ))
        .unwrap();
        let empty: &[Device] = &[];
        let cases = [
            ("discover", empty, None),
            ("proposal", empty, Some(initial.as_slice())),
            ("savedRgb", saved.as_slice(), Some(initial.as_slice())),
            ("cancelled", empty, None),
            ("replacement", empty, Some(replaced.as_slice())),
            ("rediscovered", saved.as_slice(), Some(initial.as_slice())),
            ("installed", initial.as_slice(), Some(initial.as_slice())),
        ];
        for (name, applied, proposal) in cases {
            let rows: Vec<_> = new_devices(applied, proposal)
                .map(DeviceCandidate::from)
                .collect();
            assert_eq!(
                serde_json::json!({"deviceCandidates": rows}),
                fixture[name],
                "{name}"
            );
        }
    }
}
