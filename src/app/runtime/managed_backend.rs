//! Backend lifecycle is a local capability; portable documents never grant it.
use super::*;
use crate::devices::canonical_endpoint;
use crate::{
    app::{
        backend_helper::{Backend, DetectorScope, RetirementCompletion},
        installed,
        lighting_outputs::Local,
        managed_backend::Config,
    },
    devices::Binding,
    runtime::output::SocketGuard,
};
use std::{
    net::SocketAddr,
    sync::{Mutex, Weak},
};

const DIRECT_RGB_RESERVED: &str = "Managed OpenRGB could probe resources reserved for direct local RGB. Remove those live bindings and apply before starting managed OpenRGB";
const MIXED_LOCAL_RGB: &str = "Managed OpenRGB and direct local RGB cannot use the same output plan unless the protected detector settings exclude the direct device";
pub(super) const MANAGED_RGB_RESERVED: &str = "Direct local RGB is unavailable because managed OpenRGB owns or may still be releasing local resources";

pub(super) struct StartupGuard {
    endpoint: SocketAddr,
    current: Arc<Mutex<SocketGuard>>,
}

impl StartupGuard {
    fn update(&self, guard: SocketGuard) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = guard;
    }

    fn protect(&self, factory: RgbFactory) -> RgbFactory {
        let current = self.current.clone();
        Arc::new(move |cancel| {
            // Pin this owner's guard for the whole worker lifetime.
            let guard = current.lock().unwrap_or_else(|e| e.into_inner()).clone();
            guard(None)?;
            factory(cancel.with_socket_guard(guard)).map_err(managed_output_error)
        })
    }
}

enum OpenRgbPolicy {
    External,
    Managed(Arc<()>),
}

pub(super) struct ScopedOwner {
    owner: Arc<()>,
    discovery: Weak<()>,
}

// Policy follows the factory through commits and cancellation. Remembering it
// here must not keep a discarded factory or an owned backend alive.
#[derive(Default)]
pub(super) struct OpenRgbPolicies(Vec<(Weak<RgbOpen>, OpenRgbPolicy)>);

impl OpenRgbPolicies {
    fn remember(&mut self, factory: &RgbFactory, policy: OpenRgbPolicy) {
        let target = Arc::downgrade(factory);
        self.0
            .retain(|(known, _)| known.strong_count() != 0 && !known.ptr_eq(&target));
        self.0.push((target, policy));
    }

    fn policy(&self, factory: &RgbFactory) -> Option<&OpenRgbPolicy> {
        let target = Arc::downgrade(factory);
        self.0
            .iter()
            .find_map(|(known, policy)| known.ptr_eq(&target).then_some(policy))
    }

    fn owned_by(&self, factory: &RgbFactory, owner: &Arc<()>) -> bool {
        matches!(
            self.policy(factory),
            Some(OpenRgbPolicy::Managed(known)) if Arc::ptr_eq(known, owner)
        )
    }

    fn matches(&self, previous: &RgbFactory, proposed: &RgbFactory) -> bool {
        match (self.policy(previous), self.policy(proposed)) {
            (Some(OpenRgbPolicy::External), Some(OpenRgbPolicy::External)) => true,
            (Some(OpenRgbPolicy::Managed(old)), Some(OpenRgbPolicy::Managed(new))) => {
                Arc::ptr_eq(old, new)
            }
            _ => false,
        }
    }
}

impl Runtime {
    /// Inspect a bound managed controller without starting or changing its owner.
    #[cfg(windows)]
    pub(crate) fn managed_argb_reader(
        &self,
        id: &str,
        endpoint: SocketAddr,
    ) -> Option<SocketGuard> {
        let backend = self.managed_backend.as_ref()?;
        (self.managed_backend_ids.contains(id)
            && canonical_endpoint(backend.endpoint()) == canonical_endpoint(endpoint))
        .then(|| backend.guard())
    }

    #[cfg(windows)]
    pub(crate) fn managed_argb_writer(
        &self,
        id: &str,
        endpoint: SocketAddr,
    ) -> Option<crate::transport::openrgb::ZoneSizeWriter> {
        self.managed_argb_reader(id, endpoint)?;
        self.managed_backend.as_ref()?.argb_writer()
    }

    #[cfg(windows)]
    pub(crate) fn discovered_argb_access(
        &self,
    ) -> Option<(
        SocketGuard,
        Option<crate::transport::openrgb::ZoneSizeWriter>,
    )> {
        let backend = self.managed_backend.as_ref()?;
        (backend.endpoint() == installed::BUNDLED_ENDPOINT)
            .then(|| (backend.guard(), backend.argb_writer()))
    }

    pub(super) fn managed_openrgb_retry_available(&self, id: &str) -> bool {
        let Some((backend, spec)) = self.managed_backend.as_ref().zip(self.rgb_specs.get(id))
        else {
            return false;
        };
        backend.snapshot().ready
            && self
                .openrgb_policies
                .owned_by(&spec.factory, &backend.ownership())
    }

    pub(crate) fn managed_discovery_endpoint(
        state_dir: &Path,
    ) -> Result<Option<SocketAddr>, String> {
        Ok(managed_selection(state_dir)?.map(|policy| policy.endpoint))
    }

    /// Explicit read-only discovery can start the configured backend before binding IDs exist.
    pub fn managed_discovery_guard(
        &mut self,
        state_dir: &Path,
        endpoint: SocketAddr,
    ) -> Result<Option<SocketGuard>, String> {
        let guard = self.selected_managed_guard(state_dir, endpoint)?;
        if guard.is_some() {
            self.scoped_managed_owner = None;
        }
        Ok(guard)
    }

    /// Manual Find holds a temporary permit for its exact backend owner.
    pub(crate) fn managed_connection_discovery_guard(
        &mut self,
        state_dir: &Path,
        endpoint: SocketAddr,
    ) -> Result<Option<SocketGuard>, String> {
        let created = self.managed_backend.is_none();
        let Some(guard) = self.selected_managed_guard(state_dir, endpoint)? else {
            return Ok(None);
        };
        if created {
            self.scope_managed_backend();
        }
        let owner = self.managed_backend.as_ref().unwrap().ownership();
        let Some(scope) = self
            .scoped_managed_owner
            .as_mut()
            .filter(|scope| Arc::ptr_eq(&scope.owner, &owner))
        else {
            return Ok(Some(guard));
        };
        let permit = scope.discovery.upgrade().unwrap_or_else(|| {
            let permit = Arc::new(());
            scope.discovery = Arc::downgrade(&permit);
            permit
        });
        Ok(Some(Arc::new(move |addresses| {
            let _permit = &permit;
            guard(addresses)
        })))
    }

    fn selected_managed_guard(
        &mut self,
        state_dir: &Path,
        endpoint: SocketAddr,
    ) -> Result<Option<SocketGuard>, String> {
        let Some(selection) = managed_selection(state_dir)?
            .filter(|policy| canonical_endpoint(policy.endpoint) == canonical_endpoint(endpoint))
        else {
            return Ok(None);
        };
        if let Some(error) = selection.repair {
            return Err(error);
        }
        self.managed_guard_for(state_dir, endpoint, &[]).map(Some)
    }

    pub(super) fn scope_managed_backend(&mut self) {
        self.scoped_managed_owner = self.managed_backend.as_ref().map(|backend| ScopedOwner {
            owner: backend.ownership(),
            discovery: Weak::new(),
        });
    }

    pub(super) fn retire_idle_managed_backend(&mut self) {
        let Some((scope, backend)) = self
            .scoped_managed_owner
            .as_ref()
            .zip(self.managed_backend.as_ref())
        else {
            return;
        };
        let owner = backend.ownership();
        if !Arc::ptr_eq(&scope.owner, &owner)
            || scope.discovery.strong_count() != 0
            || self
                .rgb_specs
                .values()
                .any(|spec| self.openrgb_policies.owned_by(&spec.factory, &owner))
            || self
                .pending
                .as_ref()
                .and_then(|pending| pending.outputs.as_ref())
                .is_some_and(|outputs| {
                    outputs
                        .rgb
                        .iter()
                        .any(|(_, _, factory)| self.openrgb_policies.owned_by(factory, &owner))
                })
        {
            return;
        }
        let backend = self.take_managed_backend().unwrap();
        // Keep admission closed until the exact owner confirms exit.
        self.track_managed_retirement(backend.retirement_completion());
        if let Ok(worker) = std::thread::Builder::new()
            .name("managed-openrgb-retirement".into())
            .spawn(move || {
                backend.retire();
            })
        {
            self.managed_retirement_workers.push(worker);
        }
        self.bump_view();
    }

    pub(super) fn reap_managed_retirement_workers(&mut self) {
        for worker in self
            .managed_retirement_workers
            .extract_if(.., |worker| worker.is_finished())
        {
            let _ = worker.join();
        }
    }

    fn has_reserved_direct_rgb(&self, scope: &DetectorScope) -> bool {
        // A registered output can reopen through recovery or cancellation even
        // after its current worker has drained. A queued plan can also claim it.
        let overlaps = |keys: &[String]| direct_rgb_keys(keys) && !scope.excludes_direct(keys);
        self.rgb_specs.values().any(|spec| overlaps(&spec.keys))
            || self.pending.as_ref().is_some_and(|pending| {
                pending
                    .outputs
                    .as_ref()
                    .is_some_and(|outputs| outputs.rgb.iter().any(|(_, keys, _)| overlaps(keys)))
            })
    }

    fn track_managed_retirement(&mut self, completion: RetirementCompletion) {
        self.managed_retirements.retain(|owner| !owner.confirmed());
        if !completion.confirmed()
            && !self
                .managed_retirements
                .iter()
                .any(|owner| owner.same_owner(&completion))
        {
            self.managed_retirements.push(completion);
        }
    }

    /// Preserve the admission result when the resident replaces its runtime.
    pub(crate) fn inherit_managed_ownership(&mut self, previous: &Self) {
        for completion in &previous.managed_retirements {
            self.track_managed_retirement(completion.clone());
        }
        if let Some(backend) = &previous.managed_backend {
            self.track_managed_retirement(backend.retirement_completion());
        }
    }

    fn check_direct_rgb_admission(
        &self,
        state_dir: Option<&Path>,
        keys: &[String],
    ) -> Result<(), String> {
        if !direct_rgb_keys(keys) {
            return Ok(());
        }
        if self
            .managed_retirements
            .iter()
            .any(|owner| !owner.confirmed())
        {
            return Err(MANAGED_RGB_RESERVED.into());
        }
        if let Some(backend) = &self.managed_backend {
            if !backend.detector_scope().excludes_direct(keys) {
                return Err(MANAGED_RGB_RESERVED.into());
            }
            if state_dir.is_none_or(|state_dir| backend.owns_reservation_at(state_dir)) {
                return Ok(());
            }
        }
        if state_dir.is_some_and(Backend::blocks_direct_rgb) {
            return Err(MANAGED_RGB_RESERVED.into());
        }
        Ok(())
    }

    pub(super) fn check_rgb_attachment(&self, keys: &[String]) -> Result<(), String> {
        self.check_direct_rgb_admission(installed::session_state_dir(), keys)
    }

    fn managed_guard_for(
        &mut self,
        state_dir: &Path,
        endpoint: SocketAddr,
        candidate_direct: &[Vec<String>],
    ) -> Result<SocketGuard, String> {
        let check_candidate = |scope: &DetectorScope| -> Result<(), String> {
            if candidate_direct
                .iter()
                .any(|keys| !scope.excludes_direct(keys))
            {
                return Err(MIXED_LOCAL_RGB.into());
            }
            Ok(())
        };
        if self.managed_backend.is_none() {
            let backend = Backend::start(state_dir, |scope| {
                check_candidate(scope)?;
                if self.has_reserved_direct_rgb(scope) {
                    return Err(DIRECT_RGB_RESERVED.into());
                }
                Ok(())
            })?
            .ok_or("Managed OpenRGB configuration changed during startup")?;
            if backend.endpoint() != endpoint {
                self.track_managed_retirement(backend.retire());
                return Err("Managed OpenRGB endpoint changed during startup".into());
            }
            self.managed_backend = Some(backend);
            self.managed_backend_generation = 0;
        }
        let backend = self.managed_backend.as_ref().unwrap();
        if backend.endpoint() != endpoint {
            return Err("Changing the managed backend endpoint requires a session restart".into());
        }
        check_candidate(backend.detector_scope())?;
        Ok(backend.guard())
    }

    /// Prepare candidate guards without releasing the previous live owner.
    pub fn prepare_managed_outputs(
        &mut self,
        state_dir: &Path,
        previous: Option<&Local>,
        local: &Local,
        document: &Document,
        outputs: &mut OutputPlan,
    ) -> Result<bool, String> {
        let direct = direct_rgb_plan(local, document, Some(outputs));
        for keys in &direct {
            self.check_direct_rgb_admission(Some(state_dir), keys)?;
        }
        let mut ids = BTreeSet::new();
        let mut owner = None;
        let mut created = false;
        if let Some(selection) = managed_selection(state_dir)? {
            ids = matching_ids(local, document, selection.endpoint);
            if !ids.is_empty() {
                let guard = if let Some(error) = selection.repair {
                    unavailable_guard(error)
                } else {
                    created = self.managed_backend.is_none();
                    let guard = self.managed_guard_for(state_dir, selection.endpoint, &direct)?;
                    owner = self
                        .managed_backend
                        .as_ref()
                        .map(|backend| backend.ownership());
                    guard
                };
                guard_outputs(outputs, &ids, &guard);
            }
        }
        self.record_openrgb_policies(local, outputs, &ids, owner);
        self.reuse_unchanged_native_outputs(previous, local, document, outputs, false);
        Ok(created)
    }

    pub(crate) fn request_native_outputs_at(
        &mut self,
        state_dir: &Path,
        previous: Option<&Local>,
        local: &Local,
        document: Document,
        mut outputs: OutputPlan,
        journal: Option<PathBuf>,
    ) -> Result<u64, String> {
        outputs.validate(&document)?;
        let created =
            self.prepare_managed_outputs(state_dir, previous, local, &document, &mut outputs)?;
        let requested = self.request_output_plan(document, outputs, None, journal);
        if created {
            if requested.is_ok() {
                self.scope_managed_backend();
            } else {
                self.release_managed_backend();
            }
        }
        requested
    }

    /// Queue installed startup with its recovery policy, committed only after
    /// the previous plan drains. An unavailable managed backend never grants
    /// access to another listener and does not block independent outputs.
    pub(crate) fn request_startup_outputs_for(
        &mut self,
        state_dir: &Path,
        previous: Option<&Local>,
        local: &Local,
        document: Document,
        outputs: OutputPlan,
    ) -> Result<u64, String> {
        self.request_startup_outputs_at(state_dir, previous, local, document, outputs, None)
    }

    /// Commit the saved output plan on a fresh runtime before the tray replaces
    /// its stopped runtime. The old intent is preserved if that commit fails.
    pub(crate) fn resume_startup_outputs(
        &mut self,
        state_dir: &Path,
        local: &Local,
        outputs: OutputPlan,
        target: Target,
        autonomous_rgb: bool,
    ) -> Result<(), String> {
        self.request_startup_outputs_for(state_dir, None, local, self.document.clone(), outputs)?;
        // Start the clock on the replacement host during commit. Starting it
        // on this empty host first would give the same commit a clock to drain.
        self.autonomous_rgb = autonomous_rgb;
        if !self.configuration_tick(true)? {
            return Err("Stopped outputs could not be restored".into());
        }
        self.enable_native_scene_inputs();
        self.set_group(target, true)
    }

    pub(crate) fn request_startup_outputs_at(
        &mut self,
        state_dir: &Path,
        previous: Option<&Local>,
        local: &Local,
        document: Document,
        mut outputs: OutputPlan,
        journal: Option<PathBuf>,
    ) -> Result<u64, String> {
        let direct = direct_rgb_plan(local, &document, Some(&outputs));
        let reserved = direct.iter().any(|keys| {
            self.check_direct_rgb_admission(Some(state_dir), keys)
                .is_err()
        });
        if reserved && self.managed_backend.is_some() {
            return Err(MANAGED_RGB_RESERVED.into());
        }
        let ids = match managed_selection(state_dir) {
            Ok(Some(selection)) => {
                let endpoint = selection.endpoint;
                let ids = matching_ids(local, &document, endpoint);
                let mut owner = None;
                if let Some(error) = selection.repair {
                    self.managed_backend_detail = Some(error.clone());
                    guard_outputs(&mut outputs, &ids, &unavailable_guard(error));
                } else if !ids.is_empty() {
                    let guard = if reserved {
                        // The direct retries below still wait on the previous
                        // reservation. Keep them from waiting on a new owner.
                        Err(
                            "The previous managed OpenRGB owner has not been confirmed to exit"
                                .into(),
                        )
                    } else {
                        self.managed_guard_for(state_dir, endpoint, &direct)
                    };
                    let guard = match guard {
                        Ok(guard) => {
                            owner = self
                                .managed_backend
                                .as_ref()
                                .map(|backend| backend.ownership());
                            guard
                        }
                        Err(error) => {
                            self.managed_backend_detail = Some(error.clone());
                            unavailable_guard(error)
                        }
                    };
                    if let Some(startup) = self
                        .managed_startup_guard
                        .as_ref()
                        .filter(|g| g.endpoint == endpoint)
                    {
                        startup.update(guard);
                    } else {
                        self.managed_startup_guard = Some(StartupGuard {
                            endpoint,
                            current: Arc::new(Mutex::new(guard)),
                        });
                    }
                    let startup = self.managed_startup_guard.as_ref().unwrap();
                    for (id, _, factory) in &mut outputs.rgb {
                        if ids.contains(id) {
                            *factory = startup.protect(factory.clone());
                        }
                    }
                }
                self.record_openrgb_policies(local, &outputs, &ids, owner);
                ids
            }
            Ok(None) => {
                let ids = BTreeSet::new();
                self.record_openrgb_policies(local, &outputs, &ids, None);
                ids
            }
            Err(error) => {
                // Without a readable policy we cannot distinguish managed
                // and external SDK routes. Keep them closed until repaired.
                let ids = openrgb_ids(local);
                self.managed_backend_detail = Some(error.clone());
                guard_outputs(&mut outputs, &ids, &unavailable_guard(error));
                ids
            }
        };
        self.reuse_unchanged_native_outputs(previous, local, &document, &mut outputs, true);
        if reserved {
            // The previous owner's authenticated retirement can arrive after startup.
            // Each bounded reopen must recheck that same profile before touching hardware.
            let state_dir = state_dir.to_owned();
            let retirements = self.managed_retirements.clone();
            let guard: SocketGuard = Arc::new(move |_| {
                if retirements.iter().any(|owner| !owner.confirmed())
                    || Backend::blocks_direct_rgb(&state_dir)
                {
                    return Err(MANAGED_RGB_RESERVED.into());
                }
                Ok(())
            });
            for (id, keys, factory) in &mut outputs.rgb {
                if direct_rgb_keys(keys) || direct_rgb_binding(local.devices.get(id)) {
                    *factory = guarded(factory.clone(), guard.clone());
                }
            }
        }
        self.request_output_plan(document, outputs, Some(ids), journal)
    }

    fn record_openrgb_policies(
        &mut self,
        local: &Local,
        outputs: &OutputPlan,
        managed_ids: &BTreeSet<String>,
        owner: Option<Arc<()>>,
    ) {
        for (id, _, factory) in &outputs.rgb {
            if !matches!(local.devices.get(id), Some(Binding::OpenRgb { .. })) {
                continue;
            }
            if !managed_ids.contains(id) {
                self.openrgb_policies
                    .remember(factory, OpenRgbPolicy::External);
            } else if let Some(owner) = &owner {
                self.openrgb_policies
                    .remember(factory, OpenRgbPolicy::Managed(owner.clone()));
            }
        }
    }

    fn reuse_unchanged_native_outputs(
        &self,
        previous: Option<&Local>,
        local: &Local,
        document: &Document,
        outputs: &mut OutputPlan,
        startup: bool,
    ) {
        let Some(previous) = previous else {
            return;
        };
        let ambient_route_edit = previous == local && self.can_live_edit_ambient_routes(document);
        if previous.monitors == local.monitors
            && (ambient_route_edit || self.document.ambient == document.ambient)
            && let (Some(next), Some(current)) = (&mut outputs.capture, &self.capture_factory)
        {
            *next = current.clone();
        }
        for (id, keys, factory) in &mut outputs.lcd {
            if let Some(binding) = local.devices.get(id)
                && previous.devices.get(id) == Some(binding)
                && self.device_unchanged(document, id)
                && (ambient_route_edit
                    || self.lcd.get(id).is_some_and(|worker| {
                        let phase = worker.snapshot().phase;
                        phase == lcd_worker::Phase::Ready
                            || (startup && phase == lcd_worker::Phase::Connecting)
                    })
                    || (startup && self.output_recovery.contains_key(id)))
                && let Some(spec) = self.lcd_specs.get(id).filter(|spec| spec.keys == *keys)
            {
                *factory = spec.factory.clone();
            }
        }
        if previous.door_brightness != local.door_brightness {
            return;
        }
        for (id, keys, factory) in &mut outputs.rgb {
            let Some(binding) = local.devices.get(id) else {
                continue;
            };
            // Manual Apply can reload HA credentials under the same binding ID.
            if !startup && !ambient_route_edit && matches!(binding, Binding::HomeAssistant { .. }) {
                continue;
            }
            if self.device_unchanged(document, id)
                && previous.devices.get(id) == Some(binding)
                && {
                    let phase = self.host.status(id).map(|snapshot| snapshot.phase);
                    ambient_route_edit
                        || phase == Some(Phase::Ready)
                        || (startup
                            && (phase == Some(Phase::Connecting)
                                || self.can_keep_rgb_failure(id, phase)))
                }
                && let Some(spec) = self.rgb_specs.get(id).filter(|spec| spec.keys == *keys)
                && (!matches!(binding, Binding::OpenRgb { .. })
                    || self.openrgb_policies.matches(&spec.factory, factory))
            {
                *factory = spec.factory.clone();
            }
        }
    }

    pub fn configure_managed_backend(
        &mut self,
        state_dir: &Path,
        local: &crate::app::lighting_outputs::Local,
    ) -> Result<(), String> {
        let direct = direct_rgb_plan(local, &self.document, None);
        for keys in &direct {
            self.check_direct_rgb_admission(Some(state_dir), keys)?;
        }
        let selection = match managed_selection(state_dir) {
            Ok(Some(selection)) => selection,
            Ok(None) => {
                self.release_managed_backend();
                return Ok(());
            }
            Err(error) => {
                self.release_managed_backend();
                self.managed_backend_ids = openrgb_ids(local);
                self.managed_backend_detail = Some(error);
                return Ok(());
            }
        };
        let ids = matching_ids(local, &self.document, selection.endpoint);
        if ids.is_empty() {
            self.release_managed_backend();
            return Ok(());
        }
        if let Some(error) = selection.repair {
            self.release_managed_backend();
            self.managed_backend_ids = ids;
            self.managed_backend_detail = Some(error);
            return Ok(());
        }
        if let Some(backend) = &self.managed_backend {
            if backend.endpoint() != selection.endpoint {
                return Err(
                    "Changing the managed backend endpoint requires a session restart".into(),
                );
            }
            self.scoped_managed_owner = None;
            self.managed_backend_ids = ids;
            for id in self.managed_backend_ids.clone() {
                self.reset_output_recovery(&id);
            }
            return Ok(());
        }
        self.managed_backend_ids = ids;
        if let Err(error) = self.managed_guard_for(state_dir, selection.endpoint, &direct) {
            self.managed_backend_detail = Some(error);
        }
        self.poll_managed_backend();
        Ok(())
    }

    pub fn managed_backend_detail(&self) -> Option<&str> {
        self.managed_backend_detail
            .as_deref()
            .or(installed::bundled_backend_detail())
    }

    pub fn release_managed_backend(&mut self) {
        if let Some(backend) = self.take_managed_backend() {
            self.track_managed_retirement(backend.retire());
        }
    }

    fn take_managed_backend(&mut self) -> Option<Backend> {
        self.scoped_managed_owner = None;
        if let Some(startup) = self.managed_startup_guard.take() {
            startup.update(unavailable_guard(
                "Managed OpenRGB backend was released".into(),
            ));
        }
        self.managed_backend_ids.clear();
        self.managed_backend_detail = None;
        self.managed_backend_generation = 0;
        self.managed_backend.take()
    }

    pub(super) fn guard_managed_rgb(&mut self, id: &str, factory: RgbFactory) -> RgbFactory {
        if !self.managed_backend_ids.contains(id) {
            if self
                .document
                .lighting
                .setup
                .devices
                .iter()
                .any(|device| device.id == id && device.driver == crate::devices::Driver::OpenRgb)
            {
                self.openrgb_policies
                    .remember(&factory, OpenRgbPolicy::External);
            }
            return factory;
        }
        let Some(backend) = &self.managed_backend else {
            let error = self
                .managed_backend_detail
                .clone()
                .unwrap_or_else(|| "Managed OpenRGB is unavailable".into());
            return guarded(factory, unavailable_guard(error));
        };
        let factory = guarded(factory, backend.guard());
        self.openrgb_policies
            .remember(&factory, OpenRgbPolicy::Managed(backend.ownership()));
        factory
    }

    pub(super) fn poll_managed_backend(&mut self) {
        let Some(backend) = &self.managed_backend else {
            return;
        };
        let snapshot = backend.snapshot();
        let changed = self.managed_backend_detail.as_ref() != Some(&snapshot.detail);
        self.managed_backend_detail = Some(snapshot.detail);
        if snapshot.ready {
            self.accept_managed_backend_ready(snapshot.ready_generation);
        }
        if changed {
            self.bump_view();
        }
    }

    pub(super) fn accept_managed_backend_ready(&mut self, generation: u64) {
        if self.stopped || generation == 0 || generation == self.managed_backend_generation {
            return;
        }
        self.managed_backend_generation = generation;
        if let (Some(startup), Some(backend)) = (&self.managed_startup_guard, &self.managed_backend)
            && startup.endpoint == backend.endpoint()
        {
            startup.update(backend.guard());
        }
        // A recovered server renews only its own output retries. Other RGB,
        // BLE, LCD, capture and sensor workers keep their current generations.
        for id in self.managed_backend_ids.clone() {
            self.renew_managed_output_recovery(&id);
        }
    }
}

struct ManagedSelection {
    endpoint: SocketAddr,
    repair: Option<String>,
}

fn managed_selection(state_dir: &Path) -> Result<Option<ManagedSelection>, String> {
    let config = Config::read_for_admission(state_dir)?;
    if let Some((endpoint, repair)) = installed::managed_bundle_repair(state_dir, config.as_ref())?
    {
        return Ok(Some(ManagedSelection {
            endpoint,
            repair: Some(repair),
        }));
    }
    Ok(config
        .filter(Config::enabled)
        .map(|config| ManagedSelection {
            endpoint: config.endpoint(),
            repair: None,
        }))
}

fn openrgb_ids(local: &Local) -> BTreeSet<String> {
    local
        .devices
        .iter()
        .filter(|(_, binding)| matches!(binding, Binding::OpenRgb { .. }))
        .map(|(id, _)| id.clone())
        .collect()
}

fn direct_rgb_binding(binding: Option<&Binding>) -> bool {
    matches!(
        binding,
        Some(Binding::Hid { .. } | Binding::Serial { .. } | Binding::EnePiix4 { .. })
    )
}

fn direct_rgb_plan(
    local: &Local,
    document: &Document,
    outputs: Option<&OutputPlan>,
) -> Vec<Vec<String>> {
    let active = |id: &str| {
        document
            .lighting
            .setup
            .devices
            .iter()
            .any(|device| device.id == id && device.enabled && device.role != Role::Lcd)
    };
    local
        .devices
        .iter()
        .filter(|(id, binding)| active(id) && direct_rgb_binding(Some(binding)))
        .map(|(_, binding)| binding.endpoint_keys())
        .chain(outputs.into_iter().flat_map(|outputs| {
            outputs
                .rgb
                .iter()
                .filter(|(id, keys, _)| active(id) && direct_rgb_keys(keys))
                .map(|(_, keys, _)| keys.clone())
        }))
        .collect()
}

fn direct_rgb_keys(keys: &[String]) -> bool {
    keys.iter().any(|key| {
        key.starts_with("hid:") || key.starts_with("serial:") || key.starts_with("ene-piix4:")
    })
}

fn matching_ids(
    local: &crate::app::lighting_outputs::Local,
    document: &Document,
    managed: std::net::SocketAddr,
) -> BTreeSet<String> {
    local
        .devices
        .iter()
        .filter_map(|(id, binding)| {
            let crate::devices::Binding::OpenRgb { endpoint, .. } = binding else {
                return None;
            };
            (canonical_endpoint(*endpoint) == canonical_endpoint(managed)
                && document.lighting.setup.devices.iter().any(|device| {
                    device.id == *id
                        && device.enabled
                        && device.driver == crate::devices::Driver::OpenRgb
                }))
            .then(|| id.clone())
        })
        .collect()
}

fn unavailable_guard(error: String) -> SocketGuard {
    Arc::new(move |_| Err(error.clone()))
}

fn guard_outputs(outputs: &mut OutputPlan, ids: &BTreeSet<String>, guard: &SocketGuard) {
    for (id, _, factory) in &mut outputs.rgb {
        if ids.contains(id) {
            *factory = guarded(factory.clone(), guard.clone());
        }
    }
}

fn guarded(factory: RgbFactory, guard: SocketGuard) -> RgbFactory {
    Arc::new(move |cancel| {
        guard(None)?;
        factory(cancel.with_socket_guard(guard.clone())).map_err(managed_output_error)
    })
}

fn managed_output_error(error: String) -> String {
    if error != crate::runtime::network::OPENRGB_IDENTITY_UNAVAILABLE {
        return error;
    }
    "The saved controller is missing from the managed OpenRGB inventory. If discovery was interrupted, choose Stop lighting and LCD output in the Prismestra tray. After it stops, open Prismestra and select Turn lights on to start a new scan. This stops Prismestra's other outputs during the restart. If the controller is still missing, rediscover it before Apply.".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_managed_controller_points_to_a_fresh_owned_scan() {
        let missing = crate::runtime::network::OPENRGB_IDENTITY_UNAVAILABLE;
        let guidance = managed_output_error(missing.into());
        assert!(guidance.contains("Stop lighting and LCD output in the Prismestra tray"));
        assert!(guidance.contains("Turn lights on"));
        assert_eq!(
            managed_output_error("Topology changed".into()),
            "Topology changed"
        );
    }

    #[test]
    fn prepared_managed_factories_match_only_for_the_same_backend() {
        let factory = || -> RgbFactory { Arc::new(|_| Err("Fixture never opens I/O".into())) };
        let first = factory();
        let same_owner = factory();
        let different_owner = factory();
        let unknown = factory();
        let owner = Arc::new(());
        let mut policies = OpenRgbPolicies::default();
        policies.remember(&first, OpenRgbPolicy::Managed(owner.clone()));
        policies.remember(&same_owner, OpenRgbPolicy::Managed(owner));
        policies.remember(&different_owner, OpenRgbPolicy::Managed(Arc::new(())));

        assert!(policies.matches(&first, &same_owner));
        assert!(!policies.matches(&first, &different_owner));
        assert!(!policies.matches(&first, &unknown));
    }
}
