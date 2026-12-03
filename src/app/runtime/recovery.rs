//! Opt-in bounded recovery for explicitly bound outputs, including initial failures.
use super::*;
use crate::runtime::output::OutputStartError;

const RETRY_DELAYS_US: [u64; 3] = [1_000_000, 5_000_000, 15_000_000];
// One final check after the initial 21 seconds covers the helper's 35-second
// retirement confirmation window without extending ordinary transport retries.
const FINAL_RETIREMENT_RETRY_US: u64 = 20_000_000;

const BEFORE_FIRST_RGB_WORKER: u64 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenRgbRetryTicket {
    pub document_revision: u64,
    pub generation: u64,
    pub attempt: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum OutputRetryStatus {
    Pending,
    Submitted,
    Failed(String),
    Cancelled,
}
pub type OpenRgbRetryStatus = OutputRetryStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LcdRetryTicket {
    pub document_revision: u64,
    pub generation: u64,
    pub attempt: u64,
}

#[derive(Default, PartialEq, Eq)]
enum LcdPresence {
    #[default]
    Unknown,
    Absent,
    Returned,
}

#[derive(Default)]
pub(super) struct Recovery {
    attempts: usize,
    failed_generation: Option<u64>,
    due_us: Option<u64>,
    #[cfg(any(windows, test))]
    frame_outage: Option<(u64, u64)>,
    // Worker generation and submitted frame count when the radio arrived.
    bluetooth_retry: Option<(u64, u64)>,
    manual_retry: Option<OpenRgbRetryTicket>,
    manual_attempt: u64,
    manual_started: Option<(OpenRgbRetryTicket, Option<u64>)>,
    pub(super) start_error: Option<OutputStartError>,
    lcd_presence: LcdPresence,
}
impl Recovery {
    #[cfg(any(windows, test))]
    fn frame_receipts(
        &mut self,
        snapshot: &crate::runtime::output::Snapshot,
        now: u64,
    ) -> [Option<FrameReceipt>; 2] {
        use crate::runtime::output::Phase;
        if snapshot.submitted == 0 || !matches!(snapshot.phase, Phase::Ready | Phase::Failed) {
            return [None, None];
        }
        let generation = snapshot.generation;
        // A replacement may submit and then fail before the observer sees Ready.
        let resumed = self
            .frame_outage
            .filter(|(lost_generation, _)| *lost_generation != generation)
            .map(|(lost_generation, incident)| {
                self.frame_outage = None;
                FrameReceipt {
                    incident,
                    lost_generation,
                    resumed_generation: Some(generation),
                    now,
                }
            });
        let lost = (snapshot.phase == Phase::Failed && self.frame_outage.is_none()).then(|| {
            self.frame_outage = Some((generation, now));
            FrameReceipt {
                incident: now,
                lost_generation: generation,
                resumed_generation: None,
                now,
            }
        });
        [resumed, lost]
    }

    fn observe(
        &mut self,
        generation: u64,
        failed: bool,
        now: u64,
        awaiting_retirement: bool,
    ) -> bool {
        if failed && self.failed_generation != Some(generation) {
            self.failed_generation = Some(generation);
            let delay = if awaiting_retirement && self.attempts == RETRY_DELAYS_US.len() {
                Some(FINAL_RETIREMENT_RETRY_US)
            } else {
                RETRY_DELAYS_US.get(self.attempts).copied()
            };
            self.due_us = delay.map(|delay| now.saturating_add(delay));
            return self.due_us.is_some();
        }
        false
    }
    pub(super) fn retry_scheduled(&self) -> bool {
        self.due_us.is_some()
    }
    fn take_attempt(&mut self, now: u64, reaped: bool) -> bool {
        if !reaped || !self.due_us.is_some_and(|due| now >= due) {
            return false;
        }
        self.attempts += 1;
        self.due_us = None;
        // Also bound synchronous start failures (e.g. another owner acquired the lease).
        self.failed_generation = None;
        true
    }
}

#[cfg(any(windows, test))]
struct FrameReceipt {
    incident: u64,
    lost_generation: u64,
    resumed_generation: Option<u64>,
    now: u64,
}

#[cfg(any(windows, test))]
impl FrameReceipt {
    fn message(self, id: &str, scoped: Option<&str>) -> String {
        let legacy;
        let (alias, scope) = if let Some(token) = scoped {
            (token, " v=2")
        } else {
            legacy = crate::app::assets::digest(id.as_bytes());
            (&legacy.as_str()[..16], "")
        };
        let revision = option_env!("PRISMESTRA_BUILD_SHA")
            .or(option_env!("GITHUB_SHA"))
            .filter(|value| value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .unwrap_or("unavailable");
        let event = if self.resumed_generation.is_some() {
            "rgb_frame_resumed"
        } else {
            "rgb_frame_lost"
        };
        format!(
            "event={event}{scope} pid={} output={alias} incident={:x} from={:x} gen={:x} at_us={:x} ver={} revision={revision}",
            std::process::id(),
            self.incident,
            self.lost_generation,
            self.resumed_generation.unwrap_or(self.lost_generation),
            self.now,
            env!("CARGO_PKG_VERSION"),
        )
    }
}

impl Runtime {
    fn output_recovery_paused(&self) -> bool {
        self.pending.is_some() || self.automatic_recovery_paused()
    }

    fn automatic_recovery_paused(&self) -> bool {
        self.stopped
            || self.suspended
            || self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.live_rgb.is_none())
            || self.power.pending()
            || self.power.error().is_some()
            || self.refresh.is_some()
    }

    fn supports_openrgb_retry(&self, id: &str) -> bool {
        use crate::devices::Driver;

        #[cfg(windows)]
        if self.managed_backend_ids.contains(id) && !self.managed_openrgb_retry_available(id) {
            return false;
        }
        self.document
            .lighting
            .setup
            .devices
            .iter()
            .any(|device| device.id == id && device.enabled && device.driver == Driver::OpenRgb)
    }

    /// One explicit retry for a saved OpenRGB output after its automatic budget.
    pub fn openrgb_retry_ticket(&self, id: &str) -> Option<OpenRgbRetryTicket> {
        use crate::runtime::output::Phase;

        if self.output_recovery_paused() || !self.supports_openrgb_retry(id) {
            return None;
        }
        let spec = self.rgb_specs.get(id)?;
        if spec.action_required_error.is_some() {
            return None;
        }
        let recovery = self.output_recovery.get(id)?;
        let generation = match self.host.status(id) {
            Some(snapshot) if snapshot.phase == Phase::Failed && !snapshot.requires_action => {
                snapshot.generation
            }
            None if matches!(
                recovery.start_error,
                Some(OutputStartError::EndpointLeaseBusy(_))
            ) && recovery.manual_attempt != 0 =>
            {
                BEFORE_FIRST_RGB_WORKER
            }
            _ => return None,
        };
        (recovery.attempts == RETRY_DELAYS_US.len()
            && recovery.due_us.is_none()
            && recovery.manual_retry.is_none()
            && recovery.manual_attempt < u64::MAX)
            .then_some(OpenRgbRetryTicket {
                document_revision: self.document_revision,
                generation,
                attempt: recovery.manual_attempt,
            })
    }

    /// Queue one attempt without renewing automatic recovery. False means the
    /// ticket is stale, already queued, or the output is no longer eligible.
    pub fn request_openrgb_retry(&mut self, id: &str, ticket: OpenRgbRetryTicket) -> bool {
        if self.openrgb_retry_ticket(id) != Some(ticket) {
            return false;
        }
        let attempt = if ticket.generation == BEFORE_FIRST_RGB_WORKER {
            // Reserve a fresh nonce even if the request is cancelled before dispatch.
            let Ok(attempt) = self.next_generation() else {
                return false;
            };
            attempt
        } else {
            ticket.attempt + 1
        };
        let recovery = self.output_recovery.get_mut(id).unwrap();
        recovery.manual_attempt = attempt;
        recovery.manual_retry = Some(ticket);
        recovery.manual_started = None;
        self.bump_view();
        true
    }

    /// Cancel queued work. Once dispatched, normal output lifecycle owns cancellation.
    pub fn cancel_openrgb_retry(&mut self, id: &str, ticket: OpenRgbRetryTicket) -> bool {
        let Some(recovery) = self.output_recovery.get_mut(id) else {
            return false;
        };
        if recovery.manual_retry != Some(ticket) {
            return false;
        }
        recovery.manual_retry = None;
        self.bump_view();
        true
    }

    pub fn openrgb_retry_status(&self, id: &str, ticket: OpenRgbRetryTicket) -> OpenRgbRetryStatus {
        use crate::runtime::output::Phase;
        use OutputRetryStatus::*;

        if self.output_recovery_paused() || ticket.document_revision != self.document_revision {
            return Cancelled;
        }
        let Some(recovery) = self.output_recovery.get(id) else {
            return Cancelled;
        };
        if recovery.manual_retry == Some(ticket) {
            return Pending;
        }
        match recovery.manual_started {
            Some((started, None)) if started == ticket => recovery
                .start_error
                .as_ref()
                .map_or(Cancelled, |error| Failed(error.message().into())),
            Some((started, Some(generation))) if started == ticket => {
                let Some(snapshot) = self.host.status(id).filter(|s| s.generation == generation)
                else {
                    return Cancelled;
                };
                match snapshot.phase {
                    Phase::Failed => Failed(
                        snapshot
                            .error
                            .unwrap_or_else(|| "OpenRGB недоступен".into()),
                    ),
                    Phase::Ready if snapshot.submitted != 0 => Submitted,
                    Phase::Connecting | Phase::Ready => Pending,
                    _ => Cancelled,
                }
            }
            _ => Cancelled,
        }
    }

    /// Exact endpoint keys from the committed LCD plan, never a similar device.
    #[cfg(windows)]
    pub(super) fn lcd_interface_targets(&self) -> Vec<String> {
        self.lcd_specs
            .values()
            .flat_map(|spec| &spec.keys)
            .filter_map(|key| key.strip_prefix("hid:").map(str::to_owned))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// A resident native listener reports a real bound-interface arrival. Opening
    /// still happens on the existing worker, with its descriptor/lease checks.
    pub(super) fn lcd_interface_arrived(&mut self, path: &str, reappeared: bool) {
        if self.stopped {
            return;
        }
        let paused = self.automatic_recovery_paused();
        let key = format!("hid:{}", path.to_ascii_lowercase());
        let live = self
            .pending
            .as_ref()
            .and_then(|pending| pending.live_rgb.as_ref());
        let mut returned = false;
        for (id, spec) in &self.lcd_specs {
            if !spec.keys.contains(&key) {
                continue;
            }
            let Some(recovery) = self.output_recovery.get_mut(id) else {
                continue;
            };
            if recovery.lcd_presence == LcdPresence::Absent {
                recovery.lcd_presence = LcdPresence::Returned;
                returned = true;
            } else if recovery.lcd_presence == LcdPresence::Unknown
                && !paused
                && !live.is_some_and(|live| live.retiring_lcd.contains(id))
                && self.lcd.get(id).is_none_or(|worker| {
                    reappeared || worker.snapshot().phase != lcd_worker::Phase::Ready
                })
            {
                self.lcd_arrivals.insert(id.clone());
            }
        }
        if returned {
            self.bump_view();
        }
    }

    #[cfg(any(windows, test))]
    pub(super) fn lcd_interface_removed(&mut self, path: &str) {
        if self.stopped {
            return;
        }
        let key = format!("hid:{}", path.to_ascii_lowercase());
        let mut removed = false;
        for (id, spec) in &self.lcd_specs {
            if !spec.keys.contains(&key) {
                continue;
            }
            let Some(recovery) = self.output_recovery.get_mut(id) else {
                continue;
            };
            if recovery.lcd_presence == LcdPresence::Absent {
                continue;
            }
            recovery.lcd_presence = LcdPresence::Absent;
            recovery.due_us = None;
            recovery.start_error = Some("The bound LCD interface was disconnected".into());
            self.lcd_arrivals.remove(id);
            if let Some(worker) = self.lcd.get(id) {
                worker.stop();
            }
            removed = true;
        }
        if removed {
            self.bump_view();
        }
    }

    #[cfg(windows)]
    pub(super) fn has_recoverable_surplife_output(&self) -> bool {
        self.document.lighting.setup.devices.iter().any(|device| {
            is_bound_surplife(device, self.rgb_specs.get(&device.id))
                && self.output_recovery.contains_key(&device.id)
        })
    }

    /// One extra attempt for a saved Surplife route if its final normal
    /// attempt fails. The factory still owns endpoint and capacity checks.
    #[cfg(any(windows, test))]
    pub(super) fn bluetooth_adapter_arrived(&mut self) {
        use crate::runtime::output::Phase;

        if self.automatic_recovery_paused() {
            return;
        }
        for device in &self.document.lighting.setup.devices {
            if !is_bound_surplife(device, self.rgb_specs.get(&device.id))
                || self.pending.as_ref().is_some_and(|pending| {
                    pending
                        .live_rgb
                        .as_ref()
                        .is_some_and(|plan| !plan.retained.contains(&device.id))
                })
            {
                continue;
            }
            if let Some(recovery) = self.output_recovery.get_mut(&device.id)
                && recovery.attempts == RETRY_DELAYS_US.len()
                && recovery.due_us.is_none()
                && let Some(snapshot) = self.host.status(&device.id)
                && !snapshot.requires_action
                && (snapshot.phase == Phase::Failed
                    || (snapshot.phase == Phase::Connecting && snapshot.submitted == 0))
            {
                recovery.bluetooth_retry = Some((snapshot.generation, snapshot.submitted));
            }
        }
    }

    /// Enable at most three reconnects (1/5/15s), including initial connection failures.
    /// Success does not replenish the budget. Budget is renewed only by
    /// an explicit configuration/refresh/power epoch or the return of a bound
    /// LCD interface, never by a successful factory or duplicate arrival.
    /// Generic errors use this finite budget. A worker can explicitly require user action.
    pub fn enable_output_recovery(&mut self, id: &str) -> Result<(), String> {
        if !self.rgb_specs.contains_key(id) && !self.lcd_specs.contains_key(id) {
            return Err("Output recovery requires a registered output".into());
        }
        self.output_recovery.entry(id.to_owned()).or_default();
        Ok(())
    }

    /// Call after native activation or after a committed output-plan transaction.
    pub fn enable_registered_output_recovery(&mut self) {
        for id in self.rgb_specs.keys().chain(self.lcd_specs.keys()) {
            self.output_recovery.entry(id.clone()).or_default();
        }
    }

    pub(super) fn reset_output_recovery(&mut self, id: &str) {
        self.reset_output_retry_state(id, false);
    }

    #[cfg(windows)]
    pub(super) fn renew_managed_output_recovery(&mut self, id: &str) {
        self.reset_output_retry_state(id, true);
    }

    fn reset_output_retry_state(&mut self, id: &str, _same_binding: bool) {
        self.lcd_arrivals.remove(id);
        if let Some(state) = self.output_recovery.get_mut(id) {
            let was_scheduled = state.retry_scheduled();
            *state = Recovery {
                start_error: state.start_error.take(),
                #[cfg(any(windows, test))]
                frame_outage: if _same_binding {
                    state.frame_outage
                } else {
                    None
                },
                ..Recovery::default()
            };
            if was_scheduled {
                self.bump_view();
            }
        }
    }

    pub(super) fn handle_output_start(
        &mut self,
        id: &str,
        result: Result<(), OutputStartError>,
    ) -> Result<(), String> {
        let before_first_worker = matches!(result, Err(OutputStartError::EndpointLeaseBusy(_)))
            && self.output_recovery.contains_key(id)
            && self.supports_openrgb_retry(id)
            && self.host.status(id).is_none();
        let attempt = before_first_worker.then(|| self.next_generation().unwrap_or(u64::MAX));
        if let Some(state) = self.output_recovery.get_mut(id) {
            if let Some(attempt) = attempt {
                // Initial failures have no worker generation. A runtime nonce
                // keeps their tickets distinct across outputs and power epochs.
                state.manual_attempt = attempt;
            }
            state.start_error = result.err();
            Ok(())
        } else {
            result.map_err(Into::into)
        }
    }

    pub(crate) fn lcd_retry_ticket(&self, id: &str) -> Option<LcdRetryTicket> {
        if self.output_recovery_paused()
            || self.lcd_arrivals.contains(id)
            || !self.desired.on(self.target(id))
        {
            return None;
        }
        let worker = self.lcd.get(id)?;
        self.lcd_specs.get(id)?;
        let recovery = self.output_recovery.get(id)?;
        let snapshot = worker.snapshot();
        (snapshot.phase == lcd_worker::Phase::Failed
            && recovery.failed_generation == Some(snapshot.generation)
            && recovery.attempts == RETRY_DELAYS_US.len()
            && !recovery.retry_scheduled()
            && recovery.manual_attempt < u64::MAX
            && worker.is_reaped())
        .then_some(LcdRetryTicket {
            document_revision: self.document_revision,
            generation: snapshot.generation,
            attempt: recovery.manual_attempt,
        })
    }

    /// Retry the selected failed LCD once after its automatic attempts are exhausted.
    /// A stale generation, an active recovery or a draining worker returns `Ok(false)`.
    pub fn retry_lcd_output(&mut self, id: &str, failed_generation: u64) -> Result<bool, String> {
        let Some(ticket) = self
            .lcd_retry_ticket(id)
            .filter(|ticket| ticket.generation == failed_generation)
        else {
            return Ok(false);
        };
        self.output_recovery.get_mut(id).unwrap().manual_attempt = ticket.attempt + 1;
        let spec = &self.lcd_specs[id];
        let result = self.start_registered_lcd(id, spec.keys.clone(), spec.factory.clone());
        self.handle_output_start(id, result.clone().map_err(Into::into))?;
        self.bump_view();
        result.map(|()| true)
    }

    #[cfg(windows)]
    pub(crate) fn lcd_retry_status(
        &self,
        id: &str,
        document_revision: u64,
        generation: u64,
    ) -> OutputRetryStatus {
        use OutputRetryStatus::*;
        if self.output_recovery_paused()
            || document_revision != self.document_revision
            || !self.desired.on(self.target(id))
        {
            return Cancelled;
        }
        let Some(snapshot) = self
            .lcd_status(id)
            .filter(|status| status.generation == generation)
        else {
            return Cancelled;
        };
        match snapshot.phase {
            lcd_worker::Phase::Failed => {
                Failed(snapshot.error.unwrap_or_else(|| "LCD недоступен".into()))
            }
            lcd_worker::Phase::Ready if snapshot.frames_sent > 0 => Submitted,
            lcd_worker::Phase::Connecting | lcd_worker::Phase::Ready => Pending,
            _ => Cancelled,
        }
    }

    pub(super) fn start_registered_lcd(
        &mut self,
        id: &str,
        keys: Vec<String>,
        factory: LcdFactory,
    ) -> Result<(), String> {
        if self
            .output_recovery
            .get(id)
            .is_some_and(|state| state.lcd_presence == LcdPresence::Absent)
        {
            return Err("The bound LCD interface was disconnected".into());
        }
        // Resume can restore other outputs while the old LCD call unwinds.
        // Keep this logical owner until it has actually released its worker.
        if self.lcd.get(id).is_some_and(|worker| !worker.is_reaped()) {
            return Err("Previous LCD owner is still stopping".into());
        }
        let config = self
            .document
            .lcd
            .iter()
            .find(|entry| entry.device == id)
            .ok_or("Missing registered LCD configuration")?
            .config
            .clone();
        let generation = self.next_generation()?;
        let receipt =
            lcd_worker::receipt::Request::claim(self.lcd_receipt.as_ref(), id, generation, &keys);
        let worker = lcd_worker::Worker::start_claimed(generation, keys, receipt, move |cancel| {
            let (controller, transport) = factory(config.clone(), cancel)?;
            if controller.config() != &config {
                return Err("LCD factory configuration changed".into());
            }
            Ok((controller, transport))
        })?;
        self.lcd.insert(id.to_owned(), worker);
        if let Some(state) = self.output_recovery.get_mut(id) {
            state.lcd_presence = LcdPresence::Unknown;
        }
        Ok(())
    }

    pub(super) fn recover_failed_outputs(&mut self, now: u64) -> Result<(), String> {
        use crate::runtime::output::Phase;

        let automatic_paused = self.automatic_recovery_paused();
        if self.pending.is_some() || automatic_paused {
            for state in self.output_recovery.values_mut() {
                state.manual_retry = None;
                if automatic_paused {
                    state.bluetooth_retry = None;
                }
            }
        }
        if automatic_paused {
            return Ok(());
        }
        let live = self
            .pending
            .as_ref()
            .and_then(|pending| pending.live_rgb.as_ref());
        let mut rgb = Vec::new();
        let mut lcd = Vec::new();
        let mut scheduled_retry = false;
        for (id, state) in &mut self.output_recovery {
            if let Some(spec) = self.rgb_specs.get(id) {
                // Retiring workers belong to the pending plan's drain.
                if live.is_some_and(|plan| !plan.retained.contains(id)) {
                    continue;
                }
                let snapshot = self.host.status(id);
                #[cfg(any(windows, test))]
                if let Some(snapshot) = &snapshot {
                    for receipt in state.frame_receipts(snapshot, now).into_iter().flatten() {
                        #[cfg(windows)]
                        let scope = self.journal_output_tokens.get(id).map(String::as_str);
                        #[cfg(not(windows))]
                        let scope = None;
                        let message = receipt.message(id, scope);
                        #[cfg(all(windows, not(test)))]
                        crate::app::backend_diagnostics::queue_windows_event(
                            crate::app::recovery_journal::EVENT_ID,
                            message,
                        );
                        #[cfg(test)]
                        self.rgb_frame_receipts.push(message);
                    }
                }
                if spec.action_required_error.is_some()
                    || snapshot.as_ref().is_some_and(|s| s.requires_action)
                {
                    state.manual_retry = None;
                    state.bluetooth_retry = None;
                    continue;
                }
                // Remember an arrival while the last worker is still opening.
                // A ready worker or any intervening frame consumes that evidence.
                if state
                    .bluetooth_retry
                    .is_some_and(|(generation, submitted)| {
                        snapshot.as_ref().is_none_or(|snapshot| {
                            snapshot.generation != generation
                                || snapshot.submitted != submitted
                                || !matches!(snapshot.phase, Phase::Connecting | Phase::Failed)
                        })
                    })
                {
                    state.bluetooth_retry = None;
                }
                let failed = state.start_error.is_some()
                    || snapshot.as_ref().is_some_and(|s| s.phase == Phase::Failed);
                #[cfg(windows)]
                let awaiting_retirement = snapshot.as_ref().is_some_and(|status| {
                    status.error.as_deref() == Some(super::managed_backend::MANAGED_RGB_RESERVED)
                });
                #[cfg(not(windows))]
                let awaiting_retirement = false;
                scheduled_retry |= state.observe(
                    snapshot.as_ref().map_or(0, |s| s.generation),
                    failed,
                    now,
                    awaiting_retirement,
                );
                if state.manual_retry.is_some_and(|ticket| {
                    !failed
                        || ticket.document_revision != self.document_revision
                        || snapshot
                            .as_ref()
                            .map_or(BEFORE_FIRST_RGB_WORKER, |s| s.generation)
                            != ticket.generation
                }) {
                    state.manual_retry = None;
                }
                if !failed {
                    continue;
                }
                let reaped = snapshot.is_none() || self.host.output_reaped(id);
                let bluetooth_retry = reaped && state.bluetooth_retry.take().is_some();
                if bluetooth_retry
                    || (reaped && state.manual_retry.is_some())
                    || state.take_attempt(now, reaped)
                {
                    rgb.push((
                        id.clone(),
                        spec.keys.clone(),
                        spec.factory.clone(),
                        state.manual_retry.take(),
                    ));
                }
            } else if let Some(spec) = self.lcd_specs.get(id) {
                if live.is_some_and(|live| live.retiring_lcd.contains(id)) {
                    continue;
                }
                let worker = self.lcd.get(id);
                let reaped = worker.is_none_or(lcd_worker::Worker::is_reaped);
                match state.lcd_presence {
                    LcdPresence::Absent => continue,
                    LcdPresence::Returned => {
                        if reaped {
                            *state = Recovery::default();
                            lcd.push((id.clone(), spec.keys.clone(), spec.factory.clone()));
                        }
                        continue;
                    }
                    LcdPresence::Unknown => {}
                }
                let snapshot = worker.map(lcd_worker::Worker::snapshot);
                let failed = state.start_error.is_some()
                    || snapshot
                        .as_ref()
                        .is_some_and(|s| s.phase == lcd_worker::Phase::Failed);
                // Arrival can precede failure on an idle handle. Keep the credit
                // until it fails without restarting the healthy owner.
                if failed && self.lcd_arrivals.remove(id) {
                    *state = Recovery {
                        start_error: state.start_error.take(),
                        ..Recovery::default()
                    };
                }
                scheduled_retry |= state.observe(
                    snapshot.as_ref().map_or(0, |s| s.generation),
                    failed,
                    now,
                    false,
                );
                if failed && state.take_attempt(now, reaped) {
                    lcd.push((id.clone(), spec.keys.clone(), spec.factory.clone()));
                }
            }
        }
        if scheduled_retry {
            self.bump_view();
        }
        for (id, keys, factory, manual) in rgb {
            let result = self.host.attach_claimed(&id, keys, move |c| factory(c));
            if let Some(ticket) = manual {
                let generation = result
                    .as_ref()
                    .ok()
                    .and_then(|_| self.host.status(&id).map(|s| s.generation));
                self.output_recovery.get_mut(&id).unwrap().manual_started =
                    Some((ticket, generation));
            }
            self.handle_output_start(&id, result)?;
            self.bump_view();
        }
        for (id, keys, factory) in lcd {
            let result = self.start_registered_lcd(&id, keys, factory);
            self.handle_output_start(&id, result.map_err(Into::into))?;
            self.bump_view();
        }
        Ok(())
    }
}

#[cfg(any(windows, test))]
fn is_bound_surplife(device: &crate::devices::Device, spec: Option<&RgbSpec>) -> bool {
    device.enabled
        && device.driver == crate::devices::Driver::SurplifeE1Pixels
        && spec.is_some_and(|spec| {
            spec.action_required_error.is_none()
                && spec.keys.iter().any(|key| key.starts_with("ble:"))
        })
}

#[cfg(test)]
mod tests {
    use super::Recovery;
    use crate::runtime::output::{Phase, Snapshot};

    #[test]
    fn receipt_tracks_two_failures_even_when_ready_was_never_observed_between_them() {
        let mut state = Recovery::default();
        let mut observe = |phase, generation, submitted, now| {
            let snapshot = Snapshot {
                phase,
                generation,
                submitted,
                received: submitted,
                replaced: 0,
                deferred: 0,
                last_submitted: None,
                error: None,
                requires_action: false,
                temporarily_unavailable: false,
            };
            state
                .frame_receipts(&snapshot, now)
                .into_iter()
                .flatten()
                .map(|receipt| {
                    (
                        receipt.incident,
                        receipt.lost_generation,
                        receipt.resumed_generation,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(observe(Phase::Failed, 1, 1, 10), [(10, 1, None)]);
        assert!(observe(Phase::Failed, 2, 0, 20).is_empty());
        assert_eq!(
            observe(Phase::Failed, 3, 1, 30),
            [(10, 1, Some(3)), (30, 3, None)]
        );
        assert!(observe(Phase::Failed, 3, 1, 31).is_empty());
        assert_eq!(observe(Phase::Ready, 4, 1, 40), [(30, 3, Some(4))]);
    }

    #[test]
    fn recovery_delays_and_budget_also_bound_failed_reconnection_factories() {
        let mut state = Recovery::default();
        state.observe(1, false, 0, false);
        assert!(!state.take_attempt(u64::MAX, true));
        let mut now = 0;
        for (generation, delay) in [(1, 1_000_000), (2, 5_000_000), (3, 15_000_000)] {
            state.observe(generation, true, now, false);
            assert!(!state.take_attempt(now + delay - 1, true));
            assert!(!state.take_attempt(now + delay, false));
            now += delay;
            assert!(state.take_attempt(now, true));
        }
        state.observe(4, true, now, false);
        assert!(!state.take_attempt(u64::MAX, true));
    }

    #[test]
    fn reservation_recovery_checks_once_after_the_ordinary_budget() {
        let mut state = Recovery::default();
        let mut now = 0;
        for (generation, delay) in [(1, 1_000_000), (2, 5_000_000), (3, 15_000_000)] {
            state.observe(generation, true, now, true);
            now += delay;
            assert!(state.take_attempt(now, true));
        }
        assert!(state.observe(4, true, now, true));
        assert!(!state.take_attempt(35_000_000, true));
        assert!(state.take_attempt(41_000_000, true));
        assert!(!state.observe(5, true, 41_000_000, true));
        assert!(!state.take_attempt(u64::MAX, true));
    }
}
