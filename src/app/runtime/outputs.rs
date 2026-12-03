//! A prepared set of deferred lighting capabilities. Preparation opens no devices.
use super::*;

#[cfg(windows)]
pub(crate) enum OutputActivity {
    Off,
    TurningOff,
    OffSubmitted,
    Connecting,
    Retrying(String),
    Sent(u64),
    Unavailable(Option<String>),
}

#[cfg(windows)]
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum OutputFailureReason {
    EndpointLeaseBusy,
    HomeAssistantAccessRequired,
}

pub type RgbOutput = (String, Vec<String>, RgbFactory);
pub type LcdOutput = (String, Vec<String>, LcdFactory);
#[derive(Clone, Default)]
pub struct OutputPlan {
    pub rgb: Vec<RgbOutput>,
    pub lcd: Vec<LcdOutput>,
    pub capture: Option<CaptureFactory>,
    #[cfg(windows)]
    #[doc(hidden)]
    pub journal_output_tokens: BTreeMap<String, String>,
}
impl OutputPlan {
    pub fn validate(&self, document: &Document) -> Result<(), String> {
        document.validate()?;
        let mut ids = BTreeSet::new();
        let mut endpoints = BTreeSet::new();
        for (id, keys, is_lcd) in self
            .rgb
            .iter()
            .map(|(id, k, _)| (id, k, false))
            .chain(self.lcd.iter().map(|(id, k, _)| (id, k, true)))
        {
            let device = document
                .lighting
                .setup
                .devices
                .iter()
                .find(|d| &d.id == id)
                .ok_or("Output plan references an unknown device")?;
            if !device.enabled || (device.role == Role::Lcd) != is_lcd || !ids.insert(id) {
                return Err(
                    "Output plan device is disabled, duplicated or has a different role".into(),
                );
            }
            if is_lcd
                && !document
                    .lcd
                    .iter()
                    .any(|l| &l.device == id && l.config.enabled)
            {
                return Err("Output plan LCD configuration is disabled or missing".into());
            }
            if keys.len() > 4
                || keys
                    .iter()
                    .any(|k| k.is_empty() || k.len() > 4100 || !endpoints.insert(k))
            {
                return Err("Invalid or shared output plan endpoint".into());
            }
        }
        Ok(())
    }
}
impl Runtime {
    #[cfg(windows)]
    pub(super) fn receives_scene_rgb(&self, device: &crate::devices::Device, now_ms: u64) -> bool {
        device.enabled
            && self.group_on(self.target(&device.id))
            && self.rgb_specs.contains_key(&device.id)
            && match device.role {
                Role::Canvas => true,
                Role::Ambient => {
                    self.document.ambient.routes.iter().any(|route| {
                        route.device == device.id && route.enabled && route.scene_edges
                    }) || self.host.monitor_scene_fallback(&device.id, now_ms)
                }
                Role::Lcd => false,
            }
    }

    #[cfg(windows)]
    pub(crate) fn has_active_scene_rgb(&self) -> bool {
        let now_ms = crate::clock::monotonic_ms();
        self.document.lighting.setup.devices.iter().any(|device| {
            self.receives_scene_rgb(device, now_ms)
                && matches!(self.output_activity(device), OutputActivity::Sent(_))
        })
    }

    #[cfg(windows)]
    pub(crate) fn output_activity(&self, device: &crate::devices::Device) -> OutputActivity {
        use crate::runtime::output::Phase;

        let id = &device.id;
        let is_lcd = device.role == Role::Lcd;
        let target = self.target(id);
        let group_off = !self.desired.on(target);
        // A registered output still has to submit Off. Keep its failure visible.
        let no_off_status = group_off
            && if is_lcd {
                !self.lcd_specs.contains_key(id)
            } else {
                !self.rgb_specs.contains_key(id) || self.rgb_requires_action(id)
            };
        if !device.enabled
            || self.stopped
            || no_off_status
            || (is_lcd
                && self
                    .document
                    .lcd
                    .iter()
                    .any(|entry| entry.device == *id && !entry.config.enabled))
        {
            return OutputActivity::Off;
        }
        let pending_output = self.pending.as_ref().is_some_and(|pending| {
            pending.live_rgb.as_ref().is_none_or(|live| {
                if is_lcd {
                    live.retiring_lcd.contains(id)
                } else {
                    !live.retained.contains(id)
                }
            })
        });
        if self.suspended || pending_output || self.power.pending() {
            return OutputActivity::Connecting;
        }
        if let Some(error) = self
            .rgb_specs
            .get(id)
            .and_then(|spec| spec.action_required_error.as_ref())
        {
            return OutputActivity::Unavailable(Some(error.clone()));
        }
        let recovery = self.output_recovery.get(id);
        let retry_scheduled = self.power.error().is_none()
            && recovery.is_some_and(recovery::Recovery::retry_scheduled);
        let failed_activity = |error| match error {
            Some(error) if retry_scheduled => OutputActivity::Retrying(error),
            error => OutputActivity::Unavailable(error),
        };
        if let Some(error) = recovery.and_then(|state| state.start_error.as_ref()) {
            return failed_activity(Some(error.message().into()));
        }
        let (phase, error) = if is_lcd {
            let Some(status) = self.lcd_status(id) else {
                return OutputActivity::Unavailable(None);
            };
            if status.phase == lcd_worker::Phase::Ready {
                if let Some(lcd::State::Failed(error)) = status.lcd_state {
                    return failed_activity(Some(error));
                }
                let acknowledged = status.last_ack.is_some_and(|ack| {
                    ack.active != group_off
                        && ack.revision >= self.lcd_power_revision[target.index()]
                });
                return match (group_off, acknowledged) {
                    (true, true) => OutputActivity::OffSubmitted,
                    (true, false) => OutputActivity::TurningOff,
                    (false, true) => OutputActivity::Sent(status.frames_sent),
                    (false, false) => OutputActivity::Connecting,
                };
            }
            let phase = match status.phase {
                lcd_worker::Phase::Connecting => Phase::Connecting,
                lcd_worker::Phase::Ready => Phase::Ready,
                lcd_worker::Phase::Stopping => Phase::Stopping,
                lcd_worker::Phase::Stopped => Phase::Stopped,
                lcd_worker::Phase::Failed => Phase::Failed,
            };
            (phase, status.error)
        } else {
            let Some(status) = self.host.status(id) else {
                return OutputActivity::Unavailable(None);
            };
            if status.requires_action {
                return OutputActivity::Unavailable(status.error);
            }
            if status.phase == Phase::Ready {
                return match (group_off, self.host.submission_matches_intent(id, &status)) {
                    (true, true) => OutputActivity::OffSubmitted,
                    (true, false) => OutputActivity::TurningOff,
                    (false, true) => OutputActivity::Sent(status.submitted),
                    (false, false) => OutputActivity::Connecting,
                };
            }
            (status.phase, status.error)
        };
        match phase {
            Phase::Connecting => error.map_or(OutputActivity::Connecting, OutputActivity::Retrying),
            Phase::Ready => OutputActivity::Connecting,
            Phase::Failed => failed_activity(error),
            Phase::Stopping | Phase::Stopped => OutputActivity::Unavailable(error),
        }
    }

    #[cfg(windows)]
    pub(crate) fn output_failure_reason(
        &self,
        device: &crate::devices::Device,
        activity: &OutputActivity,
    ) -> Option<OutputFailureReason> {
        use crate::{devices::Driver, runtime::output::OutputStartError};

        if device.driver == Driver::HomeAssistant
            && matches!(activity, OutputActivity::Unavailable(_))
            && self.rgb_requires_action(&device.id)
        {
            return Some(OutputFailureReason::HomeAssistantAccessRequired);
        }

        (device.driver == Driver::OpenRgb
            && !self.managed_backend_ids.contains(&device.id)
            && matches!(
                activity,
                OutputActivity::Retrying(_) | OutputActivity::Unavailable(Some(_))
            )
            && self
                .rgb_specs
                .get(&device.id)
                .is_some_and(|spec| spec.action_required_error.is_none())
            && self.output_recovery.get(&device.id).is_some_and(|state| {
                matches!(
                    state.start_error,
                    Some(OutputStartError::EndpointLeaseBusy(_))
                )
            }))
        .then_some(OutputFailureReason::EndpointLeaseBusy)
    }

    /// Retain factories, not live handles. Reversion also drains current owners first.
    pub fn output_plan(&self) -> OutputPlan {
        OutputPlan {
            rgb: self
                .rgb_specs
                .iter()
                .map(|(id, s)| (id.clone(), s.keys.clone(), s.factory.clone()))
                .collect(),
            lcd: self
                .lcd_specs
                .iter()
                .map(|(id, s)| (id.clone(), s.keys.clone(), s.factory.clone()))
                .collect(),
            capture: self.capture_factory.clone(),
            #[cfg(windows)]
            journal_output_tokens: self.journal_output_tokens.clone(),
        }
    }

    #[cfg(windows)]
    pub(crate) fn journal_output_tokens(&self) -> &BTreeMap<String, String> {
        &self.journal_output_tokens
    }

    #[cfg(windows)]
    pub(crate) fn register_journal_output_token(&mut self, id: String, token: String) {
        self.journal_output_tokens.insert(id, token);
    }
    pub fn output_revision(&self) -> u64 {
        self.output_revision
    }
    pub fn outputs_ready(&self) -> Result<bool, String> {
        self.ready(|_| false, true)
    }

    #[cfg(windows)]
    pub(crate) fn candidate_outputs_ready(
        &self,
        ids: &BTreeSet<String>,
        sources: &BTreeSet<String>,
    ) -> Result<bool, String> {
        let temporarily_unavailable = |id: &str| {
            self.host
                .status(id)
                .is_some_and(|status| status.temporarily_unavailable)
                || self.lcd_status(id).is_some_and(|status| {
                    status.error.as_deref() == Some(crate::lcd::hid_policy::TARGET_UNAVAILABLE)
                })
        };
        let ready = self.ready_for(
            |id| ids.contains(id) && !temporarily_unavailable(id),
            |_| false,
            !sources.is_empty(),
        )?;
        let devices = ready
            && ids.iter().all(|id| {
                !temporarily_unavailable(id)
                    && (self.rgb_specs.contains_key(id)
                        || self
                            .lcd_status(id)
                            .is_some_and(|status| status.last_ack.is_some()))
            });
        if sources.is_empty() {
            return Ok(devices);
        }
        let captures = self.capture_status().is_some_and(|status| {
            sources.iter().all(|source| {
                status
                    .source_status
                    .get(source)
                    .is_some_and(|source| source.observed_ms.is_some() && source.error.is_none())
            })
        });
        Ok(devices && captures)
    }
    /// Reuse the configuration drain/persistence barrier.
    pub fn request_outputs(&mut self, outputs: OutputPlan) -> Result<u64, String> {
        self.request_outputs_for(self.document.clone(), outputs)
    }
    /// One transaction for discovered controller geometry and its deferred outputs.
    pub fn request_outputs_for(
        &mut self,
        document: Document,
        outputs: OutputPlan,
    ) -> Result<u64, String> {
        self.request_output_plan(document, outputs, None, None)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn request_outputs_for_at(
        &mut self,
        document: Document,
        outputs: OutputPlan,
        journal: PathBuf,
    ) -> Result<u64, String> {
        self.request_output_plan(document, outputs, None, Some(journal))
    }

    pub(super) fn request_output_plan(
        &mut self,
        document: Document,
        outputs: OutputPlan,
        startup_managed_ids: Option<BTreeSet<String>>,
        journal: Option<PathBuf>,
    ) -> Result<u64, String> {
        if let Some(path) = &journal {
            Self::journal_path(path)?;
        }
        outputs.validate(&document)?;
        #[cfg(windows)]
        if startup_managed_ids.is_none() {
            for (_, keys, _) in &outputs.rgb {
                self.check_rgb_attachment(keys)?;
            }
        }
        let revision = self
            .output_revision
            .checked_add(1)
            .ok_or("Output revision exhausted")?;
        self.request_document_to(document, journal, Some(outputs), startup_managed_ids)?;
        Ok(revision)
    }
}
