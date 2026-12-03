//! First launch discovery and journaled persistence for installed profiles.
pub(crate) mod startup;

pub(crate) use super::lighting_bindings::discovery::DiscoveryDiagnostic;
#[cfg(test)]
use super::lighting_bindings::discovery::openrgb_factory;
use super::{
    assets::{AssetId, Store},
    device_setup,
    document::{Document, Lcd},
    lcd,
    lighting_bindings::discovery::{
        DiscoveryReason, Inventory, SdkMetadata, Target, native_factory,
        openrgb_autodiscovery_factory,
    },
    lighting_outputs::Local,
};
use crate::{
    devices::{self, Binding, Canvas, Device, MAX_DEVICES, MAX_POINTS, Point},
    runtime::output::{Cancellation, SocketGuard},
    transport::openrgb::ControllerInfo,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    net::SocketAddr,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const BACKEND_WAIT: Duration = Duration::from_secs(35);
const DISCOVERY_LIMIT: Duration = Duration::from_secs(42);
const INVENTORY_WAIT: Duration = Duration::from_secs(6);
const INVENTORY_POLL_DELAY: Duration = Duration::from_millis(250);
const INVENTORY_FINAL_READ_BUDGET: Duration = Duration::from_secs(2);
const OPENRGB_PROBE: &str = "OpenRGB";

pub(crate) struct Plan {
    pub(crate) document: Document,
    pub(crate) local: Local,
    pub(crate) issues: Vec<String>,
    pub(crate) diagnostics: Vec<DiscoveryDiagnostic>,
    pub(crate) unknown_openrgb_controller: bool,
    pub(crate) changed: bool,
    baseline: Option<Baseline>,
}

struct Task {
    cancel: Cancellation,
    thread: JoinHandle<Result<Plan, String>>,
}

type Probe = JoinHandle<Result<Discovery, String>>;

struct Scan {
    cancel: Cancellation,
    probes: Vec<(&'static str, Probe)>,
    inventory: Discovery,
    rgb_inventory: Discovery,
    rgb_update: Option<mpsc::Receiver<Discovery>>,
    updated: bool,
    progressive: bool,
    empty_sdk: Arc<AtomicBool>,
}

impl Scan {
    fn new(cancel: Cancellation, progressive: bool) -> Self {
        Self {
            cancel,
            probes: Vec::new(),
            inventory: Discovery::default(),
            rgb_inventory: Discovery::default(),
            rgb_update: None,
            updated: false,
            progressive,
            empty_sdk: Arc::default(),
        }
    }

    fn spawn(
        &mut self,
        name: &'static str,
        probe: impl FnOnce() -> Result<Discovery, String> + Send + 'static,
    ) {
        match thread::Builder::new()
            .name(format!("first-run-{name}"))
            .spawn(probe)
        {
            Ok(thread) => self.probes.push((name, thread)),
            Err(error) => {
                self.inventory.issues.push(format!("{name}: {error}"));
                if name == OPENRGB_PROBE {
                    self.rgb_inventory.sdk_metadata = Some(Arc::default());
                }
                self.updated = true;
            }
        }
    }

    fn poll(&mut self) -> Option<Discovery> {
        if let Some(inventory) = self
            .rgb_update
            .as_ref()
            .and_then(|updates| updates.try_recv().ok())
        {
            self.rgb_inventory = inventory;
            self.updated = true;
        }
        let mut index = 0;
        while index < self.probes.len() {
            if !self.probes[index].1.is_finished() {
                index += 1;
                continue;
            }
            let (name, probe) = self.probes.swap_remove(index);
            let result = probe
                .join()
                .unwrap_or_else(|_| Err("поиск завершился с ошибкой.".into()));
            let inventory = result.unwrap_or_else(|error| Discovery {
                issues: vec![format!("{name}: {error}")],
                sdk_metadata: (name == OPENRGB_PROBE).then(Arc::default),
                ..Default::default()
            });
            if name == OPENRGB_PROBE {
                self.rgb_inventory = inventory;
                self.rgb_update = None;
            } else {
                self.inventory.merge(inventory);
            }
            self.updated = true;
        }
        // Empty intermediate inventories cannot add an output. Accumulate their
        // issues, but leave the planner free for the first candidate or completion.
        if self.cancel.cancelled()
            || (!self.probes.is_empty()
                && (!self.progressive
                    || !(self.inventory.has_candidates() || self.rgb_inventory.has_candidates())))
        {
            return None;
        }
        std::mem::take(&mut self.updated).then(|| {
            let mut inventory = self.inventory.clone();
            inventory.merge(self.rgb_inventory.clone());
            inventory
        })
    }
}

#[derive(Default)]
pub(crate) struct Worker {
    scan: Option<Scan>,
    task: Option<Task>,
}

impl Worker {
    #[cfg(test)]
    pub(crate) fn start_fixture_scan(
        &mut self,
        probe: impl FnOnce(Cancellation) -> Result<Discovery, String> + Send + 'static,
    ) {
        assert!(self.is_idle());
        let cancel = Cancellation::default();
        let mut scan = Scan::new(cancel.clone(), false);
        scan.spawn(OPENRGB_PROBE, move || probe(cancel));
        self.scan = Some(scan);
    }

    pub(crate) fn scanning_without_plan(&self) -> bool {
        self.scan.is_some() && self.task.is_none()
    }

    pub(crate) fn start(
        &mut self,
        endpoint: SocketAddr,
        guard: Result<Option<SocketGuard>, String>,
        local: &Local,
        progressive: bool,
    ) -> Result<(), String> {
        if !self.is_idle() {
            return Err("Первичный поиск оборудования уже выполняется.".into());
        }
        self.scan = Some(discover(endpoint, guard, local, progressive));
        Ok(())
    }

    pub(crate) fn poll_inventory(&mut self) -> Option<Discovery> {
        // The next inventory must be applied to the map that is being prepared.
        // Leave it in the scan until the caller has collected the current plan.
        if self.task.is_some() {
            return None;
        }
        let scan = self.scan.as_mut()?;
        let result = scan.poll();
        if scan.probes.is_empty() {
            self.scan = None;
        }
        result
    }

    pub(crate) fn take_empty_sdk_observation(&self) -> bool {
        self.scan.as_ref().is_some_and(|scan| {
            scan.progressive
                && !scan.cancel.cancelled()
                && scan.empty_sdk.swap(false, Ordering::AcqRel)
        })
    }

    pub(crate) fn prepare(
        &mut self,
        document: Document,
        local: Local,
        asset_root: PathBuf,
        endpoint: SocketAddr,
        inventory: Discovery,
        baseline: Baseline,
    ) -> Result<(), String> {
        if self.task.is_some() {
            return Err("Карта устройств уже строится.".into());
        }
        let cancel = Cancellation::default();
        let token = cancel.clone();
        let thread = thread::Builder::new()
            .name("first-run-map".into())
            .spawn(move || {
                if token.cancelled() {
                    return Err(cancelled());
                }
                let mut plan = assemble(document, local, endpoint, inventory, || {
                    if token.cancelled() {
                        return Err(cancelled());
                    }
                    save_lcd_media(&asset_root)
                })?;
                if token.cancelled() {
                    return Err(cancelled());
                }
                plan.baseline = Some(baseline);
                Ok(plan)
            })
            .map_err(|e| e.to_string())?;
        self.task = Some(Task { cancel, thread });
        Ok(())
    }

    pub(crate) fn poll(&mut self) -> Option<Result<Plan, String>> {
        if !self.task.as_ref()?.thread.is_finished() {
            return None;
        }
        let task = self.task.take().unwrap();
        let result = task
            .thread
            .join()
            .unwrap_or_else(|_| Err("Первичный поиск оборудования завершился с ошибкой.".into()));
        Some(if task.cancel.cancelled() {
            Err(cancelled())
        } else {
            result
        })
    }

    pub(crate) fn cancel(&self) {
        if let Some(scan) = &self.scan {
            scan.cancel.cancel();
        }
        if let Some(task) = &self.task {
            task.cancel.cancel();
        }
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.scan.is_none() && self.task.is_none()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn cancelled() -> String {
    "Первичный поиск оборудования отменён.".into()
}

#[derive(Clone, Default)]
pub(crate) struct Discovery {
    controllers: Vec<ControllerInfo>,
    pub(crate) unconfigured_argb: Vec<crate::transport::openrgb::UnconfiguredArgb>,
    pub(crate) openrgb_inventory_complete: bool,
    pub(crate) sdk_metadata: Option<Arc<SdkMetadata>>,
    lcd_paths: Vec<String>,
    ble_pixels: Vec<(u64, usize)>,
    issues: Vec<String>,
    diagnostics: Vec<DiscoveryDiagnostic>,
}

impl Discovery {
    fn has_candidates(&self) -> bool {
        !(self.controllers.is_empty() && self.lcd_paths.is_empty() && self.ble_pixels.is_empty())
    }

    fn merge(&mut self, other: Self) {
        self.controllers.extend(other.controllers);
        self.unconfigured_argb.extend(other.unconfigured_argb);
        self.openrgb_inventory_complete |= other.openrgb_inventory_complete;
        if other.sdk_metadata.is_some() {
            self.sdk_metadata = other.sdk_metadata;
        }
        self.lcd_paths.extend(other.lcd_paths);
        self.ble_pixels.extend(other.ble_pixels);
        self.issues.extend(other.issues);
        self.diagnostics.extend(other.diagnostics);
    }
}

impl From<Inventory> for Discovery {
    fn from(inventory: Inventory) -> Self {
        Self {
            controllers: inventory
                .candidates
                .into_iter()
                .filter_map(|c| c.controller)
                .collect(),
            issues: inventory.issues,
            unconfigured_argb: inventory.unconfigured_argb,
            sdk_metadata: inventory.sdk_metadata,
            openrgb_inventory_complete: !inventory.diagnostics.iter().any(|entry| {
                matches!(
                    entry.reason,
                    DiscoveryReason::MetadataUnavailable | DiscoveryReason::InvalidGeometry
                )
            }),
            diagnostics: inventory.diagnostics,
            ..Default::default()
        }
    }
}

fn discover(
    endpoint: SocketAddr,
    guard: Result<Option<SocketGuard>, String>,
    local: &Local,
    progressive: bool,
) -> Scan {
    let started = Instant::now();
    let cancel = Cancellation::default();
    let deadline = cancel.with_guard(Arc::new(move || {
        if started.elapsed() >= DISCOVERY_LIMIT {
            Err("Первичный поиск превысил лимит времени.".into())
        } else {
            Ok(())
        }
    }));
    let bound_addresses: BTreeSet<_> = local
        .devices
        .values()
        .filter_map(|binding| match binding {
            Binding::Ble { address } => Some(*address),
            _ => None,
        })
        .collect();
    let mut scan = Scan::new(cancel, progressive);
    let ble_cancel = deadline.clone();
    scan.spawn("Surplife E1", move || {
        let mut control = crate::runtime::adapters::Control::new(ble_cancel);
        let probes = crate::transport::ble_windows::discover_pixel_controllers(
            &mut control,
            &bound_addresses,
        )?;
        let mut inventory = Discovery::default();
        for probe in probes {
            match probe.capacity {
                Ok(points) => inventory.ble_pixels.push((probe.address, points)),
                Err(error) => inventory.issues.push(format!(
                    "Surplife E1 (адрес …{:04X}): {error}",
                    probe.address & 0xffff
                )),
            }
        }
        Ok(inventory)
    });
    let lcd_cancel = deadline.clone();
    scan.spawn("TT LCD", move || {
        let lcd = device_setup::preset("tt-lcd")?.device("lcd-search")?;
        let inventory = native_factory()(Target::Device(lcd), lcd_cancel)?;
        Ok(Discovery {
            lcd_paths: inventory
                .candidates
                .into_iter()
                .map(|c| c.draft.endpoint)
                .collect(),
            issues: inventory.issues,
            ..Default::default()
        })
    });
    let (publish_rgb, receive_rgb) = mpsc::channel();
    scan.rgb_update = Some(receive_rgb);
    let empty_sdk = scan.empty_sdk.clone();
    scan.spawn(OPENRGB_PROBE, move || {
        discover_rgb(
            endpoint,
            guard,
            deadline,
            started,
            || empty_sdk.store(true, Ordering::Release),
            |first| {
                let _ = publish_rgb.send(first);
            },
        )
    });
    scan
}

fn discover_rgb(
    endpoint: SocketAddr,
    guard: Result<Option<SocketGuard>, String>,
    deadline: Cancellation,
    started: Instant,
    observe_empty: impl FnOnce(),
    publish_first: impl FnOnce(Discovery),
) -> Result<Discovery, String> {
    let guard = guard?.ok_or("Управляемый backend недоступен для первичного поиска.")?;
    if !endpoint.ip().is_loopback() || endpoint.port() == 0 {
        return Err("Для автопоиска нужен локальный управляемый OpenRGB.".into());
    }
    loop {
        if deadline.cancelled() {
            return Err(cancelled());
        }
        match guard(None) {
            Ok(()) => break,
            Err(error) if started.elapsed() >= BACKEND_WAIT => return Err(error),
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
    let until = (Instant::now() + INVENTORY_WAIT).min(started + DISCOVERY_LIMIT);
    settle_openrgb_inventory(
        endpoint,
        guard,
        deadline,
        until,
        observe_empty,
        publish_first,
    )
}

fn settle_openrgb_inventory(
    endpoint: SocketAddr,
    guard: SocketGuard,
    deadline: Cancellation,
    until: Instant,
    observe_empty: impl FnOnce(),
    publish_first: impl FnOnce(Discovery),
) -> Result<Discovery, String> {
    let first = discover_openrgb_inventory(
        endpoint,
        guard.clone(),
        deadline.clone(),
        until,
        observe_empty,
    )?;
    let Some(read_at) = until.checked_sub(INVENTORY_FINAL_READ_BUDGET) else {
        return Ok(first.into());
    };
    if first.candidates.is_empty() || read_at <= Instant::now() {
        return Ok(first.into());
    }
    // Let the first supported devices light while the backend can finish
    // enumerating its remaining controllers. Replace this snapshot on success.
    let mut first = Discovery::from(first);
    first.openrgb_inventory_complete = false;
    publish_first(first.clone());
    while let Some(remaining) = read_at.checked_duration_since(Instant::now()) {
        if deadline.cancelled() {
            return Err(cancelled());
        }
        thread::sleep(remaining.min(INVENTORY_POLL_DELAY));
    }
    let cancel = deadline
        .with_guard(Arc::new(move || {
            if Instant::now() >= until {
                Err("Поиск OpenRGB превысил лимит времени.".into())
            } else {
                Ok(())
            }
        }))
        .with_socket_guard(guard);
    let target = Target::Device(device_setup::preset("openrgb-controller")?.device("rgb-search")?);
    match openrgb_autodiscovery_factory(endpoint)(target, cancel) {
        Ok(final_inventory) => Ok(final_inventory.into()),
        Err(error) => {
            first
                .issues
                .push(format!("Повторное чтение списка OpenRGB: {error}"));
            first.sdk_metadata = Some(Arc::default());
            Ok(first)
        }
    }
}

fn discover_openrgb_inventory(
    endpoint: SocketAddr,
    guard: SocketGuard,
    deadline: Cancellation,
    until: Instant,
    observe_empty: impl FnOnce(),
) -> Result<Inventory, String> {
    let target = Target::Device(device_setup::preset("openrgb-controller")?.device("rgb-search")?);
    let factory = openrgb_autodiscovery_factory(endpoint);
    let scan_cancel = deadline.with_socket_guard(guard.clone());
    let poll_delay = INVENTORY_POLL_DELAY;
    let mut retried = false;
    let mut observe_empty = Some(observe_empty);
    loop {
        let inventory = match factory(target.clone(), scan_cancel.clone()) {
            Err(first)
                if !retried && Instant::now() + poll_delay < until && !deadline.cancelled() =>
            {
                thread::sleep(poll_delay);
                if deadline.cancelled() || Instant::now() >= until {
                    return Err(first);
                }
                // The original session was discarded. Verify ownership again before reconnecting.
                guard(None).map_err(|reason| {
                    format!("Чтение списка устройств SDK прервано ({first}). Повтор пропущен ({reason}).")
                })?;
                retried = true;
                factory(target.clone(), scan_cancel.clone()).map_err(|error| {
                    format!("Не удалось прочитать список устройств SDK ({first}). Повтор также завершился ошибкой ({error}).")
                })?
            }
            result => result?,
        };
        // The SDK listener can become ready before detectors publish physical controllers.
        if !inventory.candidates.is_empty() || Instant::now() >= until {
            return Ok(inventory);
        }
        if scan_cancel.cancelled() {
            return Err("Поиск OpenRGB прерван.".into());
        }
        // Rejected or unconfigured controllers also leave candidates empty.
        // Only a successful SDK inventory with no controllers emits this signal.
        if inventory.issues.is_empty()
            && inventory.unconfigured_argb.is_empty()
            && inventory.diagnostics.is_empty()
            && let Some(observe_empty) = observe_empty.take()
        {
            observe_empty();
        }
        thread::sleep(poll_delay);
    }
}

fn logical_id(prefix: &str, identity: &str) -> String {
    let hash = Sha256::digest(identity.as_bytes());
    let suffix: String = hash[..20]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{prefix}-{suffix}")
}

fn controller_label(controller: &ControllerInfo) -> String {
    let name: String = controller
        .name
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    if name.trim().is_empty() {
        "OpenRGB".into()
    } else {
        name
    }
}

fn controller_diagnostic(
    controller: &ControllerInfo,
    reason: DiscoveryReason,
) -> DiscoveryDiagnostic {
    DiscoveryDiagnostic::new(
        controller_label(controller),
        reason,
        controller.kind.eq_ignore_ascii_case("unknown"),
    )
}

fn native_route(controller: &ControllerInfo) -> Option<String> {
    devices::openrgb::native_route(&controller.location)
}

struct Mapped {
    device: Device,
    binding: Binding,
    points: Vec<(usize, usize)>,
    native_route: Option<String>,
    target: crate::schedule::Target,
}

fn reconcile_skydimo(
    device: &mut Device,
    current: &mut Binding,
    controller: &ControllerInfo,
    port: &str,
    sdk: Binding,
) -> Result<bool, String> {
    let devices::Driver::SkydimoSerial { model } = &device.driver else {
        return Ok(false);
    };
    let Binding::Serial {
        port: saved_port,
        serial,
        ..
    } = current
    else {
        return Ok(false);
    };
    if !device.enabled || saved_port != port {
        return Ok(false);
    }
    // The bundled detector reports the COM port, model and serial from its
    // identification handshake after opening the port. Its missing-serial
    // placeholder cannot prove that this is the saved physical controller.
    if controller.vendor != "Skydimo"
        || controller.name.strip_prefix("Skydimo ") != Some(model.as_str())
        || serial.bytes().all(|byte| byte == b'0')
        || !controller.serial.eq_ignore_ascii_case(serial)
    {
        return Err(format!(
            "{}: OpenRGB не подтвердил сохранённую модель и серийный номер на {port}.",
            device.label
        ));
    }
    if controller.leds != device.leds {
        return Err(format!(
            "{}: на {port} OpenRGB сообщает {} светодиодов, в сохранённой карте {}.",
            device.label, controller.leds, device.leds
        ));
    }
    let mut replacement = device.clone();
    replacement.driver = devices::Driver::OpenRgb;
    sdk.validate(&replacement)
        .map_err(|error| format!("{}: {error}", device.label))?;
    // Keep the saved ordering and geometry. The detector sends whole frames
    // in physical LED index order regardless of its own matrix description.
    *device = replacement;
    *current = sdk;
    Ok(true)
}

fn assemble(
    mut document: Document,
    mut local: Local,
    endpoint: SocketAddr,
    inventory: Discovery,
    mut save_media: impl FnMut() -> Result<AssetId, String>,
) -> Result<Plan, String> {
    local.validate(&document)?;
    let Discovery {
        controllers,
        lcd_paths,
        ble_pixels,
        mut issues,
        mut diagnostics,
        ..
    } = inventory;
    let initial_devices = document.lighting.setup.devices.len();
    let mut ids: BTreeSet<_> = document
        .lighting
        .setup
        .devices
        .iter()
        .map(|d| d.id.clone())
        .collect();
    let mut local_routes: BTreeSet<_> = local
        .devices
        .values()
        .flat_map(Binding::endpoint_keys)
        .collect();
    let mut by_identity = BTreeMap::<String, Vec<_>>::new();
    let mut route_counts = BTreeMap::<String, usize>::new();
    for controller in controllers {
        if let Some(route) = native_route(&controller) {
            *route_counts.entry(route).or_default() += 1;
        }
        by_identity
            .entry(devices::openrgb::identity(&controller))
            .or_default()
            .push(controller);
    }
    let setup = &mut document.lighting.setup;
    let mut reconciled = false;
    let mut mapped = Vec::new();
    let mut remaining_points = MAX_POINTS.saturating_sub(setup.canvas.points.len());
    for (identity, rows) in by_identity {
        if local_routes.contains(&format!("openrgb:{identity}")) {
            local_routes.extend(rows.iter().filter_map(native_route));
            continue;
        }
        if rows.len() != 1 {
            diagnostics.extend(rows.iter().map(|controller| {
                controller_diagnostic(controller, DiscoveryReason::AmbiguousIdentity)
            }));
            issues.push(
                "Пропущен OpenRGB-контроллер с неоднозначной физической идентичностью.".into(),
            );
            continue;
        }
        let controller = rows.into_iter().next().unwrap();
        if controller.kind.eq_ignore_ascii_case("unknown") {
            diagnostics.push(controller_diagnostic(
                &controller,
                DiscoveryReason::UnknownController,
            ));
            issues.push(format!(
                "{}: OpenRGB не определил тип устройства. Проверьте доступные типы через «Добавить устройство».",
                controller_label(&controller),
            ));
            continue;
        }
        if controller.kind.eq_ignore_ascii_case("virtual") {
            diagnostics.push(controller_diagnostic(
                &controller,
                DiscoveryReason::VirtualController,
            ));
            continue;
        }
        if !controller.supports_direct {
            diagnostics.push(controller_diagnostic(
                &controller,
                DiscoveryReason::NoDirectOutput,
            ));
            continue;
        }
        let route = native_route(&controller);
        if route.as_ref().is_some_and(|route| route_counts[route] > 1) {
            diagnostics.push(controller_diagnostic(
                &controller,
                DiscoveryReason::AmbiguousNativeRoute,
            ));
            issues.push("Пропущен OpenRGB-контроллер с неоднозначным HID/COM-подключением.".into());
            continue;
        }
        let sdk_binding = || Binding::OpenRgb {
            endpoint: devices::canonical_endpoint(endpoint),
            identity: identity.clone(),
            topology: devices::openrgb::topology(&controller),
        };
        if let Some(route) = &route
            && local_routes.contains(route)
        {
            if let Some(port) = route.strip_prefix("serial:")
                && endpoint.ip().is_loopback()
                && let Some(device) = setup.devices.iter_mut().find(|device| {
                    matches!(
                        local.devices.get(&device.id),
                        Some(Binding::Serial { port: saved, .. }) if saved == port
                    )
                })
            {
                let current = local.devices.get_mut(&device.id).unwrap();
                match reconcile_skydimo(device, current, &controller, port, sdk_binding()) {
                    Ok(true) => {
                        reconciled = true;
                        continue;
                    }
                    Ok(false) => {}
                    Err(error) => issues.push(error),
                }
            }
            diagnostics.push(controller_diagnostic(
                &controller,
                DiscoveryReason::NativeRouteAlreadyBound,
            ));
            continue;
        }
        let label = controller_label(&controller);
        let id = logical_id("auto-rgb", &identity);
        if ids.contains(&id) {
            diagnostics.push(controller_diagnostic(
                &controller,
                DiscoveryReason::LogicalIdInUse,
            ));
            issues.push(format!(
                "{label}: логический идентификатор уже используется."
            ));
            continue;
        }
        if mapped.len() + setup.devices.len() >= MAX_DEVICES || controller.leds > remaining_points {
            diagnostics.push(controller_diagnostic(
                &controller,
                DiscoveryReason::MapCapacity,
            ));
            issues.push(format!("{label}: превышена вместимость карты."));
            continue;
        }
        let Ok(points) = devices::openrgb::positions(&controller) else {
            diagnostics.push(controller_diagnostic(
                &controller,
                DiscoveryReason::InvalidGeometry,
            ));
            issues.push(format!(
                "{label}: геометрия контроллера не прошла проверку."
            ));
            continue;
        };
        let mut device =
            device_setup::preset("openrgb-controller")?.device_with_leds(&id, points.len())?;
        device.label = label;
        device.enabled = true;
        let binding = sdk_binding();
        binding.validate(&device)?;
        remaining_points -= points.len();
        mapped.push(Mapped {
            device,
            binding,
            points,
            native_route: route,
            target: crate::schedule::Target::Pc,
        });
    }

    let mut by_address = BTreeMap::<u64, (usize, usize)>::new();
    for (address, points) in ble_pixels {
        by_address.entry(address).or_insert((points, 0)).1 += 1;
    }
    for (address, (points, seen)) in by_address {
        if local_routes.contains(&format!("ble:{address}")) {
            continue;
        }
        if seen != 1
            || !crate::lighting::door::allowed(address)
            || !(1..=crate::lighting::door::MAX_PIXEL_POINTS).contains(&points)
        {
            issues.push("Surplife E1: адрес или число пикселей не прошли проверку.".into());
            continue;
        }
        let id = logical_id("auto-ble", &format!("{address:012X}"));
        if ids.contains(&id)
            || mapped.len() + setup.devices.len() >= MAX_DEVICES
            || points > remaining_points
        {
            issues.push("Surplife E1: предел карты или идентификатор уже занят.".into());
            continue;
        }
        let preset = device_setup::preset("surplife-e1")?;
        let mut device = preset.device_with_leds(&id, points)?;
        device.enabled = true;
        device.rate_hz = 25;
        let label = format!("Surplife E1 · {points} LED");
        device.label = label.clone();
        let mut number = 1;
        while setup
            .devices
            .iter()
            .chain(mapped.iter().map(|entry| &entry.device))
            .any(|existing| existing.label == device.label)
        {
            number += 1;
            device.label = format!("{label} · {number}");
        }
        let binding = Binding::Ble { address };
        binding.validate(&device)?;
        remaining_points -= points;
        mapped.push(Mapped {
            device,
            binding,
            points: (0..points).map(|x| (x, 0)).collect(),
            native_route: None,
            target: preset.target(),
        });
    }

    let tiles = free_tiles(&setup.canvas, mapped.len());
    if tiles.len() < mapped.len() {
        issues.push("Для части новых устройств нет свободного места на сохранённой карте.".into());
        diagnostics.extend(
            mapped[tiles.len()..]
                .iter()
                .filter(|item| matches!(item.binding, Binding::OpenRgb { .. }))
                .map(|item| {
                    DiscoveryDiagnostic::new(
                        item.device.label.clone(),
                        DiscoveryReason::NoFreeMapTile,
                        false,
                    )
                }),
        );
    }
    for (item, tile) in mapped.into_iter().zip(tiles) {
        local_routes.extend(item.native_route);
        setup
            .canvas
            .points
            .extend(place(&item.device.id, &item.points, tile));
        let group = match item.target {
            crate::schedule::Target::Pc => &mut document.lighting.groups.pc,
            crate::schedule::Target::Door => &mut document.lighting.groups.door,
        };
        group.push(item.device.id.clone());
        local.devices.insert(item.device.id.clone(), item.binding);
        ids.insert(item.device.id.clone());
        setup.devices.push(item.device);
    }

    let paths: BTreeMap<_, _> = lcd_paths
        .into_iter()
        .map(|path| (path.to_ascii_lowercase(), path))
        .collect();
    let mut media = None;
    for (key, path) in paths {
        if local_routes.contains(&format!("hid:{key}")) {
            continue;
        }
        let id = logical_id("auto-lcd", &key);
        if ids.contains(&id) || setup.devices.len() >= MAX_DEVICES {
            issues.push("TT LCD: предел устройств или идентификатор уже занят.".into());
            continue;
        }
        let mut device = device_setup::preset("tt-lcd")?.device(&id)?;
        let binding = Binding::Hid { path };
        if let Err(error) = binding.validate(&device) {
            issues.push(format!("TT LCD: {error}"));
            continue;
        }
        let asset = match media.get_or_insert_with(&mut save_media) {
            Ok(asset) => asset.clone(),
            Err(error) => {
                issues.push(format!("TT LCD: не удалось подготовить заставку. {error}"));
                break;
            }
        };
        device.enabled = true;
        document.lcd.push(Lcd {
            device: id.clone(),
            config: lcd::Config {
                enabled: true,
                media: Some(asset),
                ..Default::default()
            },
        });
        document.lighting.groups.pc.push(id.clone());
        local.devices.insert(id.clone(), binding);
        ids.insert(id);
        setup.devices.push(device);
    }
    let changed = reconciled || setup.devices.len() != initial_devices;
    local.validate(&document)?;
    if changed {
        // The caller persists both parts. Reject an oversized proposal before
        // it can start a runtime transition.
        document.encode()?;
        if serde_json::to_vec_pretty(&local)
            .map_err(|e| e.to_string())?
            .len()
            > devices::MAX_JSON_BYTES
        {
            return Err("Автоматические привязки превышают допустимый размер файла.".into());
        }
    }
    Ok(Plan {
        document,
        local,
        issues,
        unknown_openrgb_controller: diagnostics.iter().any(|row| row.unknown_controller),
        diagnostics,
        changed,
        baseline: None,
    })
}

const LOCAL_NAME: &str = "lighting-local.json";
const JOURNAL_NAME: &str = ".first-run-transaction.json";
const JOURNAL_LIMIT: usize = 2 * (super::document::MAX_BYTES + devices::MAX_JSON_BYTES) + 4096;

pub(crate) fn recovery_is_pending(state_dir: &Path) -> bool {
    state_dir.join(JOURNAL_NAME).symlink_metadata().is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Baseline {
    document: String,
    local: String,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Transaction {
    version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nonce: Option<[u8; 16]>,
    before: Baseline,
    after: Baseline,
    document: String,
    local: String,
}

struct Paths {
    state: PathBuf,
    profile: PathBuf,
    local: PathBuf,
    journal: PathBuf,
}

impl Paths {
    fn checked(state_dir: &Path, profile_path: &Path) -> Result<Self, String> {
        let state = super::installed::checked_local_path(state_dir).map_err(io_error)?;
        let parent = profile_path
            .parent()
            .ok_or("У профиля отсутствует каталог.")?;
        let parent = super::installed::checked_local_path(parent).map_err(io_error)?;
        if state.file_name() != Some("state".as_ref())
            || state.parent() != Some(parent.as_path())
            || profile_path.file_name() != Some("profile.json".as_ref())
        {
            return Err(
                "Первичная настройка требует установленный профиль и его каталог состояния.".into(),
            );
        }
        Ok(Self {
            profile: parent.join("profile.json"),
            local: state.join(LOCAL_NAME),
            journal: state.join(JOURNAL_NAME),
            state,
        })
    }

    fn lock(&self) -> Result<File, String> {
        let path = self.state.join(".first-run-transaction.lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(0x0020_0000)
            .open(path)
            .map_err(io_error)?;
        check_file(&file, 0)?;
        Ok(file)
    }

    fn snapshot(&self) -> Result<(Vec<u8>, Vec<u8>), String> {
        Ok((
            checked_read(&self.profile, super::document::MAX_BYTES)?,
            checked_read(&self.local, devices::MAX_JSON_BYTES)?,
        ))
    }

    fn hashes(&self) -> Result<Baseline, String> {
        let (document, local) = self.snapshot()?;
        Ok(hashes(&document, &local))
    }

    fn has_journal(&self) -> Result<bool, String> {
        match fs::symlink_metadata(&self.journal) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(io_error(error)),
        }
    }
}

fn io_error(error: io::Error) -> String {
    use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
    if matches!(
        error.raw_os_error().map(|code| code as u32),
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    ) {
        return BUSY.to_owned();
    }
    format!("Первичная настройка: {error}")
}

const BUSY: &str =
    "Файлы первичной настройки заняты. Закройте другой редактор и перезапустите Prismestra.";

fn check_file(file: &File, limit: usize) -> Result<(), String> {
    let metadata = file.metadata().map_err(io_error)?;
    if !metadata.is_file()
        || metadata.file_attributes() & 0x400 != 0
        || metadata.len() > limit as u64
    {
        return Err("Первичная настройка требует обычные файлы допустимого размера.".into());
    }
    Ok(())
}

fn checked_read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let path = super::installed::checked_local_path(path).map_err(io_error)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(0x0020_0000)
        .open(path)
        .map_err(io_error)?;
    read_bounded(&file, limit)
}

fn read_bounded(file: &File, limit: usize) -> Result<Vec<u8>, String> {
    check_file(file, limit)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > limit {
        return Err("Файл первичной настройки превышает допустимый размер.".into());
    }
    Ok(bytes)
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn hashes(document: &[u8], local: &[u8]) -> Baseline {
    Baseline {
        document: hash(document),
        local: hash(local),
    }
}

fn decode_local(bytes: &[u8]) -> Result<Local, String> {
    serde_json::from_value(super::strict_json::unique_json(
        bytes,
        devices::MAX_JSON_BYTES,
    )?)
    .map_err(|e| e.to_string())
}

fn decode_installed_document(bytes: &[u8]) -> Result<Document, String> {
    Document::decode(bytes)
        .or_else(|_| super::config::Project::decode(bytes).and_then(Document::from_lighting))
}

fn conflict() -> String {
    "Профиль или локальные привязки изменились. Проверьте текущие файлы.".into()
}

const PENDING: &str =
    "Предыдущее сохранение не завершено. Перезапустите Prismestra для восстановления.";

/// Capture exact preimages of the installed pair, including user formatting.
pub(crate) fn baseline(
    state_dir: &Path,
    profile_path: &Path,
    document: &Document,
    local: &Local,
) -> Result<Baseline, String> {
    capture_baseline(state_dir, profile_path, document, Some(local))
}

/// Capture unreadable bindings as an exact preimage for explicit repair.
pub(crate) fn baseline_for_repair(
    state_dir: &Path,
    profile_path: &Path,
    document: &Document,
) -> Result<Baseline, String> {
    capture_baseline(state_dir, profile_path, document, None)
}

fn capture_baseline(
    state_dir: &Path,
    profile_path: &Path,
    document: &Document,
    local: Option<&Local>,
) -> Result<Baseline, String> {
    let paths = Paths::checked(state_dir, profile_path)?;
    let _lock = paths.lock()?;
    if paths.has_journal()? {
        return Err(PENDING.into());
    }
    let (document_bytes, local_bytes) = paths.snapshot()?;
    let saved = decode_installed_document(&document_bytes)?;
    if &saved != document {
        return Err(conflict());
    }
    if let Some(local) = local
        && serde_json::to_value(decode_local(&local_bytes)?).map_err(|e| e.to_string())?
            != serde_json::to_value(local).map_err(|e| e.to_string())?
    {
        return Err(conflict());
    }
    Ok(hashes(&document_bytes, &local_bytes))
}

/// Retain the identity and bytes we checked until the handle-based rename.
fn open_transaction_file(path: &Path, locked: bool) -> Result<Option<File>, String> {
    use windows_sys::Win32::{
        Foundation::GENERIC_READ,
        Storage::FileSystem::{
            DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        },
    };
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    if locked {
        options
            .access_mode(GENERIC_READ | DELETE)
            .share_mode(FILE_SHARE_READ);
    }
    match options.open(path) {
        Ok(file) => {
            let metadata = file.metadata().map_err(io_error)?;
            if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            {
                return Err(conflict());
            }
            Ok(Some(file))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(error)),
    }
}

struct Publication<'a> {
    path: &'a Path,
    previous: PathBuf,
    staged: PathBuf,
    before: &'a str,
    after: &'a str,
    bytes: &'a [u8],
    limit: usize,
}

impl<'a> Publication<'a> {
    fn new(
        path: &'a Path,
        id: &str,
        before: &'a str,
        after: &'a str,
        bytes: &'a str,
        limit: usize,
    ) -> Self {
        let sidecar = |suffix| {
            let mut name = path.file_name().unwrap().to_os_string();
            name.push(format!(".first-run-{id}.{suffix}"));
            path.with_file_name(name)
        };
        Self {
            path,
            previous: sidecar("previous"),
            staged: sidecar("staged"),
            before,
            after,
            bytes: bytes.as_bytes(),
            limit,
        }
    }

    fn matches(&self, file: &File, expected: &str) -> Result<bool, String> {
        Ok(hash(&read_bounded(file, self.limit)?) == expected)
    }

    fn exact(&self, path: &Path, expected: &str, locked: bool) -> Result<Option<File>, String> {
        let file = open_transaction_file(path, locked)?;
        if let Some(file) = &file
            && !self.matches(file, expected)?
        {
            return Err(conflict());
        }
        Ok(file)
    }

    fn check(&self) -> Result<(), String> {
        match open_transaction_file(self.path, false)? {
            Some(file) => {
                let current = hash(&read_bounded(&file, self.limit)?);
                if current != self.before && current != self.after {
                    return Err(conflict());
                }
            }
            None => {
                // Both names survive only if our rename vacated the destination
                // and the staged file has yet to become the active file.
                self.interrupted(false)?;
            }
        }
        Ok(())
    }

    fn interrupted(&self, locked: bool) -> Result<(File, File), String> {
        let previous = self
            .exact(&self.previous, self.before, locked)?
            .ok_or_else(conflict)?;
        let staged = self
            .exact(&self.staged, self.after, locked)?
            .ok_or_else(conflict)?;
        Ok((previous, staged))
    }

    fn publish(&self, before_publish: impl FnOnce() -> Result<(), String>) -> Result<File, String> {
        let (previous, staged) = match open_transaction_file(self.path, true)? {
            None => self.interrupted(true)?,
            Some(current) => {
                let hash = hash(&read_bounded(&current, self.limit)?);
                if hash == self.after {
                    return Ok(current);
                }
                if hash != self.before || open_transaction_file(&self.previous, false)?.is_some() {
                    return Err(conflict());
                }
                let staged = match self.exact(&self.staged, self.after, true)? {
                    Some(staged) => staged,
                    None => {
                        crate::storage::atomic_create(&self.staged, self.bytes, self.limit)
                            .map_err(io_error)?;
                        self.exact(&self.staged, self.after, true)?
                            .ok_or_else(conflict)?
                    }
                };
                rename_new(&current, &self.previous)?;
                (current, staged)
            }
        };
        before_publish()?;
        rename_new(&staged, self.path)?;
        drop(previous);
        Ok(staged)
    }

    fn finish(&self) -> Result<(), String> {
        for (path, hash) in [(&self.previous, self.before), (&self.staged, self.after)] {
            if let Some(file) = self.exact(path, hash, true)? {
                crate::storage::remove_open(&file).map_err(io_error)?;
            }
        }
        Ok(())
    }

    fn restore_vacant(&self) -> Result<(), String> {
        match fs::symlink_metadata(self.path) {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(error)),
        }
        if let (Some(staged), Some(previous)) = (
            self.exact(&self.staged, self.after, true)?,
            self.exact(&self.previous, self.before, true)?,
        ) {
            // If an editor fills the vacancy meanwhile, its version wins.
            match rename_new(&previous, self.path) {
                Err(error) if error == conflict() => {}
                result => result?,
            }
            drop(staged);
        }
        Ok(())
    }
}

fn rename_new(file: &File, destination: &Path) -> Result<(), String> {
    match crate::storage::rename_new(file, destination) {
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                || fs::symlink_metadata(destination).is_ok() =>
        {
            Err(conflict())
        }
        result => result.map_err(io_error),
    }
}

fn publications<'a>(paths: &'a Paths, tx: &'a Transaction, journal: &[u8]) -> [Publication<'a>; 2] {
    let id = hash(journal);
    [
        Publication::new(
            &paths.local,
            &id,
            &tx.before.local,
            &tx.after.local,
            &tx.local,
            devices::MAX_JSON_BYTES,
        ),
        Publication::new(
            &paths.profile,
            &id,
            &tx.before.document,
            &tx.after.document,
            &tx.document,
            super::document::MAX_BYTES,
        ),
    ]
}

fn complete(writes: &[Publication<'_>; 2], journal: &File) -> Result<(), String> {
    for write in writes {
        write.check()?;
    }
    let _local = writes[0].publish(|| Ok(()))?;
    let _profile = writes[1].publish(|| Ok(()))?;
    // Keep the sidecars until the journal is marked complete. An interrupted
    // retry must still recognize that it already used up a staged replacement.
    crate::storage::remove_open(journal).map_err(io_error)?;
    for write in writes {
        if let Err(error) = write.finish() {
            eprintln!("Первичная настройка: {error}");
        }
    }
    Ok(())
}

fn compatible_pair([local, profile]: [&[u8]; 2]) -> bool {
    decode_installed_document(profile)
        .and_then(|document| decode_local(local)?.validate(&document))
        .is_ok()
}

fn restore_published(writes: &[Publication<'_>; 2]) -> Result<(), String> {
    let [local, profile] = writes;
    let (Some(active_local), Some(active_profile)) = (
        open_transaction_file(local.path, true)?,
        open_transaction_file(profile.path, true)?,
    ) else {
        return Ok(());
    };
    // Keep both names stable from validation through the rollback.
    let active = [active_local, active_profile];
    let local_bytes = read_bounded(&active[0], local.limit)?;
    let profile_bytes = read_bounded(&active[1], profile.limit)?;
    let current = [local_bytes.as_slice(), profile_bytes.as_slice()];
    if compatible_pair(current) {
        return Ok(());
    }

    for (index, write) in writes.iter().enumerate() {
        if write.before == write.after || hash(current[index]) != write.after {
            continue;
        }
        let Some(previous) = open_transaction_file(&write.previous, true)? else {
            continue;
        };
        let previous_bytes = read_bounded(&previous, write.limit)?;
        let mut pair = current;
        pair[index] = &previous_bytes;
        if hash(&previous_bytes) != write.before || !compatible_pair(pair) {
            continue;
        }
        // A rollback interrupted between these renames leaves the same exact
        // sidecars and vacancy as an interrupted forward publication.
        rename_new(&active[index], &write.staged)?;
        return rename_new(&previous, write.path);
    }
    Ok(())
}

pub(crate) fn persist(
    state_dir: &Path,
    profile_path: &Path,
    plan: &Plan,
) -> Result<Option<Baseline>, String> {
    if !plan.changed {
        return Ok(None);
    }
    let before = plan
        .baseline
        .as_ref()
        .ok_or("Отсутствует исходный снимок первичной настройки.")?;
    persist_pair(state_dir, profile_path, before, &plan.document, &plan.local).map(Some)
}

/// Publish the validated installed pair through the shared recovery journal.
/// Return the exact postimage to use as the baseline for the next save.
pub(crate) fn persist_pair(
    state_dir: &Path,
    profile_path: &Path,
    before: &Baseline,
    document: &Document,
    local: &Local,
) -> Result<Baseline, String> {
    persist_pair_with(state_dir, profile_path, before, document, local, || {})
}

/// Notify the caller once this attempt's recovery journal is published, even
/// if opening the record or publishing the pair subsequently fails.
pub(crate) fn persist_pair_with(
    state_dir: &Path,
    profile_path: &Path,
    before: &Baseline,
    document: &Document,
    local: &Local,
    on_prepared: impl FnOnce(),
) -> Result<Baseline, String> {
    let paths = Paths::checked(state_dir, profile_path)?;
    let _lock = paths.lock()?;
    if paths.has_journal()? {
        return Err(PENDING.into());
    }
    if &paths.hashes()? != before {
        return Err(conflict());
    }
    local.validate(document)?;
    let document = String::from_utf8(document.encode()?).map_err(|e| e.to_string())?;
    let local = serde_json::to_string_pretty(local).map_err(|e| e.to_string())?;
    if local.len() > devices::MAX_JSON_BYTES {
        return Err("Файл локальных привязок превышает допустимый размер.".into());
    }
    let after = hashes(document.as_bytes(), local.as_bytes());
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).map_err(|error| error.to_string())?;
    let transaction = Transaction {
        version: 2,
        nonce: Some(nonce),
        before: before.clone(),
        after,
        document,
        local,
    };
    let journal = serde_json::to_vec(&transaction).map_err(|e| e.to_string())?;
    crate::storage::atomic_create(&paths.journal, &journal, JOURNAL_LIMIT).map_err(io_error)?;
    on_prepared();
    let record = open_transaction_file(&paths.journal, true)?.ok_or_else(conflict)?;
    if read_bounded(&record, JOURNAL_LIMIT)? != journal {
        return Err(conflict());
    }
    complete(&publications(&paths, &transaction, &journal), &record)?;
    Ok(transaction.after)
}

fn parse_transaction(journal: &[u8]) -> Result<Transaction, String> {
    let transaction: Transaction =
        serde_json::from_value(super::strict_json::unique_json(journal, JOURNAL_LIMIT)?)
            .map_err(|e| e.to_string())?;
    if !matches!(
        (transaction.version, transaction.nonce),
        (1, None) | (2, Some(_))
    ) || !devices::openrgb::valid_hash(&transaction.before.document)
        || !devices::openrgb::valid_hash(&transaction.before.local)
        || transaction.after
            != hashes(
                transaction.document.as_bytes(),
                transaction.local.as_bytes(),
            )
    {
        return Err("Повреждена запись восстановления первичной настройки.".into());
    }
    let document = Document::decode(transaction.document.as_bytes())?;
    decode_local(transaction.local.as_bytes())?.validate(&document)?;
    Ok(transaction)
}

fn quarantine(paths: &Paths, journal: &File, reason: &str) -> Result<(), String> {
    for suffix in 0..64 {
        let path = paths.state.join(format!(
            ".first-run-transaction.conflict-{}-{suffix}.json",
            std::process::id()
        ));
        match crate::storage::rename_new(journal, &path) {
            Ok(()) => {
                eprintln!(
                    "Первичная настройка: {reason} Запись сохранена в {}.",
                    path.display()
                );
                return Ok(());
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io_error(error)),
        }
    }
    Err("Не удалось сохранить конфликтную запись первичной настройки.".into())
}

/// Finish an exact interrupted pair, or restore a proven preimage that fits a
/// conflicting user edit. Keep conflicting records available for repair.
pub(crate) fn recover(state_dir: &Path, profile_path: &Path) -> Result<(), String> {
    let paths = Paths::checked(state_dir, profile_path)?;
    if !paths.has_journal()? {
        return Ok(());
    }
    match recover_pending(&paths) {
        Err(error)
            if error == BUSY
                && checked_read(&paths.profile, super::document::MAX_BYTES).is_ok()
                && fs::symlink_metadata(&paths.local).is_ok_and(|metadata| {
                    metadata.is_file() && metadata.file_attributes() & 0x400 == 0
                }) =>
        {
            // Both active names remain in place. The editor can open the
            // document now, and the next launch can retry the same journal.
            eprintln!("Первичная настройка: {error}");
            Ok(())
        }
        result => result,
    }
}

fn recover_pending(paths: &Paths) -> Result<(), String> {
    let _lock = paths.lock()?;
    let Some(record) = open_transaction_file(&paths.journal, true)? else {
        return Ok(());
    };
    let journal = read_bounded(&record, JOURNAL_LIMIT)?;
    let transaction = match parse_transaction(&journal) {
        Ok(transaction) => transaction,
        Err(error) => return quarantine(paths, &record, &error),
    };
    let writes = publications(paths, &transaction, &journal);
    match complete(&writes, &record) {
        Err(error) if error == conflict() => {
            for write in &writes {
                write.restore_vacant()?;
            }
            match restore_published(&writes) {
                Err(error) if error == conflict() => {}
                result => result?,
            }
            quarantine(paths, &record, &error)
        }
        result => result,
    }
}

#[derive(Clone, Copy)]
struct Tile {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn free_tiles(canvas: &Canvas, count: usize) -> Vec<Tile> {
    if count == 0 {
        return vec![];
    }
    let count = count as u32;
    let width = canvas.width.min(128);
    let height = canvas.height.min(128);
    let mut columns = (1..=width).find(|n| n * n >= count).unwrap_or(width);
    let mut rows = count.div_ceil(columns).min(height);
    loop {
        // Match the floor-based rectangle boundaries even for uneven grids.
        let occupied: BTreeSet<_> = canvas
            .points
            .iter()
            .map(|point| {
                (
                    ((point.x + 1) * columns - 1) / canvas.width,
                    ((point.y + 1) * rows - 1) / canvas.height,
                )
            })
            .collect();
        let tiles: Vec<_> = (0..rows)
            .flat_map(|row| (0..columns).map(move |col| (col, row)))
            .filter(|cell| !occupied.contains(cell))
            .map(|(col, row)| {
                let x = col * canvas.width / columns;
                let y = row * canvas.height / rows;
                Tile {
                    x,
                    y,
                    width: (col + 1) * canvas.width / columns - x,
                    height: (row + 1) * canvas.height / rows - y,
                }
            })
            .take(count as usize)
            .collect();
        if tiles.len() == count as usize || (columns == width && rows == height) {
            return tiles;
        }
        columns = (columns * 2).min(width);
        rows = (rows * 2).min(height);
    }
}

fn place(id: &str, points: &[(usize, usize)], tile: Tile) -> Vec<Point> {
    let x_span = points.iter().map(|p| p.0).max().unwrap_or(0) as u64;
    let y_span = points.iter().map(|p| p.1).max().unwrap_or(0) as u64;
    let w = u64::from(tile.width - 1);
    let h = u64::from(tile.height - 1);
    let (mapped_w, mapped_h) = match (x_span, y_span) {
        (0, 0) => (0, 0),
        (0, _) => (0, h),
        (_, 0) => (w, 0),
        _ if w * y_span <= h * x_span => (w, w * y_span / x_span),
        _ => (h * x_span / y_span, h),
    };
    let map = |value: usize, span: u64, extent: u64, available: u64| {
        ((available - extent) / 2 + value as u64 * extent / span.max(1)) as u32
    };
    points
        .iter()
        .enumerate()
        .map(|(led, &(x, y))| Point {
            device: id.into(),
            led,
            x: tile.x + map(x, x_span, mapped_w, w),
            y: tile.y + map(y, y_span, mapped_h, h),
        })
        .collect()
}

fn save_lcd_media(root: &Path) -> Result<AssetId, String> {
    Store::new(root.to_path_buf())?.put(
        crate::lcd::media::BUILTIN_KALEIDOSCOPE_GIF,
        crate::lcd::media::MAX_SOURCE,
    )
}

#[cfg(test)]
#[path = "../../tests/support/openrgb_peer.rs"]
#[allow(dead_code)]
pub(crate) mod openrgb_peer;

#[cfg(test)]
#[path = "first_run/mixed_outputs.rs"]
mod mixed_outputs;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::config::{Groups, Project},
        devices::Setup,
        transport::openrgb::{MatrixInfo, ZoneInfo},
    };

    #[test]
    fn only_a_readable_openrgb_snapshot_confirms_absence_from_the_argb_inventory() {
        let target = Target::Device(
            device_setup::preset("openrgb-controller")
                .unwrap()
                .device("rgb-search")
                .unwrap(),
        );
        for (reason, complete) in [
            (None, true),
            (Some(DiscoveryReason::NoDirectOutput), true),
            (Some(DiscoveryReason::MetadataUnavailable), false),
            (Some(DiscoveryReason::InvalidGeometry), false),
        ] {
            let mut inventory = Inventory::empty(target.clone());
            if let Some(reason) = reason {
                inventory.diagnostics.push(DiscoveryDiagnostic::new(
                    "Fixture".into(),
                    reason,
                    false,
                ));
            }
            let result = scan_fixture(
                false,
                Ok(inventory.into()),
                Ok(Discovery::default()),
                Ok(Discovery::default()),
            );
            assert_eq!(result.openrgb_inventory_complete, complete);
        }

        let failed = scan_fixture(
            false,
            Err("Fixture SDK read failed".into()),
            Ok(Discovery::default()),
            Ok(Discovery::default()),
        );
        assert!(!failed.openrgb_inventory_complete);
    }

    #[test]
    fn sdk_discovery_preserves_rejected_unknown_and_binds_healthy_controller() {
        let peer = openrgb_peer::Peer::with_unknown_neighbor_without_direct();
        let inventory = discover_openrgb_inventory(
            peer.endpoint,
            Arc::new(|_| Ok(())),
            Cancellation::default(),
            Instant::now() + INVENTORY_WAIT,
            || panic!("a rejected device is not an empty SDK inventory"),
        )
        .unwrap();
        assert_eq!(inventory.candidates.len(), 1);
        assert_eq!(
            inventory.candidates[0].controller.as_ref().unwrap().name,
            "Fixture"
        );
        let inventory = scan_fixture(
            false,
            Ok(inventory.into()),
            Ok(Discovery::default()),
            Ok(Discovery::default()),
        );
        let (_fixture, profile, state, _) = crate::app::installed::tests::fresh_profile();
        let document = Document::load(&profile).unwrap();
        let local = Local::read(&state.join(LOCAL_NAME), &document).unwrap();
        let original = baseline(&state, &profile, &document, &local).unwrap();
        let mut plan =
            assemble(document, local, peer.endpoint, inventory, || unreachable!()).unwrap();
        assert!(plan.unknown_openrgb_controller);
        assert_eq!(
            serde_json::to_value(&plan.diagnostics).unwrap(),
            serde_json::json!([{"label": "Unknown fixture", "reason": "noDirectOutput"}])
        );
        plan.baseline = Some(original);
        persist(&state, &profile, &plan).unwrap();
        let saved = Document::load(&profile).unwrap();
        assert_eq!(saved.lighting.setup.devices.len(), 1);
        let device = &saved.lighting.setup.devices[0];
        assert_eq!(device.label, "Fixture");
        let local = Local::read(&state.join(LOCAL_NAME), &saved).unwrap();
        assert_eq!(local.devices.len(), 1);
        assert!(matches!(local.devices[&device.id], Binding::OpenRgb { .. }));
        assert!(
            peer.calls
                .lock()
                .unwrap()
                .iter()
                .all(|call| !matches!(call.1, 1050 | 1101))
        );
    }

    #[test]
    fn sdk_discovery_keeps_geometry_and_identity_rejections_distinct() {
        for (serial, expected_candidates) in [("INVALID-SERIAL", 1), ("FAKE-SERIAL", 0)] {
            let peer = openrgb_peer::Peer::with_invalid_neighbor(serial);
            let target = Target::Device(
                device_setup::preset("openrgb-controller")
                    .unwrap()
                    .device("rgb-search")
                    .unwrap(),
            );
            let inventory =
                openrgb_autodiscovery_factory(peer.endpoint)(target, Cancellation::default())
                    .unwrap();
            assert_eq!(inventory.candidates.len(), expected_candidates);
            let reasons: Vec<_> = inventory.diagnostics.iter().map(|row| row.reason).collect();
            if expected_candidates == 0 {
                assert_eq!(
                    reasons,
                    [
                        DiscoveryReason::AmbiguousIdentity,
                        DiscoveryReason::InvalidGeometry
                    ]
                );
            } else {
                assert_eq!(reasons, [DiscoveryReason::InvalidGeometry]);
            }
        }
    }

    #[test]
    fn sdk_inventory_observes_late_controller_after_first_light() {
        let peer = openrgb_peer::Peer::with_late_neighbor();
        let (send, receive) = mpsc::channel();
        let cancel = Cancellation::default();
        let mut scan = Scan::new(cancel.clone(), true);
        scan.rgb_update = Some(receive);
        let endpoint = peer.endpoint;
        let start = Instant::now();
        let until = start + Duration::from_secs(3);
        scan.spawn(OPENRGB_PROBE, move || {
            settle_openrgb_inventory(
                endpoint,
                Arc::new(|_| Ok(())),
                cancel,
                until,
                || panic!("inventory starts with a healthy controller"),
                |inventory| send.send(inventory).unwrap(),
            )
        });
        let mut worker = Worker {
            scan: Some(scan),
            task: None,
        };
        let first = loop {
            if let Some(inventory) = worker.poll_inventory() {
                break inventory;
            }
            assert!(
                Instant::now() < until,
                "the first inventory was not published"
            );
            thread::sleep(Duration::from_millis(5));
        };
        assert!(!worker.is_idle(), "first light waited for the settle read");
        assert_eq!(first.controllers.len(), 1);
        let (document, local) = empty();
        let first = assemble(document, local, endpoint, first, || unreachable!()).unwrap();
        assert!(first.changed);
        assert_eq!(first.document.lighting.setup.devices.len(), 1);
        let first_device = first.document.lighting.setup.devices[0].clone();
        let first_binding = first.local.devices[&first_device.id].clone();

        let final_inventory = finish_scan(&mut worker);
        assert_eq!(final_inventory.controllers.len(), 2);
        let final_plan = assemble(
            first.document,
            first.local,
            endpoint,
            final_inventory,
            || unreachable!(),
        )
        .unwrap();
        assert!(final_plan.changed);
        assert_eq!(final_plan.document.lighting.setup.devices.len(), 2);
        assert_eq!(final_plan.document.lighting.setup.devices[0], first_device);
        assert_eq!(final_plan.local.devices[&first_device.id], first_binding);
        assert_eq!(
            final_plan.document.lighting.setup.devices[1].label,
            "Late fixture"
        );
        let calls = peer.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|call| call.1 == 0).count(), 2);
        assert!(calls.iter().all(|call| !matches!(call.1, 1050 | 1101)));
    }

    #[test]
    fn sdk_signals_empty_while_scan_can_still_find_a_late_controller() {
        let peer = openrgb_peer::Peer::new(false);
        peer.hide_inventory(true);
        let mut scan = Scan::new(Cancellation::default(), true);
        let empty_sdk = scan.empty_sdk.clone();
        let endpoint = peer.endpoint;
        let cancel = scan.cancel.clone();
        scan.spawn("OpenRGB", move || {
            discover_rgb(
                endpoint,
                Ok(Some(Arc::new(|_| Ok(())))),
                cancel,
                Instant::now(),
                || {
                    empty_sdk.store(true, Ordering::Release);
                },
                |_| {},
            )
        });
        let mut worker = Worker {
            scan: Some(scan),
            task: None,
        };
        let until = Instant::now() + Duration::from_secs(5);
        while !worker.take_empty_sdk_observation() {
            assert!(worker.poll_inventory().is_none());
            assert!(Instant::now() < until, "no early empty SDK observation");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!worker.is_idle(), "the probe is still running");
        assert!(
            !worker.take_empty_sdk_observation(),
            "the signal is one-shot"
        );
        assert!(worker.poll_inventory().is_none(), "no empty map is built");

        peer.hide_inventory(false);
        let inventory = finish_scan(&mut worker);
        assert_eq!(inventory.controllers.len(), 1);
        assert!(worker.is_idle());
    }

    #[test]
    fn sdk_inventory_retries_one_interrupted_read() {
        let peer = openrgb_peer::Peer::disconnect_inventory(1);
        let inventory = discover_openrgb_inventory(
            peer.endpoint,
            Arc::new(|_| Ok(())),
            Cancellation::default(),
            Instant::now() + INVENTORY_WAIT,
            || panic!("a failed read or a nonempty inventory is not an empty observation"),
        )
        .unwrap();
        assert_eq!(inventory.candidates.len(), 1);
        let calls = peer.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|call| call.1 == 0).count(), 2);
        assert!(calls.iter().all(|call| !matches!(call.1, 1050 | 1101)));
    }

    #[test]
    fn sdk_inventory_reports_persistent_failure_after_one_retry() {
        let peer = openrgb_peer::Peer::disconnect_inventory(3);
        let Err(error) = discover_openrgb_inventory(
            peer.endpoint,
            Arc::new(|_| Ok(())),
            Cancellation::default(),
            Instant::now() + INVENTORY_WAIT,
            || panic!("a failed read or a nonempty inventory is not an empty observation"),
        ) else {
            panic!("the SDK receiver breaks every read");
        };
        assert!(error.contains("Повтор также завершился ошибкой"), "{error}");
        assert_eq!(error.matches("OpenRGB:").count(), 2, "{error}");
        let calls = peer.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|call| call.1 == 0).count(), 2);
        assert!(calls.iter().all(|call| !matches!(call.1, 1050 | 1101)));
    }

    #[test]
    fn sdk_inventory_checks_the_connected_socket_before_protocol_requests() {
        let receiver = openrgb_peer::Peer::disconnect_inventory(0);
        let endpoint = receiver.endpoint;
        let calls = receiver.calls.clone();
        let sockets = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = sockets.clone();
        let inventory = discover_openrgb_inventory(
            endpoint,
            Arc::new(move |socket| {
                if let Some((local, peer)) = socket {
                    assert!(calls.lock().unwrap().is_empty());
                    assert!(local.ip().is_loopback());
                    assert_ne!(local.port(), 0);
                    assert_eq!(peer, endpoint);
                    observed.lock().unwrap().push((local, peer));
                }
                Ok(())
            }),
            Cancellation::default(),
            Instant::now() + INVENTORY_WAIT,
            || panic!("nonempty SDK inventory"),
        )
        .unwrap();
        assert_eq!(inventory.candidates.len(), 1);
        assert_eq!(sockets.lock().unwrap().len(), 1);
    }

    #[test]
    fn sdk_inventory_does_not_reconnect_after_ownership_loss() {
        let peer = openrgb_peer::Peer::disconnect_inventory(1);
        let calls = peer.calls.clone();
        let guard = Arc::new(move |_| {
            if calls.lock().unwrap().iter().any(|call| call.1 == 0) {
                return Err("Порт больше не принадлежит приложению".into());
            }
            Ok(())
        });
        let Err(error) = discover_openrgb_inventory(
            peer.endpoint,
            guard,
            Cancellation::default(),
            Instant::now() + INVENTORY_WAIT,
            || panic!("a failed read or a nonempty inventory is not an empty observation"),
        ) else {
            panic!("the ownership guard closes the route");
        };
        assert!(
            error.contains("Повтор пропущен (Порт больше не принадлежит приложению)"),
            "{error}"
        );
        let calls = peer.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|call| call.1 == 40).count(), 1);
        assert!(calls.iter().all(|call| !matches!(call.1, 1050 | 1101)));
    }

    fn empty() -> (Document, Local) {
        let document = Document::from_lighting(Project {
            version: 1,
            setup: Setup {
                version: 1,
                devices: vec![],
                canvas: Canvas {
                    width: 120,
                    height: 80,
                    points: vec![],
                },
            },
            scene: crate::ui::windows::default_scene(),
            schedule: crate::schedule::Config {
                timezone: "UTC".into(),
                ..Default::default()
            },
            groups: Groups {
                pc: vec![],
                door: vec![],
            },
        })
        .unwrap();
        let local = Local {
            version: 1,
            devices: Default::default(),
            monitors: Default::default(),
            door_brightness: 68,
        };
        (document, local)
    }

    fn controller(name: &str) -> ControllerInfo {
        ControllerInfo {
            id: 1,
            name: name.into(),
            vendor: "vendor".into(),
            serial: "serial".into(),
            location: "usb".into(),
            kind: "keyboard".into(),
            leds: 3,
            supports_direct: true,
            led_names: vec!["0".into(), "1".into(), "2".into()],
            zones: vec![ZoneInfo {
                id: 0,
                name: "keys".into(),
                kind: "matrix".into(),
                leds: 3,
                reported_leds: 3,
                led_offset: 0,
                matrix_warning: None,
                reported_matrix: None,
                matrix: Some(MatrixInfo {
                    width: 2,
                    height: 2,
                    led_indices: vec![Some(2), None, Some(0), Some(1)],
                }),
            }],
        }
    }

    fn endpoint() -> SocketAddr {
        "127.0.0.1:17422".parse().unwrap()
    }

    fn scan_fixture(
        progressive: bool,
        openrgb: Result<Discovery, String>,
        lcd: Result<Discovery, String>,
        ble: Result<Discovery, String>,
    ) -> Discovery {
        let mut scan = Scan::new(Cancellation::default(), progressive);
        scan.spawn("OpenRGB", move || openrgb);
        scan.spawn("TT LCD", move || lcd);
        scan.spawn("Surplife E1", move || ble);
        let mut worker = Worker {
            scan: Some(scan),
            task: None,
        };
        finish_scan(&mut worker)
    }

    fn finish_scan(worker: &mut Worker) -> Discovery {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut inventory = None;
        while !worker.is_idle() {
            if let Some(update) = worker.poll_inventory() {
                inventory = Some(update);
            }
            assert!(Instant::now() < deadline, "fixture scan did not finish");
            thread::sleep(Duration::from_millis(5));
        }
        inventory.expect("fixture scan produced no inventory")
    }

    #[test]
    fn progressive_scan_prepares_only_devices_or_the_final_inventory() {
        fn run(
            profile: &Path,
            state: &Path,
            with_outputs: bool,
        ) -> (usize, Vec<Duration>, Duration) {
            let mut document = Document::load(profile).unwrap();
            let mut local = Local::read(&state.join(LOCAL_NAME), &document).unwrap();
            let (send_lcd, wait_lcd) = std::sync::mpsc::channel();
            let (send_rgb, wait_rgb) = std::sync::mpsc::channel();
            let mut scan = Scan::new(Cancellation::default(), true);
            scan.spawn("Surplife E1", || Err("fixture: radio unavailable".into()));
            scan.spawn("TT LCD", move || {
                wait_lcd.recv().map_err(|error| error.to_string())
            });
            scan.spawn("OpenRGB", move || {
                wait_rgb.recv().map_err(|error| error.to_string())
            });
            let mut worker = Worker {
                scan: Some(scan),
                task: None,
            };
            let started = Instant::now();
            let until = started + Duration::from_secs(8);
            let mut plans = 0;
            let mut applied = Vec::new();
            let mut last_issues = Vec::new();
            let mut collect = |finished_probe| {
                while !worker
                    .scan
                    .as_ref()
                    .unwrap()
                    .probes
                    .iter()
                    .any(|(name, probe)| *name == finished_probe && probe.is_finished())
                {
                    assert!(Instant::now() < until, "probe did not finish");
                    thread::sleep(Duration::from_millis(1));
                }
                let Some(inventory) = worker.poll_inventory() else {
                    return;
                };
                plans += 1;
                let baseline = baseline(state, profile, &document, &local).unwrap();
                worker
                    .prepare(
                        document.clone(),
                        local.clone(),
                        state.join("assets"),
                        endpoint(),
                        inventory,
                        baseline,
                    )
                    .unwrap();
                let plan = loop {
                    if let Some(plan) = worker.poll() {
                        break plan.unwrap();
                    }
                    assert!(Instant::now() < until, "map did not finish");
                    thread::sleep(Duration::from_millis(1));
                };
                if plan.changed {
                    persist(state, profile, &plan).unwrap();
                    applied.push(started.elapsed());
                    document = plan.document;
                    local = plan.local;
                }
                last_issues = plan.issues;
            };
            collect("Surplife E1");
            let mut lcd = Discovery::default();
            if with_outputs {
                lcd.lcd_paths
                    .push(r"\\?\hid#vid_264a&pid_233c&mi_01#stand#{synthetic-interface}".into());
            }
            send_lcd.send(lcd).unwrap();
            collect("TT LCD");
            let mut rgb = Discovery::default();
            if with_outputs {
                rgb.controllers.push(controller("Late keyboard"));
            }
            send_rgb.send(rgb).unwrap();
            collect("OpenRGB");
            assert!(worker.is_idle());
            assert_eq!(last_issues, ["Surplife E1: fixture: radio unavailable"]);
            assert_eq!(
                Document::load(profile)
                    .unwrap()
                    .lighting
                    .setup
                    .devices
                    .len(),
                if with_outputs { 2 } else { 0 }
            );
            (plans, applied, started.elapsed())
        }

        let (_fixture, profile, state, _) = super::super::installed::tests::fresh_profile();
        let empty: Vec<_> = (0..3).map(|_| run(&profile, &state, false)).collect();
        let late = run(&profile, &state, true);
        println!("Three empty scans (plans, applications, elapsed): {empty:?}");
        println!("First LCD and late OpenRGB (plans, apply times, elapsed): {late:?}");
        assert!(
            empty
                .iter()
                .all(|(plans, applied, _)| *plans == 1 && applied.is_empty())
        );
        assert_eq!((late.0, late.1.len()), (2, 2));
    }

    #[test]
    fn progressive_inventory_waits_for_the_map_already_being_built() {
        let (document, local) = empty();
        let initial = Discovery {
            ble_pixels: vec![(0x1122_3344_5501, 3)],
            ..Default::default()
        };
        let first = assemble(document, local, endpoint(), initial.clone(), || {
            panic!("the BLE fixture must not create LCD media")
        })
        .unwrap();
        let first_device = first.document.lighting.setup.devices[0].clone();
        let (release, hold) = std::sync::mpsc::channel();
        let task = Task {
            cancel: Cancellation::default(),
            thread: thread::spawn(move || {
                hold.recv().map_err(|error| error.to_string())?;
                Ok(first)
            }),
        };
        let mut scan = Scan {
            inventory: initial,
            ..Scan::new(Cancellation::default(), true)
        };
        scan.spawn("OpenRGB", || {
            Ok(Discovery {
                controllers: vec![controller("Keyboard")],
                ..Default::default()
            })
        });
        let until = Instant::now() + Duration::from_secs(5);
        while !scan.probes[0].1.is_finished() {
            assert!(Instant::now() < until, "late probe did not finish");
            thread::sleep(Duration::from_millis(5));
        }
        let mut worker = Worker {
            scan: Some(scan),
            task: Some(task),
        };
        assert!(worker.poll().is_none());
        assert!(
            worker.poll_inventory().is_none(),
            "worker delivered a new inventory while its first map was pending"
        );

        release.send(()).unwrap();
        let first = loop {
            if let Some(first) = worker.poll() {
                break first.unwrap();
            }
            assert!(Instant::now() < until, "first map did not finish");
            thread::sleep(Duration::from_millis(5));
        };
        let inventory = worker.poll_inventory().expect("late inventory was lost");
        let complete = assemble(first.document, first.local, endpoint(), inventory, || {
            panic!("the BLE/OpenRGB fixture must not create LCD media")
        })
        .unwrap();
        assert_eq!(complete.document.lighting.setup.devices.len(), 2);
        assert!(
            complete
                .document
                .lighting
                .setup
                .devices
                .contains(&first_device)
        );
        assert!(worker.is_idle());
        assert!(worker.poll_inventory().is_none());
    }

    #[test]
    fn first_run_matrix_maps_only_available_local_devices() {
        use devices::Driver::{OpenRgb, SurplifeE1Pixels, TtLcd};

        let address = 0x1234_5678_9abc;
        let path = r"\\?\hid#vid_264a&pid_233c&mi_01#stand#{synthetic-interface}";
        let keyboard = controller("Keyboard");
        let asset = AssetId::try_from("0".repeat(64)).unwrap();
        for (case, drivers, rgb_failed) in [
            ("no devices", vec![], false),
            ("only BLE", vec![SurplifeE1Pixels], false),
            ("only LCD", vec![TtLcd], false),
            ("only OpenRGB", vec![OpenRgb], false),
            ("BLE and LCD", vec![SurplifeE1Pixels, TtLcd], false),
            ("OpenRGB and BLE", vec![OpenRgb, SurplifeE1Pixels], false),
            ("OpenRGB and LCD", vec![OpenRgb, TtLcd], false),
            (
                "BLE and LCD with failed OpenRGB",
                vec![SurplifeE1Pixels, TtLcd],
                true,
            ),
            (
                "all local families",
                vec![OpenRgb, SurplifeE1Pixels, TtLcd],
                false,
            ),
        ] {
            let (document, local) = empty();
            let (rgb_found, lcd_found, ble_found) = (
                drivers.contains(&OpenRgb),
                drivers.contains(&TtLcd),
                drivers.contains(&SurplifeE1Pixels),
            );
            let inventory = scan_fixture(
                true,
                if rgb_failed {
                    Err("fixture backend unavailable".into())
                } else {
                    Ok(Discovery {
                        controllers: rgb_found.then(|| keyboard.clone()).into_iter().collect(),
                        ..Default::default()
                    })
                },
                Ok(Discovery {
                    lcd_paths: lcd_found.then(|| path.to_owned()).into_iter().collect(),
                    ..Default::default()
                }),
                Ok(Discovery {
                    ble_pixels: ble_found.then_some((address, 3)).into_iter().collect(),
                    ..Default::default()
                }),
            );
            let mut media_requests = 0;
            let plan = assemble(document.clone(), local, endpoint(), inventory, || {
                media_requests += 1;
                Ok(asset.clone())
            })
            .unwrap_or_else(|error| panic!("{case}: {error}"));
            let lighting = &plan.document.lighting;
            assert_eq!(plan.changed, !drivers.is_empty(), "{case}");
            assert_eq!(lighting.setup.devices.len(), drivers.len(), "{case}");
            assert_eq!(plan.local.devices.len(), drivers.len(), "{case}");
            assert_eq!(plan.issues.len(), usize::from(rgb_failed), "{case}");
            if rgb_failed {
                assert_eq!(plan.issues[0], "OpenRGB: fixture backend unavailable");
            }
            assert_eq!(media_requests, usize::from(lcd_found), "{case}");
            assert_eq!(plan.document.lcd.len(), usize::from(lcd_found), "{case}");
            assert_eq!(lighting.scene, document.lighting.scene, "{case}");
            if drivers.is_empty() {
                assert_eq!(plan.document, document);
                let outputs = plan
                    .local
                    .prepare(&plan.document, &std::env::temp_dir())
                    .unwrap();
                assert!(outputs.rgb.is_empty() && outputs.lcd.is_empty());
                assert!(outputs.capture.is_none());
            }
            assert_eq!(
                lighting.setup.canvas.points.len(),
                3 * (usize::from(rgb_found) + usize::from(ble_found)),
                "{case}"
            );
            for (device, driver) in lighting.setup.devices.iter().zip(drivers) {
                assert!(device.enabled, "{case}");
                assert_eq!(device.driver, driver, "{case}");
                let expected_binding = match driver {
                    OpenRgb => Binding::OpenRgb {
                        endpoint: endpoint(),
                        identity: devices::openrgb::identity(&keyboard),
                        topology: devices::openrgb::topology(&keyboard),
                    },
                    SurplifeE1Pixels => Binding::Ble { address },
                    TtLcd => Binding::Hid { path: path.into() },
                    _ => unreachable!(),
                };
                assert_eq!(plan.local.devices[&device.id], expected_binding, "{case}");
                let group = if driver == SurplifeE1Pixels {
                    &lighting.groups.door
                } else {
                    &lighting.groups.pc
                };
                assert!(group.contains(&device.id), "{case}");
            }
        }
    }

    #[test]
    fn absent_and_failed_local_probes_preserve_saved_network_devices() {
        use crate::schedule::Target;

        let (mut document, mut local) = empty();
        let ha_endpoint = "http://ha.example.test:8123";
        for (preset, id, enabled, x, binding) in [
            (
                "home-assistant-light",
                "saved-ha",
                true,
                7,
                Binding::HomeAssistant {
                    endpoint: ha_endpoint.into(),
                    entity: "light.office".into(),
                    credential_id: devices::home_assistant::credential_id(ha_endpoint).unwrap(),
                },
            ),
            (
                "wled-ddp",
                "saved-wled",
                false,
                25,
                Binding::WledDdp {
                    endpoint: "192.0.2.10:4048".parse().unwrap(),
                    controller: None,
                },
            ),
        ] {
            let mut device = device_setup::preset(preset)
                .unwrap()
                .device_with_leds(id, 1)
                .unwrap();
            device.label = format!("Fixture {id}");
            device.enabled = enabled;
            document = device_setup::add(
                &document,
                device,
                Target::Pc,
                Some(device_setup::Layout::Line {
                    x0: x,
                    y0: 4,
                    x1: x,
                    y1: 4,
                }),
            )
            .unwrap();
            local.devices.insert(id.into(), binding);
        }

        let original_local = serde_json::to_value(&local).unwrap();
        for openrgb in [Ok(Discovery::default()), Err("fixture SDK failed".into())] {
            let failed = openrgb.is_err();
            let inventory = scan_fixture(
                false,
                openrgb,
                Ok(Discovery::default()),
                Ok(Discovery::default()),
            );
            let plan = assemble(
                document.clone(),
                local.clone(),
                endpoint(),
                inventory,
                || unreachable!("no LCD was discovered"),
            )
            .unwrap();
            assert!(!plan.changed);
            assert_eq!(plan.issues.len(), usize::from(failed));
            assert_eq!(plan.document, document);
            assert_eq!(serde_json::to_value(plan.local).unwrap(), original_local);
        }
    }

    #[test]
    fn clean_scan_builds_lcd_and_ble_map_before_openrgb_is_available() {
        let (_fixture, path, state, _) = super::super::installed::tests::fresh_profile();
        let mut document = Document::load(&path).unwrap();
        let mut local = Local::read(&state.join(LOCAL_NAME), &document).unwrap();
        let asset_root = state.join("assets");
        let (release, waiting) = std::sync::mpsc::channel();
        let address = 0x1234_5678_9abc;
        let mut scan = Scan::new(Cancellation::default(), true);
        scan.spawn("OpenRGB", move || {
            waiting.recv().map_err(|error| error.to_string())?;
            Ok(Discovery {
                controllers: vec![controller("Keyboard")],
                ..Default::default()
            })
        });
        scan.spawn("TT LCD", || {
            Ok(Discovery {
                lcd_paths: vec![
                    r"\\?\hid#vid_264a&pid_233c&mi_01#stand#{synthetic-interface}".into(),
                ],
                ..Default::default()
            })
        });
        scan.spawn("Surplife E1", move || {
            Ok(Discovery {
                ble_pixels: vec![(address, 3)],
                ..Default::default()
            })
        });
        let mut worker = Worker {
            scan: Some(scan),
            task: None,
        };
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut apply_inventory = |worker: &mut Worker| {
            let inventory = loop {
                if let Some(inventory) = worker.poll_inventory() {
                    break inventory;
                }
                assert!(
                    Instant::now() < deadline,
                    "fixture inventory did not arrive"
                );
                thread::sleep(Duration::from_millis(5));
            };
            let before = baseline(&state, &path, &document, &local).unwrap();
            worker
                .prepare(
                    document.clone(),
                    local.clone(),
                    asset_root.clone(),
                    endpoint(),
                    inventory,
                    before,
                )
                .unwrap();
            let plan = loop {
                if let Some(plan) = worker.poll() {
                    break plan.unwrap();
                }
                assert!(Instant::now() < deadline, "fixture map did not finish");
                thread::sleep(Duration::from_millis(5));
            };
            assert!(plan.changed);
            persist(&state, &path, &plan).unwrap();
            document = Document::load(&path).unwrap();
            local = Local::read(&state.join(LOCAL_NAME), &document).unwrap();
            assert_eq!(document, plan.document);
            document.clone()
        };
        let before_rgb = loop {
            let map = apply_inventory(&mut worker);
            assert!(!worker.is_idle());
            if map.lighting.setup.devices.len() == 2 {
                break map;
            }
        };
        assert_eq!(before_rgb.lcd.len(), 1);
        assert_eq!(before_rgb.lighting.setup.canvas.points.len(), 3);
        release.send(()).unwrap();
        let complete = apply_inventory(&mut worker);
        assert!(worker.is_idle());
        assert_eq!(complete.lighting.setup.devices.len(), 3);
        assert_eq!(complete.lighting.setup.canvas.points.len(), 6);
        assert_eq!(complete.lcd, before_rgb.lcd);
        assert_eq!(complete.lighting.scene, before_rgb.lighting.scene);
        assert!(
            complete
                .lighting
                .setup
                .canvas
                .points
                .starts_with(&before_rgb.lighting.setup.canvas.points)
        );
    }

    #[test]
    fn progressively_discovered_hid_route_keeps_its_first_verified_owner() {
        let path = r"\\?\hid#vid_264a&pid_233c&mi_01#stand#{synthetic-interface}".to_owned();
        let mut rgb = controller("Keyboard");
        rgb.location = format!("HID: {path}");
        let (document, local) = empty();
        let first = assemble(
            document,
            local,
            endpoint(),
            Discovery {
                controllers: vec![rgb.clone()],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        assert!(first.changed && first.local.devices.len() == 1);
        let second = assemble(
            first.document.clone(),
            first.local,
            endpoint(),
            Discovery {
                controllers: vec![rgb],
                lcd_paths: vec![path],
                ..Default::default()
            },
            || panic!("an owned HID endpoint must not create a second output"),
        )
        .unwrap();
        assert!(!second.changed);
        assert_eq!(second.document, first.document);
    }

    struct SavedFixture {
        root: PathBuf,
        state: PathBuf,
        profile: PathBuf,
    }

    impl SavedFixture {
        fn new() -> (Self, Plan) {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "prismestra-first-run-transaction-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let state = root.join("state");
            fs::create_dir(&root).unwrap();
            fs::create_dir(&state).unwrap();
            let profile = root.join("profile.json");
            let (document, local) = empty();
            document.save(&profile).unwrap();
            fs::write(
                state.join(LOCAL_NAME),
                serde_json::to_vec_pretty(&local).unwrap(),
            )
            .unwrap();
            let plan = Self::plan(&state, &profile);
            (
                Self {
                    root,
                    state,
                    profile,
                },
                plan,
            )
        }

        fn plan(state: &Path, profile: &Path) -> Plan {
            let document = Document::load(profile).unwrap();
            let local = Local::read(&state.join(LOCAL_NAME), &document).unwrap();
            let baseline = baseline(state, profile, &document, &local).unwrap();
            let mut plan = assemble(
                document,
                local,
                endpoint(),
                Discovery {
                    controllers: vec![controller("controller")],
                    ..Default::default()
                },
                || unreachable!(),
            )
            .unwrap();
            plan.baseline = Some(baseline);
            plan
        }

        fn interrupt_before_profile(&self, plan: &Plan) {
            use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
            let reader = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&self.profile)
                .unwrap();
            assert!(persist(&self.state, &self.profile, plan).is_err());
            drop(reader);
            assert!(self.state.join(JOURNAL_NAME).is_file());
        }
    }

    impl Drop for SavedFixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.profile);
            for name in [LOCAL_NAME, JOURNAL_NAME, ".first-run-transaction.lock"] {
                let _ = fs::remove_file(self.state.join(name));
            }
            for dir in [&self.state, &self.root] {
                if let Ok(entries) = fs::read_dir(dir) {
                    for entry in entries.flatten().filter(|entry| {
                        let name = entry.file_name();
                        let name = name.to_string_lossy();
                        name.starts_with(".first-run-transaction.conflict-")
                            || name.starts_with("profile.json.first-run-")
                            || name.starts_with("lighting-local.json.first-run-")
                    }) {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
            let _ = fs::remove_dir(&self.state);
            let _ = fs::remove_dir(&self.root);
        }
    }

    #[test]
    fn incomplete_pair_recovers_and_never_overwrites_an_external_edit() {
        for change_profile in [false, true] {
            let (fixture, plan) = SavedFixture::new();
            let before = fs::read(&fixture.profile).unwrap();
            let local_path = fixture.state.join(LOCAL_NAME);
            let original_local = fs::read(&local_path).unwrap();
            // A real Windows reader denies replacement while allowing the
            // preimage check. This interrupts the second atomic write.
            fixture.interrupt_before_profile(&plan);
            let journal = fixture.state.join(JOURNAL_NAME);
            assert!(journal.is_file());
            let journal_bytes = fs::read(&journal).unwrap();
            assert_eq!(fs::read(&fixture.profile).unwrap(), before);
            let written_local = fs::read(&local_path).unwrap();
            assert_eq!(
                written_local,
                serde_json::to_vec_pretty(&plan.local).unwrap()
            );

            if change_profile {
                let mut edited = Document::load(&fixture.profile).unwrap();
                edited.lighting.scene.brightness = 84;
                let user_edit = edited.encode().unwrap();
                fs::write(&fixture.profile, &user_edit).unwrap();
                assert!(Local::read(&local_path, &edited).is_err());
                recover(&fixture.state, &fixture.profile).unwrap();
                assert_eq!(fs::read(&fixture.profile).unwrap(), user_edit);
                assert_eq!(fs::read(&local_path).unwrap(), original_local);
                Local::read(&local_path, &edited).unwrap();
                assert!(!journal.exists());
                let record = fs::read_dir(&fixture.state)
                    .unwrap()
                    .flatten()
                    .find(|entry| {
                        entry
                            .file_name()
                            .to_string_lossy()
                            .starts_with(".first-run-transaction.conflict-")
                    })
                    .unwrap();
                assert_eq!(fs::read(record.path()).unwrap(), journal_bytes);
                recover(&fixture.state, &fixture.profile).unwrap();
                assert_eq!(fs::read(&local_path).unwrap(), original_local);
            } else {
                recover(&fixture.state, &fixture.profile).unwrap();
                assert_eq!(Document::load(&fixture.profile).unwrap(), plan.document);
                assert_eq!(fs::read(&local_path).unwrap(), written_local);
                assert!(!journal.exists());
            }
        }
    }

    #[test]
    fn external_editor_claiming_vacant_name_keeps_its_file_and_both_proposals() {
        let (fixture, plan) = SavedFixture::new();
        let original = fs::read(&fixture.profile).unwrap();
        let mut user_edit = original.clone();
        user_edit.push(b'\n');
        fixture.interrupt_before_profile(&plan);
        let paths = Paths::checked(&fixture.state, &fixture.profile).unwrap();
        let journal = fs::read(&paths.journal).unwrap();
        let transaction = parse_transaction(&journal).unwrap();
        let writes = publications(&paths, &transaction, &journal);

        // The competing editor creates a real file after the old profile has
        // moved and before the validated proposal claims the active name.
        assert_eq!(
            writes[1]
                .publish(|| {
                    assert!(!paths.profile.exists());
                    crate::storage::atomic_write(
                        &paths.profile,
                        &user_edit,
                        super::super::document::MAX_BYTES,
                    )
                    .unwrap();
                    Ok(())
                })
                .unwrap_err(),
            conflict()
        );
        recover(&fixture.state, &fixture.profile).unwrap();
        assert_eq!(fs::read(&paths.profile).unwrap(), user_edit);
        assert_eq!(fs::read(&writes[1].previous).unwrap(), original);
        assert_eq!(fs::read(&writes[1].staged).unwrap(), writes[1].bytes);
        assert_eq!(fs::read(&writes[0].staged).unwrap(), writes[0].bytes);
        assert!(!paths.journal.exists());
        let current = Document::load(&paths.profile).unwrap();
        Local::read(&paths.local, &current).unwrap();
    }

    #[test]
    fn recovery_defers_while_an_editor_keeps_a_readable_profile_busy() {
        let (fixture, plan) = SavedFixture::new();
        fixture.interrupt_before_profile(&plan);
        let paths = Paths::checked(&fixture.state, &fixture.profile).unwrap();
        let journal = fs::read(&paths.journal).unwrap();
        let original = Document::load(&paths.profile).unwrap();
        let reader = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&paths.profile)
            .unwrap();
        recover(&fixture.state, &fixture.profile).unwrap();
        assert_eq!(Document::load(&paths.profile).unwrap(), original);
        assert_eq!(fs::read(&paths.journal).unwrap(), journal);
        drop(reader);
        recover(&fixture.state, &fixture.profile).unwrap();
        assert_eq!(Document::load(&paths.profile).unwrap(), plan.document);
        assert!(!paths.journal.exists());
    }

    #[test]
    fn installed_bootstrap_passes_a_conflicting_profile_to_editor_without_activation() {
        let (fixture, profile, state, preview_args) =
            super::super::installed::tests::fresh_profile();
        let original = fs::read(&profile).unwrap();
        let plan = SavedFixture::plan(&state, &profile);
        let reader = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&profile)
            .unwrap();
        assert_eq!(persist(&state, &profile, &plan).unwrap_err(), BUSY);
        let local = state.join(LOCAL_NAME);
        let journal = state.join(JOURNAL_NAME);
        let tentative = fs::read(&local).unwrap();

        // The real installed bootstrap passes the document only. Native
        // activation is deferred even if the private draft is still busy.
        assert_eq!(fixture.reopen_profile().unwrap(), preview_args);
        assert!(
            !preview_args
                .iter()
                .any(|arg| arg == "--start-connected" || arg == "--native-lighting")
        );
        assert!(journal.is_file());
        assert!(recovery_is_pending(&state));
        assert_eq!(fs::read(&profile).unwrap(), original);
        drop(reader);
        // The prior bindings can no longer be identified by their exact
        // transaction hash. Leave both active files available for repair.
        let paths = Paths::checked(&state, &profile).unwrap();
        let record = fs::read(&journal).unwrap();
        let transaction = parse_transaction(&record).unwrap();
        let writes = publications(&paths, &transaction, &record);
        let mut ambiguous = fs::read(&writes[0].previous).unwrap();
        ambiguous.push(b'\n');
        fs::write(&writes[0].previous, &ambiguous).unwrap();
        let mut external = Document::load(&profile).unwrap();
        external.lighting.scene.brightness = 84;
        external.save(&profile).unwrap();

        assert_eq!(fixture.reopen_profile().unwrap(), preview_args);
        assert!(!journal.exists());
        assert!(!recovery_is_pending(&state));
        assert_eq!(Document::load(&profile).unwrap(), external);
        assert_eq!(fs::read(&local).unwrap(), tentative);
        assert_eq!(fs::read(&writes[0].previous).unwrap(), ambiguous);
        assert!(Local::read(&local, &external).is_err());
        assert!(Local::read_draft(&local, &external).is_ok());
    }

    #[test]
    fn recovery_finishes_a_vacancy_but_respects_a_later_deletion() {
        for deleted_after_publish in [false, true] {
            let (fixture, plan) = SavedFixture::new();
            fixture.interrupt_before_profile(&plan);
            let paths = Paths::checked(&fixture.state, &fixture.profile).unwrap();
            let journal = fs::read(&paths.journal).unwrap();
            let transaction = parse_transaction(&journal).unwrap();
            let writes = publications(&paths, &transaction, &journal);
            if deleted_after_publish {
                drop(writes[1].publish(|| Ok(())).unwrap());
                fs::remove_file(&paths.profile).unwrap();
            } else {
                // Drop the handles and leave the on-disk state that a process
                // interruption at this step would leave behind.
                let interruption = "interrupt before publication".to_owned();
                assert_eq!(
                    writes[1].publish(|| Err(interruption.clone())).unwrap_err(),
                    interruption
                );
                assert!(writes[1].staged.is_file());
            }
            assert!(!paths.profile.exists());
            recover(&fixture.state, &fixture.profile).unwrap();
            assert!(!paths.journal.exists());
            if deleted_after_publish {
                assert!(!paths.profile.exists());
                assert!(writes[1].previous.is_file());
            } else {
                assert_eq!(Document::load(&paths.profile).unwrap(), plan.document);
                assert!(!writes[1].previous.exists());
            }
        }
    }

    #[test]
    fn recovery_respects_an_editor_reinstating_the_original_bytes() {
        let (fixture, plan) = SavedFixture::new();
        let original = fs::read(&fixture.profile).unwrap();
        fixture.interrupt_before_profile(&plan);
        let paths = Paths::checked(&fixture.state, &fixture.profile).unwrap();
        let journal = fs::read(&paths.journal).unwrap();
        let transaction = parse_transaction(&journal).unwrap();
        let writes = publications(&paths, &transaction, &journal);
        drop(writes[1].publish(|| Ok(())).unwrap());
        fs::write(&paths.profile, &original).unwrap();
        recover(&fixture.state, &fixture.profile).unwrap();
        assert_eq!(fs::read(&paths.profile).unwrap(), original);
        assert!(!writes[1].staged.exists());
        assert!(!paths.journal.exists());
    }

    #[test]
    fn recovery_accepts_an_interrupted_version_one_journal() {
        let (fixture, plan) = SavedFixture::new();
        let paths = Paths::checked(&fixture.state, &fixture.profile).unwrap();
        let document = String::from_utf8(plan.document.encode().unwrap()).unwrap();
        let local = serde_json::to_string_pretty(&plan.local).unwrap();
        let transaction = Transaction {
            version: 1,
            nonce: None,
            before: plan.baseline.unwrap(),
            after: hashes(document.as_bytes(), local.as_bytes()),
            document,
            local,
        };
        fs::write(&paths.journal, serde_json::to_vec(&transaction).unwrap()).unwrap();
        fs::write(&paths.local, transaction.local).unwrap();
        recover(&fixture.state, &fixture.profile).unwrap();
        assert_eq!(Document::load(&paths.profile).unwrap(), plan.document);
        assert!(!paths.journal.exists());
    }

    #[test]
    fn preimage_change_prevents_any_publication_or_target_replacement() {
        let (fixture, plan) = SavedFixture::new();
        let profile = fs::read(&fixture.profile).unwrap();
        let local = fixture.state.join(LOCAL_NAME);
        let mut user_edit = fs::read(&local).unwrap();
        user_edit.push(b'\n');
        fs::write(&local, &user_edit).unwrap();
        assert!(persist(&fixture.state, &fixture.profile, &plan).is_err());
        assert_eq!(fs::read(&fixture.profile).unwrap(), profile);
        assert_eq!(fs::read(&local).unwrap(), user_edit);
        assert!(!fixture.state.join(JOURNAL_NAME).exists());
    }

    #[test]
    fn installed_save_validates_the_pair_and_advances_its_baseline() {
        let (fixture, plan) = SavedFixture::new();
        let paths = Paths::checked(&fixture.state, &fixture.profile).unwrap();
        let before = plan.baseline.as_ref().unwrap();
        let original = Document::load(&paths.profile).unwrap();
        let save = |before, document, local| {
            persist_pair(&paths.state, &paths.profile, before, document, local)
        };
        assert!(save(before, &original, &plan.local).is_err());
        assert_eq!(&paths.hashes().unwrap(), before);
        assert!(!paths.has_journal().unwrap());

        let saved = save(before, &plan.document, &plan.local).unwrap();
        assert_eq!(paths.hashes().unwrap(), saved);
        assert_ne!(&saved, before);

        let mut edited_local = plan.local.clone();
        edited_local.door_brightness = 42;
        assert_eq!(
            save(before, &plan.document, &edited_local).unwrap_err(),
            conflict()
        );
        assert_eq!(paths.hashes().unwrap(), saved);
        assert!(!paths.has_journal().unwrap());

        let saved_again = save(&saved, &plan.document, &edited_local).unwrap();
        assert_ne!(saved_again, saved);
        assert_eq!(paths.hashes().unwrap(), saved_again);
        let document = Document::load(&paths.profile).unwrap();
        let local = Local::read(&paths.local, &document).unwrap();
        assert_eq!(document, plan.document);
        assert_eq!(local.door_brightness, edited_local.door_brightness);
    }

    #[test]
    fn repair_requires_an_exact_snapshot_of_the_invalid_bindings() {
        let (fixture, plan) = SavedFixture::new();
        let paths = Paths::checked(&fixture.state, &fixture.profile).unwrap();
        let (document, local) = empty();
        fs::write(&paths.local, b"{").unwrap();
        assert!(baseline(&paths.state, &paths.profile, &document, &local).is_err());
        assert!(baseline_for_repair(&paths.state, &paths.profile, &plan.document).is_err());
        let before = baseline_for_repair(&paths.state, &paths.profile, &document).unwrap();
        assert_eq!(fs::read(&paths.local).unwrap(), b"{");
        assert!(!paths.has_journal().unwrap());

        fs::write(&paths.local, b"[").unwrap();
        let save = |before| {
            persist_pair(
                &paths.state,
                &paths.profile,
                before,
                &plan.document,
                &plan.local,
            )
        };
        assert_eq!(save(&before).unwrap_err(), conflict());
        assert_eq!(fs::read(&paths.local).unwrap(), b"[");
        assert!(!paths.has_journal().unwrap());

        let before = baseline_for_repair(&paths.state, &paths.profile, &document).unwrap();
        save(&before).unwrap();
        let document = Document::load(&paths.profile).unwrap();
        Local::read(&paths.local, &document).unwrap();
        assert_eq!(document, plan.document);
    }

    #[test]
    fn installed_save_blocks_while_its_recovery_record_is_pending() {
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

        for interrupt_local in [true, false] {
            let (fixture, plan) = SavedFixture::new();
            let paths = Paths::checked(&fixture.state, &fixture.profile).unwrap();
            let before = plan.baseline.as_ref().unwrap();
            let reader = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(if interrupt_local {
                    &paths.local
                } else {
                    &paths.profile
                })
                .unwrap();
            assert_eq!(
                persist_pair(
                    &paths.state,
                    &paths.profile,
                    before,
                    &plan.document,
                    &plan.local
                )
                .unwrap_err(),
                BUSY
            );
            drop(reader);
            let interrupted = paths.hashes().unwrap();
            assert_eq!(&interrupted.document, &before.document);
            assert_eq!(interrupted.local == before.local, interrupt_local);

            let record = fs::read(&paths.journal).unwrap();
            let mut other_local = plan.local.clone();
            other_local.door_brightness = 42;
            assert_eq!(
                persist_pair(
                    &paths.state,
                    &paths.profile,
                    before,
                    &plan.document,
                    &other_local
                )
                .unwrap_err(),
                PENDING
            );
            assert_eq!(fs::read(&paths.journal).unwrap(), record);
            assert_eq!(paths.hashes().unwrap(), interrupted);

            recover(&fixture.state, &fixture.profile).unwrap();
            assert!(!paths.has_journal().unwrap());
            let document = Document::load(&paths.profile).unwrap();
            let local = Local::read(&paths.local, &document).unwrap();
            assert_eq!(document, plan.document);
            assert_eq!(local.door_brightness, plan.local.door_brightness);
        }
    }

    #[test]
    fn empty_installed_profile_reaches_first_sdk6_frame_and_saves_map() {
        use crate::app::runtime::{OpenRgbRetryStatus, OutputActivity};
        use crate::app::{installed, managed_backend, runtime::Runtime};
        use crate::runtime::output::{Lease, Phase};
        use crate::ui::windows::device_activity_for;
        use std::net::UdpSocket;

        let (_fixture, profile, state, _) = installed::tests::fresh_profile();
        let document = Document::load(&profile).unwrap();
        let local = Local::read(&state.join(LOCAL_NAME), &document).unwrap();
        assert!(document.lighting.setup.devices.is_empty());
        assert!(document.lighting.setup.canvas.points.is_empty());
        assert!(local.devices.is_empty());
        let before = baseline(&state, &profile, &document, &local).unwrap();

        let peer = openrgb_peer::Peer::new(false);
        let managed = managed_backend::Config::read_optional(&state)
            .unwrap()
            .unwrap();
        // The test route must never match the bundled backend or start its helper.
        assert_ne!(peer.endpoint, managed.endpoint());
        let target = device_setup::preset("openrgb-controller")
            .unwrap()
            .device("rgb-search")
            .unwrap();
        let inventory =
            openrgb_factory(peer.endpoint)(Target::Device(target), Cancellation::default())
                .unwrap();
        assert_eq!(inventory.candidates.len(), 1);
        assert!(
            peer.calls
                .lock()
                .unwrap()
                .iter()
                .all(|call| !matches!(call.1, 1050 | 1101)),
            "discovery must leave output untouched"
        );
        let mut plan = assemble(
            document.clone(),
            local,
            peer.endpoint,
            Discovery {
                controllers: inventory
                    .candidates
                    .into_iter()
                    .map(|candidate| candidate.controller.unwrap())
                    .collect(),
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        plan.baseline = Some(before);
        assert!(plan.changed);
        assert_eq!(plan.document.lighting.setup.devices.len(), 1);
        assert_eq!(plan.document.lighting.setup.canvas.points.len(), 2);
        assert_eq!(plan.local.devices.len(), 1);
        let rgb_id = plan.document.lighting.setup.devices[0].id.clone();
        let wled = UdpSocket::bind("127.0.0.1:0").unwrap();
        wled.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let setup = &mut plan.document.lighting.setup;
        setup.devices.push(Device {
            id: "wled".into(),
            label: "Explicitly selected loopback WLED".into(),
            driver: devices::Driver::WledDdp,
            leds: 1,
            ..setup.devices[0].clone()
        });
        setup.canvas.points.push(Point {
            device: "wled".into(),
            led: 0,
            x: 0,
            y: setup.canvas.height,
        });
        setup.canvas.height += 1;
        plan.document.lighting.groups.pc.push("wled".into());
        plan.local.devices.insert(
            "wled".into(),
            Binding::WledDdp {
                endpoint: wled.local_addr().unwrap(),
                controller: None,
            },
        );

        let mut runtime = Runtime::new(document, None).unwrap();
        let outputs = plan
            .local
            .prepare(&plan.document, &state.join("assets"))
            .unwrap();
        let rgb_keys = outputs
            .rgb
            .iter()
            .find(|(id, _, _)| id == &rgb_id)
            .unwrap()
            .1
            .clone();
        let revision = runtime
            .request_startup_outputs_for(&state, None, &plan.local, plan.document.clone(), outputs)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            runtime
                .tick(crate::clock::monotonic_us(), 1_700_000_000)
                .unwrap();
            if peer.calls.lock().unwrap().iter().any(|call| call.1 == 1050) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "no SDK6 frame reached the receiver"
            );
            thread::sleep(Duration::from_millis(5));
        }
        {
            let calls = peer.calls.lock().unwrap();
            let mut writes = calls.iter().filter(|call| matches!(call.1, 1050 | 1101));
            // Discovery reports ID 7, then the first output session reports ID 8.
            let direct = writes.next().unwrap();
            assert_eq!((direct.0, direct.1), (8, 1101));
            let frame = writes.next().unwrap();
            assert_eq!((frame.0, frame.1), (8, 1050));
            assert_eq!(frame.2.len(), 14);
            assert_eq!(&frame.2[..6], &[14, 0, 0, 0, 2, 0]);
            assert!(
                frame.2[6..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|color| color[..3] != [0, 0, 0])
            );
        }
        assert_eq!(runtime.output_revision(), revision);
        assert_eq!(runtime.document(), &plan.document);
        persist(&state, &profile, &plan).unwrap();
        let reloaded = Document::load(&profile).unwrap();
        let local = Local::read(&state.join(LOCAL_NAME), &reloaded).unwrap();
        assert_eq!(reloaded, plan.document);
        assert_eq!(
            serde_json::to_value(&local).unwrap(),
            serde_json::to_value(&plan.local).unwrap()
        );
        let mut datagram = [0; 64];
        assert_eq!(wled.recv(&mut datagram).unwrap(), 13);
        let neighbor = runtime.host().status("wled").unwrap();
        let first = runtime.host().status(&rgb_id).unwrap();
        assert_eq!(first.phase, Phase::Ready);
        assert!(runtime.openrgb_retry_ticket(&rgb_id).is_none());
        let ipc = |runtime: &Runtime| device_activity_for(runtime, true, false, 1);
        assert_eq!(ipc(&runtime)["reasons"], serde_json::json!({}));
        let step = |runtime: &mut Runtime, now| runtime.tick(now, 1_700_000_000).unwrap();
        let wait_until = |runtime: &mut Runtime, now, done: &dyn Fn(&Runtime) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                step(runtime, now);
                if done(runtime) {
                    break;
                }
                assert!(Instant::now() < deadline, "no expected recovery transition");
                thread::sleep(Duration::from_millis(5));
            }
        };
        let mut now = crate::clock::monotonic_us() + 50_000;
        peer.set_paused(true);
        wait_until(&mut runtime, now, &|runtime| {
            runtime.host().status(&rgb_id).unwrap().phase == Phase::Failed
        });
        for delay in [1_000_000, 5_000_000] {
            step(&mut runtime, now);
            let generation = runtime.host().status(&rgb_id).unwrap().generation;
            now += delay;
            wait_until(&mut runtime, now, &|runtime| {
                let state = runtime.host().status(&rgb_id).unwrap();
                state.generation != generation && state.phase == Phase::Failed
            });
        }
        step(&mut runtime, now);
        assert_eq!(ipc(&runtime)["reasons"], serde_json::json!({}));
        let deadline = Instant::now() + Duration::from_secs(5);
        let competing_lease = loop {
            step(&mut runtime, now);
            if let Ok(lease) = Lease::acquire(rgb_keys.clone()) {
                break lease;
            }
            assert!(
                Instant::now() < deadline,
                "failed worker did not release its lease"
            );
            thread::sleep(Duration::from_millis(5));
        };
        assert!(Lease::acquire(rgb_keys).is_err());
        peer.set_paused(false);
        let before_conflict = peer.calls.lock().unwrap().len();
        now += 15_000_000;
        step(&mut runtime, now);
        let rgb = runtime
            .document()
            .lighting
            .setup
            .devices
            .iter()
            .find(|device| device.id == rgb_id)
            .unwrap();
        let activity = runtime.output_activity(rgb);
        assert!(
            matches!(activity,OutputActivity::Unavailable(Some(ref error)) if error.contains("still owned by another output"))
        );
        assert_eq!(peer.calls.lock().unwrap().len(), before_conflict);
        let activity = ipc(&runtime);
        assert_eq!(
            activity["reasons"],
            serde_json::json!({ (rgb_id.clone()): "endpointLeaseBusy" })
        );
        assert_eq!(activity["retryTickets"].as_object().unwrap().len(), 1);
        assert!(activity["retryTickets"][rgb_id.as_str()].is_string());
        assert_eq!(
            device_activity_for(&runtime, false, false, 1)["reasons"],
            serde_json::json!({})
        );
        let ticket = runtime
            .openrgb_retry_ticket(&rgb_id)
            .expect("automatically created binding can retry");
        eprintln!(
            "last automatic attempt blocked by a held external-output lease; SDK commands=0, manual token present"
        );
        drop(competing_lease);
        assert!(runtime.request_openrgb_retry(&rgb_id, ticket));
        assert!(!runtime.request_openrgb_retry(&rgb_id, ticket));
        wait_until(&mut runtime, now + 50_000, &|runtime| {
            runtime.openrgb_retry_status(&rgb_id, ticket) == OpenRgbRetryStatus::Submitted
        });
        let after = runtime.host().status("wled").unwrap();
        assert_eq!(after.generation, neighbor.generation);
        assert!(after.submitted > neighbor.submitted);
        let activity = ipc(&runtime);
        assert_eq!(activity["reasons"], serde_json::json!({}));
        assert_eq!(activity["retryTickets"], serde_json::json!({}));
        assert_eq!(wled.recv(&mut datagram).unwrap(), 13);
        assert_eq!(runtime.output_revision(), revision);
        let calls = peer.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|call| call.1 == 1101).count(), 2);
        drop(calls);
        eprintln!(
            "auto-assigned external OpenRGB: {rgb_id}, first generation {}, retry submitted, WLED generation {} retained, frames {} -> {}",
            first.generation, after.generation, neighbor.submitted, after.submitted
        );
        runtime.stop();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !runtime.drained() {
            assert!(Instant::now() < deadline, "SDK6 output did not drain");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn first_map_drives_software_frames_and_round_trips_through_profile_and_local() {
        use crate::{
            app::runtime::Runtime,
            devices::Driver,
            lighting::color::Rgb,
            runtime::output::{RgbDriver, WriteResult},
        };
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct Sink {
            frames: Arc<AtomicUsize>,
            nonblack: Arc<AtomicUsize>,
        }
        impl RgbDriver for Sink {
            fn protocol(&self) -> Driver {
                Driver::OpenRgb
            }
            fn leds(&self) -> usize {
                3
            }
            fn write(&mut self, colors: &[Rgb], _: &Cancellation) -> Result<WriteResult, String> {
                if colors.len() != self.leds() {
                    return Err("Fixture frame geometry changed.".into());
                }
                if colors.iter().any(|color| *color != Rgb::default()) {
                    self.nonblack.fetch_add(1, Ordering::SeqCst);
                }
                self.frames.fetch_add(1, Ordering::SeqCst);
                Ok(WriteResult::Submitted)
            }
        }

        let (fixture, plan) = SavedFixture::new();
        let mut runtime = Runtime::new(Document::load(&fixture.profile).unwrap(), None).unwrap();
        let mut outputs = plan
            .local
            .prepare(&plan.document, &fixture.state.join("assets"))
            .unwrap();
        assert_eq!(outputs.rgb.len(), 1);
        assert!(outputs.lcd.is_empty() && outputs.capture.is_none());
        assert_eq!(outputs.rgb[0].0, plan.document.lighting.setup.devices[0].id);
        let frames = Arc::new(AtomicUsize::new(0));
        let nonblack = Arc::new(AtomicUsize::new(0));
        let (submitted, colored) = (frames.clone(), nonblack.clone());
        outputs.rgb[0].2 = Arc::new(move |_| {
            Ok(Box::new(Sink {
                frames: submitted.clone(),
                nonblack: colored.clone(),
            }))
        });
        let revision = runtime
            .request_startup_outputs_for(
                &fixture.state,
                None,
                &plan.local,
                plan.document.clone(),
                outputs,
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while frames.load(Ordering::SeqCst) < 3 && Instant::now() < deadline {
            runtime
                .tick(crate::clock::monotonic_us(), 1_700_000_000)
                .unwrap();
            thread::sleep(Duration::from_millis(5));
        }
        assert!(frames.load(Ordering::SeqCst) >= 3);
        assert!(nonblack.load(Ordering::SeqCst) > 0);
        assert_eq!(runtime.output_revision(), revision);
        assert_eq!(runtime.document(), &plan.document);
        assert!(matches!(
            runtime.output_activity(&plan.document.lighting.setup.devices[0]),
            crate::app::runtime::OutputActivity::Sent(frames) if frames > 0
        ));
        persist(&fixture.state, &fixture.profile, &plan).unwrap();
        let reloaded = Document::load(&fixture.profile).unwrap();
        let local = Local::read(&fixture.state.join(LOCAL_NAME), &reloaded).unwrap();
        assert_eq!(reloaded, plan.document);
        assert_eq!(
            serde_json::to_vec(&local).unwrap(),
            serde_json::to_vec(&plan.local).unwrap()
        );
        runtime.stop();
    }

    #[test]
    fn separate_tiles_keep_wire_order_and_reject_ambiguous_or_non_direct_candidates() {
        let (document, local) = empty();
        let mut virtual_device = controller("virtual");
        virtual_device.kind = "Virtual".into();
        let mut basic = controller("basic");
        basic.supports_direct = false;
        let dup = controller("duplicate");
        let plan = assemble(
            document,
            local,
            endpoint(),
            Discovery {
                controllers: vec![
                    controller("first"),
                    controller("second"),
                    dup.clone(),
                    dup,
                    virtual_device,
                    basic,
                ],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        assert!(plan.changed);
        assert_eq!(plan.document.lighting.setup.devices.len(), 2);
        assert_eq!(plan.local.devices.len(), 2);
        assert_eq!(plan.issues.len(), 1);
        for device in &plan.document.lighting.setup.devices {
            assert!(device.enabled);
            let points: Vec<_> = plan
                .document
                .lighting
                .setup
                .canvas
                .points
                .iter()
                .filter(|p| p.device == device.id)
                .collect();
            assert!(points[2].y < points[0].y);
            assert_eq!(points[2].x, points[0].x);
            assert!(points[0].x < points[1].x);
            assert_eq!(points[0].y, points[1].y);
        }
        let points = &plan.document.lighting.setup.canvas.points;
        assert!(points[0..3].iter().all(|p| p.x < 60));
        assert!(points[3..6].iter().all(|p| p.x >= 60));
    }

    #[test]
    fn first_light_preserves_saved_output_and_skips_ambiguous_or_unknown_types() {
        let (document, local) = empty();
        let saved = controller("Fixture");
        let original = assemble(
            document,
            local,
            endpoint(),
            Discovery {
                controllers: vec![saved.clone()],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        assert!(!original.unknown_openrgb_controller);
        let (mut document, local) = (original.document, original.local);
        document.lighting.setup.devices[0].enabled = false;
        let saved_device = document.lighting.setup.devices[0].clone();
        let saved_binding = local.devices[&saved_device.id].clone();
        let saved_points = document.lighting.setup.canvas.points.clone();

        let mut duplicate = saved.clone();
        duplicate.serial = "duplicate".into();
        let mut duplicate_again = duplicate.clone();
        duplicate_again.id += 1;
        let mut independent = saved.clone();
        independent.serial = "independent".into();
        let mut unknown = saved.clone();
        unknown.serial = "unknown".into();
        unknown.kind = "Unknown".into();
        let independent_id = logical_id("auto-rgb", &devices::openrgb::identity(&independent));
        let plan = assemble(
            document,
            local,
            endpoint(),
            Discovery {
                controllers: vec![duplicate, unknown, independent, saved, duplicate_again],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();

        let setup = &plan.document.lighting.setup;
        assert_eq!(setup.devices.len(), 2);
        assert_eq!(setup.devices[0], saved_device);
        assert_eq!(setup.devices[1].id, independent_id);
        assert_eq!(plan.local.devices.len(), 2);
        assert!(plan.local.devices.contains_key(&independent_id));
        assert_eq!(plan.local.devices[&saved_device.id], saved_binding);
        assert!(setup.canvas.points.starts_with(&saved_points));
        assert!(plan.unknown_openrgb_controller);
        assert!(
            plan.issues
                .iter()
                .any(|issue| issue.contains("неоднозначн"))
        );
        assert!(plan.issues.iter().any(|issue| {
            issue.contains("Fixture: OpenRGB не определил тип устройства")
                && issue.contains("«Добавить устройство»")
        }));
    }

    #[test]
    fn physical_identity_from_another_server_preserves_disabled_user_geometry() {
        let (document, local) = empty();
        let original = controller("owned");
        let plan = assemble(
            document,
            local,
            endpoint(),
            Discovery {
                controllers: vec![original.clone()],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        let (mut document, mut local) = (plan.document, plan.local);
        document.lighting.setup.devices[0].enabled = false;
        document.lighting.setup.canvas.points[0].x = 11;
        if let Binding::OpenRgb { endpoint, .. } = local.devices.values_mut().next().unwrap() {
            *endpoint = "192.0.2.10:6742".parse().unwrap();
        }
        let expected_local = serde_json::to_vec(&local).unwrap();
        let mut again = original;
        again.id = 10;
        let plan = assemble(
            document.clone(),
            local,
            endpoint(),
            Discovery {
                controllers: vec![again],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        assert!(!plan.changed);
        assert_eq!(plan.document, document);
        assert_eq!(serde_json::to_vec(&plan.local).unwrap(), expected_local);
        let retained = document.lighting.setup.canvas.points.clone();
        let extended = assemble(
            plan.document,
            plan.local,
            endpoint(),
            Discovery {
                controllers: vec![controller("new")],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        let setup = &extended.document.lighting.setup;
        assert!(extended.changed);
        assert!(!setup.devices[0].enabled);
        assert_eq!(&setup.canvas.points[..retained.len()], retained.as_slice());
        assert!(
            setup.canvas.points[retained.len()..]
                .iter()
                .all(|new| { retained.iter().all(|old| (old.x, old.y) != (new.x, new.y)) })
        );
    }

    #[test]
    fn known_skydimo_com_binding_keeps_ownership_when_openrgb_reports_the_port() {
        let (document, mut local) = empty();
        let mut device = device_setup::preset("SK0410")
            .unwrap()
            .device_with_leds("saved-strip", 3)
            .unwrap();
        device.enabled = true;
        let document = device_setup::add(
            &document,
            device,
            crate::schedule::Target::Pc,
            Some(device_setup::Layout::Line {
                x0: 0,
                y0: 1,
                x1: 9,
                y1: 1,
            }),
        )
        .unwrap();
        local.devices.insert(
            "saved-strip".into(),
            Binding::Serial {
                port: "COM4".into(),
                instance_id: r"USB\VID_1A86&PID_7523\fixture".into(),
                serial: "001122".into(),
            },
        );
        let mut alias = controller("Skydimo");
        alias.location = r"Serial: \\.\com4".into();
        let plan = assemble(
            document.clone(),
            local,
            endpoint(),
            Discovery {
                controllers: vec![alias],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        assert!(!plan.changed);
        assert_eq!(plan.document, document);
        assert!(matches!(
            plan.local.devices["saved-strip"],
            Binding::Serial { .. }
        ));
    }

    fn saved_skydimo_ambient() -> (Document, Local, ControllerInfo) {
        use crate::app::{ambient, ambient_windows};
        use crate::capture::ambient::{Mode, Zone};
        use crate::schedule::Target;

        let (document, mut local) = empty();
        let mut strip = device_setup::preset("SK0132")
            .unwrap()
            .device("ambient-strip")
            .unwrap();
        strip.role = devices::Role::Ambient;
        strip.enabled = false;
        strip.label = "Monitor backlight".into();
        strip.rate_hz = 48;
        let leds = strip.leds;
        let document = device_setup::add(&document, strip, Target::Pc, None).unwrap();
        let mut canvas = device_setup::preset("openrgb-controller")
            .unwrap()
            .device_with_leds("saved-canvas", 2)
            .unwrap();
        canvas.enabled = false;
        let mut document = device_setup::add(
            &document,
            canvas,
            Target::Door,
            Some(device_setup::Layout::Line {
                x0: 2,
                y0: 3,
                x1: 8,
                y1: 3,
            }),
        )
        .unwrap();
        let mut zone = Zone::linear(leds, true, Mode::ScreenCopy).unwrap();
        zone.map.swap(0, 4);
        document.ambient = ambient::Config {
            sources: vec![ambient::Source {
                key: "saved-source".into(),
                rate_hz: 29,
                crop: None,
                stale_after_ms: 700,
            }],
            routes: vec![ambient::Route {
                device: "ambient-strip".into(),
                source: "saved-source".into(),
                scene_edges: false,
                enabled: true,
                zone,
                processing: Default::default(),
                output: Default::default(),
            }],
        };
        document.lighting.setup.devices[0].enabled = true;
        local.devices.insert(
            "ambient-strip".into(),
            Binding::Serial {
                port: "COM4".into(),
                instance_id: r"USB\VID_1A86&PID_7523\fixture".into(),
                serial: "00A1B2".into(),
            },
        );
        local.monitors.monitors.push(ambient_windows::Binding {
            source: "saved-source".into(),
            device_name: r"\\.\DISPLAY2".into(),
            fingerprint: None,
        });
        let mut row = controller("Skydimo SK0132");
        row.vendor = "Skydimo".into();
        row.kind = "ledstrip".into();
        row.location = r"Serial: \\.\com4".into();
        row.serial = "00a1b2".into();
        row.leds = leds;
        row.led_names = (1..=leds)
            .map(|index| format!("Output 1, LED {index}"))
            .collect();
        row.zones[0].name = "Output 1".into();
        row.zones[0].kind = "linear".into();
        row.zones[0].leds = leds;
        row.zones[0].reported_leds = leds;
        row.zones[0].matrix = None;
        (document, local, row)
    }

    #[test]
    fn sdk_owned_skydimo_switches_transport_without_changing_saved_ambient_or_canvas() {
        let (mut expected_document, mut expected_local, row) = saved_skydimo_ambient();
        let plan = assemble(
            expected_document.clone(),
            expected_local.clone(),
            endpoint(),
            Discovery {
                controllers: vec![row.clone()],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        expected_document.lighting.setup.devices[0].driver = devices::Driver::OpenRgb;
        expected_local.devices.insert(
            "ambient-strip".into(),
            Binding::OpenRgb {
                endpoint: endpoint(),
                identity: devices::openrgb::identity(&row),
                topology: devices::openrgb::topology(&row),
            },
        );
        assert!(plan.changed);
        assert!(plan.issues.is_empty());
        assert_eq!(plan.document, expected_document);
        assert_eq!(
            serde_json::to_value(plan.local).unwrap(),
            serde_json::to_value(expected_local).unwrap()
        );
    }

    #[test]
    fn sdk_skydimo_requires_matching_model_serial_count_and_unique_com() {
        let (document, local, row) = saved_skydimo_ambient();
        let mut model = row.clone();
        model.name = "Skydimo SK0133".into();
        let mut count = row.clone();
        count.leds -= 1;
        let mut serial = row.clone();
        serial.serial = "00A1B3".into();
        let mut competing = row.clone();
        competing.name = "Other controller".into();
        for controllers in [vec![model], vec![count], vec![serial], vec![row, competing]] {
            let plan = assemble(
                document.clone(),
                local.clone(),
                endpoint(),
                Discovery {
                    controllers,
                    ..Default::default()
                },
                || unreachable!(),
            )
            .unwrap();
            assert!(!plan.changed);
            assert!(!plan.issues.is_empty());
            assert_eq!(plan.document, document);
            assert_eq!(
                serde_json::to_value(plan.local).unwrap(),
                serde_json::to_value(&local).unwrap()
            );
        }
    }

    #[test]
    fn absent_sdk_controller_and_disabled_skydimo_keep_the_native_binding() {
        let (mut document, local, row) = saved_skydimo_ambient();
        for controllers in [vec![], vec![row]] {
            if !controllers.is_empty() {
                document.lighting.setup.devices[0].enabled = false;
            }
            let plan = assemble(
                document.clone(),
                local.clone(),
                endpoint(),
                Discovery {
                    controllers,
                    ..Default::default()
                },
                || unreachable!(),
            )
            .unwrap();
            assert!(!plan.changed);
            assert!(plan.issues.is_empty());
            assert_eq!(plan.document, document);
            assert_eq!(
                serde_json::to_value(plan.local).unwrap(),
                serde_json::to_value(&local).unwrap()
            );
        }
    }

    #[test]
    fn e1_uses_confirmed_point_counts_and_respects_saved_ble_bindings() {
        let (document, local) = empty();
        let (left, right) = (0x1234_5678_9abc, 0x1234_5678_9abd);
        let plan = assemble(
            document,
            local,
            endpoint(),
            Discovery {
                ble_pixels: vec![(right, 256), (left, 153), (0, 153), (3, 0)],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        assert_eq!(plan.document.lighting.groups.pc.len(), 0);
        assert_eq!(plan.document.lighting.groups.door.len(), 2);
        assert_eq!(plan.issues.len(), 2);
        let mut document = plan.document;
        let local = plan.local;
        let setup = &mut document.lighting.setup;
        assert_eq!(setup.canvas.points.len(), 409);
        assert_eq!(
            setup.devices.iter().map(|d| d.leds).collect::<Vec<_>>(),
            [153, 256]
        );
        for (device, address) in setup.devices.iter().zip([left, right]) {
            assert_eq!(device.driver, devices::Driver::SurplifeE1Pixels);
            assert!(device.enabled);
            assert_eq!(device.rate_hz, 25);
            assert_eq!(local.devices[&device.id], Binding::Ble { address });
            assert_eq!(
                device.id,
                logical_id("auto-ble", &format!("{address:012X}"))
            );
        }
        setup.devices[0].enabled = false;
        let rerun = assemble(
            document.clone(),
            local,
            endpoint(),
            Discovery {
                ble_pixels: vec![(left, 157)],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        assert!(!rerun.changed);
        assert_eq!(rerun.document, document);
    }

    #[test]
    fn e1_same_capacity_labels_are_distinct_and_saved_labels_stay_put() {
        let (document, local) = empty();
        let (left, right, third) = (0x1234_5678_9abc, 0x1234_5678_9abd, 0x1234_5678_9abe);
        let plan = assemble(
            document,
            local,
            endpoint(),
            Discovery {
                ble_pixels: vec![(right, 153), (left, 153)],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        let devices = &plan.document.lighting.setup.devices;
        assert_eq!(devices[0].label, "Surplife E1 · 153 LED");
        assert_eq!(devices[1].label, "Surplife E1 · 153 LED · 2");
        let previous = devices.clone();
        let plan = assemble(
            plan.document,
            plan.local,
            endpoint(),
            Discovery {
                ble_pixels: vec![(third, 153)],
                ..Default::default()
            },
            || unreachable!(),
        )
        .unwrap();
        let devices = &plan.document.lighting.setup.devices;
        assert_eq!(&devices[..2], &previous);
        assert_eq!(devices[2].label, "Surplife E1 · 153 LED · 3");
        assert_eq!(plan.document.lighting.setup.canvas.points.len(), 3 * 153);
        for (device, address) in devices.iter().zip([left, right, third]) {
            assert_eq!(plan.local.devices[&device.id], Binding::Ble { address });
        }
    }

    #[test]
    fn tt_lcd_requires_usable_media_and_uses_a_decodable_animation() {
        let path = r"\\?\hid#vid_264a&pid_233c&mi_01#stand#{synthetic-interface}".to_owned();
        let (document, local) = empty();
        let inventory = || Discovery {
            lcd_paths: vec![path.clone(), path.to_ascii_uppercase()],
            ..Default::default()
        };
        let not_ready = assemble(
            document.clone(),
            local.clone(),
            endpoint(),
            inventory(),
            || Err("disk fixture".into()),
        )
        .unwrap();
        assert!(!not_ready.changed);
        assert_eq!(not_ready.document, document);
        assert_eq!(not_ready.issues.len(), 1);

        let folder =
            std::env::temp_dir().join(format!("prismestra-first-run-test-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let plan = assemble(document, local, endpoint(), inventory(), || {
            save_lcd_media(&folder)
        })
        .unwrap();
        assert!(plan.changed && plan.document.lcd.len() == 1);
        assert!(plan.document.lighting.setup.devices[0].enabled);
        let asset = plan.document.lcd[0].config.media.as_ref().unwrap();
        let store = Store::new(folder.clone()).unwrap();
        let bytes = store.read(asset, crate::lcd::media::MAX_SOURCE).unwrap();
        let frames = crate::lcd::media::decoded_frames(Arc::from(bytes))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(frames.len() > 1 && frames[0].0 != frames[1].0);
        std::fs::remove_file(folder.join(asset.as_str())).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
