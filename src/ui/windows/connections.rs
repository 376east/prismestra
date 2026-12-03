//! Private binding authoring and explicit activation.
use super::*;
use crate::app::lighting_bindings::{
    Draft, Workspace,
    discovery::{self, Target as BindingTarget},
};
use crate::{app::lighting_outputs::Local, devices::Binding};
#[path = "connections_stand.rs"]
mod stand;
pub(super) fn exercise(hwnd: HWND, state: &State) -> Result<(), String> {
    stand::exercise(hwnd, state)?;
    stand::exercise_openrgb(state)?;
    stand::exercise_home_assistant(state)
}
pub(super) fn snapshot_scan(state: &State) -> Result<(), String> {
    stand::snapshot_scan(state)
}
const TARGET_LABEL: i32 = 1800;
const TARGET: i32 = 1801;
const SCAN: i32 = 1802;
pub(super) const LIST: i32 = 1803;
const NOTE: i32 = 1804;
const ENDPOINT_LABEL: i32 = 1805;
pub(super) const ENDPOINT: i32 = 1806;
const IDENTITY_LABEL: i32 = 1807;
const IDENTITY: i32 = 1808;
const SERIAL_LABEL: i32 = 1809;
const SERIAL: i32 = 1810;
pub(super) const SAVE_BINDING: i32 = 1811;
const RESET_BINDING: i32 = 1812;
const REMOVE: i32 = 1813;
const PRUNE: i32 = 1814;
const PATH: i32 = 1815;
const RESULT_LABEL: i32 = 1816;
const PATH_LABEL: i32 = 1817;
pub(super) const APPLY_OUTPUTS: i32 = 1818;
pub(super) const REVERT_OUTPUTS: i32 = 1819;
const ACTIVE_STATUS: i32 = 1820;
const SAVE_KEY: i32 = 1821;
pub(super) const CONFIGURE_PORTABLE_OPENRGB: i32 = 1822;
const PORTABLE_HELPER_NOTE: i32 = 1823;
const PORTABLE_HELPER_MESSAGE_EN: &str = "The OpenRGB task pins the executable. Ask an administrator to verify the replacement and update the pin, then confirm it with --reauthorize-portable-openrgb. See managed-openrgb.md.";
const PORTABLE_HELPER_MESSAGE: &str = "Настройки OpenRGB закреплены за задачей. Для смены EXE попросите администратора проверить новый файл и обновить пин в задаче. Затем подтвердите файл через --reauthorize-portable-openrgb. Инструкция в managed-openrgb.md.";
type PlanFactory = std::sync::Arc<
    dyn Fn(
            &crate::app::lighting_outputs::Local,
            &Document,
            &std::path::Path,
        ) -> Result<crate::app::runtime::OutputPlan, String>
        + Send
        + Sync,
>;
struct Activation {
    factory: PlanFactory,
    native: bool,
}
pub(super) fn editor_device_removal_bindings(
    applied: &Document,
    proposed: &Document,
    local: &Local,
) -> Result<Option<Local>, String> {
    let mut candidate = local.clone();
    for old in &applied.lighting.setup.devices {
        if !proposed
            .lighting
            .setup
            .devices
            .iter()
            .any(|next| next.id == old.id)
        {
            candidate.devices.remove(&old.id);
        }
    }
    if candidate == *local {
        return Ok(None);
    }
    candidate.validate(proposed)?;
    Ok(Some(candidate))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum EditorDeviceBinding {
    DraftOnly,
    Unbound,
    Bound,
}

impl EditorDeviceBinding {
    pub(super) fn guard_enable(self, language: Language) -> Result<(), String> {
        let message = match self {
            Self::DraftOnly => language.text(
                "Сначала примените добавление выключенного устройства. Затем найдите и привяжите его в «Подключениях».",
                "Apply the new device while it is off. Then find and bind it in Connections.",
            ),
            Self::Unbound => language.text(
                "Сначала найдите устройство в «Подключениях» и примените его привязку.",
                "Find the device in Connections and apply its binding before enabling it.",
            ),
            Self::Bound => return Ok(()),
        };
        Err(message.into())
    }
}

pub(super) fn editor_device_binding(
    editor: &crate::ui::editor::Editor,
    applied: &Document,
    local: Option<&Local>,
) -> Option<EditorDeviceBinding> {
    let local = local?;
    let id = editor.selected_device_id()?;
    let device = editor.document.lighting.setup.devices.get(editor.index)?;
    if !applied
        .lighting
        .setup
        .devices
        .iter()
        .any(|device| device.id == id)
    {
        return Some(EditorDeviceBinding::DraftOnly);
    }
    Some(
        if local
            .devices
            .get(id)
            .is_some_and(|binding| binding.validate(device).is_ok())
        {
            EditorDeviceBinding::Bound
        } else {
            EditorDeviceBinding::Unbound
        },
    )
}

struct Previous {
    document: Document,
    applied_document: Document,
    applied_revision: u64,
    awaiting_acceptance: bool,
    plan: crate::app::runtime::OutputPlan,
    local: Option<crate::app::lighting_outputs::Local>,
    verified: Option<(Document, Local)>,
    stopped: Option<Local>,
    location: Option<ProfileLocation>,
}
impl Previous {
    fn applies_to(&self, document: &Document, revision: u64) -> bool {
        self.applied_revision == revision && self.applied_document == *document
    }
}
#[derive(Clone, Copy)]
enum SwitchKind {
    Apply,
    Revert,
    EditorMonitor,
    DeviceRemoval { reuse_applied: bool },
}
struct Pending {
    kind: SwitchKind,
    revision: u64,
    local: Option<crate::app::lighting_outputs::Local>,
    previous: Previous,
    retry_unaccepted: bool,
    monitor_workspace: Option<Workspace>,
}

#[derive(Debug, PartialEq)]
struct LayoutChange {
    id: String,
    label: String,
    configured: usize,
    detected: usize,
}

#[derive(Debug, PartialEq)]
struct OpenRgbTopologyChange {
    id: String,
    label: String,
    previous: String,
    proposed: String,
}

#[derive(Debug, PartialEq)]
struct LayoutReview {
    context: u64,
    current: Document,
    proposed: Document,
    local: Local,
    observed_counts: BTreeMap<String, usize>,
    changes: Vec<LayoutChange>,
    openrgb_topologies: Vec<OpenRgbTopologyChange>,
    disabled: Vec<String>,
}

impl LayoutReview {
    fn message(&self, language: Language) -> String {
        let mut rows = Vec::new();
        if !self.changes.is_empty() {
            rows.push(
                language
                    .text(
                        "Раскладка этих устройств изменится:",
                        "These device maps will be replaced:",
                    )
                    .to_owned(),
            );
            rows.extend(self.changes.iter().map(|change| {
                if change.configured == change.detected {
                    format!(
                        "{}: {} ({} {})",
                        change.label,
                        language.text(
                            "изменится положение светодиодов",
                            "LED positions will change"
                        ),
                        change.configured,
                        language.text("светодиодов", "LEDs")
                    )
                } else {
                    format!(
                        "{}: {} → {} {}",
                        change.label,
                        change.configured,
                        change.detected,
                        language.text("светодиодов", "LEDs")
                    )
                }
            }));
        }
        if !self.openrgb_topologies.is_empty() {
            rows.push(
                language
                    .text(
                        "OpenRGB сообщил другую раскладку или режим вывода этих устройств.",
                        "OpenRGB reported a different LED layout or output mode for these devices.",
                    )
                    .to_owned(),
            );
            rows.extend(
                self.openrgb_topologies
                    .iter()
                    .map(|change| change.label.clone()),
            );
        }
        if !self.disabled.is_empty() {
            rows.push(format!(
                "{}: {}.",
                language.text(
                    "Эти устройства выключатся, потому что их привязки удалены",
                    "These devices will be turned off because their binding was removed"
                ),
                self.disabled.join(", ")
            ));
        }
        rows.push(
            language
                .text(
                    "\nПрименить эти изменения в текущем сеансе?",
                    "\nApply these changes to this session?",
                )
                .into(),
        );
        rows.join("\n")
    }
}

fn canvas_maps(document: &Document) -> BTreeMap<&str, BTreeMap<usize, (u32, u32)>> {
    let mut maps = BTreeMap::<_, BTreeMap<_, _>>::new();
    for point in &document.lighting.setup.canvas.points {
        maps.entry(point.device.as_str())
            .or_default()
            .insert(point.led, (point.x, point.y));
    }
    maps
}

fn layout_changes(current: &Document, proposed: &Document) -> Vec<LayoutChange> {
    if current == proposed {
        return Vec::new();
    }
    let previous_maps = canvas_maps(current);
    let proposed_maps = canvas_maps(proposed);
    current
        .lighting
        .setup
        .devices
        .iter()
        .filter_map(|device| {
            let next = proposed
                .lighting
                .setup
                .devices
                .iter()
                .find(|d| d.id == device.id)?;
            (device.leds != next.leds
                || previous_maps.get(device.id.as_str()) != proposed_maps.get(device.id.as_str()))
            .then(|| LayoutChange {
                id: device.id.clone(),
                label: device.label.clone(),
                configured: device.leds,
                detected: next.leds,
            })
        })
        .collect()
}

const STALE_LAYOUT_REVIEW: &str =
    "The connections changed. Apply again to review the current proposal.";

enum LayoutObservation<'a> {
    OpenRgb(&'a crate::transport::openrgb::ControllerInfo),
    Wled(&'a crate::transport::wled_info::Info),
    Surplife(usize),
}

impl LayoutObservation<'_> {
    fn leds(&self) -> usize {
        match self {
            Self::OpenRgb(controller) => controller.leds,
            Self::Wled(info) => info.led_count,
            Self::Surplife(count) => *count,
        }
    }
    fn adopt(&self, document: &Document, id: &str) -> Result<Document, String> {
        use crate::app::device_setup;
        match self {
            Self::OpenRgb(controller) => device_setup::adopt_openrgb(document, id, controller),
            Self::Wled(info) => device_setup::adopt_wled(document, id, info),
            Self::Surplife(count) => device_setup::adopt_surplife(document, id, *count),
        }
    }
}

fn review_layout(
    connections: &Editor,
    context: u64,
    current: &Document,
    proposed: &mut Document,
    (prior, local): (Option<&Local>, &Local),
    disabled: Vec<String>,
    approved: Option<&LayoutReview>,
) -> Result<Option<Box<LayoutReview>>, String> {
    // Keep matching observations in the review even when their maps already match.
    let mut observed_counts = BTreeMap::new();
    let mut openrgb_topologies = Vec::new();
    for (id, binding) in &local.devices {
        if let Binding::OpenRgb {
            identity, topology, ..
        } = binding
            && let Some(Binding::OpenRgb {
                identity: previous_identity,
                topology: previous_topology,
                ..
            }) = prior.and_then(|prior| prior.devices.get(id))
            && identity == previous_identity
            && topology != previous_topology
            && let Some(device) = current.lighting.setup.devices.iter().find(|d| d.id == *id)
        {
            openrgb_topologies.push(OpenRgbTopologyChange {
                id: id.clone(),
                label: device.label.clone(),
                previous: previous_topology.clone(),
                proposed: topology.clone(),
            });
        }
        if let Some(observation) = connections.layout_observation(proposed, id, binding) {
            *proposed = observation.adopt(proposed, id)?;
            observed_counts.insert(id.clone(), observation.leds());
        }
    }

    let changes = layout_changes(current, proposed);
    if let Some(approved) = approved {
        if approved.context != context
            || &approved.current != current
            || &approved.proposed != proposed
            || &approved.local != local
            || approved.observed_counts != observed_counts
            || approved.changes != changes
            || approved.openrgb_topologies != openrgb_topologies
            || approved.disabled != disabled
        {
            return Err(STALE_LAYOUT_REVIEW.into());
        }
    } else if !changes.is_empty() || !openrgb_topologies.is_empty() || !disabled.is_empty() {
        return Ok(Some(Box::new(LayoutReview {
            context,
            current: current.clone(),
            proposed: proposed.clone(),
            local: local.clone(),
            observed_counts,
            changes,
            openrgb_topologies,
            disabled,
        })));
    }
    Ok(None)
}

pub(super) fn confirm_connection_apply(hwnd: HWND, state: &State) -> Result<(), String> {
    let language = state.language;
    let (review, stop_epoch, revision) = {
        let mut slot = state.app.try_borrow_mut().map_err(|_| "Editor is busy")?;
        let app = slot.as_mut().ok_or("Editor is unavailable")?;
        if app.shutdown.active() {
            return Ok(());
        }
        if app.connections.pending.is_some() {
            return app.command(APPLY_OUTPUTS, BN_CLICKED as u16);
        }
        let review = app.apply_connections(false, None)?;
        app.refresh_connections();
        (
            review,
            state.final_stop_render.get().epoch,
            app.output_runtime().output_revision(),
        )
    };
    let Some(review) = review else {
        return Ok(());
    };
    // Both UI hosts use this dialog. Release the App borrow before pumping messages.
    let answer = unsafe {
        MessageBoxW(
            hwnd,
            wide(&review.message(language)).as_ptr(),
            wide(language.text(
                "Проверка изменений подключений",
                "Review connection changes",
            ))
            .as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        )
    };
    if answer == 0 {
        return Err(language
            .text(
                "Не удалось открыть подтверждение раскладки. Нажмите «Применить» ещё раз.",
                "Couldn’t open the layout confirmation. Apply again to retry.",
            )
            .into());
    }
    if answer != IDYES {
        return Ok(());
    }
    let mut slot = state.app.try_borrow_mut().map_err(|_| "Editor is busy")?;
    let app = slot.as_mut().ok_or("Editor is unavailable")?;
    if state.final_stop_render.get().epoch != stop_epoch
        || app.output_runtime().output_revision() != revision
    {
        return Err(STALE_LAYOUT_REVIEW.into());
    }
    app.apply_connections(false, Some(&review))?;
    app.refresh_connections();
    Ok(())
}

pub(super) fn is_control(id: i32) -> bool {
    (TARGET_LABEL..=PORTABLE_HELPER_NOTE).contains(&id)
}

#[derive(serde::Serialize)]
pub(super) struct BleSearch {
    request: u32,
    device: String,
    #[serde(skip)]
    profile_revision: u64,
    status: BleSearchStatus,
    count: usize,
    failed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

#[derive(PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum BleSearchStatus {
    Running,
    Found,
    Empty,
    Error,
}

impl BleSearch {
    fn finish(&mut self, result: &Result<discovery::Inventory, String>) {
        self.status = match result {
            Ok(inventory) => {
                self.count = inventory.candidates.len();
                self.failed = inventory.issues.len();
                match (self.count, self.failed) {
                    (0, 0) => BleSearchStatus::Empty,
                    (0, _) => BleSearchStatus::Error,
                    _ => BleSearchStatus::Found,
                }
            }
            Err(message) => {
                self.message = Some(message.clone());
                BleSearchStatus::Error
            }
        };
    }

    fn allows_selection(&self, request: u32, device: &str, index: usize) -> bool {
        self.request == request
            && self.device == device
            && self.status == BleSearchStatus::Found
            && index < self.count
    }
}

#[cfg(test)]
#[test]
fn ble_connection_attempt_reports_only_current_results_and_distinguishes_failures() {
    use serde_json::json;
    let target = BindingTarget::Device(
        crate::app::device_setup::preset("surplife-e1")
            .unwrap()
            .device("strip")
            .unwrap(),
    );
    let attempt = || BleSearch {
        request: 21,
        device: "strip".into(),
        profile_revision: 1,
        status: BleSearchStatus::Running,
        count: 0,
        failed: 0,
        message: None,
    };
    let mut search = attempt();
    assert_eq!(
        json!(search),
        json!({
            "request": 21, "device": "strip", "status": "running", "count": 0, "failed": 0
        })
    );
    assert!(!search.allows_selection(21, "strip", 0));
    search.finish(&Ok(discovery::Inventory::empty(target.clone())));
    assert_eq!(json!(search)["status"], "empty");
    assert!(!search.allows_selection(21, "strip", 0));

    let mut search = attempt();
    search.finish(&Err("fixture: adapter unavailable".into()));
    assert_eq!(json!(search)["status"], "error");
    assert_eq!(json!(search)["message"], "fixture: adapter unavailable");
    let mut inventory = discovery::Inventory::empty(target);
    inventory.issues.push("No EA81 response".into());
    let mut search = attempt();
    search.finish(&Ok(inventory.clone()));
    assert_eq!(json!(search)["status"], "error");
    assert_eq!(json!(search)["failed"], 1);
    for (endpoint, label) in [("020000001234", "First E1"), ("020000011234", "Second E1")] {
        inventory.candidates.push(discovery::Candidate {
            wled: None,
            controller: None,
            label: label.into(),
            draft: Draft {
                endpoint: endpoint.into(),
                serial: "153".into(),
                ..Default::default()
            },
        });
    }
    let mut search = attempt();
    search.finish(&Ok(inventory));
    assert_eq!(json!(search)["status"], "found");
    assert_eq!(json!(search)["count"], 2);
    assert_eq!(json!(search)["failed"], 1);
    assert!(search.allows_selection(21, "strip", 0));
    assert!(search.allows_selection(21, "strip", 1));
    assert!(!search.allows_selection(20, "strip", 1));
    assert!(!search.allows_selection(21, "another", 1));
    assert!(!search.allows_selection(21, "strip", 2));
}

pub(super) struct Editor {
    activation: Option<Activation>,
    pending: Option<Pending>,
    previous: Option<Previous>,
    watch_outputs: bool,
    verification_pending: bool,
    verified: Option<(Document, Local)>,
    prior_verified: Option<(Document, Local)>,
    stand_keys: BTreeMap<String, String>,
    path: PathBuf,
    factory: Option<discovery::Factory>,
    pub(super) scan: discovery::Worker,
    workspace: Option<Workspace>,
    targets: Vec<BindingTarget>,
    selected: Option<usize>,
    inventory: Option<discovery::Inventory>,
    ble_search: Option<BleSearch>,
    scan_endpoint: Option<String>,
    managed_find_guard: Option<crate::runtime::output::SocketGuard>,
    controllers: BTreeMap<String, crate::transport::openrgb::ControllerInfo>,
    wled_controllers: BTreeMap<String, crate::transport::wled_info::Info>,
    surplife_points: BTreeMap<String, (u64, usize)>,
    edited: bool,
    removed: bool,
    syncing: bool,
}
impl Editor {
    pub(super) fn monitor_draft_blocks_offer(&self, document: &Document, source: &str) -> bool {
        let contains = |workspace: &Workspace| {
            workspace
                .local
                .monitors
                .monitors
                .iter()
                .any(|monitor| monitor.source == source)
        };
        self.workspace.as_ref().is_some_and(contains)
            || Workspace::open(&self.path, document)
                .as_ref()
                .map_or(true, contains)
    }

    pub(super) fn new(path: PathBuf, factory: Option<discovery::Factory>) -> Self {
        Self {
            activation: None,
            pending: None,
            previous: None,
            watch_outputs: false,
            verification_pending: false,
            verified: None,
            prior_verified: None,
            stand_keys: BTreeMap::new(),
            path,
            factory,
            scan: Default::default(),
            workspace: None,
            targets: vec![],
            // Select the first entry when a target list is first available.
            selected: Some(0),
            inventory: None,
            ble_search: None,
            scan_endpoint: None,
            managed_find_guard: None,
            controllers: BTreeMap::new(),
            wled_controllers: BTreeMap::new(),
            surplife_points: BTreeMap::new(),
            edited: false,
            removed: false,
            syncing: false,
        }
    }
    pub(super) fn activation(mut self, diagnostic: bool, selftest: bool) -> Self {
        if selftest {
            self.activation = Some(Activation {
                native: false,
                factory: std::sync::Arc::new(|_, doc, root| {
                    super::super::stand::prepare(doc, root, &super::super::stand::Feed::default())
                }),
            });
        } else if !diagnostic {
            self.activation = Some(Activation {
                native: true,
                factory: std::sync::Arc::new(|local, doc, root| local.prepare(doc, root)),
            });
        }
        self
    }
    pub(super) fn stopped(&mut self) {
        self.cancel_find();
        self.pending = None;
        self.previous = None;
        self.watch_outputs = false;
        self.verification_pending = false;
    }
    fn remember_verified(&mut self, verified: (Document, Local)) {
        if self.verified.as_ref() != Some(&verified) {
            self.prior_verified = self.verified.replace(verified);
        }
    }
    pub(super) fn cancel_find(&mut self) {
        self.ble_search = None;
        self.managed_find_guard = None;
        self.scan.cancel();
    }
    fn current(&self) -> Option<&BindingTarget> {
        self.selected.and_then(|index| self.targets.get(index))
    }
    fn replace_targets(&mut self, targets: Vec<BindingTarget>) {
        self.selected = match self.current() {
            Some(previous) => targets.iter().position(|next| match (previous, next) {
                (BindingTarget::Device(old), BindingTarget::Device(new)) => old.id == new.id,
                (BindingTarget::Monitor(old), BindingTarget::Monitor(new)) => old == new,
                _ => false,
            }),
            None => self.selected,
        };
        self.targets = targets;
    }
    fn scannable(&self) -> bool {
        matches!(self.current(), Some(BindingTarget::Monitor(_)))
            || matches!(self.current(),Some(BindingTarget::Device(d)) if matches!(d.driver,crate::devices::Driver::HomeAssistant|crate::devices::Driver::OpenRgb|crate::devices::Driver::WledDdp|crate::devices::Driver::SurplifeE1Pixels|crate::devices::Driver::Fusion2{..}|crate::devices::Driver::Valkyrie{..}|crate::devices::Driver::TtLcd|crate::devices::Driver::SkydimoSerial{..}))
    }
    fn home_assistant(&self) -> bool {
        matches!(self.current(),Some(BindingTarget::Device(d)) if d.driver==crate::devices::Driver::HomeAssistant)
    }
    fn wled(&self) -> bool {
        matches!(self.current(),Some(BindingTarget::Device(d)) if d.driver==crate::devices::Driver::WledDdp)
    }
    fn key(&self, id: &str) -> Result<String, String> {
        match self.activation.as_ref().map(|a| a.native) {
            Some(true) => crate::credentials_windows::read(id)
                .map_err(|e| e.to_string())?
                .ok_or("Сначала сохраните ключ Home Assistant.".into()),
            Some(false) => self
                .stand_keys
                .get(id)
                .cloned()
                .ok_or("Сначала сохраните тестовый ключ.".into()),
            None => Err("Ключи в диагностическом снимке недоступны.".into()),
        }
    }
    fn dirty(&self) -> bool {
        self.edited || self.workspace.as_ref().is_some_and(|w| w.dirty)
    }

    fn layout_observation(
        &self,
        document: &Document,
        id: &str,
        binding: &Binding,
    ) -> Option<LayoutObservation<'_>> {
        use crate::devices::{Driver, openrgb};
        match binding {
            Binding::OpenRgb {
                identity, topology, ..
            } => self
                .controllers
                .get(id)
                .filter(|controller| {
                    openrgb::identity(controller) == *identity
                        && openrgb::topology(controller) == *topology
                })
                .map(LayoutObservation::OpenRgb),
            Binding::WledDdp {
                controller: Some(controller),
                ..
            } => self
                .wled_controllers
                .get(id)
                .filter(|info| info.stable_id() == controller.identity)
                .map(LayoutObservation::Wled),
            Binding::Ble { address }
                if document
                    .lighting
                    .setup
                    .devices
                    .iter()
                    .any(|device| device.id == id && device.driver == Driver::SurplifeE1Pixels) =>
            {
                self.surplife_points
                    .get(id)
                    .filter(|(known, _)| known == address)
                    .map(|(_, count)| LayoutObservation::Surplife(*count))
            }
            _ => None,
        }
    }

    fn saved_connections_need_apply(
        &self,
        document: &Document,
        candidate: &Local,
        applied: &Local,
    ) -> bool {
        let mut candidate = candidate.clone();
        let mut applied = applied.clone();
        candidate.retain_document_targets(document);
        applied.retain_document_targets(document);
        candidate != applied
            || document.lighting.setup.devices.iter().any(|device| {
                candidate
                    .devices
                    .get(&device.id)
                    .and_then(|binding| self.layout_observation(document, &device.id, binding))
                    .is_some_and(|observation| observation.leds() != device.leds)
            })
    }
}
impl App {
    pub(super) fn connection_candidate_ready(&self, local: &Local) -> Result<bool, String> {
        self.runtime.read(|runtime| {
            Self::connection_candidate_ready_for(
                runtime,
                local,
                self.saved_pair.as_ref(),
                &self.connections,
            )
        })
    }

    pub(super) fn connection_candidate_ready_for(
        runtime: &Runtime,
        local: &Local,
        saved: Option<&SavedPair>,
        connections: &Editor,
    ) -> Result<bool, String> {
        let known = [
            saved.and_then(|pair| Some((&pair.document, pair.local.as_ref()?))),
            connections
                .verified
                .as_ref()
                .map(|(document, local)| (document, local)),
            connections
                .prior_verified
                .as_ref()
                .map(|(document, local)| (document, local)),
        ];
        let targets =
            crate::app::lighting_bindings::verification_targets(runtime.document(), local, &known);
        let ready = runtime.candidate_outputs_ready(&targets.outputs, &targets.sources)?;
        Ok(ready && !targets.unverified_address)
    }

    pub(super) fn can_stage_connection_save(&self) -> bool {
        self.page == Page::Connections
            && self.connections.workspace.is_some()
            && self.connections.pending.is_none()
            && self.connections.current().is_some()
    }

    pub(super) fn build_connections(&mut self, parent: HWND) -> Result<(), String> {
        let language = self.language;
        self.control(parent, ACTIVE_STATUS, "STATIC", "", 0)?;
        self.control(
            parent,
            TARGET_LABEL,
            "STATIC",
            language.text("Устройство или источник экрана", "Device or screen source"),
            0,
        )?;
        self.control(
            parent,
            TARGET,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        )?;
        self.control(
            parent,
            SCAN,
            "BUTTON",
            language.text("Найти устройства", "Find devices"),
            BS_PUSHBUTTON as u32,
        )?;
        self.control(
            parent,
            RESULT_LABEL,
            "STATIC",
            language.text("Результаты поиска", "Search results"),
            0,
        )?;
        self.control(
            parent,
            LIST,
            "LISTBOX",
            "",
            LBS_NOTIFY as u32 | WS_VSCROLL | WS_HSCROLL | WS_BORDER,
        )?;
        for (label, field, text) in [
            (
                ENDPOINT_LABEL,
                ENDPOINT,
                language.text("Подключение", "Connection"),
            ),
            (
                IDENTITY_LABEL,
                IDENTITY,
                language.text("Дополнительно", "Additional settings"),
            ),
            (
                SERIAL_LABEL,
                SERIAL,
                language.text("ID контроллера (HEX)", "Controller ID (hex)"),
            ),
        ] {
            self.control(parent, label, "STATIC", text, 0)?;
            self.control(parent, field, "EDIT", "", WS_BORDER | ES_AUTOHSCROLL as u32)?;
            unsafe {
                SendMessageW(self.h(field), EM_SETLIMITTEXT, 4096, 0);
            }
        }
        for (id, label) in [
            (SAVE_KEY, language.text("Сохранить ключ", "Save key")),
            (
                SAVE_BINDING,
                if self.installed_profile_root.is_some() {
                    language.text("Сохранить черновик", "Save draft")
                } else {
                    language.text("Сохранить", "Save")
                },
            ),
            (
                RESET_BINDING,
                language.text("Отменить правки", "Discard changes"),
            ),
            (REMOVE, language.text("Удалить привязку", "Remove binding")),
            (
                PRUNE,
                language.text(
                    "Убрать привязки вне профиля",
                    "Remove bindings outside this profile",
                ),
            ),
            (APPLY_OUTPUTS, language.text("Применить", "Apply")),
            (REVERT_OUTPUTS, language.text("Вернуть", "Revert")),
            (
                CONFIGURE_PORTABLE_OPENRGB,
                language.text("Настроить локальный OpenRGB…", "Set up local OpenRGB…"),
            ),
        ] {
            self.control(parent, id, "BUTTON", label, BS_PUSHBUTTON as u32)?;
        }
        self.control(
            parent,
            PATH_LABEL,
            "STATIC",
            language.text("Локальный файл", "Local file"),
            0,
        )?;
        self.control(
            parent,
            PATH,
            "EDIT",
            "",
            ES_READONLY as u32 | ES_AUTOHSCROLL as u32 | WS_BORDER,
        )?;
        self.control(
            parent,
            NOTE,
            "EDIT",
            "",
            ES_READONLY as u32 | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | WS_VSCROLL,
        )?;
        self.control(
            parent,
            PORTABLE_HELPER_NOTE,
            "STATIC",
            language.text(PORTABLE_HELPER_MESSAGE, PORTABLE_HELPER_MESSAGE_EN),
            0,
        )?;
        Ok(())
    }
    pub(super) fn portable_helper_notice(&self) -> Option<&'static str> {
        (self.page == Page::Connections
            && self.portable_openrgb_setup
            && crate::app::managed_backend::provision::helper_reference_present(&self.state_dir)
                .unwrap_or(false))
        .then_some(
            self.language
                .text(PORTABLE_HELPER_MESSAGE, PORTABLE_HELPER_MESSAGE_EN),
        )
    }

    pub(super) fn connection_visible(&self, id: i32) -> bool {
        if self.page != Page::Connections {
            return false;
        }
        match id {
            PORTABLE_HELPER_NOTE => self.portable_helper_notice().is_some(),
            CONFIGURE_PORTABLE_OPENRGB => {
                self.portable_openrgb_setup
                    && crate::app::managed_backend::provision::initial_available(&self.state_dir)
                        .unwrap_or(false)
            }
            ENDPOINT | ENDPOINT_LABEL => self.connections.current().is_some(),
            IDENTITY | IDENTITY_LABEL => {
                matches!(self.connections.current(),Some(BindingTarget::Device(d)) if matches!(d.driver,crate::devices::Driver::HomeAssistant|crate::devices::Driver::WledDdp|crate::devices::Driver::SkydimoSerial{..}|crate::devices::Driver::EneDram))
            }
            SAVE_KEY => self.connections.home_assistant(),
            SERIAL | SERIAL_LABEL => {
                matches!(self.connections.current(),Some(BindingTarget::Device(d)) if matches!(d.driver,crate::devices::Driver::HomeAssistant|crate::devices::Driver::WledDdp|crate::devices::Driver::SkydimoSerial{..}))
            }
            _ => true,
        }
    }
    pub(super) fn connections_layout(&self, w: i32, h: i32) {
        let r = right_panel(w);
        let left = r - CONTENT_LEFT - 24;
        self.pos(ACTIVE_STATUS, CONTENT_LEFT, 174, w - CONTENT_LEFT - 24, 18);
        self.pos(TARGET_LABEL, CONTENT_LEFT, 194, left, 22);
        self.pos(TARGET, CONTENT_LEFT, 220, left, 220);
        self.pos(CONFIGURE_PORTABLE_OPENRGB, r, 194, 280, 24);
        self.pos(SCAN, r, 220, 280, 30);
        self.pos(RESULT_LABEL, CONTENT_LEFT, 246, left, 20);
        let helper_height = if self.portable_helper_notice().is_some() {
            80
        } else {
            0
        };
        self.pos(
            LIST,
            CONTENT_LEFT,
            268,
            left,
            (h - 416 - helper_height).max(120),
        );
        self.size_connection_results();
        self.pos(PORTABLE_HELPER_NOTE, CONTENT_LEFT, h - 220, left, 76);
        self.pos(NOTE, CONTENT_LEFT, h - 140, left, 64);
        for (label, field, y) in [
            (ENDPOINT_LABEL, ENDPOINT, 262),
            (IDENTITY_LABEL, IDENTITY, 316),
            (SERIAL_LABEL, SERIAL, 370),
        ] {
            self.pos(label, r, y, 280, 22);
            self.pos(field, r, y + 24, 280, 26);
        }
        if self.connections.home_assistant() {
            self.pos(SERIAL, r, 394, 136, 26);
        }
        self.pos(SAVE_KEY, r + 144, 394, 136, 26);
        self.pos(SAVE_BINDING, r, 430, 132, 28);
        self.pos(RESET_BINDING, r + 144, 430, 136, 28);
        self.pos(REMOVE, r, 466, 280, 28);
        self.pos(PRUNE, r, 502, 280, 28);
        self.pos(APPLY_OUTPUTS, r, 538, 132, 28);
        self.pos(REVERT_OUTPUTS, r + 144, 538, 136, 28);
        self.pos(PATH_LABEL, CONTENT_LEFT, h - 71, 110, 22);
        self.pos(
            PATH,
            CONTENT_LEFT + 116,
            h - 71,
            w - CONTENT_LEFT - 24 - 116,
            22,
        );
    }
    pub(super) fn guard_connections_close(&self) -> Result<(), String> {
        if self.page == Page::Connections && self.connections.dirty() {
            Err("Сохраните локальные привязки или нажмите «Отменить правки».".into())
        } else {
            Ok(())
        }
    }
    pub(super) fn connections_need_apply(&self) -> bool {
        if self.connections.pending.is_some() {
            return self.output_runtime().configuration_error().is_some();
        }
        self.connections
            .workspace
            .as_ref()
            .is_some_and(|workspace| {
                let Some(applied) = self.native_lighting.as_ref() else {
                    return true;
                };
                self.connections.saved_connections_need_apply(
                    self.runtime.document(),
                    &workspace.local,
                    applied,
                )
            })
    }
    pub(super) fn guard_connections_exit(&self) -> Result<(), String> {
        if self.page == Page::Connections && self.connections.pending.is_some() {
            Err("Дождитесь применения подключений или отмените его.".into())
        } else if self.page == Page::Connections && self.connections.dirty() {
            Err("Сохраните локальные привязки или нажмите «Отменить правки».".into())
        } else {
            Ok(())
        }
    }
    pub(super) fn open_connections(&mut self) -> Result<(), String> {
        if self.connections.dirty() {
            return Err("Сначала сохраните или отмените правки подключения.".into());
        }
        if !self.connections.scan.is_idle() {
            return Err("Дождитесь завершения поиска устройств.".into());
        }
        let path = &self.connections.path;
        let document = self.runtime.document();
        let saved = self
            .saved_pair
            .as_ref()
            .and_then(|saved| saved.local.as_ref());
        self.connections.workspace = Some(Workspace::open_seeded(path, document, saved)?);
        let targets = self
            .runtime
            .document()
            .lighting
            .setup
            .devices
            .iter()
            .cloned()
            .map(BindingTarget::Device)
            .chain(
                self.runtime
                    .document()
                    .ambient
                    .sources
                    .iter()
                    .map(|s| BindingTarget::Monitor(s.key.clone())),
            )
            .collect();
        self.connections.replace_targets(targets);
        unsafe {
            SendMessageW(self.h(TARGET), CB_RESETCONTENT, 0, 0);
        }
        for target in &self.connections.targets {
            let label = match target {
                BindingTarget::Device(d) => format!("{} · {}", d.label, d.id),
                BindingTarget::Monitor(key) => format!("Экран · {key}"),
            };
            self.add(TARGET, &label);
        }
        unsafe {
            SendMessageW(
                self.h(TARGET),
                CB_SETCURSEL,
                self.connections.selected.unwrap_or(usize::MAX),
                0,
            );
        }
        self.load_connection_fields();
        Ok(())
    }
    pub(super) fn select_connection_device(&mut self, device: &str) -> Result<(), String> {
        self.guard_connections_exit()?;
        if !self.connections.scan.is_idle() {
            return Err("Дождитесь завершения поиска устройств.".into());
        }
        let index = self
            .connections
            .targets
            .iter()
            .position(|target| matches!(target, BindingTarget::Device(d) if d.id == device))
            .ok_or("Устройство отсутствует в списке подключений")?;
        unsafe {
            SendMessageW(self.h(TARGET), CB_SETCURSEL, index, 0);
        }
        self.connections_command(TARGET, CBN_SELCHANGE as u16)?;
        Ok(())
    }

    pub(super) fn ble_connection_search_available(&self) -> bool {
        self.connections.factory.is_some() && self.connections.activation.is_some()
    }

    pub(super) fn ble_search_snapshot(&self) -> Option<&BleSearch> {
        let search = self.connections.ble_search.as_ref()?;
        (self.page == Page::Connections
            && search.profile_revision == self.profile_revision
            && matches!(self.connections.current(), Some(BindingTarget::Device(device))
                if device.id == search.device
                    && self.runtime.document().lighting.setup.devices.contains(device)))
        .then_some(search)
    }

    pub(super) fn has_explicit_ble_search(&self) -> bool {
        self.page == Page::Connections && self.connections.ble_search.is_some()
    }

    pub(super) fn select_ble_connection(
        &mut self,
        request: u32,
        device: &str,
        index: usize,
    ) -> Result<(), String> {
        if !self
            .ble_search_snapshot()
            .is_some_and(|search| search.allows_selection(request, device, index))
        {
            return Err(self
                .language
                .text(
                    "Результат поиска устарел. Повторите поиск Bluetooth.",
                    "This result has expired. Search Bluetooth again.",
                )
                .into());
        }
        native_forms::set_field(self, LIST, &index.to_string())
    }

    pub(super) fn find_ble_connection(
        &mut self,
        request: u32,
        device: String,
    ) -> Result<(), String> {
        if request == 0
            || !self.ble_connection_search_available()
            || !matches!(self.page, Page::Devices | Page::Connections)
            || !self
                .runtime
                .document()
                .lighting
                .setup
                .devices
                .iter()
                .any(|output| {
                    output.id == device && output.driver == crate::devices::Driver::SurplifeE1Pixels
                })
        {
            return Err(self
                .language
                .text(
                    "Поиск доступен для применённого устройства Surplife E1.",
                    "Search is available for an applied Surplife E1 device.",
                )
                .into());
        }
        self.guard_connections_exit()?;
        if !self.connections.scan.is_idle() {
            return Err(self
                .language
                .text(
                    "Дождитесь завершения текущего поиска.",
                    "Wait for the current search to finish.",
                )
                .into());
        }
        if self.page != Page::Connections {
            self.command(NAV_CONNECTIONS, 0)?;
        }
        self.select_connection_device(&device)?;
        let target = self
            .connections
            .current()
            .cloned()
            .ok_or("No connection target")?;
        let factory = self.ble_scan_factory(&device)?;
        self.start_connection_scan(target, factory)?;
        self.connections.scan_endpoint = None;
        self.connections.ble_search = Some(BleSearch {
            request,
            device,
            profile_revision: self.profile_revision,
            status: BleSearchStatus::Running,
            count: 0,
            failed: 0,
            message: None,
        });
        self.refresh_connections();
        Ok(())
    }

    fn ble_scan_factory(&self, selected: &str) -> Result<discovery::Factory, String> {
        if !self
            .connections
            .activation
            .as_ref()
            .is_some_and(|activation| activation.native)
        {
            return self
                .connections
                .factory
                .clone()
                .ok_or("Device discovery unavailable".into());
        }
        let active = self
            .native_lighting
            .iter()
            .flat_map(|local| local.devices.values());
        let saved = self.connections.workspace.iter().flat_map(|workspace| {
            workspace
                .local
                .devices
                .iter()
                .filter(move |(id, _)| id.as_str() != selected)
                .map(|(_, binding)| binding)
        });
        let excluded = active
            .chain(saved)
            .filter_map(|binding| match binding {
                Binding::Ble { address } => Some(*address),
                _ => None,
            })
            .collect();
        Ok(discovery::surplife_scan_factory(excluded))
    }

    fn start_connection_scan(
        &mut self,
        target: BindingTarget,
        factory: discovery::Factory,
    ) -> Result<(), String> {
        self.connections.scan.start(target, factory)?;
        self.connections.ble_search = None;
        self.connections.inventory = None;
        unsafe {
            SendMessageW(self.h(LIST), LB_RESETCONTENT, 0, 0);
            SendMessageW(self.h(LIST), LB_SETHORIZONTALEXTENT, 0, 0);
        }
        Ok(())
    }

    fn load_connection_fields(&mut self) {
        let draft = self
            .connections
            .workspace
            .as_ref()
            .and_then(|w| match self.connections.current()? {
                BindingTarget::Device(d) => w.local.devices.get(&d.id).map(Draft::from_binding),
                BindingTarget::Monitor(key) => w
                    .local
                    .monitors
                    .monitors
                    .iter()
                    .find(|m| &m.source == key)
                    .map(|m| Draft {
                        endpoint: m.device_name.clone(),
                        ..Default::default()
                    }),
            })
            .unwrap_or_default();
        self.connections.syncing = true;
        unsafe {
            SendMessageW(
                self.h(SERIAL),
                EM_SETPASSWORDCHAR,
                if self.connections.home_assistant() {
                    0x2022
                } else {
                    0
                },
                0,
            );
        }
        let language = self.language;
        self.set_text(
            SERIAL_LABEL,
            if self.connections.home_assistant() {
                language.text(
                    "Новый ключ (пусто = сохранённый)",
                    "New key (leave empty to use the saved key)",
                )
            } else {
                if self.connections.wled() {
                    language.text("HTTP WLED (пусто = порт 80)", "WLED HTTP (default port 80)")
                } else {
                    language.text("ID контроллера (HEX)", "Controller ID (hex)")
                }
            },
        );
        self.set_text(ENDPOINT, &draft.endpoint);
        self.set_text(IDENTITY, &draft.identity);
        self.set_text(
            SERIAL,
            if self.connections.home_assistant() {
                ""
            } else {
                &draft.serial
            },
        );
        self.connections.syncing = false;
        self.connections.edited = false;
        self.connections.removed = false;
        self.connections.inventory = None;
        self.connections.ble_search = None;
        unsafe {
            SendMessageW(self.h(LIST), LB_RESETCONTENT, 0, 0);
        }
        let label = match self.connections.current() {
            Some(BindingTarget::Monitor(_)) => r"Экран Windows (например, \\.\DISPLAY1)",
            Some(BindingTarget::Device(d)) => match d.driver {
                crate::devices::Driver::HomeAssistant => language.text(
                    "Адрес Home Assistant (http://IP:8123)",
                    "Home Assistant address (http://IP:8123)",
                ),
                crate::devices::Driver::OpenRgb => {
                    language.text("SDK-сервер OpenRGB", "OpenRGB SDK server")
                }
                crate::devices::Driver::WledDdp => language.text(
                    "IP:порт WLED DDP (обычно 4048)",
                    "WLED DDP IP:port (usually 4048)",
                ),
                crate::devices::Driver::DoorBle | crate::devices::Driver::SurplifeE1Pixels => {
                    language.text(
                        "MAC Bluetooth-контроллера",
                        "Bluetooth controller MAC address",
                    )
                }
                crate::devices::Driver::EneDram => {
                    language.text("Проверенный модуль PawnIO", "Verified PawnIO module")
                }
                crate::devices::Driver::SkydimoSerial { .. } => {
                    language.text("COM-порт контроллера", "Controller COM port")
                }
                _ => language.text("Путь интерфейса HID", "HID interface path"),
            },
            None => language.text("Подключение", "Connection"),
        };
        self.set_text(ENDPOINT_LABEL, label);
        self.set_text(IDENTITY_LABEL,if self.connections.home_assistant(){language.text("Светильник (light.office)", "Light entity (light.example)")}else if self.connections.wled(){language.text("Идентичность WLED (из поиска)", "WLED identity (from discovery)")}else if matches!(self.connections.current(),Some(BindingTarget::Device(d)) if matches!(d.driver,crate::devices::Driver::EneDram)){language.text("Адрес RAM (0x70..0x76)", "RAM address (0x70–0x76)")}else{language.text("USB instance (из метаданных)", "USB instance (from metadata)")});
        self.refresh_connections();
        self.connections_layout(self.width, self.height);
        self.show_page();
    }
    pub(super) fn refresh_connections(&self) {
        let language = self.language;
        self.set_text(PATH, &self.connections.path.to_string_lossy());
        let n = self.connections.workspace.as_ref().map_or(0, |w| {
            w.orphan_ids(self.runtime.document()).len()
                + w.local
                    .monitors
                    .monitors
                    .iter()
                    .filter(|m| {
                        !self
                            .runtime
                            .document()
                            .ambient
                            .sources
                            .iter()
                            .any(|s| s.key == m.source)
                    })
                    .count()
        });
        let orphan_note = match language {
            Language::En => {
                format!("Bindings for devices and screen sources no longer in this profile: {n}.")
            }
            Language::Ru => format!(
                "Привязки к устройствам и источникам экрана, которых уже нет в профиле: {n}."
            ),
        };
        let note = if !self.connections.scan.is_idle() {
            if matches!(self.connections.current(),Some(BindingTarget::Device(d)) if d.driver == crate::devices::Driver::SurplifeE1Pixels)
            {
                language.text("Проверка Surplife: подключение по BLE и чтение возможностей; цвет и конфигурация не меняются.", "Checking Surplife capabilities over Bluetooth. Lighting and configuration are unchanged.").into()
            } else {
                language
                    .text(
                        "Поиск устройств… RGB-команды не отправляются.",
                        "Looking for devices. No RGB commands are sent.",
                    )
                    .into()
            }
        } else if self.connections.targets.is_empty() {
            match language {
                Language::En => {
                    format!("Add a device in Devices or add a screen source. {orphan_note}")
                }
                Language::Ru => format!(
                    "Добавьте устройство на вкладке «Устройства» или добавьте источник экрана. {orphan_note}"
                ),
            }
        } else if self.connections.current().is_none() {
            language
                .text(
                    "Выберите устройство или источник экрана.",
                    "Choose a device or screen source.",
                )
                .into()
        } else if let Some(message) = self
            .ble_search_snapshot()
            .and_then(|search| search.message.as_deref())
        {
            format!(
                "{} {message}",
                language.text(
                    "Поиск Bluetooth завершился с ошибкой.",
                    "Bluetooth search failed.",
                )
            )
        } else if let Some(inventory) = &self.connections.inventory {
            let count = inventory.candidates.len();
            let issues = inventory.issues.join(" ");
            if !inventory.unconfigured_argb.is_empty() && count == 0 {
                language.text(
                    "Нет доступного выхода ARGB. Для привязки нужен выход с настроенными LED.",
                    "No ARGB output is available. A binding requires an output with configured LEDs.",
                ).to_owned()
            } else if count == 0
                && self
                    .ble_search_snapshot()
                    .is_some_and(|search| search.failed > 0)
            {
                format!("{} {issues}", language.text(
                    "Найденные контроллеры не подтвердили число LED. Повторите поиск или введите известный MAC.",
                    "The detected controllers could not confirm their LED count. Search again or enter a known MAC address.",
                ))
            } else if count == 0 {
                let message = language.text(
                    "Подходящие подключения не найдены.",
                    "No matching connections found.",
                );
                if issues.is_empty() {
                    message.into()
                } else {
                    format!("{message} {issues}")
                }
            } else {
                let channels = if inventory.unconfigured_argb.is_empty() {
                    ""
                } else {
                    language.text(
                        "Будут подключены каналы с LED. 0 LED — пустой канал. ",
                        "Channels with LEDs will be connected. 0 LEDs marks an empty channel. ",
                    )
                };
                match language {
                    Language::En => format!(
                        "Found: {count}. Select a result, save the binding, then select Apply. {channels}{issues}"
                    ),
                    Language::Ru => format!(
                        "Найдено: {count}. Выберите результат, сохраните привязку и нажмите «Применить». {channels}{issues}"
                    ),
                }
            }
        } else {
            let hint = match self.connections.current() {
                Some(BindingTarget::Device(d)) => match d.driver {
                    crate::devices::Driver::HomeAssistant => {
                        language.text("Пустой адрес: найти сервер в сети. Затем сохраните ключ и найдите светильник. Вывод до 1 Гц.", "Leave the address empty to discover a server. Save the key, then find the light. Output runs at up to 1 Hz.")
                    }
                    crate::devices::Driver::OpenRgb => {
                        language.text("Поиск читает SDK; «Применить» включает Direct.", "Discovery reads the SDK. Apply enables Direct mode.")
                    }
                    crate::devices::Driver::WledDdp => {
                        language.text("Пустой адрес: найти WLED в сети. Можно указать IP:4048 вручную. Поиск читает число LED и идентичность.", "Leave the address empty to discover WLED, or enter IP:4048. Discovery reads the LED count and identity.")
                    }
                    crate::devices::Driver::DoorBle | crate::devices::Driver::SurplifeE1Pixels => {
                        language.text("Укажите MAC-адрес ленты. Автоматический поиск для этого протокола не поддерживается.", "Enter the strip MAC address. This protocol requires manual setup.")
                    }
                    crate::devices::Driver::EneDram => {
                        language.text("Укажите проверенный модуль доступа и адрес. Сканирование шины здесь не выполняется.", "Enter the verified access module and address. This screen does not scan the bus.")
                    }
                    crate::devices::Driver::SkydimoSerial { .. } => {
                        language.text("Поиск показывает USB-порты CH340, но не подтверждает модель ленты. Укажите также известный HEX ID контроллера.", "Discovery lists CH340 USB ports. Also enter the known controller ID in hex to identify the strip model.")
                    }
                    _ => {
                        language.text("Найдите устройство и выберите результат или укажите известный путь вручную.", "Find the device and select the result, or enter its path.")
                    }
                },
                _ => language.text("Найдите монитор и выберите его из списка.", "Find the monitor and select it from the list."),
            };
            match language {
                Language::En => {
                    format!(
                        "{hint} Save writes the bindings. Apply switches the active connections. {orphan_note}"
                    )
                }
                Language::Ru => format!(
                    "{hint} «Сохранить» записывает привязки, «Применить» переключает подключения. {orphan_note}"
                ),
            }
        };
        self.set_text(NOTE, &note);
        let active = if self.connections.pending.is_some() {
            language.text(
                "Сейчас: меняются подключения подсветки.",
                "Updating lighting connections…",
            )
        } else if let Some(local) = &self.native_lighting {
            let same = self.connections.workspace.as_ref().is_some_and(|saved| {
                match self.connections.current() {
                    Some(BindingTarget::Device(d)) => {
                        local.devices.get(&d.id) == saved.local.devices.get(&d.id)
                    }
                    Some(BindingTarget::Monitor(key)) => {
                        local
                            .monitors
                            .monitors
                            .iter()
                            .find(|m| &m.source == key)
                            .map(|m| &m.device_name)
                            == saved
                                .local
                                .monitors
                                .monitors
                                .iter()
                                .find(|m| &m.source == key)
                                .map(|m| &m.device_name)
                    }
                    None => true,
                }
            });
            if same {
                language.text(
                    "Сейчас: аппаратный набор. Выбранная привязка совпадает с сохранённой.",
                    "Hardware output is active. The selected binding matches the saved binding.",
                )
            } else {
                language.text("Сейчас: аппаратный набор. Сохранённая привязка отличается от применённой.", "Hardware output is active. The saved binding differs from the applied binding.")
            }
        } else {
            language.text(
                "Сейчас: программный предпросмотр; физические выходы не подключены.",
                "Preview mode. Physical outputs are disconnected.",
            )
        };
        let backend = self
            .runtime
            .read(|runtime| runtime.managed_backend_detail().map(str::to_owned));
        self.set_text(
            ACTIVE_STATUS,
            &backend.map_or_else(
                || active.to_owned(),
                |backend| format!("{active} · {backend}"),
            ),
        );
        let switching = self.connections.pending.is_some();
        let ready = self.connections.workspace.is_some() && !switching;
        self.set_text(
            APPLY_OUTPUTS,
            if switching {
                language.text("Повторить", "Retry")
            } else {
                language.text("Применить", "Apply")
            },
        );
        self.set_text(
            RESET_BINDING,
            if switching {
                language.text("Отменить", "Cancel")
            } else {
                language.text("Отменить правки", "Discard changes")
            },
        );
        let target = self.connections.current().is_some();
        for (id, on) in [
            (
                SCAN,
                ready
                    && target
                    && self.connections.factory.is_some()
                    && self.connections.scannable()
                    && self.connections.scan.is_idle(),
            ),
            (TARGET, ready && !self.connections.targets.is_empty()),
            (LIST, ready && target),
            (ENDPOINT, ready && target),
            (IDENTITY, ready && target),
            (SERIAL, ready && target),
            (
                SAVE_KEY,
                ready && target && self.connections.activation.is_some(),
            ),
            (SAVE_BINDING, ready && self.connections.dirty()),
            (RESET_BINDING, ready || switching),
            (
                APPLY_OUTPUTS,
                self.connections.activation.is_some()
                    && if switching {
                        self.output_runtime().configuration_error().is_some()
                    } else {
                        ready
                            && !self.connections.dirty()
                            && self.connections.scan.is_idle()
                            && !self.runtime.pending_configuration()
                            && self.pending_open.is_none()
                    },
            ),
            (
                REVERT_OUTPUTS,
                !switching
                    && ready
                    && self.connections.previous.is_some()
                    && !self.connections.dirty()
                    && self.connections.scan.is_idle()
                    && !self.runtime.pending_configuration(),
            ),
            (REMOVE, ready && target),
            (PRUNE, ready && n > 0),
        ] {
            unsafe {
                EnableWindow(self.h(id), i32::from(on));
            }
        }
    }
    pub(super) fn connections_command(&mut self, id: i32, notice: u16) -> Result<bool, String> {
        if !is_control(id) {
            return Ok(false);
        }
        if self.page != Page::Connections {
            return Err("Подключения открыты на другой странице.".into());
        }
        if self.connections.pending.is_some() && !matches!(id, APPLY_OUTPUTS | RESET_BINDING) {
            return Err("Дождитесь применения подключений или отмените его.".into());
        }
        match id {
            SAVE_KEY if notice == BN_CLICKED as u16 => {
                if !self.connections.home_assistant() {
                    return Err("Ключ относится только к Home Assistant.".into());
                }
                let endpoint =
                    crate::devices::home_assistant::canonical_endpoint(self.text(ENDPOINT).trim())?;
                let key = crate::devices::home_assistant::credential_id(&endpoint)?;
                let token = self.text(SERIAL);
                if token.len() > crate::credentials_windows::MAX_TOKEN_BYTES {
                    return Err("Ключ превышает предел хранилища Windows (2560 байт).".into());
                }
                crate::transport::home_assistant::Client::new(
                    crate::transport::home_assistant::Endpoint::parse(&endpoint)
                        .map_err(|e| e.to_string())?,
                    token.clone(),
                )
                .map_err(|e| e.to_string())?;
                match self.connections.activation.as_ref().map(|a| a.native) {
                    Some(true) => {
                        crate::credentials_windows::save(&key, &token).map_err(|e| e.to_string())?
                    }
                    Some(false) => {
                        self.connections.stand_keys.insert(key, token);
                    }
                    None => return Err("Хранилище отключено в снимке.".into()),
                }
                self.connections.syncing = true;
                self.set_text(SERIAL, "");
                self.connections.syncing = false;
                self.status = "Ключ сохранён отдельно от профиля. Для работающего выхода примените подключения заново.".into();
            }
            APPLY_OUTPUTS if notice == BN_CLICKED as u16 => {
                if self.connections.pending.is_some() {
                    self.output_runtime_mut().retry_configuration()?;
                } else if self.apply_connections(false, None)?.is_some() {
                    return Err("Review and confirm the connection changes before applying.".into());
                }
            }
            REVERT_OUTPUTS if notice == BN_CLICKED as u16 => {
                self.apply_connections(true, None)?;
            }
            ENDPOINT | IDENTITY | SERIAL if notice == EN_CHANGE as u16 => {
                if !self.connections.syncing {
                    self.connections.edited = true;
                    self.connections.removed = false;
                    if id == ENDPOINT {
                        self.connections.managed_find_guard = None;
                    }
                }
            }
            TARGET if notice == CBN_SELCHANGE as u16 => {
                if self.connections.dirty() || !self.connections.scan.is_idle() {
                    unsafe {
                        SendMessageW(
                            self.h(TARGET),
                            CB_SETCURSEL,
                            self.connections.selected.unwrap_or(usize::MAX),
                            0,
                        );
                    }
                    return Err("Сначала сохраните/отмените правки и дождитесь поиска.".into());
                }
                let selected = unsafe { SendMessageW(self.h(TARGET), CB_GETCURSEL, 0, 0) };
                if selected >= 0 && (selected as usize) < self.connections.targets.len() {
                    self.connections.managed_find_guard = None;
                    self.connections.selected = Some(selected as usize);
                    self.load_connection_fields();
                }
            }
            SCAN if notice == BN_CLICKED as u16 => {
                if !self.connections.scan.is_idle() {
                    return Err("Дождитесь завершения текущего поиска.".into());
                }
                if !self.connections.scannable() {
                    return Err("Для этого семейства подключение задаётся вручную.".into());
                }
                let target = self
                    .connections
                    .current()
                    .cloned()
                    .ok_or("Не выбрано устройство")?;
                let factory = self
                    .connections
                    .factory
                    .clone()
                    .ok_or("Аппаратный поиск в этом снимке отключён.")?;
                if self.connections.home_assistant() && !self.text(ENDPOINT).trim().is_empty() {
                    if !self.text(SERIAL).is_empty() {
                        return Err("Сначала сохраните новый ключ.".into());
                    }
                    let key =
                        crate::devices::home_assistant::credential_id(self.text(ENDPOINT).trim())?;
                    self.connections.key(&key)?;
                }
                let network = matches!(&target,BindingTarget::Device(d) if matches!(d.driver,crate::devices::Driver::OpenRgb|crate::devices::Driver::HomeAssistant|crate::devices::Driver::WledDdp|crate::devices::Driver::SurplifeE1Pixels));
                let mut managed_find_guard = None;
                let factory = if network
                    && self
                        .connections
                        .activation
                        .as_ref()
                        .is_some_and(|a| a.native)
                {
                    let endpoint = self.text(ENDPOINT);
                    if matches!(&target, BindingTarget::Device(d) if d.driver == crate::devices::Driver::SurplifeE1Pixels)
                    {
                        let binding = Draft {
                            endpoint: endpoint.clone(),
                            ..Default::default()
                        }
                        .binding(match &target {
                            BindingTarget::Device(d) => d,
                            _ => unreachable!(),
                        })?;
                        let crate::devices::Binding::Ble { address } = binding else {
                            unreachable!()
                        };
                        self.connections.scan_endpoint = Some(endpoint);
                        discovery::surplife_factory(address)
                    } else if endpoint.trim().is_empty()
                        && (self.connections.home_assistant() || self.connections.wled())
                    {
                        self.connections.scan_endpoint = Some(endpoint);
                        discovery::network_factory()
                    } else if self.connections.home_assistant() {
                        if !self.text(SERIAL).is_empty() {
                            return Err("Сначала сохраните новый ключ.".into());
                        }
                        let key = crate::devices::home_assistant::credential_id(endpoint.trim())?;
                        let token = self.connections.key(&key)?;
                        self.connections.scan_endpoint = Some(endpoint.clone());
                        discovery::home_assistant_factory(endpoint, token)?
                    } else if self.connections.wled() {
                        let endpoint: std::net::SocketAddr = endpoint
                            .trim()
                            .parse()
                            .map_err(|_| "Введите IP:порт DDP, например 192.168.1.20:4048")?;
                        let endpoint = crate::devices::canonical_endpoint(endpoint);
                        let http = self.text(SERIAL);
                        let http = if http.trim().is_empty() {
                            format!("http://{}", std::net::SocketAddr::new(endpoint.ip(), 80))
                        } else {
                            http.trim().to_owned()
                        };
                        self.connections.scan_endpoint = Some(self.text(ENDPOINT));
                        discovery::wled_factory(endpoint, http)
                    } else {
                        let endpoint = if endpoint.trim().is_empty() {
                            Runtime::managed_discovery_endpoint(&self.state_dir)?
                                .map(|endpoint| endpoint.to_string())
                                .unwrap_or_else(|| "127.0.0.1:6742".into())
                        } else {
                            endpoint.trim().to_owned()
                        };
                        let endpoint = crate::devices::canonical_endpoint(
                            endpoint
                                .parse()
                                .map_err(|_| "Введите IP:порт SDK-сервера OpenRGB")?,
                        );
                        self.connections.scan_endpoint = Some(self.text(ENDPOINT));
                        let factory = discovery::openrgb_factory(endpoint);
                        let state_dir = self.state_dir.clone();
                        if let Some(guard) = self.output_runtime_mut().with(|runtime, _| {
                            runtime.managed_connection_discovery_guard(&state_dir, endpoint)
                        })? {
                            managed_find_guard = Some(guard.clone());
                            std::sync::Arc::new(
                                move |target, cancel: crate::runtime::output::Cancellation| {
                                    let until = Instant::now() + std::time::Duration::from_secs(35);
                                    loop {
                                        if cancel.cancelled() {
                                            return Err("OpenRGB discovery cancelled".into());
                                        }
                                        match guard(None) {
                                            Ok(()) => break,
                                            Err(error) if Instant::now() >= until => {
                                                return Err(error);
                                            }
                                            Err(_) => std::thread::sleep(
                                                std::time::Duration::from_millis(100),
                                            ),
                                        }
                                    }
                                    factory(target, cancel.with_socket_guard(guard.clone()))
                                },
                            ) as discovery::Factory
                        } else {
                            factory
                        }
                    }
                } else {
                    self.connections.scan_endpoint = None;
                    factory
                };
                self.start_connection_scan(target, factory)?;
                self.connections.managed_find_guard = managed_find_guard;
                if network {
                    self.connections.edited = false;
                }
            }
            LIST if notice == LBN_SELCHANGE as u16 => {
                if self.connections.edited {
                    unsafe {
                        SendMessageW(self.h(LIST), LB_SETCURSEL, usize::MAX, 0);
                    }
                    return Err("Сначала сохраните или отмените введённые значения.".into());
                }
                let selected = unsafe { SendMessageW(self.h(LIST), LB_GETCURSEL, 0, 0) };
                let draft = self
                    .connections
                    .inventory
                    .as_ref()
                    .and_then(|v| {
                        usize::try_from(selected)
                            .ok()
                            .and_then(|i| v.candidates.get(i))
                    })
                    .cloned()
                    .ok_or("Результат поиска не выбран")?;
                if let Some(controller) = &draft.controller
                    && let Some(BindingTarget::Device(device)) = self.connections.current().cloned()
                {
                    self.connections
                        .controllers
                        .insert(device.id, controller.clone());
                }
                if let Some(info) = &draft.wled
                    && let Some(BindingTarget::Device(device)) = self.connections.current().cloned()
                {
                    self.connections
                        .wled_controllers
                        .insert(device.id, info.clone());
                }
                if let Some(BindingTarget::Device(device)) = self.connections.current().cloned()
                    && device.driver == crate::devices::Driver::SurplifeE1Pixels
                {
                    let address = u64::from_str_radix(&draft.draft.endpoint, 16)
                        .map_err(|_| "Invalid Surplife address")?;
                    let points = draft
                        .draft
                        .serial
                        .parse()
                        .map_err(|_| "Invalid Surplife point count")?;
                    self.connections
                        .surplife_points
                        .insert(device.id, (address, points));
                }
                let draft = draft.draft;
                self.connections.syncing = true;
                self.set_text(ENDPOINT, &draft.endpoint);
                self.set_text(IDENTITY, &draft.identity);
                self.set_text(
                    SERIAL,
                    if self.connections.home_assistant() {
                        ""
                    } else {
                        &draft.serial
                    },
                );
                self.connections.syncing = false;
                self.connections.edited = true;
                self.connections.removed = false;
            }
            SAVE_BINDING if notice == BN_CLICKED as u16 => {
                if self.connections.home_assistant() && !self.text(SERIAL).is_empty() {
                    return Err("Сначала сохраните новый ключ отдельно.".into());
                }
                let serial = if self.connections.removed {
                    String::new()
                } else if self.connections.home_assistant() {
                    crate::devices::home_assistant::credential_id(self.text(ENDPOINT).trim())?
                } else {
                    self.text(SERIAL)
                };
                let draft = Draft {
                    endpoint: self.text(ENDPOINT),
                    identity: self.text(IDENTITY),
                    serial,
                };
                let target = self.connections.current().cloned();
                let workspace = self
                    .connections
                    .workspace
                    .as_mut()
                    .ok_or("Файл привязок не открыт")?;
                if target.is_some()
                    && !self.connections.removed
                    && [&draft.endpoint, &draft.identity, &draft.serial]
                        .iter()
                        .any(|s| !s.is_empty())
                {
                    match target {
                        Some(BindingTarget::Device(d)) => {
                            workspace.assign(self.runtime.document(), &d, &draft)?
                        }
                        Some(BindingTarget::Monitor(key)) => workspace.assign_monitor(
                            self.runtime.document(),
                            &key,
                            draft.endpoint.trim(),
                        )?,
                        None => return Err("Не выбран источник привязки".into()),
                    }
                }
                workspace.save(self.runtime.document())?;
                self.connections.edited = false;
                self.connections.removed = false;
                self.load_connection_fields();
                self.status = if self.installed_profile_root.is_some() {
                    self.language.text(
                        "Черновик сохранён. Нажмите «Применить», чтобы проверить подключения в этой сессии.",
                        "Draft saved. Select Apply to try these connections in this session.",
                    )
                } else {
                    "Привязки сохранены локально. Текущие подключения не переключались; новый файл применяется при аппаратном запуске."
                }.into();
            }
            RESET_BINDING if notice == BN_CLICKED as u16 => {
                if self.connections.pending.is_some() {
                    self.output_runtime_mut().cancel_configuration()?;
                    self.status = "Отменяю применение подключений…".into();
                    self.refresh_connections();
                    return Ok(true);
                }
                self.connections.cancel_find();
                if !self.connections.scan.is_idle() {
                    return Err("Поиск отменяется; нажмите ещё раз после завершения.".into());
                }
                self.connections.edited = false;
                if let Some(w) = &mut self.connections.workspace {
                    w.dirty = false;
                }
                self.open_connections()?;
            }
            REMOVE if notice == BN_CLICKED as u16 => {
                let target = self
                    .connections
                    .current()
                    .cloned()
                    .ok_or("Устройство не выбрано")?;
                let w = self
                    .connections
                    .workspace
                    .as_mut()
                    .ok_or("Файл не открыт")?;
                match target {
                    BindingTarget::Device(d) => w.remove(&d.id),
                    BindingTarget::Monitor(key) => w.remove_monitor(&key),
                }
                self.connections.managed_find_guard = None;
                self.connections.removed = true;
                self.connections.edited = true;
                self.status =
                    "Удаление привязки в черновике. Нажмите «Сохранить», чтобы записать файл."
                        .into();
            }
            PRUNE if notice == BN_CLICKED as u16 => {
                if let Some(w) = &mut self.connections.workspace {
                    w.prune_orphans(self.runtime.document());
                }
                self.status = self.language.text(
                    "Из черновика убраны привязки к устройствам и источникам экрана вне профиля.",
                    "Removed draft bindings for devices and screen sources outside this profile.",
                ).into();
            }
            _ => {}
        }
        self.refresh_connections();
        Ok(true)
    }
    fn apply_connections(
        &mut self,
        revert: bool,
        approved: Option<&LayoutReview>,
    ) -> Result<Option<Box<LayoutReview>>, String> {
        if self.page != Page::Connections
            || self.shutdown.active()
            || self.connections.pending.is_some()
            || self.connections.dirty()
            || !self.connections.scan.is_idle()
            || self.runtime.pending_configuration()
            || self.pending_open.is_some()
        {
            return Err("Сохраните или отмените правки и дождитесь текущих операций.".into());
        }
        if revert
            && self.connections.previous.as_ref().is_some_and(|old| {
                !old.applies_to(self.runtime.document(), self.runtime.output_revision())
            })
        {
            self.connections.previous = None;
            self.refresh_connections();
            return Err("После применения профиль или подключения изменились. Выберите и примените нужные подключения заново.".into());
        }
        let activation = self
            .connections
            .activation
            .as_ref()
            .ok_or("Применение к устройствам в этом снимке отключено")?;
        let (document, plan, local) = if revert {
            let old = self
                .connections
                .previous
                .as_ref()
                .ok_or("Нет предыдущего подключения")?;
            let plan = if let Some(local) = &old.local {
                (activation.factory)(local, &old.document, &self.asset_root)?
            } else {
                old.plan.clone()
            };
            (old.document.clone(), plan, old.local.clone())
        } else {
            let current = self.runtime.document();
            let mut document = current.clone();
            let mut disabled = Vec::new();
            let prior = self
                .native_lighting
                .as_ref()
                .or(self.stopped_lighting.as_ref())
                .or_else(|| {
                    self.preview_owner
                        .as_ref()
                        .and_then(|owner| owner.local.as_ref().or(owner.stopped.as_ref()))
                })
                .or_else(|| {
                    self.saved_pair
                        .as_ref()
                        .and_then(|saved| saved.local.as_ref())
                });
            let mut local = if self.installed_profile_root.is_some() {
                let workspace = self
                    .connections
                    .workspace
                    .as_ref()
                    .ok_or("Черновик подключений не открыт")?;
                workspace.check_unchanged(&document)?;
                let local = workspace.local.clone();
                if let Some(prior) = prior {
                    for device in &mut document.lighting.setup.devices {
                        if device.enabled
                            && prior.devices.contains_key(&device.id)
                            && !local.devices.contains_key(&device.id)
                        {
                            disabled.push(device.label.clone());
                            device.enabled = false;
                        }
                    }
                }
                local
            } else {
                crate::app::lighting_outputs::Local::read_draft(&self.connections.path, &document)?
            };
            // The draft can serve several profiles. Apply only the current targets.
            local.retain_document_targets(&document);
            let review = review_layout(
                &self.connections,
                self.context_revision,
                current,
                &mut document,
                (prior, &local),
                disabled,
                approved,
            )?;
            local.validate(&document)?;
            if review.is_some() {
                return Ok(review);
            }
            let plan = (activation.factory)(&local, &document, &self.asset_root)?;
            (document, plan, activation.native.then_some(local))
        };
        let path = if revert {
            self.connections
                .previous
                .as_ref()
                .and_then(|previous| previous.location.as_ref())
                .map_or(self.path.as_deref(), |location| location.path.as_deref())
        } else {
            self.path.as_deref()
        };
        let journal = journal_path(&self.state_dir, path, &document);
        let kind = if revert {
            SwitchKind::Revert
        } else {
            SwitchKind::Apply
        };
        self.queue_connection_switch(document, plan, local, journal, kind, None)?;
        self.connections.managed_find_guard = None;
        Ok(None)
    }

    pub(super) fn apply_editor_device_removal(
        &mut self,
        document: Document,
        local: Local,
        journal: PathBuf,
    ) -> Result<(), String> {
        let current = self.runtime.document();
        let mut removal_only = current.clone();
        for old in &current.lighting.setup.devices {
            if !document
                .lighting
                .setup
                .devices
                .iter()
                .any(|next| next.id == old.id)
            {
                removal_only = crate::app::device_setup::remove(&removal_only, &old.id)?;
            }
        }
        let reuse_applied = removal_only == document;
        let plan = if reuse_applied {
            // Existing factories already carry their transport and ownership checks.
            let mut plan = self.runtime.output_plan();
            plan.rgb.retain(|(id, _, _)| local.devices.contains_key(id));
            plan.lcd.retain(|(id, _, _)| local.devices.contains_key(id));
            if !document.ambient.routes.iter().any(|route| route.enabled) {
                plan.capture = None;
            }
            plan
        } else {
            local.prepare(&document, &self.asset_root)?
        };
        self.queue_connection_switch(
            document,
            plan,
            Some(local),
            journal,
            SwitchKind::DeviceRemoval { reuse_applied },
            None,
        )
    }

    fn queue_connection_switch(
        &mut self,
        document: Document,
        plan: crate::app::runtime::OutputPlan,
        local: Option<Local>,
        journal: PathBuf,
        kind: SwitchKind,
        monitor_workspace: Option<Workspace>,
    ) -> Result<(), String> {
        plan.validate(&document)?;
        let (runtime, current_local, stopped_local, location) = match self.preview_owner.as_mut() {
            Some(owner) => (
                &mut owner.runtime,
                owner.local.as_ref(),
                owner.stopped.as_ref(),
                Some(owner.location.clone()),
            ),
            None => (
                &mut self.runtime,
                self.native_lighting.as_ref(),
                self.stopped_lighting.as_ref(),
                None,
            ),
        };
        let installed = self.installed_profile_root.is_some();
        let connections = &self.connections;
        let saved = self.saved_pair.as_ref();
        let change_journal = installed
            || location.is_some()
            || (matches!(kind, SwitchKind::Revert)
                && connections
                    .previous
                    .as_ref()
                    .is_some_and(|old| old.location.is_some()));
        let (previous, retry_unaccepted) = runtime.with(|runtime, _| {
            let document_before = runtime.document().clone();
            let plan_before = runtime.output_plan();
            let accepted_local = current_local.or(stopped_local).filter(|local| {
                installed
                    && Self::connection_candidate_ready_for(runtime, local, saved, connections)
                        == Ok(true)
            });
            let retry_unaccepted = matches!(kind, SwitchKind::Apply)
                && connections.previous.as_ref().is_some_and(|old| {
                    old.awaiting_acceptance
                        && old.applies_to(&document_before, runtime.output_revision())
                })
                && match current_local.filter(|_| installed) {
                    Some(_) => accepted_local.is_none(),
                    None => runtime.outputs_ready() != Ok(true),
                };
            // The active binding may only be known through the current Save.
            // Keep that evidence with Return even if a later Save replaces it.
            let verified = accepted_local
                .map(|local| (document_before.clone(), local.clone()))
                .or_else(|| connections.verified.clone());
            let applied_document = document.clone();
            let revision = if matches!(
                kind,
                SwitchKind::DeviceRemoval {
                    reuse_applied: true
                }
            ) {
                runtime.request_outputs_for_at(document, plan, journal)
            } else if let Some(local) = &local {
                if installed && matches!(kind, SwitchKind::Revert) {
                    runtime.request_startup_outputs_at(
                        &self.state_dir,
                        current_local,
                        local,
                        document,
                        plan,
                        Some(journal),
                    )
                } else {
                    runtime.request_native_outputs_at(
                        &self.state_dir,
                        current_local,
                        local,
                        document,
                        plan,
                        change_journal.then_some(journal),
                    )
                }
            } else if change_journal {
                runtime.request_outputs_for_at(document, plan, journal)
            } else {
                runtime.request_outputs_for(document, plan)
            }?;
            Ok((
                Previous {
                    document: document_before,
                    applied_document,
                    applied_revision: revision,
                    awaiting_acceptance: matches!(kind, SwitchKind::Apply),
                    plan: plan_before,
                    local: current_local.cloned(),
                    verified,
                    stopped: stopped_local.cloned(),
                    location,
                },
                retry_unaccepted,
            ))
        })?;
        self.connections.pending = Some(Pending {
            kind,
            revision: previous.applied_revision,
            local,
            previous,
            retry_unaccepted,
            monitor_workspace,
        });
        self.connections.watch_outputs = false;
        self.status = "Смена подключений: ожидаю завершения прежних потоков подсветки.".into();
        Ok(())
    }
    pub(super) fn connection_switching(&self) -> bool {
        self.connections.pending.is_some()
    }

    pub(super) fn apply_editor_monitor_binding(
        &mut self,
        document: Document,
        local: Local,
        journal: PathBuf,
    ) -> Result<(), String> {
        if self.connection_switching() {
            return Err("Wait for the connection change to finish.".into());
        }
        let current = self
            .native_lighting
            .as_ref()
            .ok_or(super::screen_binding::CHANGED)?;
        let mut added = local
            .monitors
            .monitors
            .iter()
            .filter(|monitor| !current.monitors.monitors.contains(monitor));
        let monitor = added
            .next()
            .filter(|_| added.next().is_none())
            .ok_or(super::screen_binding::CHANGED)?;
        let mut workspace =
            Workspace::open_seeded(&self.connections.path, &document, Some(current))?;
        workspace.stage_confirmed_monitor(&document, monitor)?;
        let plan = local.prepare(&document, &self.asset_root)?;
        self.queue_connection_switch(
            document,
            plan,
            Some(local),
            journal,
            SwitchKind::EditorMonitor,
            Some(workspace),
        )
    }

    pub(super) fn accept_connection_switch(&mut self) {
        if let Some(previous) = &mut self.connections.previous
            && previous.applies_to(self.runtime.document(), self.runtime.output_revision())
        {
            previous.awaiting_acceptance = false;
        }
    }
    pub(super) fn keep_committed_connections_on_stop(&mut self) {
        // Stop holds the runtime lock. No output revision can commit after this read.
        if self
            .connections
            .pending
            .as_ref()
            .is_some_and(|pending| self.output_runtime().output_revision() == pending.revision)
        {
            let pending = self.connections.pending.take().unwrap();
            self.publish_connection_switch(pending);
        }
    }

    fn publish_connection_switch(&mut self, mut pending: Pending) {
        if let Some(mut workspace) = pending.monitor_workspace.take() {
            match workspace.save(self.runtime.document()) {
                Ok(()) => self.connections.workspace = Some(workspace),
                Err(error) => {
                    // This source is off, so the committed document is valid with the prior Local.
                    self.context_revision = self.context_revision.wrapping_add(1);
                    let index = self.editor.as_ref().map_or(0, |editor| editor.index);
                    self.reset_editor_preserving_device(index);
                    self.status = format!("{} {error}", self.language.text(
                        "Привязку монитора не удалось сохранить. Прежняя карта подключений сохранена.",
                        "Could not save the monitor binding. The previous connection map is still applied.",
                    ));
                    return;
                }
            }
        }
        let switched_profile = self.take_preview_owner().is_some();
        if switched_profile {
            self.sources.release_lighting();
        }
        if self.installed_profile_root.is_some() && pending.local != pending.previous.local {
            self.dirty = true;
        }
        if switched_profile || self.runtime.document() != &pending.previous.document {
            self.dirty = true;
            self.context_revision = self.context_revision.wrapping_add(1);
            if matches!(pending.kind, SwitchKind::EditorMonitor) {
                let index = self.editor.as_ref().map_or(0, |editor| editor.index);
                self.reset_editor_preserving_device(index);
            } else {
                self.reset_editor(0);
            }
        }
        self.native_lighting = pending.local;
        let mut restored_location = None;
        self.stopped_lighting = None;
        if matches!(pending.kind, SwitchKind::Revert) {
            if let Some(previous) = self.connections.previous.take() {
                self.stopped_lighting = previous.stopped;
                restored_location = previous.location;
                if let Some(verified) = previous.verified {
                    self.connections.remember_verified(verified);
                }
            }
        } else if let Some(previous) = self
            .connections
            .previous
            .as_mut()
            .filter(|_| pending.retry_unaccepted)
        {
            // A retry replaces the unaccepted candidate, preserving the
            // last working Return target until a replacement is accepted.
            previous.applied_document = pending.previous.applied_document;
            previous.applied_revision = pending.revision;
        } else {
            self.connections.previous = Some(pending.previous);
        }
        self.connections.watch_outputs = true;
        self.connections.verification_pending = self.installed_profile_root.is_some();
        self.status = if matches!(pending.kind, SwitchKind::EditorMonitor) {
            self.language
                .text(
                    "Привязка монитора сохранена и применена.",
                    "Monitor binding saved and applied.",
                )
                .into()
        } else {
            "Подключения выбраны; ожидаю открытия устройств. Файл привязок не изменён.".into()
        };
        if let Some(mut location) = restored_location {
            location.dirty |= self.saved_pair.as_ref().is_some_and(|saved| {
                location.saved_baseline.as_ref() != Some(&saved.baseline)
                    && (&saved.document != self.runtime.document()
                        || saved.local.as_ref()
                            != self
                                .native_lighting
                                .as_ref()
                                .or(self.stopped_lighting.as_ref()))
            });
            self.restore_profile_location(location);
            if self.page == Page::Connections
                && let Err(error) = self.open_connections()
            {
                self.status = error;
            }
        }
        self.set_text(
            PC_ON,
            if self.native_lighting.is_some() {
                "Подсветка ПК"
            } else {
                "ПК в предпросмотре"
            },
        );
        self.set_text(
            DOOR_ON,
            if self.native_lighting.is_some() {
                "Лента у двери"
            } else {
                "Лента в предпросмотре"
            },
        );
        self.set_text(
            SCHED_ON,
            if self.native_lighting.is_some() {
                "Включить расписание подсветки"
            } else {
                "Включить расписание предпросмотра"
            },
        );
        self.set_text(
            APPLY_SCHED,
            if self.native_lighting.is_some() {
                "Применить к устройствам"
            } else {
                "Применить к предпросмотру"
            },
        );
    }

    pub(super) fn poll_connection_switch(&mut self) -> bool {
        if self.shutdown.active() {
            return false;
        }
        let previous_status = self.status.clone();
        if self.connections.pending.is_some() {
            if self.output_runtime().pending_configuration() {
                if let Some(error) = self.output_runtime().configuration_error() {
                    self.status = format!(
                        "Подключения не применены: {error}. Повторите или отмените применение."
                    );
                }
                self.refresh_connections();
                return previous_status != self.status;
            }
            let pending = self.connections.pending.take().unwrap();
            if self.output_runtime().output_revision() == pending.revision {
                self.publish_connection_switch(pending);
            } else {
                if matches!(pending.kind, SwitchKind::DeviceRemoval { .. }) {
                    let index = self.editor.as_ref().map_or(0, |editor| editor.index);
                    self.reset_editor_preserving_device(index);
                }
                self.connections.watch_outputs = self.preview_owner.is_none();
                self.status="Применение отменено. Восстанавливаются прежние подключения; файл привязок не изменён.".into();
            }
            let (runtime, local) = match self.preview_owner.as_mut() {
                Some(owner) => (&mut owner.runtime, owner.local.as_ref()),
                None => (&mut self.runtime, self.native_lighting.as_ref()),
            };
            if let Err(error) = runtime.with(|runtime, _| {
                runtime.enable_registered_output_recovery();
                if let Some(local) = local {
                    runtime.configure_managed_backend(&self.state_dir, local)?;
                } else {
                    runtime.release_managed_backend();
                }
                Ok(())
            }) {
                self.status = format!("Состояние локального backend: {error}");
            }
            self.refresh_connections();
            self.show_page();
        }
        if self.connections.verification_pending
            && let Some(local) = &self.native_lighting
            && self.connection_candidate_ready(local) == Ok(true)
        {
            self.connections
                .remember_verified((self.runtime.document().clone(), local.clone()));
            self.connections.verification_pending = false;
            self.accept_connection_switch();
        }
        if self.connections.watch_outputs {
            match self.runtime.outputs_ready() {
                Ok(false) => {}
                Ok(true) => {
                    self.connections.watch_outputs = false;
                    if self.installed_profile_root.is_none() {
                        self.accept_connection_switch();
                    }
                    self.status="Подключения открыты. Проверяйте передачу и вид устройств; «Вернуть» восстановит предыдущий набор без изменения файла.".into();
                }
                Err(error) => {
                    self.connections.watch_outputs = false;
                    self.status = format!(
                        "Сбой подключения: {error}. Можно исправить привязки и применить снова либо нажать «Вернуть». Файл не перезаписан."
                    );
                }
            }
        }
        previous_status != self.status
    }
    fn size_connection_results(&self) {
        let list = self.h(LIST);
        let mut width = 0;
        if let Some(inventory) = &self.connections.inventory {
            let dc = unsafe { GetDC(list) };
            if !dc.is_null() {
                let old = unsafe { SelectObject(dc, self.painter.body_font()) };
                for candidate in &inventory.candidates {
                    let label = wide(&candidate.label);
                    let mut size = SIZE::default();
                    if unsafe {
                        GetTextExtentPoint32W(
                            dc,
                            label.as_ptr(),
                            (label.len() - 1) as i32,
                            &mut size,
                        )
                    } != 0
                    {
                        width = width.max(size.cx + px(8, self.dpi));
                    }
                }
                unsafe {
                    SelectObject(dc, old);
                    ReleaseDC(list, dc);
                }
            }
        }
        unsafe { SendMessageW(list, LB_SETHORIZONTALEXTENT, width as usize, 0) };
    }

    pub(super) fn poll_connections(&mut self) -> bool {
        let editing_connections = self.page == Page::Connections && !self.widgets.is_empty();
        if !editing_connections {
            self.connections.cancel_find();
        }
        let Some((target, result)) = self.connections.scan.poll() else {
            return false;
        };
        let changed_endpoint = self
            .connections
            .scan_endpoint
            .take()
            .is_some_and(|endpoint| endpoint != self.text(ENDPOINT));
        let stale_ble_search =
            self.connections.ble_search.is_some() && self.ble_search_snapshot().is_none();
        if !editing_connections
            || changed_endpoint
            || stale_ble_search
            || self.connections.current() != Some(&target)
        {
            self.connections.managed_find_guard = None;
            self.connections.ble_search = None;
            return false;
        }
        if let Some(search) = self.connections.ble_search.as_mut() {
            search.finish(&result);
        }
        match result {
            Ok(inventory) => {
                unsafe {
                    SendMessageW(self.h(LIST), LB_RESETCONTENT, 0, 0);
                }
                for c in &inventory.candidates {
                    unsafe {
                        SendMessageW(
                            self.h(LIST),
                            LB_ADDSTRING,
                            0,
                            wide(&c.label).as_ptr() as isize,
                        );
                    }
                }
                self.connections.inventory = Some(inventory);
            }
            Err(e) => {
                if self.connections.ble_search.is_none() {
                    self.status = e;
                }
                self.connections.inventory = None;
                self.connections.managed_find_guard = None;
            }
        }
        self.size_connection_results();
        self.refresh_connections();
        true
    }
}
pub(super) fn stand_factory() -> discovery::Factory {
    std::sync::Arc::new(|target, _| {
        let mut inventory = discovery::Inventory::empty(target.clone());
        if matches!(&target,BindingTarget::Device(d) if d.driver==crate::devices::Driver::OpenRgb) {
            let controller = stand::openrgb_controller();
            inventory.candidates.push(discovery::Candidate {
                wled: None,
                controller: Some(controller.clone()),
                label: "Программный OpenRGB · 3 LED · не оборудование".into(),
                draft: Draft {
                    endpoint: "127.0.0.1:6742".into(),
                    identity: crate::devices::openrgb::identity(&controller),
                    serial: crate::devices::openrgb::topology(&controller),
                },
            });
            return Ok(inventory);
        }
        let draft = match &target {
            BindingTarget::Device(d) if d.driver == crate::devices::Driver::HomeAssistant => {
                Some(Draft {
                    endpoint: "http://127.0.0.1:8123".into(),
                    identity: "light.fixture".into(),
                    serial: crate::devices::home_assistant::credential_id("http://127.0.0.1:8123")?,
                })
            }
            BindingTarget::Device(d)
                if matches!(d.driver, crate::devices::Driver::Fusion2 { .. }) =>
            {
                Some(Draft {
                    endpoint:
                        r"\\?\hid#vid_048d&pid_5702#stand#{4d1e55b2-f16f-11cf-88cb-001111000030}"
                            .into(),
                    ..Default::default()
                })
            }
            BindingTarget::Monitor(_) => Some(Draft {
                endpoint: r"\\.\DISPLAY42".into(),
                ..Default::default()
            }),
            _ => None,
        };
        if let Some(draft) = draft {
            inventory.candidates.push(discovery::Candidate {
                wled: None,
                controller: None,
                label: "Программный пример · не обнаруженное оборудование".into(),
                draft,
            });
        } else {
            inventory
                .issues
                .push("Для этого семейства в данном стенде нет примера.".into());
        }
        Ok(inventory)
    })
}

#[cfg(test)]
mod activation_tests {
    use super::*;

    #[test]
    fn screen_binding_offer_respects_a_saved_monitor_draft_before_connections_open() {
        let (_fixture, profile, state, _) = crate::app::installed::tests::fresh_profile();
        let mut document = Document::load(&profile).unwrap();
        document.ambient.sources.push(crate::app::ambient::Source {
            key: "screen-1".into(),
            rate_hz: 30,
            crop: None,
            stale_after_ms: 1000,
        });
        let path = state.join("monitor-workspace-fixture.json");
        let editor = Editor::new(path.clone(), None);
        assert!(!editor.monitor_draft_blocks_offer(&document, "screen-1"));
        let mut workspace = Workspace::open(&path, &document).unwrap();
        workspace
            .assign_monitor(&document, "screen-1", r"\\.\DISPLAY9")
            .unwrap();
        workspace.save(&document).unwrap();
        assert!(editor.monitor_draft_blocks_offer(&document, "screen-1"));
        assert!(!editor.monitor_draft_blocks_offer(&document, "another-source"));
        std::fs::write(&path, b"unfinished draft").unwrap();
        assert!(editor.monitor_draft_blocks_offer(&document, "screen-1"));
    }

    fn lcd(id: &str) -> BindingTarget {
        BindingTarget::Device(
            crate::app::device_setup::preset("tt-lcd")
                .unwrap()
                .device(id)
                .unwrap(),
        )
    }

    #[test]
    fn refresh_preserves_binding_target_identity_after_device_removal() {
        let mut editor = Editor::new(PathBuf::from("unused.json"), None);
        editor.replace_targets(vec![lcd("first"), lcd("selected"), lcd("other")]);
        assert_eq!(editor.current(), Some(&lcd("first")));
        editor.selected = Some(1);

        let mut renamed = lcd("selected");
        if let BindingTarget::Device(device) = &mut renamed {
            device.label = "Renamed".into();
        }
        editor.replace_targets(vec![renamed.clone(), lcd("other")]);
        assert_eq!(editor.current(), Some(&renamed));
    }

    #[test]
    fn refresh_requires_explicit_selection_if_the_target_disappears() {
        let monitor = BindingTarget::Monitor("shared".into());
        let mut editor = Editor::new(PathBuf::from("unused.json"), None);
        editor.replace_targets(vec![lcd("shared"), monitor.clone()]);

        editor.replace_targets(vec![monitor.clone(), lcd("other")]);
        assert!(editor.current().is_none());
        editor.replace_targets(vec![lcd("other"), monitor.clone()]);
        assert!(editor.current().is_none());

        editor.replace_targets(Vec::new());
        editor.replace_targets(vec![lcd("other"), monitor.clone()]);
        assert!(editor.current().is_none());

        editor.selected = Some(1);
        editor.replace_targets(vec![monitor.clone(), lcd("shared")]);
        assert_eq!(editor.current(), Some(&monitor));
    }

    #[test]
    fn normal_ui_can_explicitly_apply_native_bindings_but_diagnostics_cannot() {
        let normal = Editor::new(PathBuf::from("unused.json"), None).activation(false, false);
        assert!(normal.activation.as_ref().is_some_and(|a| a.native));
        let snapshot = Editor::new(PathBuf::from("unused.json"), None).activation(true, false);
        assert!(snapshot.activation.is_none());
        let stand = Editor::new(PathBuf::from("unused.json"), None).activation(true, true);
        assert!(stand.activation.as_ref().is_some_and(|a| !a.native));
    }

    fn canvas_document(devices: Vec<crate::devices::Device>) -> Document {
        use crate::{
            app::config::Groups,
            devices::{Canvas, Point, Setup},
        };
        let points = devices
            .iter()
            .enumerate()
            .flat_map(|(row, device)| {
                (0..device.leds).map(move |led| Point {
                    device: device.id.clone(),
                    led,
                    x: led as u32,
                    y: 1 + row as u32,
                })
            })
            .collect();
        let groups = Groups {
            pc: devices.iter().skip(1).map(|d| d.id.clone()).collect(),
            door: vec![devices[0].id.clone()],
        };
        Document::from_lighting(crate::app::config::Project {
            version: 1,
            setup: Setup {
                version: 1,
                devices,
                canvas: Canvas {
                    width: 256,
                    height: 3,
                    points,
                },
            },
            scene: crate::runtime::scene::example(),
            schedule: crate::schedule::Config::default(),
            groups,
        })
        .unwrap()
    }

    #[test]
    fn editor_deletion_removes_only_the_bound_id_present_in_the_applied_document() {
        let preset = crate::app::device_setup::preset("wled-ddp").unwrap();
        let previous = canvas_document(vec![
            preset.device_with_leds("removed", 16).unwrap(),
            preset.device_with_leds("neighbor", 16).unwrap(),
        ]);
        let candidate = crate::app::device_setup::remove(&previous, "removed").unwrap();
        let bindings = |ip| Binding::WledDdp {
            endpoint: ([192, 0, 2, ip], 4048).into(),
            controller: None,
        };
        let current = Local {
            version: 1,
            devices: [
                ("removed".into(), bindings(1)),
                ("neighbor".into(), bindings(2)),
            ]
            .into(),
            monitors: Default::default(),
            door_brightness: 60,
        };
        assert!(current.validate(&candidate).is_err());
        let trimmed = editor_device_removal_bindings(&previous, &candidate, &current)
            .unwrap()
            .unwrap();
        assert_eq!(trimmed.devices, [("neighbor".into(), bindings(2))].into());
        assert_eq!(trimmed.monitors, current.monitors);
        assert_eq!(trimmed.door_brightness, current.door_brightness);
        assert!(current.validate(&previous).is_ok());
        assert!(
            editor_device_removal_bindings(&previous, &previous, &current)
                .unwrap()
                .is_none()
        );
        let mut unrelated_orphan = current.clone();
        unrelated_orphan
            .devices
            .insert("already-absent".into(), bindings(3));
        assert!(editor_device_removal_bindings(&previous, &candidate, &unrelated_orphan).is_err());
    }

    fn proposed_layout(
        editor: &Editor,
        context: u64,
        document: &Document,
        local: &Local,
        approved: Option<&LayoutReview>,
    ) -> Result<(Document, Option<Box<LayoutReview>>), String> {
        let mut proposed = document.clone();
        let review = review_layout(
            editor,
            context,
            document,
            &mut proposed,
            (None, local),
            vec![],
            approved,
        )?;
        Ok((proposed, review))
    }

    #[test]
    fn surplife_layout_confirmation_covers_cancel_retry_and_equal_counts() {
        let preset = crate::app::device_setup::preset("surplife-e1").unwrap();
        let mut strip = preset.device_with_leds("strip", 120).unwrap();
        strip.label = "Desk strip".into();
        let neighbor = preset.device_with_leds("neighbor", 153).unwrap();
        let document = canvas_document(vec![strip, neighbor.clone()]);
        let local = Local {
            version: 1,
            devices: [
                ("strip".into(), Binding::Ble { address: 1 }),
                ("neighbor".into(), Binding::Ble { address: 2 }),
            ]
            .into(),
            monitors: Default::default(),
            door_brightness: 100,
        };
        let mut editor = Editor::new(PathBuf::from("unused.json"), None);
        editor.surplife_points = [("strip".into(), (1, 120)), ("neighbor".into(), (2, 153))].into();
        assert!(!editor.saved_connections_need_apply(&document, &local, &local));
        assert!(
            proposed_layout(&editor, 42, &document, &local, None)
                .unwrap()
                .1
                .is_none()
        );

        editor.surplife_points.insert("strip".into(), (7, 153));
        assert!(!editor.saved_connections_need_apply(&document, &local, &local));
        editor.surplife_points.insert("strip".into(), (1, 153));
        assert!(editor.saved_connections_need_apply(&document, &local, &local));
        let (_, cancelled) = proposed_layout(&editor, 42, &document, &local, None).unwrap();
        let cancelled = cancelled.unwrap();
        assert!(
            cancelled
                .message(Language::En)
                .contains("Desk strip: 120 → 153 LEDs")
        );
        assert!(
            cancelled
                .message(Language::Ru)
                .contains("Desk strip: 120 → 153 светодиодов")
        );
        assert!(
            cancelled
                .message(Language::Ru)
                .contains("Применить эти изменения")
        );
        assert!(!cancelled.message(Language::En).contains(&neighbor.label));
        drop(cancelled);
        assert_eq!(document.lighting.setup.devices[0].leds, 120);
        assert_eq!(document.lighting.setup.canvas.points[0].y, 1);
        let (_, approved) = proposed_layout(&editor, 42, &document, &local, None).unwrap();
        let approved = approved.unwrap();
        assert_eq!(
            proposed_layout(&editor, 43, &document, &local, Some(&approved)).unwrap_err(),
            STALE_LAYOUT_REVIEW
        );
        editor.surplife_points.insert("strip".into(), (1, 144));
        assert_eq!(
            proposed_layout(&editor, 42, &document, &local, Some(&approved)).unwrap_err(),
            STALE_LAYOUT_REVIEW
        );
        editor.surplife_points.insert("strip".into(), (1, 153));
        let (applied, review) =
            proposed_layout(&editor, 42, &document, &local, Some(&approved)).unwrap();
        assert!(review.is_none());
        assert_eq!(applied.lighting.setup.devices[0].leds, 153);
        assert!(!editor.saved_connections_need_apply(&applied, &local, &local));
        assert_eq!(applied.lighting.setup.devices[1], neighbor);
        assert!(
            applied
                .lighting
                .setup
                .canvas
                .points
                .iter()
                .filter(|p| p.device == "strip")
                .all(|p| p.y == 0)
        );
        assert!(
            applied
                .lighting
                .setup
                .canvas
                .points
                .iter()
                .filter(|p| p.device == "neighbor")
                .eq(document
                    .lighting
                    .setup
                    .canvas
                    .points
                    .iter()
                    .filter(|p| p.device == "neighbor"))
        );
        assert_eq!(applied.lighting.groups, document.lighting.groups);
        assert!(
            proposed_layout(&editor, 42, &applied, &local, None)
                .unwrap()
                .1
                .is_none()
        );
    }

    #[test]
    fn openrgb_and_wled_share_one_review_and_require_the_approved_sources() {
        use crate::devices::{Device, Driver, Role, openrgb, wled};

        let mut controller = stand::openrgb_controller();
        let info = crate::transport::wled_info::parse_info(
            br#"{"leds":{"count":4},"mac":"02aabbccddee"}"#,
        )
        .unwrap();
        let openrgb = Device {
            id: "sdk".into(),
            label: "SDK keys".into(),
            role: Role::Canvas,
            driver: Driver::OpenRgb,
            leds: 1,
            rate_hz: 25,
            enabled: true,
        };
        let strip = Device {
            id: "wled".into(),
            label: "WLED strip".into(),
            driver: Driver::WledDdp,
            ..openrgb.clone()
        };
        let document = canvas_document(vec![openrgb, strip]);
        let local = Local {
            version: 1,
            devices: [
                (
                    "sdk".into(),
                    Binding::OpenRgb {
                        endpoint: "127.0.0.1:6742".parse().unwrap(),
                        identity: openrgb::identity(&controller),
                        topology: openrgb::topology(&controller),
                    },
                ),
                (
                    "wled".into(),
                    Binding::WledDdp {
                        endpoint: "127.0.0.1:4048".parse().unwrap(),
                        controller: Some(wled::Controller {
                            http_endpoint: "http://127.0.0.1:80".into(),
                            identity: info.stable_id(),
                        }),
                    },
                ),
            ]
            .into(),
            monitors: Default::default(),
            door_brightness: 100,
        };
        let mut editor = Editor::new(PathBuf::from("unused.json"), None);
        editor.controllers.insert("sdk".into(), controller.clone());
        editor.wled_controllers.insert("wled".into(), info);
        let (proposed, review) = proposed_layout(&editor, 1, &document, &local, None).unwrap();
        let review = review.unwrap();
        assert_eq!(
            review
                .changes
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["sdk", "wled"]
        );
        assert!(
            review
                .message(Language::En)
                .contains("SDK keys: 1 → 3 LEDs")
        );
        assert!(
            review
                .message(Language::En)
                .contains("WLED strip: 1 → 4 LEDs")
        );
        local.validate(&proposed).unwrap();

        let mut edited_local = local.clone();
        edited_local.door_brightness = 25;
        assert_eq!(
            proposed_layout(&editor, 1, &document, &edited_local, Some(&review)).unwrap_err(),
            STALE_LAYOUT_REVIEW
        );
        let (accepted, next_review) =
            proposed_layout(&editor, 1, &document, &local, Some(&review)).unwrap();
        assert_eq!(accepted, proposed);
        assert!(next_review.is_none());
        assert!(
            proposed_layout(&editor, 1, &accepted, &local, None)
                .unwrap()
                .1
                .is_none()
        );

        // The SDK map already matches. Changing its source still invalidates
        // a WLED review whose proposed document would otherwise be identical.
        let current_sdk =
            crate::app::device_setup::adopt_openrgb(&document, "sdk", &controller).unwrap();
        let (wled_proposal, wled_review) =
            proposed_layout(&editor, 1, &current_sdk, &local, None).unwrap();
        let wled_review = wled_review.unwrap();
        assert_eq!(wled_review.changes.len(), 1);
        assert_eq!(wled_review.changes[0].id, "wled");
        controller.led_names.swap(0, 1);
        editor.controllers.insert("sdk".into(), controller);
        assert_eq!(
            proposed_layout(&editor, 1, &current_sdk, &local, None)
                .unwrap()
                .0,
            wled_proposal
        );
        assert_eq!(
            proposed_layout(&editor, 1, &current_sdk, &local, Some(&wled_review)).unwrap_err(),
            STALE_LAYOUT_REVIEW
        );
    }

    #[test]
    fn the_common_review_detects_same_size_remapping_by_wire_index() {
        let preset = crate::app::device_setup::preset("surplife-e1").unwrap();
        let document = canvas_document(vec![preset.device_with_leds("strip", 120).unwrap()]);
        let mut proposed = document.clone();
        proposed.lighting.setup.canvas.points.reverse();
        assert!(layout_changes(&document, &proposed).is_empty());

        proposed.lighting.setup.canvas.points[0].y = 0;
        let changes = layout_changes(&document, &proposed);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].id, "strip");
        assert_eq!(changes[0].configured, changes[0].detected);
    }

    #[test]
    fn same_size_openrgb_topology_requires_review_without_remapping_the_canvas() {
        use crate::devices::openrgb;

        let controller = stand::openrgb_controller();
        let mut observed = controller.clone();
        observed.zones[0]
            .matrix
            .as_mut()
            .unwrap()
            .led_indices
            .swap(0, 1);
        let before = openrgb::topology(&controller);
        let after = openrgb::topology(&observed);
        assert_ne!(before, after);
        let mut device = crate::app::device_setup::preset("openrgb-controller")
            .unwrap()
            .device_with_leds("sdk", controller.leds)
            .unwrap();
        device.label = "SDK keys".into();
        let document = canvas_document(vec![device]);
        let binding = |topology: String| Binding::OpenRgb {
            endpoint: "127.0.0.1:6742".parse().unwrap(),
            identity: openrgb::identity(&controller),
            topology,
        };
        let previous = Local {
            version: 1,
            devices: [("sdk".into(), binding(before.clone()))].into(),
            monitors: Default::default(),
            door_brightness: 100,
        };
        let mut next = previous.clone();
        next.devices.insert("sdk".into(), binding(after.clone()));
        let mut editor = Editor::new(PathBuf::from("unused.json"), None);
        editor.controllers.insert("sdk".into(), observed);
        let review = |prior: &Local, approved: Option<&LayoutReview>| {
            let mut proposed = document.clone();
            let review = review_layout(
                &editor,
                42,
                &document,
                &mut proposed,
                (Some(prior), &next),
                vec![],
                approved,
            )?;
            assert_eq!(proposed, document);
            Ok::<_, String>(review)
        };
        let approved = review(&previous, None).unwrap().unwrap();
        assert!(approved.changes.is_empty());
        assert_eq!(
            approved.openrgb_topologies,
            [OpenRgbTopologyChange {
                id: "sdk".into(),
                label: "SDK keys".into(),
                previous: before.clone(),
                proposed: after.clone(),
            }]
        );
        assert!(
            approved
                .message(Language::En)
                .contains("OpenRGB reported a different LED layout")
        );
        assert!(approved.message(Language::En).contains("SDK keys"));
        assert!(review(&previous, Some(&approved)).unwrap().is_none());
        assert!(review(&next, None).unwrap().is_none());

        let mut changed_previous = previous;
        changed_previous
            .devices
            .insert("sdk".into(), binding("3".repeat(64)));
        assert_eq!(
            review(&changed_previous, Some(&approved)).unwrap_err(),
            STALE_LAYOUT_REVIEW
        );
    }
}
