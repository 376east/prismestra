//! Native editor and persistent session. Installed startup restores saved hardware routes.
use self::{locale::Language, shell_text::Text as ShellText};
use super::{CONTENT_LEFT, MIN_HEIGHT, MIN_WIDTH, Page, View, paint::Painter, right_panel};
use crate::{
    app::{
        config::{Groups, Project},
        document::Document,
        runtime::Runtime,
    },
    devices::Setup,
    lighting::scene::Effect,
    runtime::scene::{NoisePalette, NoiseSettings, Scene},
    schedule::{self, Target},
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ffi::OsString,
    fs::File,
    io::Read,
    mem::size_of,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    rc::Rc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::Dialogs::*,
        Controls::*,
        HiDpi::*,
        Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled},
        WindowsAndMessaging::*,
    },
};
const TBM_GETPOS: u32 = WM_USER;
mod alice;
mod brand_icon;
mod classic_properties;
mod connections;
mod first_run;
mod modern;
#[cfg(test)]
pub(crate) use modern::device_activity_for;
mod native_forms;
mod portable;
mod resident;
pub(crate) use resident::{Instance, shutdown_installed};
mod locale;
mod runtime_client;
mod screen_binding;
mod shell_text;
mod update_schedule;
mod updates;
mod web_shell;
mod window_placement;
const MODERN_RETURN: i32 = 109;
mod sources;
mod startup_ack;
use runtime_client::Client;
const CLASS: &str = "PrismestraWindow";
fn editor_ex_style(snapshot: bool) -> u32 {
    WS_EX_CONTROLPARENT | if snapshot { 0 } else { WS_EX_APPWINDOW }
}
const PRODUCT_NAME: &str = "Prismestra";
const NAV_SCENE: i32 = 101;
const NAV_DEVICES: i32 = 102;
const NAV_SCHEDULE: i32 = 103;
const NAV_AMBIENT: i32 = 104;
const NAV_LCD: i32 = 105;
const NAV_TEMPS: i32 = 106;
const NAV_SOURCES: i32 = 108;
const NAV_CONNECTIONS: i32 = 114;
const MODAL_COMMANDS: &[i32] = &[
    OPEN,
    SAVE,
    SAVE_PROFILE_COPY,
    EXPORT,
    COLOR_EDIT,
    E_FILE,
    sources::MODULE_SELECT,
    connections::CONFIGURE_PORTABLE_OPENRGB,
    connections::APPLY_OUTPUTS,
];
const E_TARGET: i32 = 701;
const E_LIST: i32 = 702;
const E_HINT: i32 = 703;
const E_VALUE: i32 = 704;
const E_CHOICE: i32 = 705;
const E_SET: i32 = 706;
const E_APPLY: i32 = 707;
const E_RESET: i32 = 708;
const E_RETRY: i32 = 709;
const E_FILE: i32 = 710;
const E_ADD: i32 = 711;
const E_REMOVE: i32 = 712;
const E_TEST: i32 = 713;
const E_PRESET: i32 = 714;
const E_NEW_LABEL: i32 = 715;
const E_LED_COUNT: i32 = 716;
const E_LED_LABEL: i32 = 717;
const E_ROUTE_DEVICE: i32 = 718;
const E_ROUTE_SOURCE: i32 = 719;
const OPEN: i32 = 110;
const SAVE: i32 = 111;
const SAVE_PROFILE_COPY: i32 = 113;
const EXPORT: i32 = 112;
const EFFECT: i32 = 201;
const BRIGHT: i32 = 202;
const SPEED: i32 = 203;
const FPS: i32 = 204;
const COLOR_INDEX: i32 = 205;
const COLOR_EDIT: i32 = 206;
const PC_ON: i32 = 207;
const DOOR_ON: i32 = 208;
const APPLY_CAPTURE: i32 = 209;
const SCHED_ON: i32 = 401;
const SCHED_PAUSE: i32 = 402;
const TIME_PC: i32 = 403;
const TIME_DOOR: i32 = 404;
const TIME_OFF: i32 = 405;
const TIMEZONE: i32 = 406;
const APPLY_SCHED: i32 = 407;
const FIRST_LABEL: i32 = 600;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn last(action: &str) -> String {
    format!("{action}: {}", std::io::Error::last_os_error())
}
fn px(value: i32, dpi: u32) -> i32 {
    ((i64::from(value) * i64::from(dpi) + 48) / 96) as i32
}
fn wall() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().min(i64::MAX as u64) as i64)
}
#[derive(Default)]
struct Options {
    native_lighting: Option<PathBuf>,
    start_connected: bool,
    project: Option<PathBuf>,
    setup: Option<PathBuf>,
    scene: Option<PathBuf>,
    state_dir: Option<PathBuf>,
    snapshot: Option<PathBuf>,
    dpi: Option<u32>,
    size: Option<(i32, i32)>,
    page: Option<Page>,
    allow_sensor_discovery: bool,
    source_discovery_page: bool,
    selftest: bool,
    no_snapshot: bool,
    classic_editor: bool,
}
fn options(args: Vec<OsString>) -> Result<Options, String> {
    let mut o = Options::default();
    let mut it = args.into_iter();
    while let Some(key) = it.next() {
        let key = key.to_str().ok_or("Invalid option encoding")?;
        if key == "--start-connected" {
            if o.start_connected {
                return Err("Duplicate start-connected option".into());
            }
            o.start_connected = true;
            continue;
        }
        if key == "--classic-editor" {
            o.classic_editor = true;
            continue;
        }
        if key == "--selftest" {
            o.selftest = true;
            continue;
        }
        if key == "--no-snapshot" {
            o.no_snapshot = true;
            continue;
        }

        if key == "--allow-sensor-discovery" {
            o.allow_sensor_discovery = true;
            continue;
        }
        let value = it.next().ok_or_else(|| format!("Missing value for{key}"))?;
        if value.to_str().is_some_and(|v| v.starts_with("--")) {
            return Err(format!("Missing value for{key}"));
        }
        match key {
            "--native-lighting" => {
                if o.native_lighting.is_some() {
                    return Err("Duplicate native lighting option".into());
                }
                o.native_lighting = Some(value.into());
            }
            "--project" => o.project = Some(value.into()),
            "--setup" => o.setup = Some(value.into()),
            "--scene" => o.scene = Some(value.into()),
            "--state-dir" => o.state_dir = Some(value.into()),
            "--snapshot" => o.snapshot = Some(value.into()),
            "--dpi" => {
                let dpi = value
                    .to_str()
                    .ok_or("Invalid DPI")?
                    .parse::<u32>()
                    .map_err(|_| "Invalid DPI")?;
                if !(96..=384).contains(&dpi) {
                    return Err("DPI must be96..384".into());
                }
                o.dpi = Some(dpi);
            }
            "--size" => {
                let text = value.to_str().ok_or("Invalid size")?;
                let (w, h) = text.split_once('x').ok_or("ExpectedWIDTHxHEIGHT")?;
                let (w, h) = (
                    w.parse::<i32>().map_err(|_| "Invalid width")?,
                    h.parse::<i32>().map_err(|_| "Invalid height")?,
                );
                if !(960..=4096).contains(&w) || !(640..=2160).contains(&h) {
                    return Err("Preview size outside960..4096x640..2160DIP".into());
                }
                o.size = Some((w, h));
            }

            "--page" => {
                o.page = Some(match value.to_str() {
                    Some("scene") => Page::Scene,
                    Some("devices") => Page::Devices,
                    Some("schedule") => Page::Schedule,
                    Some("ambient") => Page::Ambient,
                    Some("lcd") => Page::Lcd,
                    Some("temperatures") => Page::Temperatures,
                    Some("sources") => Page::Sources,
                    Some("source-discovery") => {
                        o.source_discovery_page = true;
                        Page::Sources
                    }
                    Some("connections") => Page::Connections,
                    _ => {
                        return Err(
                            "Page must be scene/devices/connections/schedule/ambient/lcd/temperatures/sources/source-discovery"
                                .into(),
                        );
                    }
                })
            }
            _ => {
                return Err(format!("Unknown option{key}"));
            }
        }
    }
    if o.no_snapshot && (!o.selftest || o.snapshot.is_some()) {
        return Err("Use --no-snapshot only with --selftest and without --snapshot".into());
    }
    if o.project.is_some() && (o.setup.is_some() || o.scene.is_some()) {
        return Err("Useproject ORsetup+scene".into());
    }
    if o.start_connected && (o.project.is_none() || o.native_lighting.is_some()) {
        return Err("Use --start-connected with --project and saved local connections".into());
    }
    if (o.native_lighting.is_some() || o.start_connected) && (o.selftest || o.snapshot.is_some()) {
        return Err("Native lighting is forbidden in snapshots and selftests".into());
    }
    if o.allow_sensor_discovery && (o.selftest || o.snapshot.is_some()) {
        return Err("Native discovery is forbidden in snapshots and selftests".into());
    }

    Ok(o)
}
fn journal_path(root: &Path, profile: Option<&Path>, document: &Document) -> PathBuf {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    if let Some(profile) = profile {
        let path = std::fs::canonicalize(profile).unwrap_or_else(|_| profile.to_path_buf());
        let name = path.to_string_lossy().to_lowercase();
        digest.update(name.as_bytes());
    }
    digest.update([0]);
    digest.update(serde_json::to_vec(&document.lighting.setup).expect("serializable setup"));
    digest.update(serde_json::to_vec(&document.lighting.groups).expect("serializable groups"));
    let hash = digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    root.join(format!("runtime-{hash}.json"))
}
fn wrap_words(text: &str, fits: impl Fn(&str) -> bool) -> String {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.into()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && !fits(&candidate) {
                lines.push(std::mem::take(&mut line));
                line.push_str(word);
            } else {
                line = candidate;
            }
        }
        lines.push(line);
    }
    lines.join("\r\n")
}
fn rates(current: u32) -> Vec<u32> {
    let mut values = vec![15, 25, 30, 48, 60, 144];
    if !values.contains(&current) {
        values.push(current);
        values.sort_unstable();
    }
    values
}
pub(crate) fn default_scene() -> Scene {
    Scene {
        effect: Effect::NoiseMap,
        colors: vec![0x120100, 0x480500, 0x961801, 0xe64005, 0xff7814],
        brightness: 60,
        speed: 8,
        fps: 25,
        temperature: 0,
        tint: 0,
        noise: NoiseSettings {
            frequency: 0.055,
            amplitude: 1.0,
            lacunarity: 0.75,
            persistence: 0.4,
            octaves: 2,
            motion: 0,
            motion_speed: 1,
        },
        noise_palette: NoisePalette::Custom,
        rainbow_width: 10,
        device_looks: Default::default(),
    }
}
fn load_project(path: &Path) -> Result<(Project, Option<Document>), String> {
    match Document::load(path) {
        Ok(document) => Ok((document.lighting.clone(), Some(document))),
        Err(document_error) => Project::load(path)
            .map(|p| (p, None))
            .map_err(|project_error| {
                format!("Неверный документ: {document_error}; {project_error}")
            }),
    }
}
fn load_profile(path: &Path, asset_root: &Path) -> Result<crate::app::bundle::Profile, String> {
    let mut prefix = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(4)
        .read_to_end(&mut prefix)
        .map_err(|e| e.to_string())?;
    if prefix == b"PK\x03\x04"
        || path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        let loaded = crate::app::bundle::load(path)?;
        let store = crate::app::assets::Store::new(asset_root.to_owned())?;
        loaded.install(&store)
    } else {
        let (p, document) = load_project(path)?;
        let document = match document {
            Some(document) => document,
            None => Document::from_lighting(p)?,
        };
        Ok(crate::app::bundle::Profile { document })
    }
}
#[cfg(test)]
fn save_project(path: &Path, project: &Project, document: Option<&Document>) -> Result<(), String> {
    if let Some(document) = document {
        let mut next = document.clone();
        next.lighting = project.clone();
        next.save(path)
    } else {
        project.save(path)
    }
}
fn project(o: &Options) -> Result<(Project, Option<Document>), String> {
    if let Some(path) = &o.project {
        return load_project(path);
    }
    let setup = if let Some(path) = &o.setup {
        Setup::load(path)?
    } else {
        Setup {
            version: 1,
            devices: vec![],
            canvas: crate::devices::Canvas {
                width: 140,
                height: 80,
                points: vec![],
            },
        }
    };
    let scene = if let Some(path) = &o.scene {
        let mut bytes = vec![];
        File::open(path)
            .map_err(|e| e.to_string())?
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 4 * 1024 * 1024 {
            return Err("Scene exceeds4MiB".into());
        }
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
    } else {
        default_scene()
    };
    let mut groups = Groups {
        pc: vec![],
        door: vec![],
    };
    for d in &setup.devices {
        if matches!(
            d.driver,
            crate::devices::Driver::DoorBle | crate::devices::Driver::SurplifeE1Pixels
        ) {
            groups.door.push(d.id.clone());
        } else {
            groups.pc.push(d.id.clone());
        }
    }
    let p = Project {
        version: 1,
        setup,
        scene,
        schedule: schedule::Config::default(),
        groups,
    };
    p.validate()?;
    Ok((p, None))
}
struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}
impl Bitmap {
    fn new(width: i32, height: i32) -> Result<Self, String> {
        if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 32 * 1024 * 1024 {
            return Err("UI buffer size outside bounds".into());
        }
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        if dc.is_null() {
            return Err(last("Create UI buffer DC"));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap =
            unsafe { CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
        if bitmap.is_null() || bits.is_null() {
            unsafe {
                DeleteDC(dc);
            }
            return Err(last("Create UI bitmap"));
        }
        let old = unsafe { SelectObject(dc, bitmap) };
        if old.is_null() || old as isize == -1 {
            unsafe {
                DeleteObject(bitmap);
                DeleteDC(dc);
            }
            return Err(last("Select UI bitmap"));
        }
        Ok(Self {
            dc,
            bitmap,
            old,
            bits: bits.cast(),
            width,
            height,
        })
    }
    fn save(&self, path: &Path) -> Result<(), String> {
        if unsafe { GdiFlush() } == 0 {
            return Err(last("Finish snapshot drawing"));
        }
        if path.exists() {
            return Err("Snapshot output already exists".into());
        }
        let raw = unsafe {
            std::slice::from_raw_parts(self.bits, self.width as usize * self.height as usize * 4)
        };
        let mut image = image::RgbImage::new(self.width as u32, self.height as u32);
        for (p, b) in image.pixels_mut().zip(raw.as_chunks::<4>().0) {
            *p = image::Rgb([b[2], b[1], b[0]]);
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        image
            .write_to(&mut file, image::ImageFormat::Png)
            .map_err(|e| e.to_string())
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
#[derive(Clone)]
enum ActiveSceneSelection {
    Saved(String),
    AppliedSnapshot { id: Option<String>, scene: Scene },
}

struct App {
    installed_profile_root: Option<PathBuf>,
    saved_pair: Option<SavedPair>,
    imported_profile: bool,
    language: Language,
    web_mode: bool,
    first_run: first_run::Startup,
    connections: connections::Editor,
    native_lighting: Option<crate::app::lighting_outputs::Local>,
    stopped_lighting: Option<crate::app::lighting_outputs::Local>,
    sources: sources::Editor,
    runtime: Client,
    asset_root: PathBuf,
    feed: super::stand::Feed,
    editor: Option<super::editor::Editor>,
    editor_dirty: bool,
    detail: String,
    was_pending: bool,
    context_revision: u64,
    profile_revision: u64,
    active_library_scene: Option<(u64, ActiveSceneSelection)>,
    scene_lamp_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    lcd_image: Vec<u8>,
    lcd_image_size: (u32, u32),
    lcd_frame: (u64, u64),
    ambient_image: Vec<crate::lighting::color::Rgb>,
    ambient_frame: (u64, u64),
    last_status: Instant,
    pending_open: Option<PendingOpen>,
    preview_owner: Option<PreviewOwner>,
    shutdown: crate::app::shutdown::Shutdown,
    painter: Painter,
    widgets: BTreeMap<i32, HWND>,
    page: Page,
    dpi: u32,
    width: i32,
    height: i32,
    buffer: Option<Bitmap>,
    dirty: bool,
    status: String,
    path: Option<PathBuf>,
    state_dir: PathBuf,
    portable_openrgb_setup: bool,
    groups: [bool; 2],
}
struct SavedPair {
    baseline: crate::app::first_run::Baseline,
    document: Document,
    local: Option<crate::app::lighting_outputs::Local>,
}

impl SavedPair {
    fn read(state: &Path, profile: &Path, document: &Document) -> Result<Self, String> {
        let local = crate::app::lighting_outputs::Local::read_draft(
            &state.join("lighting-local.json"),
            document,
        )
        .ok();
        let baseline = if let Some(local) = &local {
            crate::app::first_run::baseline(state, profile, document, local)?
        } else {
            crate::app::first_run::baseline_for_repair(state, profile, document)?
        };
        Ok(Self {
            baseline,
            document: document.clone(),
            local,
        })
    }
}

struct PendingOpen {
    runtime: Runtime,
    path: PathBuf,
    keep_outputs: bool,
}

#[derive(Clone)]
struct ProfileLocation {
    path: Option<PathBuf>,
    imported: bool,
    dirty: bool,
    saved_baseline: Option<crate::app::first_run::Baseline>,
}

struct PreviewOwner {
    runtime: Client,
    local: Option<crate::app::lighting_outputs::Local>,
    stopped: Option<crate::app::lighting_outputs::Local>,
    location: ProfileLocation,
}

fn select_output_runtime<'a>(edited: &'a Client, retained: Option<&'a Client>) -> &'a Client {
    retained.unwrap_or(edited)
}

impl App {
    fn output_runtime(&self) -> &Client {
        select_output_runtime(
            &self.runtime,
            self.preview_owner.as_ref().map(|owner| &owner.runtime),
        )
    }

    fn output_runtime_mut(&mut self) -> &mut Client {
        match &mut self.preview_owner {
            Some(owner) => &mut owner.runtime,
            None => &mut self.runtime,
        }
    }

    fn take_preview_owner(&mut self) -> Option<ProfileLocation> {
        let owner = self.preview_owner.take()?;
        self.runtime = owner.runtime;
        self.native_lighting = owner.local;
        self.stopped_lighting = owner.stopped;
        Some(owner.location)
    }

    fn restore_profile_location(&mut self, location: ProfileLocation) {
        self.path = location.path;
        self.imported_profile = location.imported;
        self.dirty = location.dirty;
        self.profile_revision = self.profile_revision.wrapping_add(1);
        self.context_revision = self.context_revision.wrapping_add(1);
    }

    fn set_lighting_group(&mut self, target: Target, on: bool) -> Result<(), String> {
        if on && let Some(local) = &self.stopped_lighting {
            if self.runtime.pending_configuration() || self.connection_switching() {
                return Err("Дождитесь применения подключений.".into());
            }
            self.runtime.with(|runtime, _| {
                let document = runtime.document().clone();
                let journal = journal_path(&self.state_dir, self.path.as_deref(), &document);
                let outputs = local.prepare(&document, &self.asset_root)?;
                let mut candidate = Runtime::new(document, Some(journal))?;
                candidate.inherit_managed_ownership(runtime);
                // Stage under the existing coordinator so only one runtime can tick the journal.
                candidate.resume_startup_outputs(
                    &self.state_dir,
                    local,
                    outputs,
                    target,
                    runtime.autonomous_rgb(),
                )?;
                *runtime = candidate;
                Ok(())
            })?;
            self.native_lighting = self.stopped_lighting.take();
            self.startup_output_labels();
            return Ok(());
        }
        self.runtime.set_group(target, on)
    }

    fn attach_outputs(&mut self) -> Result<(), String> {
        if let Some(local) = &self.native_lighting {
            self.runtime
                .with(|r, _| local.attach_missing(r, &self.asset_root))
        } else {
            self.runtime
                .with(|r, _| super::stand::attach_missing(r, &self.asset_root, &self.feed))
        }
    }
    fn view(&self) -> View<'_> {
        View {
            english: self.language == Language::En,
            native_lighting: self.native_lighting.is_some(),
            project: self.runtime.project(),
            colors: self.runtime.colors(),
            page: self.page,
            status: classic_status_text(
                self.native_startup_status().unwrap_or(&self.status),
                self.language,
            ),
            dirty: self.dirty,
            pc_on: self.runtime.group_on(Target::Pc),
            door_on: self.runtime.group_on(Target::Door),
            detail: if self.page == Page::Connections && self.saved_pair.is_some() {
                self.language.text(
                    "Сохраните черновик, примените подключения и сохраните профиль для следующего запуска.",
                    "Save the draft, apply the connections, then save the profile for the next launch.",
                )
            } else if self.page == Page::Connections {
                self.language.text(
                    "Локальные привязки хранятся отдельно от профиля. Сохранение не включает устройства.",
                    "Local bindings are stored separately from the profile. Saving does not turn on devices.",
                )
            } else if self.page == Page::Sources {
                self.language.text(
                    "Локальные датчики · сохранение настроек не запускает оборудование",
                    "Local sensors · Saving settings does not start hardware",
                )
            } else {
                &self.detail
            },
            lcd_preview: if self.lcd_image.is_empty() {
                None
            } else {
                Some(super::Surface {
                    width: self.lcd_image_size.0,
                    height: self.lcd_image_size.1,
                    bgra: &self.lcd_image,
                })
            },
            ambient_colors: (!self.ambient_image.is_empty())
                .then_some(self.ambient_image.as_slice()),
            lcd_hint: match self
                .runtime
                .document()
                .lcd
                .get(self.editor.as_ref().map_or(0, |e| e.index))
            {
                Some(entry) if !entry.config.has_content() => self.language.text(
                    "Выберите фон или включите панель температур",
                    "Choose a background or enable the temperature panel",
                ),
                Some(entry) if !entry.config.enabled => self
                    .language
                    .text("Включите воспроизведение", "Turn on LCD output"),
                Some(entry)
                    if self
                        .runtime
                        .lcd_status(&entry.device)
                        .is_some_and(|s| s.error.is_some()) =>
                {
                    self.language.text(
                        "Нет кадра.\nПроверьте настройки LCD.",
                        "No frame.\nCheck the LCD settings.",
                    )
                }
                Some(_) => self.language.text("Подготовка кадра…", "Preparing frame…"),
                None => self.language.text("LCD не добавлен", "No LCD added"),
            },
        }
    }
    fn combo_index(&self, id: i32) -> Option<usize> {
        let index = unsafe { SendMessageW(self.h(id), CB_GETCURSEL, 0, 0) };
        (index >= 0).then_some(index as usize)
    }
    fn control(
        &mut self,
        parent: HWND,
        id: i32,
        class: &str,
        text: &str,
        style: u32,
    ) -> Result<(), String> {
        if self.widgets.contains_key(&id) {
            return Err(format!("Duplicate native control ID: {id}"));
        }
        let handle = unsafe {
            CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                0,
                0,
                10,
                10,
                parent,
                id as usize as HMENU,
                GetModuleHandleW(null()),
                null(),
            )
        };
        if handle.is_null() {
            return Err(last("Create native control"));
        }
        unsafe {
            SendMessageW(handle, WM_SETFONT, self.painter.body_font() as usize, 1);
        }
        self.widgets.insert(id, handle);
        Ok(())
    }
    fn build(&mut self, parent: HWND, language: Language) -> Result<(), String> {
        let installed = self.installed_profile_root.is_some();
        self.control(
            parent,
            MODERN_RETURN,
            "BUTTON",
            ShellText::ModernEditor.get(language),
            BS_PUSHBUTTON as u32,
        )?;
        for (id, text) in [
            (NAV_SCENE, ShellText::Scene.get(language)),
            (NAV_DEVICES, ShellText::Devices.get(language)),
            (NAV_CONNECTIONS, ShellText::Connections.get(language)),
            (NAV_SCHEDULE, ShellText::Schedule.get(language)),
            (NAV_AMBIENT, ShellText::ScreenLighting.get(language)),
            (NAV_LCD, "LCD"),
            (NAV_TEMPS, ShellText::Temperatures.get(language)),
            (NAV_SOURCES, ShellText::Sensors.get(language)),
        ] {
            self.control(
                parent,
                id,
                "BUTTON",
                text,
                BS_AUTORADIOBUTTON as u32
                    | BS_PUSHLIKE as u32
                    | if id == NAV_SCENE { WS_GROUP } else { 0 },
            )?;
        }
        self.control(
            parent,
            OPEN,
            "BUTTON",
            ShellText::OpenProfile.get(language),
            BS_PUSHBUTTON as u32,
        )?;
        self.control(
            parent,
            SAVE,
            "BUTTON",
            if installed {
                language.text("Сохранить профиль", "Save profile")
            } else {
                ShellText::SaveProfile.get(language)
            },
            BS_PUSHBUTTON as u32,
        )?;
        if installed {
            self.control(
                parent,
                SAVE_PROFILE_COPY,
                "BUTTON",
                language.text("Сохранить копию…", "Save a copy…"),
                BS_PUSHBUTTON as u32,
            )?;
        }
        self.control(
            parent,
            EXPORT,
            "BUTTON",
            ShellText::ExportZip.get(language),
            BS_PUSHBUTTON as u32,
        )?;
        self.control(
            parent,
            EFFECT,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        )?;
        for &effect in Effect::ALL {
            self.add(
                EFFECT,
                language.text(effect.label(), effect.english_label()),
            );
        }
        self.control(
            parent,
            APPLY_CAPTURE,
            "BUTTON",
            language.text("Применить источник", "Apply source"),
            BS_PUSHBUTTON as u32,
        )?;
        self.control(
            parent,
            BRIGHT,
            "msctls_trackbar32",
            "",
            TBS_HORZ | TBS_NOTICKS,
        )?;
        self.control(
            parent,
            SPEED,
            "msctls_trackbar32",
            "",
            TBS_HORZ | TBS_NOTICKS,
        )?;
        self.control(
            parent,
            FPS,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        )?;
        self.control(
            parent,
            COLOR_INDEX,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        )?;
        self.control(
            parent,
            COLOR_EDIT,
            "BUTTON",
            language.text("Изменить…", "Edit…"),
            BS_PUSHBUTTON as u32,
        )?;
        self.control(
            parent,
            PC_ON,
            "BUTTON",
            if self.native_lighting.is_some() {
                language.text("Подсветка ПК", "PC lighting")
            } else {
                language.text("ПК в предпросмотре", "Preview PC lighting")
            },
            BS_AUTOCHECKBOX as u32,
        )?;
        self.control(
            parent,
            DOOR_ON,
            "BUTTON",
            if self.native_lighting.is_some() {
                language.text("Лента у двери", "Door strip")
            } else {
                language.text("Лента в предпросмотре", "Preview the strip")
            },
            BS_AUTOCHECKBOX as u32,
        )?;
        self.control(
            parent,
            SCHED_ON,
            "BUTTON",
            match (language, self.native_lighting.is_some()) {
                (Language::En, _) => ShellText::EnableSchedule.get(language),
                (Language::Ru, true) => "Включить расписание подсветки",
                (Language::Ru, false) => "Включить расписание предпросмотра",
            },
            BS_AUTOCHECKBOX as u32,
        )?;
        self.control(
            parent,
            SCHED_PAUSE,
            "BUTTON",
            ShellText::PauseSchedule.get(language),
            BS_AUTOCHECKBOX as u32,
        )?;
        for (id, text) in [
            (TIME_PC, "10:00"),
            (TIME_DOOR, "17:00"),
            (TIME_OFF, "02:00"),
            (TIMEZONE, "Europe/Moscow"),
        ] {
            self.control(parent, id, "EDIT", text, WS_BORDER | ES_AUTOHSCROLL as u32)?;
        }
        self.control(
            parent,
            APPLY_SCHED,
            "BUTTON",
            match (language, self.native_lighting.is_some()) {
                (Language::En, _) => ShellText::ApplySchedule.get(language),
                (Language::Ru, true) => "Применить к устройствам",
                (Language::Ru, false) => "Применить к предпросмотру",
            },
            BS_PUSHBUTTON as u32,
        )?;
        for (i, text) in [
            language.text("Режим", "Effect"),
            language.text("Яркость", "Brightness"),
            language.text("Скорость", "Speed"),
            language.text("Частота", "Frame rate"),
            language.text("Цвет палитры", "Palette color"),
            if language == Language::En {
                "Primary lighting on"
            } else {
                "ПК включается"
            },
            if language == Language::En {
                "Secondary lighting on"
            } else {
                "Лента включается"
            },
            if language == Language::En {
                "All lights off"
            } else {
                "Всё выключается"
            },
            ShellText::TimeZone.get(language),
        ]
        .into_iter()
        .enumerate()
        {
            self.control(parent, FIRST_LABEL + i as i32, "STATIC", text, 0)?;
            unsafe {
                SetWindowLongPtrW(
                    self.h(FIRST_LABEL + i as i32),
                    GWL_STYLE,
                    GetWindowLongPtrW(self.h(FIRST_LABEL + i as i32), GWL_STYLE)
                        & !(WS_TABSTOP as isize),
                );
            }
        }
        self.build_editor(parent)?;
        self.build_sources(parent)?;
        self.build_connections(parent)?;
        self.sync();
        Ok(())
    }
    fn h(&self, id: i32) -> HWND {
        if self.widgets.is_empty() {
            null_mut()
        } else {
            self.widgets[&id]
        }
    }
    fn add(&self, id: i32, text: &str) {
        unsafe {
            SendMessageW(self.h(id), CB_ADDSTRING, 0, wide(text).as_ptr() as isize);
        }
    }
    fn set_text(&self, id: i32, text: &str) {
        unsafe {
            SetWindowTextW(self.h(id), wide(text).as_ptr());
        }
    }
    fn checked(&self, id: i32) -> bool {
        unsafe { SendMessageW(self.h(id), BM_GETCHECK, 0, 0) == BST_CHECKED as isize }
    }
    fn set_check(&self, id: i32, checked: bool) {
        unsafe {
            SendMessageW(
                self.h(id),
                BM_SETCHECK,
                if checked { BST_CHECKED } else { BST_UNCHECKED } as usize,
                0,
            );
        }
    }
    fn text(&self, id: i32) -> String {
        let mut b = [0u16; 512];
        let count = unsafe { GetWindowTextW(self.h(id), b.as_mut_ptr(), b.len() as i32) };
        String::from_utf16_lossy(&b[..count.max(0) as usize])
    }
    fn sync(&mut self) {
        let p = self.runtime.project();
        let language = self.language;
        let index = Effect::ALL
            .iter()
            .position(|&effect| effect == p.scene.effect)
            .unwrap_or_default();
        unsafe {
            SendMessageW(self.h(EFFECT), CB_SETCURSEL, index, 0);
            SendMessageW(self.h(BRIGHT), TBM_SETRANGE, 0, 100 << 16);
            SendMessageW(self.h(BRIGHT), TBM_SETPOS, 1, p.scene.brightness as isize);
            SendMessageW(self.h(SPEED), TBM_SETRANGE, 0, 100 << 16);
            SendMessageW(
                self.h(SPEED),
                TBM_SETPOS,
                1,
                p.scene.effect.normalized_speed(p.scene.speed).unwrap_or(0) as isize,
            );
        }
        self.set_text(
            FIRST_LABEL + 1,
            &format!(
                "{} · {}%",
                language.text("Яркость", "Brightness"),
                p.scene.brightness
            ),
        );
        let clock_label = match p.scene.effect {
            effect if effect.uses_audio() => Some(language.text("Системный звук", "System audio")),
            Effect::DayNight => Some(language.text("Местное время", "Local time")),
            Effect::ThermalTint | Effect::ThermalGauge => {
                Some(language.text("Источники температуры", "Temperature sources"))
            }
            _ => None,
        };
        let label = clock_label.map_or_else(
            || format!("{} · {}", language.text("Скорость", "Speed"), p.scene.speed),
            |name| format!("{} · {name}", language.text("Источник", "Source")),
        );
        self.set_text(FIRST_LABEL + 2, &label);
        unsafe {
            EnableWindow(self.h(SPEED), i32::from(clock_label.is_none()));
            EnableWindow(
                self.h(APPLY_CAPTURE),
                i32::from(
                    self.native_lighting.is_some()
                        && p.scene.effect.needs_explicit_capture()
                        && !self.runtime.read(Runtime::capture_authorized),
                ),
            );
        }
        let rates = rates(p.scene.fps);
        let color_index = unsafe { SendMessageW(self.h(COLOR_INDEX), CB_GETCURSEL, 0, 0) }.max(0);
        unsafe {
            SendMessageW(self.h(FPS), CB_RESETCONTENT, 0, 0);
        }
        for n in &rates {
            self.add(FPS, &format!("{n} {}", language.text("кадров/с", "fps")));
        }
        unsafe {
            SendMessageW(
                self.h(FPS),
                CB_SETCURSEL,
                rates.iter().position(|n| *n == p.scene.fps).unwrap_or(1),
                0,
            );
            SendMessageW(self.h(COLOR_INDEX), CB_RESETCONTENT, 0, 0);
        }
        for (i, c) in p.scene.colors.iter().enumerate() {
            self.add(
                COLOR_INDEX,
                &format!("{} {} · #{c:06X}", language.text("Цвет", "Color"), i + 1),
            );
        }
        unsafe {
            SendMessageW(
                self.h(COLOR_INDEX),
                CB_SETCURSEL,
                (color_index as usize).min(p.scene.colors.len() - 1),
                0,
            );
        }
        self.groups = [
            self.runtime.group_on(Target::Pc),
            self.runtime.group_on(Target::Door),
        ];
        self.set_check(PC_ON, self.groups[0]);
        self.set_check(DOOR_ON, self.groups[1]);
        self.set_check(SCHED_ON, p.schedule.enabled);
        self.set_check(SCHED_PAUSE, p.schedule.paused);
        for (id, minute) in [TIME_PC, TIME_DOOR, TIME_OFF]
            .into_iter()
            .zip(p.schedule.times)
        {
            self.set_text(id, &format!("{:02}:{:02}", minute / 60, minute % 60));
        }
        self.set_text(TIMEZONE, &p.schedule.timezone);
        self.refresh_devices();
    }
    fn pos(&self, id: i32, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            MoveWindow(
                self.h(id),
                px(x, self.dpi),
                px(y, self.dpi),
                px(w, self.dpi),
                px(h, self.dpi),
                1,
            );
        }
    }
    fn layout(&mut self, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.buffer = None;
        let (w, h) = (
            (i64::from(width) * 96 / i64::from(self.dpi)) as i32,
            (i64::from(height) * 96 / i64::from(self.dpi)) as i32,
        );
        for (id, y) in [
            (NAV_SCENE, 112),
            (NAV_DEVICES, 146),
            (NAV_CONNECTIONS, 180),
            (NAV_SCHEDULE, 214),
            (NAV_AMBIENT, 248),
            (NAV_LCD, 282),
            (NAV_TEMPS, 316),
            (NAV_SOURCES, 350),
        ] {
            self.pos(id, 16, y, 132, 32);
        }
        self.pos(MODERN_RETURN, 16, 72, 156, 32);
        self.pos(OPEN, 16, h - 132, 132, 32);
        self.pos(SAVE, 16, h - 92, 132, 32);
        if self.widgets.contains_key(&SAVE_PROFILE_COPY) {
            self.pos(SAVE_PROFILE_COPY, 16, h - 52, 132, 32);
        }
        self.pos(EXPORT, 16, h - 172, 132, 32);
        // Native list rows need breathing room independently of the font.
        // Reapply on DPI changes as well as the initial layout.
        unsafe {
            SendMessageW(
                self.h(E_LIST),
                LB_SETITEMHEIGHT,
                0,
                px(26, self.dpi) as isize,
            );
        }
        let r = right_panel(w);
        for (id, y) in [(EFFECT, 166), (FPS, 392), (COLOR_INDEX, 464)] {
            self.pos(id, r, y, if id == COLOR_INDEX { 144 } else { 280 }, 250);
        }
        self.pos(COLOR_EDIT, r + 152, 464, 128, 30);
        self.pos(BRIGHT, r, 244, 280, 28);
        self.pos(SPEED, r, 318, 280, 28);
        self.pos(PC_ON, r, 522, 280, 28);
        self.pos(DOOR_ON, r, 554, 280, 28);
        self.pos(APPLY_CAPTURE, r, 589, 280, 30);
        for (i, y) in [142, 220, 294, 368, 440].into_iter().enumerate() {
            self.pos(FIRST_LABEL + i as i32, r, y, 280, 22);
        }
        self.pos(SCHED_ON, CONTENT_LEFT, 190, 450, 28);
        self.pos(SCHED_PAUSE, CONTENT_LEFT, 228, 450, 28);
        for (i, id) in [TIME_PC, TIME_DOOR, TIME_OFF, TIMEZONE]
            .into_iter()
            .enumerate()
        {
            let y = 278 + i as i32 * 44;
            self.pos(FIRST_LABEL + 5 + i as i32, CONTENT_LEFT, y, 180, 24);
            self.pos(
                id,
                CONTENT_LEFT + 196,
                y,
                if id == TIMEZONE { 280 } else { 110 },
                28,
            );
        }
        self.pos(APPLY_SCHED, CONTENT_LEFT + 510, 254, 230, 34);
        self.editor_layout(w, h);
        self.sources_layout(w, h);
        self.connections_layout(w, h);
        self.show_page();
    }
    fn show_page(&self) {
        if self.web_mode {
            for hwnd in self.widgets.values() {
                unsafe {
                    ShowWindow(*hwnd, SW_HIDE);
                }
            }
            return;
        }
        for id in [
            NAV_SCENE,
            NAV_DEVICES,
            NAV_SCHEDULE,
            NAV_AMBIENT,
            NAV_LCD,
            NAV_TEMPS,
            NAV_SOURCES,
            NAV_CONNECTIONS,
        ] {
            self.set_check(
                id,
                (id == NAV_SCENE && self.page == Page::Scene)
                    || (id == NAV_DEVICES && self.page == Page::Devices)
                    || (id == NAV_SCHEDULE && self.page == Page::Schedule)
                    || (id == NAV_AMBIENT && self.page == Page::Ambient)
                    || (id == NAV_LCD && self.page == Page::Lcd)
                    || (id == NAV_TEMPS && self.page == Page::Temperatures)
                    || (id == NAV_SOURCES && self.page == Page::Sources)
                    || (id == NAV_CONNECTIONS && self.page == Page::Connections),
            );
        }
        for (id, hwnd) in &self.widgets {
            let show = if connections::is_control(*id) {
                self.connection_visible(*id)
            } else if sources::is_control(*id) {
                self.source_visible(*id)
            } else if (E_TARGET..=E_ROUTE_SOURCE).contains(id) {
                let settings = self.settings_page();
                settings
                    && match *id {
                        E_CHOICE => self.selected_field().is_some_and(|f| !f.choices.is_empty()),
                        E_VALUE => self.selected_field().is_none_or(|f| f.choices.is_empty()),
                        E_FILE => self.selected_field().is_some_and(|f| f.file),
                        E_ADD => true,
                        E_REMOVE => matches!(
                            self.page,
                            Page::Temperatures | Page::Devices | Page::Ambient
                        ),
                        E_NEW_LABEL => matches!(self.page, Page::Devices | Page::Ambient),
                        E_ROUTE_DEVICE | E_ROUTE_SOURCE => self.page == Page::Ambient,
                        E_PRESET | E_LED_COUNT | E_LED_LABEL => self.page == Page::Devices,
                        E_TEST => self.editor_test_available(),
                        _ => true,
                    }
            } else if (FIRST_LABEL..FIRST_LABEL + 9).contains(id) {
                if *id < FIRST_LABEL + 5 {
                    self.page == Page::Scene
                } else {
                    self.page == Page::Schedule
                }
            } else if (200..300).contains(id) {
                self.page == Page::Scene
            } else if (400..500).contains(id) {
                self.page == Page::Schedule
            } else {
                true
            };
            unsafe {
                ShowWindow(*hwnd, if show { SW_SHOWNA } else { SW_HIDE });
            }
        }
        if self.shutdown.active() {
            for hwnd in self.widgets.values() {
                unsafe {
                    EnableWindow(*hwnd, 0);
                }
            }
        }
    }

    fn request_close(&mut self) {
        if !self.widgets.is_empty()
            && let Err(error) = self.guard_connections_close()
        {
            self.status = error;
            self.show_page();
            return;
        }
        if !self.widgets.is_empty()
            && let Err(error) = self.guard_sources_exit()
        {
            self.status = error;
            self.show_page();
            return;
        }

        self.begin_shutdown();
    }
    fn begin_shutdown(&mut self) {
        alice::cancel_lamp_on_shutdown(&mut self.scene_lamp_cancel);
        self.first_run
            .cancel(first_run::CancellationReason::Shutdown);
        self.sources.release_lighting();
        self.connections.cancel_find();
        self.sources.scan.cancel();
        if let Some(pending) = &mut self.pending_open {
            pending.runtime.stop();
        }
        let output = self
            .preview_owner
            .as_mut()
            .map_or(&mut self.runtime, |owner| &mut owner.runtime);
        if let Err(error) = output.request_shutdown(&mut self.shutdown) {
            self.status = error;
            return;
        }
        self.keep_committed_connections_on_stop();
        self.status = self.shutdown.message();
        self.show_page();
    }
    fn close_ready(&mut self) -> bool {
        self.shutdown.phase() == crate::app::shutdown::Phase::Ready
            && self.first_run.drained()
            && self.output_runtime_mut().drained()
            && self.sources.scan.is_idle()
            && self.connections.scan.is_idle()
            && self.sources.drained()
            && self
                .pending_open
                .as_mut()
                .is_none_or(|pending| pending.runtime.drained())
    }
    fn build_editor(&mut self, parent: HWND) -> Result<(), String> {
        self.control(
            parent,
            E_TARGET,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        )?;
        self.control(
            parent,
            E_LIST,
            "LISTBOX",
            "",
            WS_BORDER | WS_VSCROLL | LBS_NOTIFY as u32,
        )?;
        self.control(parent, E_HINT, "STATIC", "", 0)?;
        let language = self.language;
        self.control(
            parent,
            E_NEW_LABEL,
            "STATIC",
            language.text("Новое устройство", "New device"),
            0,
        )?;
        for id in [E_ROUTE_DEVICE, E_ROUTE_SOURCE] {
            self.control(
                parent,
                id,
                "COMBOBOX",
                "",
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
            )?;
        }
        self.control(
            parent,
            E_PRESET,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        )?;
        for preset in crate::app::device_setup::catalog() {
            let label = if language == Language::En {
                native_forms::english_device_preset_label(preset.id).unwrap_or(preset.label)
            } else {
                preset.label
            };
            self.add(E_PRESET, label);
        }
        self.control(parent, E_LED_LABEL, "STATIC", "LED", 0)?;
        self.control(
            parent,
            E_LED_COUNT,
            "EDIT",
            "",
            WS_BORDER | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32,
        )?;
        unsafe {
            SendMessageW(self.h(E_PRESET), CB_SETCURSEL, 0, 0);
        }
        self.control(
            parent,
            E_VALUE,
            "EDIT",
            "",
            WS_BORDER | ES_AUTOHSCROLL as u32,
        )?;
        self.control(
            parent,
            E_CHOICE,
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        )?;
        for (id, text) in [
            (E_SET, language.text("Изменить", "Edit")),
            (E_APPLY, language.text("Применить", "Apply")),
            (E_RESET, language.text("Сбросить", "Discard")),
            (E_RETRY, language.text("Повторить", "Retry")),
            (E_FILE, language.text("Выбрать файл…", "Choose file…")),
            (E_ADD, language.text("Добавить", "Add")),
            (E_REMOVE, language.text("Удалить", "Remove")),
            (E_TEST, language.text("Тестовый кадр", "Test frame")),
        ] {
            self.control(parent, id, "BUTTON", text, BS_PUSHBUTTON as u32)?;
        }
        unsafe {
            for id in [E_HINT, E_NEW_LABEL, E_LED_LABEL] {
                let h = self.h(id);
                SetWindowLongPtrW(
                    h,
                    GWL_STYLE,
                    GetWindowLongPtrW(h, GWL_STYLE) & !(WS_TABSTOP as isize),
                );
            }
        }
        self.reset_editor(0);
        Ok(())
    }
    fn settings_page(&self) -> bool {
        matches!(
            self.page,
            Page::Devices | Page::Ambient | Page::Lcd | Page::Temperatures
        )
    }
    fn reset_editor(&mut self, index: usize) {
        self.sources.discard_lcd_sensor_draft();
        self.lcd_image.clear();
        self.ambient_image.clear();
        self.lcd_frame = (0, 0);
        self.ambient_frame = (0, 0);
        self.editor = if self.settings_page() {
            Some(super::editor::Editor {
                document: self.runtime.document().clone(),
                page: self.page,
                index,
            })
        } else {
            None
        };
        self.editor_dirty = false;
        self.refresh_editor(true);
    }
    fn reset_editor_preserving_device(&mut self, index: usize) {
        let index = self
            .editor
            .as_ref()
            .filter(|editor| self.page == Page::Devices && editor.page == Page::Devices)
            .map_or(index, |editor| {
                editor.device_index_in(self.runtime.document())
            });
        self.reset_editor(index);
    }
    fn selected_field(&self) -> Option<super::editor::Field> {
        let row = unsafe { SendMessageW(self.h(E_LIST), LB_GETCURSEL, 0, 0) };
        self.editor.as_ref()?.fields().into_iter().nth(row as usize)
    }
    fn refresh_editor(&mut self, targets: bool) {
        let language = self.language;
        self.detail = match self.page {
            Page::Ambient if self.editor.as_ref().is_some_and(|e| e.document.ambient.routes.is_empty()
                && e.ambient_candidates().is_empty()) =>
                language.text("Добавьте ленту в «Устройствах» и выберите назначение «От экрана».", "Add a strip in Devices and select Screen lighting as its output mode."),
            Page::Ambient => self.editor.as_ref()
                .and_then(super::editor::Editor::ambient_route_notice)
                .map_or_else(
                    || language.text("Источник здесь логический. Предпросмотр получает только явно включённый тестовый кадр.", "The source is a profile reference. The preview uses a test frame when you request it."),
                    |notice| language.text(notice, "This Home Assistant light uses an older screen-lighting route. Select Shared canvas in Devices, then turn the light back on."),
                ),
            Page::Lcd if self.editor.as_ref().is_some_and(|e| e.document.lcd.is_empty()) =>
                language.text("Добавьте TT LCD кнопкой ниже, затем выберите анимацию.", "Add a TT LCD, then choose a background or animation."),
            Page::Lcd => language.text("Анимация и панель температур. Передача выполняется в памяти, без доступа к помпе.", "Configure display media and the temperature panel. The preview runs in memory."),
            Page::Temperatures => language.text("Логические источники. Тестовые показания задаются отдельной кнопкой и действуют 5 секунд.", "Profile temperature sources. A test reading lasts five seconds."),
            _ => "",
        }.into();
        self.refresh_devices();
        if targets {
            if self.page == Page::Ambient {
                unsafe {
                    SendMessageW(self.h(E_ROUTE_DEVICE), CB_RESETCONTENT, 0, 0);
                    SendMessageW(self.h(E_ROUTE_SOURCE), CB_RESETCONTENT, 0, 0);
                }
                self.add(
                    E_ROUTE_SOURCE,
                    self.language
                        .text("Новый источник (без привязки)", "New source (unbound)"),
                );
                if let Some(e) = &self.editor {
                    for (_, label) in e.ambient_candidates() {
                        self.add(E_ROUTE_DEVICE, &label);
                    }
                    for source in &e.document.ambient.sources {
                        self.add(E_ROUTE_SOURCE, &source.key);
                    }
                }
                unsafe {
                    SendMessageW(self.h(E_ROUTE_DEVICE), CB_SETCURSEL, 0, 0);
                    SendMessageW(self.h(E_ROUTE_SOURCE), CB_SETCURSEL, 0, 0);
                }
            }
            unsafe {
                SendMessageW(self.h(E_TARGET), CB_RESETCONTENT, 0, 0);
            }
            if let Some(e) = &self.editor {
                for name in super::editor::Editor::targets(&e.document, self.page) {
                    self.add(E_TARGET, &name);
                }
                unsafe {
                    SendMessageW(self.h(E_TARGET), CB_SETCURSEL, e.index, 0);
                }
            }
        }
        let row = unsafe { SendMessageW(self.h(E_LIST), LB_GETCURSEL, 0, 0) }.max(0) as usize;
        unsafe {
            SendMessageW(self.h(E_LIST), LB_RESETCONTENT, 0, 0);
        }
        let fields = self.editor.as_ref().map(|e| e.fields()).unwrap_or_default();
        for field in &fields {
            let f = classic_properties::for_display(field.clone(), self.page, self.language);
            let value = f
                .choices
                .iter()
                .find(|(_, v)| v == &f.value)
                .map_or(f.value.as_str(), |(label, _)| label.as_str());
            let text = format!("{}: {}", f.label, value);
            unsafe {
                SendMessageW(
                    self.h(E_LIST),
                    LB_ADDSTRING,
                    0,
                    wide(&text).as_ptr() as isize,
                );
            }
        }
        if !fields.is_empty() {
            unsafe {
                SendMessageW(self.h(E_LIST), LB_SETCURSEL, row.min(fields.len() - 1), 0);
            }
        }
        self.refresh_field();
    }
    fn refresh_field(&self) {
        unsafe {
            SendMessageW(self.h(E_CHOICE), CB_RESETCONTENT, 0, 0);
        }
        if let Some(f) = self.selected_field() {
            let f = classic_properties::for_display(f, self.page, self.language);
            self.set_text(E_HINT, &self.wrap_hint(&format!("{}\n{}", f.label, f.hint)));
            self.set_text(E_VALUE, &f.value);
            for (label, _) in &f.choices {
                self.add(E_CHOICE, label);
            }
            if let Some(index) = f.choices.iter().position(|(_, v)| v == &f.value) {
                unsafe {
                    SendMessageW(self.h(E_CHOICE), CB_SETCURSEL, index, 0);
                }
            }
        } else {
            let hint = match self.page {
                Page::Ambient => self.language.text(
                    "Выберите связь с экраном или добавьте новую слева.",
                    "Select a screen route or add one on the left.",
                ),
                Page::Lcd => self.language.text(
                    "Выберите LCD или добавьте новый кнопкой слева.",
                    "Select an LCD or add one on the left.",
                ),
                _ => self.language.text(
                    "Выберите устройство или источник.",
                    "Select a device or source.",
                ),
            };
            self.set_text(E_HINT, &self.wrap_hint(hint));
            self.set_text(E_VALUE, "");
        }
        self.editor_buttons();
        self.show_page();
    }
    fn wrap_hint(&self, text: &str) -> String {
        self.wrap_control_text(E_HINT, text, px(274, self.dpi))
    }
    fn wrap_control_text(&self, id: i32, text: &str, max: i32) -> String {
        let hwnd = self.h(id);
        let hdc = unsafe { GetDC(hwnd) };
        if hdc.is_null() {
            return text.into();
        }
        let old = unsafe { SelectObject(hdc, self.painter.body_font()) };
        let result = wrap_words(text, |line| {
            let wide = wide(line);
            let mut size = SIZE::default();
            unsafe {
                GetTextExtentPoint32W(hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut size) != 0
                    && size.cx <= max
            }
        });
        unsafe {
            SelectObject(hdc, old);
            ReleaseDC(hwnd, hdc);
        }
        result
    }
    fn editor_test_available(&self) -> bool {
        match self.page {
            Page::Ambient => self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.can_test_ambient_capture(self.runtime.document())),
            Page::Temperatures => true,
            _ => false,
        }
    }
    fn editor_buttons(&self) {
        let pending = self.runtime.pending_configuration()
            || self.connection_switching()
            || self.pending_open.is_some();
        let field = self.selected_field();
        for (id, enabled) in [
            (E_SET, field.as_ref().is_some_and(|f| !f.file) && !pending),
            (E_FILE, field.as_ref().is_some_and(|f| f.file) && !pending),
            (E_APPLY, self.editor_dirty && !pending),
            (E_RESET, self.editor_dirty || pending),
            (
                E_RETRY,
                self.runtime.configuration_error().is_some() || self.runtime.error().is_some(),
            ),
            (E_TARGET, !pending),
            (E_PRESET, !pending),
            (E_ROUTE_DEVICE, !pending),
            (E_ROUTE_SOURCE, !pending),
            (E_LED_COUNT, !pending),
            (E_VALUE, !pending),
            (E_CHOICE, !pending),
            (E_LIST, !pending),
            (E_TEST, !pending && self.editor_test_available()),
            (
                E_ADD,
                !pending
                    && (self.page != Page::Ambient
                        || unsafe {
                            SendMessageW(self.h(E_ROUTE_DEVICE), CB_GETCURSEL, 0, 0) >= 0
                        }),
            ),
            (
                E_REMOVE,
                !pending
                    && self.editor.as_ref().is_some_and(|e| {
                        if self.page == Page::Devices {
                            e.document.lighting.setup.devices.get(e.index).is_some()
                        } else if self.page == Page::Ambient {
                            e.document.ambient.routes.get(e.index).is_some()
                        } else {
                            e.document.temperatures.sources.get(e.index).is_some()
                        }
                    }),
            ),
        ] {
            unsafe {
                EnableWindow(self.h(id), enabled as i32);
            }
        }
    }
    fn editor_layout(&self, w: i32, h: i32) {
        let r = right_panel(w);
        let left = r - CONTENT_LEFT - 24;
        self.pos(E_TARGET, CONTENT_LEFT, 184, left, 240);
        self.pos(E_LIST, CONTENT_LEFT, 228, left, h - 228 - 130);
        let lcd = self.page == Page::Lcd;
        self.pos(E_HINT, r, if lcd { 380 } else { 228 }, 280, 76);
        for id in [E_VALUE, E_CHOICE] {
            self.pos(
                id,
                r,
                if lcd { 464 } else { 320 },
                280,
                if id == E_CHOICE { 240 } else { 30 },
            );
        }
        self.pos(E_SET, r, if lcd { 504 } else { 364 }, 280, 32);
        self.pos(E_FILE, r, 544, 280, 32);
        self.pos(E_APPLY, CONTENT_LEFT, h - 92, 128, 32);
        self.pos(E_RESET, CONTENT_LEFT + 140, h - 92, 120, 32);
        self.pos(E_RETRY, CONTENT_LEFT + 272, h - 92, 120, 32);
        self.pos(E_ADD, CONTENT_LEFT, 184, 128, 32);
        self.pos(E_REMOVE, CONTENT_LEFT + 140, 184, 120, 32);
        if self.page == Page::Temperatures {
            self.pos(E_TARGET, CONTENT_LEFT, 184, left - 272, 240);
            self.pos(E_ADD, r, 184, 132, 32);
            self.pos(E_REMOVE, r + 144, 184, 136, 32);
        }
        if self.page == Page::Devices {
            self.set_text(
                E_NEW_LABEL,
                self.language.text("Новое устройство", "New device"),
            );
            self.pos(E_REMOVE, r, 184, 280, 32);
            self.pos(E_NEW_LABEL, r, 410, 210, 24);
            self.pos(E_LED_LABEL, r + 222, 410, 58, 24);
            self.pos(E_PRESET, r, 438, 210, 240);
            self.pos(E_LED_COUNT, r + 222, 438, 58, 30);
            self.pos(E_ADD, r, 478, 280, 32);
        }
        self.set_text(
            E_ADD,
            if lcd {
                self.language.text("Добавить TT LCD", "Add TT LCD")
            } else {
                self.language.text("Добавить", "Add")
            },
        );
        self.set_text(
            E_REMOVE,
            if self.page == Page::Ambient {
                self.language.text("Удалить связь", "Remove route")
            } else {
                self.language.text("Удалить", "Remove")
            },
        );
        if self.page == Page::Ambient {
            self.pos(E_LIST, CONTENT_LEFT, 228, left, h - 228 - 218);
            self.pos(E_NEW_LABEL, CONTENT_LEFT, h - 208, left, 22);
            self.set_text(
                E_NEW_LABEL,
                self.language
                    .text("Добавить связь с экраном", "Add a screen route"),
            );
            self.pos(E_ROUTE_DEVICE, CONTENT_LEFT, h - 180, left, 240);
            self.pos(E_ROUTE_SOURCE, CONTENT_LEFT, h - 140, left - 140, 240);
            self.pos(E_ADD, CONTENT_LEFT + left - 128, h - 140, 128, 32);
            self.pos(E_REMOVE, r, 184, 280, 32);
        } else if lcd {
            self.pos(E_LIST, CONTENT_LEFT, 228, left, h - 228 - 180);
            self.pos(E_ADD, CONTENT_LEFT, h - 140, 190, 32);
        }
        self.pos(
            E_TEST,
            r,
            if self.page == Page::Ambient {
                h - 92
            } else {
                430
            },
            280,
            32,
        );
        self.set_text(
            E_TEST,
            if self.page == Page::Temperatures {
                self.language
                    .text("Подать тестовые 40°C", "Use test reading of 40 °C")
            } else {
                if self.native_lighting.is_some() {
                    self.language
                        .text("Проверить источник экрана", "Check capture source")
                } else {
                    self.language
                        .text("Показать тестовый кадр", "Show test frame")
                }
            },
        );
    }
    fn editor_command(&mut self, id: i32, notice: u16) -> Result<bool, String> {
        self.editor_command_with_monitor_offer(id, notice, None)
    }
    fn editor_command_with_monitor_offer(
        &mut self,
        id: i32,
        notice: u16,
        monitor_offer: Option<&str>,
    ) -> Result<bool, String> {
        if self.runtime.pending_configuration() && ![E_RESET, E_RETRY].contains(&id) {
            return Err("Дождитесь применения параметров или нажмите «Сбросить».".into());
        }
        match id {
            E_ROUTE_DEVICE | E_ROUTE_SOURCE if notice == CBN_SELCHANGE as u16 => {
                self.editor_buttons()
            }
            E_PRESET if notice == CBN_SELCHANGE as u16 => self.set_text(E_LED_COUNT, ""),
            E_TARGET if notice == CBN_SELCHANGE as u16 => {
                let index = unsafe { SendMessageW(self.h(E_TARGET), CB_GETCURSEL, 0, 0) };
                if let Some(editor) = &mut self.editor {
                    editor.index = index.max(0) as usize;
                }
                self.lcd_image.clear();
                self.ambient_image.clear();
                self.lcd_frame = (0, 0);
                self.ambient_frame = (0, 0);
                self.refresh_editor(true);
            }
            E_LIST if notice == LBN_SELCHANGE as u16 => self.refresh_field(),
            E_SET => {
                let f = self.selected_field().ok_or("Выберите параметр")?;
                let value = if f.choices.is_empty() {
                    self.text(E_VALUE)
                } else {
                    let index = unsafe { SendMessageW(self.h(E_CHOICE), CB_GETCURSEL, 0, 0) };
                    f.choices
                        .get(index as usize)
                        .ok_or("Выберите значение")?
                        .1
                        .clone()
                };
                let editor = self.editor.as_ref().ok_or("Нет редактора")?;
                if f.key == "enabled"
                    && value == "true"
                    && let Some(binding) = self.editor_device_binding(editor)
                {
                    binding.guard_enable(self.language)?;
                }
                self.editor
                    .as_mut()
                    .ok_or("Нет редактора")?
                    .set(f.key, &value)?;
                self.editor_dirty = true;
                self.dirty = true;
                self.status = "Параметр изменён. Нажмите «Применить».".into();
                self.refresh_editor(false);
            }
            E_APPLY => {
                if self.retry_lcd_sensor_publication() {
                    self.poll_lcd_sensor_readings();
                    return Ok(true);
                }
                let mut next = self
                    .editor
                    .as_ref()
                    .ok_or("Нет параметров")?
                    .merged(self.runtime.document())?;
                let reading_scope = self.prepare_lcd_sensor_scope(&mut next)?;
                let journal = journal_path(&self.state_dir, self.path.as_deref(), &next);
                if let Some(offer) = monitor_offer {
                    let local = self.confirm_screen_binding(&next, offer)?;
                    self.apply_editor_monitor_binding(next, local, journal)?;
                } else {
                    self.apply_editor_document(next, journal)?;
                }
                if let Some(scope) = reading_scope {
                    self.await_lcd_sensor_scope(scope);
                }
                self.was_pending =
                    self.runtime.pending_configuration() && !self.connection_switching();
                self.editor_dirty = false;
                self.dirty = true;
                if self.was_pending || self.connection_switching() {
                    self.status = "Проверка и применение параметров…".into();
                } else {
                    let index = self.editor.as_ref().map_or(0, |editor| editor.index);
                    self.context_revision = self.context_revision.wrapping_add(1);
                    self.reset_editor_preserving_device(index);
                    self.sync();
                    self.status = self
                        .language
                        .text("Параметры обновлены.", "Settings updated.")
                        .into();
                }
                self.editor_buttons();
            }
            E_RESET => {
                if self.connection_switching() && !self.runtime.pending_configuration() {
                    self.poll_connection_switch();
                    return Ok(true);
                }
                if self.runtime.pending_configuration() {
                    self.runtime.cancel_configuration()?;
                    self.cancel_lcd_sensor_scope();
                } else {
                    self.guard_discard_lcd_publication()?;
                    let index = self.editor.as_ref().map_or(0, |e| e.index);
                    self.reset_editor_preserving_device(index);
                }
                self.status = "Изменения параметров отменены.".into();
            }
            E_RETRY => {
                if self.runtime.pending_configuration() {
                    self.runtime.retry_configuration()?;
                } else {
                    self.runtime.refresh_devices(crate::clock::monotonic_us())?;
                }
                self.status = "Повторная проверка подключений…".into();
            }
            E_ADD => {
                let selected = unsafe { SendMessageW(self.h(E_PRESET), CB_GETCURSEL, 0, 0) };
                let led_count = self.text(E_LED_COUNT);
                let route_device =
                    unsafe { SendMessageW(self.h(E_ROUTE_DEVICE), CB_GETCURSEL, 0, 0) };
                let route_source =
                    unsafe { SendMessageW(self.h(E_ROUTE_SOURCE), CB_GETCURSEL, 0, 0) };
                let editor = self.editor.as_mut().ok_or("Нет редактора")?;
                if self.page == Page::Ambient {
                    let device = editor
                        .ambient_candidates()
                        .get(route_device as usize)
                        .ok_or(
                            "Добавьте экранную ленту в разделе «Устройства» и выберите её здесь",
                        )?
                        .0
                        .clone();
                    let source = if route_source == 0 {
                        None
                    } else {
                        Some(
                            editor
                                .document
                                .ambient
                                .sources
                                .get((route_source - 1) as usize)
                                .ok_or("Выберите источник экрана")?
                                .key
                                .clone(),
                        )
                    };
                    editor.add_ambient_route(&device, source.as_deref())?;
                    self.editor_dirty = true;
                    self.dirty = true;
                    self.status =
                        "Связь добавлена выключенной. Настройте её и нажмите «Применить».".into();
                    self.refresh_editor(true);
                    return Ok(true);
                }
                if self.page == Page::Lcd {
                    editor.add_lcd_device()?;
                    self.editor_dirty = true;
                    self.dirty = true;
                    self.status =
                        "LCD добавлен выключенным. Выберите фон или настройте панель температур."
                            .into();
                    self.refresh_editor(true);
                    return Ok(true);
                }
                if self.page == Page::Devices {
                    let preset = crate::app::device_setup::catalog()
                        .get(selected as usize)
                        .ok_or("Выберите поддерживаемый протокол")?;
                    if led_count.trim().is_empty() {
                        editor.add_device(preset.id)?;
                    } else {
                        editor.add_device_with_leds(
                            preset.id,
                            led_count.trim().parse().map_err(|_| "Введите число LED")?,
                        )?;
                    }
                    self.editor_dirty = true;
                    self.dirty = true;
                    self.refresh_editor(true);
                    return Ok(true);
                }
                let mut n = 1;
                while editor
                    .document
                    .temperatures
                    .sources
                    .iter()
                    .any(|s| s.key == format!("sensor{n}"))
                {
                    n += 1;
                }
                editor
                    .document
                    .temperatures
                    .sources
                    .push(crate::app::sensors::Source {
                        key: format!("sensor{n}"),
                        value: crate::app::sensors::Value::Sensor {
                            input: format!("input{n}"),
                        },
                    });
                editor.index = editor.document.temperatures.sources.len() - 1;
                self.editor_dirty = true;
                self.dirty = true;
                self.refresh_editor(true);
            }
            E_REMOVE => {
                let editor = self.editor.as_mut().ok_or("Нет редактора")?;
                if self.page == Page::Ambient {
                    editor.remove_ambient_route()?;
                    self.editor_dirty = true;
                    self.dirty = true;
                    self.status =
                        "Связь удалена в черновике; устройство выключено, источник сохранён."
                            .into();
                    self.refresh_editor(true);
                    return Ok(true);
                }
                if self.page == Page::Devices {
                    editor.remove_device()?;
                    self.editor_dirty = true;
                    self.dirty = true;
                    self.refresh_editor(true);
                    return Ok(true);
                }
                if editor.index >= editor.document.temperatures.sources.len() {
                    return Err("Выберите источник".into());
                }
                editor.document.temperatures.sources.remove(editor.index);
                editor.index = editor.index.saturating_sub(1);
                self.editor_dirty = true;
                self.dirty = true;
                self.refresh_editor(true);
            }
            E_TEST => {
                if !self.editor_test_available() {
                    return Err("Действие недоступно на этой странице".into());
                }
                if self.page == Page::Ambient {
                    self.feed.enable();
                    self.attach_outputs()?;
                    self.status = if self.native_lighting.is_some() {
                        "Захват выбранного экрана запрошен; проверьте статус источника.".into()
                    } else {
                        "Включён синтетический кадр. Рабочий стол не захватывается.".into()
                    };
                } else {
                    if self.native_lighting.is_some() {
                        return Err(
                            "Тестовые температуры доступны только на программном стенде.".into(),
                        );
                    }
                    let now = crate::clock::monotonic_us();
                    let mut keys = std::collections::BTreeSet::new();
                    let inputs = self
                        .runtime
                        .document()
                        .temperatures
                        .sources
                        .iter()
                        .filter_map(|s| {
                            if let crate::app::sensors::Value::Sensor { input } = &s.value {
                                keys.insert(input.clone()).then(|| crate::app::lcd::Sample {
                                    key: input.clone(),
                                    celsius: 40.,
                                    observed_ms: now / 1000,
                                })
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>();
                    self.runtime.accept_temperatures(&inputs, now)?;
                    self.status = "Поданы явно тестовые 40°C; они устареют через 5 секунд.".into();
                }
            }
            E_FILE => return Ok(false),
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn save(&mut self, path: &Path) -> Result<(), String> {
        self.guard_lcd_profile_save()?;
        if self.editor_dirty {
            let document = self
                .editor
                .as_ref()
                .ok_or("Нет черновика")?
                .merged(self.runtime.document())?;
            document.save(path)?;
            if self.preview_owner.is_some() {
                return Ok(());
            }
            self.runtime.export_journal_for(
                &document,
                journal_path(&self.state_dir, Some(path), &document),
            )
        } else {
            self.runtime.save(path)?;
            if self.preview_owner.is_some() {
                return Ok(());
            }
            self.runtime.relocate_journal(journal_path(
                &self.state_dir,
                Some(path),
                self.runtime.requested_document(),
            ))
        }
    }
    fn ready_to_save_installed_profile(&self) -> Result<(), String> {
        if self.shutdown.active()
            || self.editor_dirty
            || self.runtime.pending_configuration()
            || self.pending_open.is_some()
            || self.connection_switching()
            || self.first_run.configuring()
        {
            return Err(self
                .language
                .text(
                    "Примените или отмените правки параметров перед сохранением профиля.",
                    "Apply or discard output settings before saving the profile.",
                )
                .into());
        }
        Ok(())
    }

    fn editor_device_binding(
        &self,
        editor: &crate::ui::editor::Editor,
    ) -> Option<connections::EditorDeviceBinding> {
        connections::editor_device_binding(
            editor,
            self.runtime.document(),
            self.native_lighting.as_ref(),
        )
    }

    fn apply_editor_document(
        &mut self,
        document: Document,
        journal: PathBuf,
    ) -> Result<(), String> {
        if self.connection_switching() {
            return Err("Дождитесь применения подключений или отмените его.".into());
        }
        if let Some(local) = &self.native_lighting {
            let current = self.runtime.document();
            if self.page == Page::Devices
                && self.installed_profile_root.is_some()
                && let Some(candidate) =
                    connections::editor_device_removal_bindings(current, &document, local)?
            {
                return self.apply_editor_device_removal(document, candidate, journal);
            }
            local.validate(&document)?;
            let opens_output = document.lighting.setup.devices.iter().any(|device| {
                device.enabled
                    && !current.lighting.setup.devices.iter().any(|old| {
                        old.enabled
                            && old.id == device.id
                            && old.driver == device.driver
                            && old.role == device.role
                            && old.leds == device.leds
                    })
            });
            if opens_output {
                let plan = local.prepare(&document, &self.asset_root)?;
                return self.runtime.with(|runtime, _| {
                    runtime.request_native_outputs_at(
                        &self.state_dir,
                        Some(local),
                        local,
                        document,
                        plan,
                        Some(journal),
                    )?;
                    Ok(())
                });
            }
        }
        if self.preview_owner.is_some() {
            self.runtime
                .with(|runtime, _| runtime.request_document(document))
        } else {
            self.runtime.request_document_at(document, journal)
        }
    }

    fn installed_local_to_save(&self) -> Result<&crate::app::lighting_outputs::Local, String> {
        let applied = self
            .native_lighting
            .as_ref()
            .or(self.stopped_lighting.as_ref());
        // Return to preview clears the applied Local but keeps the import origin.
        if self.imported_profile && applied.is_none() {
            return Err(self.language.text(
                "Примените подключения импортированного профиля перед сохранением для следующего запуска.",
                "Apply the imported profile’s connections before saving it for the next launch.",
            ).into());
        }
        let saved = self
            .saved_pair
            .as_ref()
            .ok_or("Не удалось сверить стартовый профиль и привязки. Перезапустите Prismestra.")?;
        let local = applied
            .or(saved.local.as_ref())
            .ok_or("Исправьте и примените привязки перед сохранением профиля.")?;
        local.validate(self.runtime.document())?;
        Ok(local)
    }

    fn save_installed_profile(
        &mut self,
        path: &Path,
        offline_approval: Option<(&Document, u64)>,
    ) -> Result<(), String> {
        self.ready_to_save_installed_profile()?;
        self.guard_lcd_profile_save()?;
        let local = self.installed_local_to_save()?.clone();
        let saved = self.saved_pair.as_ref().expect("installed pair checked");
        let connections = &self.connections;
        let language = self.language;
        let (baseline, document) = self.runtime.with(|runtime, _| {
            if let Some((approved, outputs)) = offline_approval
                && (runtime.document() != approved || runtime.output_revision() != outputs)
            {
                return Err("Подключения изменились. Повторите сохранение.".into());
            }
            if !Self::connection_candidate_ready_for(runtime, &local, Some(saved), connections)?
                && offline_approval.is_none()
            {
                return Err(language
                    .text(
                        "Новые подключения больше не готовы. Повторите сохранение.",
                        "The new connections are no longer ready. Save again to review.",
                    )
                    .into());
            }
            let journal = journal_path(&self.state_dir, Some(path), runtime.document());
            let prepared = Cell::new(false);
            runtime.save_with_journal_at(
                journal,
                |document| {
                    let baseline = crate::app::first_run::persist_pair_with(
                        &self.state_dir,
                        path,
                        &saved.baseline,
                        document,
                        &local,
                        || prepared.set(true),
                    )?;
                    Ok((baseline, document.clone()))
                },
                || prepared.get(),
            )
        })?;
        self.saved_pair = Some(SavedPair {
            baseline,
            document,
            local: Some(local),
        });
        self.accept_connection_switch();
        Ok(())
    }
    fn export_profile(&self, path: &Path) -> Result<usize, String> {
        if self.pending_open.is_some() || self.runtime.pending_configuration() {
            return Err("Дождитесь применения или открытия профиля.".into());
        }
        let document = if self.editor_dirty {
            self.editor
                .as_ref()
                .ok_or("Нет черновика")?
                .merged(self.runtime.document())?
        } else {
            self.runtime.document().clone()
        };
        let store = crate::app::assets::Store::new(self.asset_root.clone())?;
        crate::app::bundle::export(path, &document, &store)
    }
    fn ready_to_open_profile(&self) -> Result<(), String> {
        self.guard_connections_exit()?;
        self.guard_sources_exit()?;
        if self.shutdown.active()
            || !self.connections.scan.is_idle()
            || self.pending_open.is_some()
            || self.runtime.pending_configuration()
            || self.connection_switching()
            || self.first_run.configuring()
        {
            return Err("Дождитесь применения или открытия профиля.".into());
        }
        Ok(())
    }

    fn open_profile(&mut self, path: &Path) -> Result<(), String> {
        self.ready_to_open_profile()?;
        let imported = load_profile(path, &self.asset_root)?;
        let document = imported.document;
        let keep_outputs = self.preview_owner.is_some()
            || self.installed_profile_root.is_some()
            || self.native_lighting.is_some()
            || self.stopped_lighting.is_some();
        let journal = (!keep_outputs).then(|| journal_path(&self.state_dir, Some(path), &document));
        let mut candidate = Runtime::new(document, journal)?;
        if self.runtime.autonomous_rgb() {
            candidate.enable_autonomous_rgb()?;
        }
        self.first_run.profile_open_requested(true);
        if !keep_outputs {
            self.sources.release_lighting();
            self.runtime.stop();
        }
        self.pending_open = Some(PendingOpen {
            runtime: candidate,
            path: path.to_owned(),
            keep_outputs,
        });
        self.status = "Открываю профиль в предпросмотре…".into();
        Ok(())
    }
    fn refresh_devices(&mut self) {
        if self.page != Page::Devices {
            return;
        }
        let selected = self
            .editor
            .as_ref()
            .and_then(|e| e.document.lighting.setup.devices.get(e.index));
        self.detail = selected.map_or_else(
            || {
                self.language
                    .text(
                        "Добавьте устройство из списка поддерживаемых протоколов.",
                        "Add a device from the supported protocols.",
                    )
                    .into()
            },
            |device| {
                let applied = self
                    .runtime
                    .project()
                    .setup
                    .devices
                    .iter()
                    .find(|d| d.id == device.id);
                let Some(applied) = applied else {
                    return self
                        .language
                        .text(
                            "Новое устройство в черновике. Примените параметры.",
                            "The new device is in the draft. Select Apply to use it.",
                        )
                        .into();
                };
                if self.native_lighting.is_none() && applied.enabled {
                    return self.language.text("Предпросмотр", "Preview").into();
                }
                self.runtime.read(|runtime| {
                    device_activity_detail(&applied.driver, runtime.output_activity(applied))
                })
            },
        );
    }
    fn update_scene(&mut self, scene: Scene, applied: bool) -> Result<(), String> {
        if applied && self.native_lighting.is_some() {
            self.runtime
                .with(|runtime, _| runtime.apply_native_scene(scene))?;
        } else {
            self.runtime.set_scene(scene)?;
        }
        self.mark_scene_edited();
        Ok(())
    }
    fn mark_scene_edited(&mut self) {
        self.active_library_scene = None;
        self.dirty = true;
        self.status = "Сцена изменена и ещё не сохранена.".into();
        self.sync();
    }
    fn changed_scene(&mut self, scene: Scene) -> Result<(), String> {
        self.update_scene(scene, false)
    }
    fn command(&mut self, id: i32, notice: u16) -> Result<(), String> {
        if matches!(
            id,
            NAV_SCENE
                | NAV_DEVICES
                | NAV_SCHEDULE
                | NAV_AMBIENT
                | NAV_LCD
                | NAV_TEMPS
                | NAV_SOURCES
                | OPEN
        ) {
            self.guard_connections_exit()?;
        }
        if self.shutdown.active() {
            return Ok(());
        }
        if self.pending_open.is_some() {
            return Err("Ожидается завершение предыдущих операций.".into());
        }
        if [
            NAV_SCENE,
            NAV_DEVICES,
            NAV_SCHEDULE,
            NAV_AMBIENT,
            NAV_LCD,
            NAV_TEMPS,
            NAV_SOURCES,
            NAV_CONNECTIONS,
            OPEN,
        ]
        .contains(&id)
        {
            self.guard_sources_exit()?;
        }
        if self.connections_command(id, notice)? || self.sources_command(id, notice)? {
            return Ok(());
        }
        if (E_TARGET..=E_ROUTE_SOURCE).contains(&id) && self.editor_command(id, notice)? {
            return Ok(());
        }

        match id {
            NAV_SCENE | NAV_DEVICES | NAV_SCHEDULE | NAV_AMBIENT | NAV_LCD | NAV_TEMPS
            | NAV_SOURCES | NAV_CONNECTIONS => {
                if self.editor_dirty || self.runtime.pending_configuration() {
                    self.show_page();
                    return Err("Сначала примените или сбросьте параметры.".into());
                }
                self.page = match id {
                    NAV_SCENE => Page::Scene,
                    NAV_DEVICES => Page::Devices,
                    NAV_SCHEDULE => Page::Schedule,
                    NAV_AMBIENT => Page::Ambient,
                    NAV_LCD => Page::Lcd,
                    NAV_SOURCES => Page::Sources,
                    NAV_CONNECTIONS => Page::Connections,
                    _ => Page::Temperatures,
                };
                self.lcd_image.clear();
                self.ambient_image.clear();
                self.lcd_frame = (0, 0);
                self.ambient_frame = (0, 0);
                self.reset_editor(0);

                if self.page == Page::Sources {
                    self.refresh_sources();
                }
                self.layout(self.width, self.height);
                if self.page == Page::Connections {
                    self.open_connections()?;
                }
                self.refresh_devices();
                self.show_page();
            }
            EFFECT if notice == CBN_SELCHANGE as u16 => {
                let mut s = self.runtime.project().scene.clone();
                let index = unsafe { SendMessageW(self.h(EFFECT), CB_GETCURSEL, 0, 0) };
                s.effect = *Effect::ALL.get(index as usize).ok_or("Не выбран эффект")?;
                let (lo, hi) = s.effect.limits();
                s.speed = s.speed.clamp(lo, hi);
                self.changed_scene(s)?;
            }
            APPLY_CAPTURE
                if self.page == Page::Scene
                    && self.runtime.project().scene.effect.needs_explicit_capture() =>
            {
                self.update_scene(self.runtime.project().scene.clone(), true)?;
            }
            FPS if notice == CBN_SELCHANGE as u16 => {
                let index = unsafe { SendMessageW(self.h(FPS), CB_GETCURSEL, 0, 0) };
                let mut s = self.runtime.project().scene.clone();
                s.fps = *rates(s.fps)
                    .get(index as usize)
                    .ok_or("Не выбрана частота")?;
                self.changed_scene(s)?;
            }
            PC_ON | DOOR_ON => {
                let target = if id == PC_ON {
                    Target::Pc
                } else {
                    Target::Door
                };
                let result = self.set_lighting_group(target, self.checked(id));
                self.set_check(id, self.runtime.group_on(target));
                result?;
                self.status = if self.native_lighting.is_some() {
                    "Состояние группы изменено. Проверьте статусы устройств.".into()
                } else {
                    "Видимость изменена только в предпросмотре.".into()
                };
            }
            APPLY_SCHED => {
                let mut c = self.runtime.project().schedule.clone();
                c.enabled = self.checked(SCHED_ON);
                c.paused = self.checked(SCHED_PAUSE);
                c.timezone = self.text(TIMEZONE);
                for (i, id) in [TIME_PC, TIME_DOOR, TIME_OFF].into_iter().enumerate() {
                    c.times[i] = parse_time(&self.text(id))?;
                }
                self.runtime.configure_schedule(c)?;
                self.dirty = true;
                self.status = if self.native_lighting.is_some() {
                    "Расписание обновлено для подключённых устройств.".into()
                } else {
                    "Расписание применяется к предпросмотру. Устройства не подключены.".into()
                };
                self.sync();
            }
            _ => {}
        }
        Ok(())
    }
    fn slider(&mut self, handle: HWND) -> Result<(), String> {
        if self.shutdown.active() {
            return Ok(());
        }
        let mut s = self.runtime.project().scene.clone();
        let value = unsafe { SendMessageW(handle, TBM_GETPOS, 0, 0) } as i32;
        if handle == self.h(BRIGHT) {
            s.brightness = u8::try_from(value).map_err(|_| "Недопустимая яркость")?;
        } else if handle == self.h(SPEED) {
            s.speed = s.effect.native_speed(value).map_err(str::to_owned)?;
        } else {
            return Ok(());
        }
        self.changed_scene(s)
    }
    fn tick(&mut self) -> Result<bool, String> {
        self.runtime.refresh();
        let startup_changed = self.poll_first_run();
        let mut output_status_changed = false;
        if let Some(owner) = &mut self.preview_owner {
            if let Err(error) = owner
                .runtime
                .tick(crate::clock::monotonic_us(), wall())
                .and(owner.runtime.maintenance(|r, _| self.sources.poll(r)))
            {
                let status = format!(
                    "{}: {error}",
                    self.language.text("Активный профиль", "Active profile")
                );
                output_status_changed = self.status != status;
                self.status = status;
            }
        } else {
            self.runtime.maintenance(|r, _| self.sources.poll(r))?;
        }
        if self.sources.last_status.elapsed() >= std::time::Duration::from_millis(500) {
            self.refresh_source_status();
            self.sources.last_status = Instant::now();
        }
        let scan_changed = self.poll_source_discovery()
            | self.poll_connections()
            | self.poll_connection_switch()
            | startup_changed
            | output_status_changed;
        if self.shutdown.active() {
            let previous = self.status.clone();
            let output = self
                .preview_owner
                .as_mut()
                .map_or(&mut self.runtime, |owner| &mut owner.runtime);
            output.poll_shutdown(&mut self.shutdown)?;
            self.status = self.shutdown.message();
            if self.shutdown.phase() == crate::app::shutdown::Phase::Ready
                && (!self.sources.scan.is_idle() || !self.connections.scan.is_idle())
            {
                self.status = "Ожидаю завершения поиска метаданных устройств…".into();
            }
            self.show_page();
            return Ok(previous != self.status || scan_changed);
        }
        if let Some(next) = self.pending_open.as_mut() {
            if !next.keep_outputs {
                if !self.runtime.drained() {
                    return Ok(scan_changed);
                }
                self.runtime.maintenance(|previous, _| {
                    previous.release_managed_backend();
                    next.runtime.inherit_managed_ownership(previous);
                    Ok(())
                })?;
            }
            let PendingOpen {
                runtime,
                path,
                keep_outputs,
            } = self.pending_open.take().unwrap();
            let mut preview = Client::new(runtime, self.runtime.background())?;
            preview.with(|runtime, _| {
                super::stand::attach_missing(runtime, &self.asset_root, &self.feed)
            })?;
            let previous = std::mem::replace(&mut self.runtime, preview);
            if keep_outputs && self.preview_owner.is_none() {
                self.preview_owner = Some(PreviewOwner {
                    runtime: previous,
                    local: self.native_lighting.take(),
                    stopped: self.stopped_lighting.take(),
                    location: ProfileLocation {
                        path: self.path.take(),
                        imported: self.imported_profile,
                        dirty: self.dirty,
                        saved_baseline: self
                            .saved_pair
                            .as_ref()
                            .map(|saved| saved.baseline.clone()),
                    },
                });
            }
            self.imported_profile = self.installed_profile_root.is_some();
            self.stopped_lighting = None;
            self.context_revision = self.context_revision.wrapping_add(1);
            self.profile_revision = self.profile_revision.wrapping_add(1);
            self.native_lighting = None;
            self.connections.stopped();
            self.set_text(PC_ON, "ПК в предпросмотре");
            self.set_text(DOOR_ON, "Лента в предпросмотре");
            self.set_text(SCHED_ON, "Включить расписание предпросмотра");
            self.set_text(APPLY_SCHED, "Применить к предпросмотру");
            self.path = Some(path);
            self.dirty = false;
            self.was_pending = false;
            self.reset_editor(0);
            self.sync();
            self.status = if keep_outputs {
                self.language.text(
                    "Предыдущий профиль продолжает работу. Примените подключения, чтобы переключить вывод.",
                    "The previous profile is still active. Apply Connections to switch the outputs.",
                )
            } else {
                self.language.text(
                    "Профиль открыт в предпросмотре. Для вывода примените подключения.",
                    "Profile opened in preview. Apply Connections to activate its outputs.",
                )
            }.into();
            if self.page == Page::Sources {
                self.refresh_sources();
            }
            if self.page == Page::Connections {
                self.open_connections()?;
            }
        }
        let previous = self.runtime.view_revision();
        let connection_switching = self.connection_switching() || self.first_run.configuring();
        self.runtime.tick(crate::clock::monotonic_us(), wall())?;
        let mut changed = self.runtime.view_revision() != previous || scan_changed;
        changed |= self.poll_connection_switch();
        if self.was_pending && !self.runtime.pending_configuration() && !connection_switching {
            self.context_revision = self.context_revision.wrapping_add(1);
            self.attach_outputs()?;
            let index = self.editor.as_ref().map_or(0, |e| e.index);
            self.reset_editor_preserving_device(index);
            self.sync();
            self.status = if self.native_lighting.is_some() {
                "Параметры обновлены. Проверяйте статусы передачи устройств.".into()
            } else {
                "Параметры обновлены на программном стенде.".into()
            };
            changed = true;
        }
        self.was_pending = self.runtime.pending_configuration()
            && !self.first_run.configuring()
            && !self.connection_switching();
        changed |= self.poll_lcd_sensor_readings();
        if let Some(error) = self.runtime.configuration_error() {
            self.status = format!("Не удалось применить: {error}");
            self.editor_buttons();
        }
        let groups = [
            self.runtime.group_on(Target::Pc),
            self.runtime.group_on(Target::Door),
        ];
        if groups != self.groups {
            self.groups = groups;
            self.set_check(PC_ON, groups[0]);
            self.set_check(DOOR_ON, groups[1]);
            changed = true;
        }
        if self.widgets.is_empty() {
            return Ok(changed);
        }
        if self.page == Page::Lcd
            && let Some(entry) = self
                .runtime
                .document()
                .lcd
                .get(self.editor.as_ref().map_or(0, |e| e.index))
            && let Some(snapshot) = self.runtime.lcd_status(&entry.device)
        {
            let frame = (snapshot.generation, snapshot.frames_sent);
            if snapshot.error.is_none() && frame != self.lcd_frame && !snapshot.preview.is_empty() {
                let image = image::load_from_memory(&snapshot.preview)
                    .map_err(|e| e.to_string())?
                    .into_rgba8();
                self.lcd_image_size = (image.width(), image.height());
                self.lcd_image = image.into_raw();
                for pixel in self.lcd_image.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                self.lcd_frame = frame;
                changed = true;
            }
            if let Some(error) = snapshot.error {
                changed |= !self.lcd_image.is_empty();
                self.lcd_image.clear();
                self.lcd_frame = (0, 0);
                self.detail = format!("Предпросмотр недоступен: {error}");
            }
        }
        if self.page == Page::Ambient
            && let Some(route) = self
                .editor
                .as_ref()
                .and_then(|e| e.document.ambient.routes.get(e.index))
            && let Some(detail) = self
                .runtime
                .read(|r| r.ambient_source_detail(&route.device))
            && self.detail != detail
        {
            detail.clone_into(&mut self.detail);
            changed = true;
        }
        if self.page == Page::Ambient
            && let Some(snapshot) = self.runtime.capture_status()
        {
            let frame = (snapshot.generation, snapshot.frame_revision);
            if frame != self.ambient_frame {
                self.ambient_image = self
                    .editor
                    .as_ref()
                    .and_then(|e| e.document.ambient.routes.get(e.index))
                    .and_then(|r| snapshot.frames.get(&r.device))
                    .map_or_else(Vec::new, |v| v.to_vec());
                self.ambient_frame = frame;
                changed = true;
            }
        }
        if self.page == Page::Temperatures
            && let Some(source) = self
                .editor
                .as_ref()
                .and_then(|e| e.document.temperatures.sources.get(e.index))
        {
            let now = crate::clock::monotonic_ms();
            let celsius = self
                .runtime
                .temperature_samples()
                .iter()
                .find(|s| {
                    s.key == source.key
                        && now
                            .checked_sub(s.observed_ms)
                            .is_some_and(|age| age <= 5000)
                })
                .map(|s| s.celsius);
            self.detail = temperature_detail(self.language, &source.key, celsius);
        }
        if self.page == Page::Devices
            && self.last_status.elapsed() >= std::time::Duration::from_millis(500)
        {
            self.refresh_devices();
            self.last_status = Instant::now();
            changed = true;
        }
        Ok(changed)
    }
    fn render(&mut self, target: HDC) -> Result<(), String> {
        if self.width <= 0 || self.height <= 0 {
            return Ok(());
        }
        if self.buffer.is_none() {
            self.buffer = Some(Bitmap::new(self.width, self.height)?);
        }
        let buffer = self.buffer.as_ref().unwrap();
        self.painter
            .paint(buffer.dc, self.width, self.height, &self.view())?;
        if unsafe {
            BitBlt(
                target,
                0,
                0,
                self.width,
                self.height,
                buffer.dc,
                0,
                0,
                SRCCOPY,
            )
        } == 0
        {
            return Err(last("Present UI frame"));
        }
        Ok(())
    }
}

fn temperature_detail(language: Language, key: &str, celsius: Option<f64>) -> String {
    match (language, celsius) {
        (Language::En, Some(celsius)) => format!("{key}: {celsius:.1}°C · temperature source"),
        (Language::En, None) => {
            format!("{key}: no recent reading. The test applies 40°C for 5 seconds.")
        }
        (_, Some(celsius)) => format!("{key}: {celsius:.1}°C · источник температуры"),
        (_, None) => {
            format!("{key}: нет свежих показаний. Тестовая кнопка задаёт 40°C на 5 секунд.")
        }
    }
}
fn parse_time(s: &str) -> Result<u16, String> {
    let (h, m) = s
        .trim()
        .split_once(':')
        .ok_or("Время должно быть в формате ЧЧ:ММ")?;
    let (h, m) = (
        h.parse::<u16>().map_err(|_| "Некорректный час")?,
        m.parse::<u16>().map_err(|_| "Некорректные минуты")?,
    );
    if h >= 24 || m >= 60 {
        return Err("Время вне диапазона00:00–23:59".into());
    }
    Ok(h * 60 + m)
}
// A receipt for rendering the final Stop view into an explicit print target.
// Reset on every completed Stop so a previous editor/session cannot satisfy it.
#[derive(Clone, Copy, Debug)]
struct FinalStopRender {
    epoch: u64,
    hwnd: HWND,
    invalidated: bool,
    prints: u64,
}
impl Default for FinalStopRender {
    fn default() -> Self {
        Self {
            epoch: 0,
            hwnd: null_mut(),
            invalidated: false,
            prints: 0,
        }
    }
}
struct State {
    icon: brand_icon::Icon,
    language: Language,
    modern_enabled: bool,
    webview_user_data: web_shell::UserDataFolder,
    webview: RefCell<Option<web_shell::WebShell>>,
    modern_session: RefCell<Option<modern::Session>>,
    sign_in_startup: RefCell<modern::sign_in_startup::Preference>,
    app: RefCell<Option<App>>,
    snapshot: bool,
    resident: Cell<bool>,
    editor_window: Rc<Cell<HWND>>,
    tray_scene_ready: Cell<bool>,
    shell_window: Cell<HWND>,
    activation_message: Cell<u32>,
    activation_requested: Cell<bool>,
    session_action: Cell<resident::Action>,
    tray_enabled: Cell<bool>,
    tray_registration: Cell<resident::TrayRegistration>,
    update_schedule: RefCell<Option<update_schedule::Schedule>>,
    pending_power: Cell<resident::PowerIntent>,
    final_stop_render: Cell<FinalStopRender>,
}
fn dialog(hwnd: HWND, language: Language, save: bool) -> Result<Option<PathBuf>, String> {
    profile_dialog(hwnd, language, save, false)
}
fn profile_dialog_filter(language: Language, save: bool, bundle: bool) -> &'static str {
    if bundle {
        language.text(
            "Профиль с GIF и шрифтами (*.zip)\0*.zip\0\0",
            "Profile with GIFs and fonts (*.zip)\0*.zip\0\0",
        )
    } else if save {
        language.text(
            "Профиль без файлов медиа (*.json)\0*.json\0\0",
            "Profile without media files (*.json)\0*.json\0\0",
        )
    } else {
        language.text(
            "Профили (*.json;*.zip)\0*.json;*.zip\0\0",
            "Profiles (*.json;*.zip)\0*.json;*.zip\0\0",
        )
    }
}
fn profile_dialog(
    hwnd: HWND,
    language: Language,
    save: bool,
    bundle: bool,
) -> Result<Option<PathBuf>, String> {
    let filter = profile_dialog_filter(language, save, bundle);
    file_dialog(
        hwnd,
        language,
        save,
        filter,
        if bundle { "zip" } else { "json" },
    )
}
fn file_dialog(
    hwnd: HWND,
    language: Language,
    save: bool,
    filter: &str,
    extension: &str,
) -> Result<Option<PathBuf>, String> {
    file_dialog_named(hwnd, language, save, filter, extension, "")
}

fn file_dialog_named(
    hwnd: HWND,
    language: Language,
    save: bool,
    filter: &str,
    extension: &str,
    initial_name: &str,
) -> Result<Option<PathBuf>, String> {
    let mut file = [0u16; 32768];
    let name = wide(initial_name);
    if name.len() > file.len() {
        return Err(language
            .text("Имя файла слишком длинное", "The file name is too long")
            .into());
    }
    file[..name.len()].copy_from_slice(&name);
    let filter = wide(filter);
    let title = wide(if save {
        language.text("Сохранить файл", "Save file")
    } else {
        language.text("Открыть файл", "Open file")
    });
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrTitle: title.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrDefExt: null(),
        Flags: OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ext = wide(extension);
    if !extension.is_empty() {
        o.lpstrDefExt = ext.as_ptr();
    }
    let okay = unsafe {
        if save {
            GetSaveFileNameW(&mut o)
        } else {
            GetOpenFileNameW(&mut o)
        }
    };
    if okay == 0 {
        let e = unsafe { CommDlgExtendedError() };
        if e == 0 {
            return Ok(None);
        }
        return Err(format!(
            "{} (0x{e:x})",
            language.text(
                "Не удалось открыть окно выбора файла",
                "Could not open the file dialog"
            )
        ));
    }
    let end = file
        .iter()
        .position(|c| *c == 0)
        .ok_or(language.text("Незавершённый путь файла", "Incomplete file path"))?;
    Ok(Some(PathBuf::from(
        String::from_utf16(&file[..end])
            .map_err(|_| language.text("Неверный путь файла", "Invalid file path"))?,
    )))
}
fn save_dialog(hwnd: HWND, state: &State) -> Result<Option<PathBuf>, String> {
    let (root, offline) = {
        let slot = state.app.try_borrow().map_err(|_| "UI занято")?;
        let app = slot.as_ref().ok_or("UI не создан")?;
        let root = app.installed_profile_root.clone();
        let offline = if root.is_some() {
            app.ready_to_save_installed_profile()?;
            let local = app.installed_local_to_save()?;
            if app.connection_candidate_ready(local)? {
                None
            } else {
                Some((
                    app.runtime.document().clone(),
                    local.clone(),
                    app.context_revision,
                    app.runtime.output_revision(),
                    state.final_stop_render.get().epoch,
                ))
            }
        } else {
            None
        };
        (root, offline)
    };
    if offline.is_some() {
        let language = state.language;
        let confirmed = unsafe {
            MessageBoxW(
                hwnd,
                wide(language.text(
                    "Новые подключения ещё не открылись. Сделать их стартовыми без проверки?",
                    "The new connections haven’t opened yet. Use them at startup without verification?",
                ))
                .as_ptr(),
                wide(language.text("Сохранение подключений", "Save connections")).as_ptr(),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
            )
        };
        if confirmed != IDYES {
            return Ok(None);
        }
    }
    let standalone_path = if root.is_none() {
        let Some(path) = dialog(hwnd, state.language, true)? else {
            return Ok(None);
        };
        Some(path)
    } else {
        None
    };
    let mut slot = state.app.try_borrow_mut().map_err(|_| "UI занято")?;
    let app = slot.as_mut().ok_or("UI не создан")?;
    let path = if let Some(root) = &root {
        let path = crate::app::installed::startup_profile_destination(root)?;
        if let Some((document, local, context, outputs, stop_epoch)) = &offline
            && (app.runtime.document() != document
                || app.installed_local_to_save()? != local
                || app.context_revision != *context
                || app.runtime.output_revision() != *outputs
                || state.final_stop_render.get().epoch != *stop_epoch)
        {
            return Err("Подключения изменились. Повторите сохранение.".into());
        }
        let approval = offline
            .as_ref()
            .map(|(document, _, _, outputs, _)| (document, *outputs));
        app.save_installed_profile(&path, approval)?;
        path
    } else {
        let path = standalone_path.expect("standalone save dialog returned a path");
        app.save(&path)?;
        path
    };
    app.path = Some(path.clone());
    app.dirty = false;
    app.status = "Профиль сохранён.".into();
    Ok(Some(path))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProfileCloseDecision {
    Proceed,
    Discard,
    Cancel,
}

fn confirm_profile_close(hwnd: HWND, state: &State) -> Result<ProfileCloseDecision, String> {
    let dirty = state
        .app
        .try_borrow()
        .map_err(|_| "UI занято")?
        .as_ref()
        .is_some_and(|a| a.dirty);
    if !dirty {
        return Ok(ProfileCloseDecision::Proceed);
    }
    let answer = unsafe {
        MessageBoxW(
            hwnd,
            wide(ShellText::SaveChangedProfile.get(state.language)).as_ptr(),
            wide(ShellText::UnsavedChanges.get(state.language)).as_ptr(),
            MB_YESNOCANCEL | MB_ICONQUESTION,
        )
    };
    profile_close_decision(answer, || {
        save_dialog(hwnd, state).map(|path| path.is_some())
    })
}

fn profile_close_decision(
    answer: i32,
    save: impl FnOnce() -> Result<bool, String>,
) -> Result<ProfileCloseDecision, String> {
    match answer {
        IDYES => Ok(if save()? {
            ProfileCloseDecision::Proceed
        } else {
            ProfileCloseDecision::Cancel
        }),
        IDNO => Ok(ProfileCloseDecision::Discard),
        _ => Ok(ProfileCloseDecision::Cancel),
    }
}

fn confirm_discard(hwnd: HWND, state: &State) -> Result<bool, String> {
    Ok(confirm_profile_close(hwnd, state)? != ProfileCloseDecision::Cancel)
}
fn asset_dialog_filter(language: Language, font: bool) -> &'static str {
    if font {
        language.text(
            "Шрифт (*.ttf;*.otf)\0*.ttf;*.otf\0Все файлы\0*.*\0\0",
            "Fonts (*.ttf;*.otf)\0*.ttf;*.otf\0All files\0*.*\0\0",
        )
    } else {
        language.text(
            "Анимация / изображение\0*.gif;*.png;*.apng;*.jpg;*.jpeg;*.bmp\0Все файлы\0*.*\0\0",
            "Animations and images\0*.gif;*.png;*.apng;*.jpg;*.jpeg;*.bmp\0All files\0*.*\0\0",
        )
    }
}
fn asset_dialog(hwnd: HWND, language: Language, font: bool) -> Result<Option<PathBuf>, String> {
    file_dialog(
        hwnd,
        language,
        false,
        asset_dialog_filter(language, font),
        "",
    )
}
fn import_asset(app: &mut App, path: &Path, key: &str) -> Result<(), String> {
    let limit = if key == "font" {
        8 * 1024 * 1024
    } else {
        crate::lcd::media::MAX_SOURCE
    };
    let file = File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err("Файл слишком большой или не является обычным файлом".into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let id = crate::app::assets::Store::new(app.asset_root.clone())?.put(&bytes, limit)?;
    let editor = app.editor.as_mut().ok_or("Нет редактора LCD")?;
    let config = &mut editor
        .document
        .lcd
        .get_mut(editor.index)
        .ok_or("Выберите LCD")?
        .config;
    match key {
        "font" => config.font = Some(id),
        "media" => config.media = Some(id),
        _ => return Err("Выберите фон или шрифт".into()),
    };
    app.editor_dirty = true;
    app.dirty = true;
    app.status = "Файл добавлен в профиль. Нажмите «Применить».".into();
    app.refresh_editor(false);
    Ok(())
}
fn modal_profile_command(hwnd: HWND, state: &State, id: i32) -> Result<Option<PathBuf>, String> {
    {
        let slot = state.app.try_borrow().map_err(|_| "UI занято")?;
        let a = slot.as_ref().ok_or("UI не создан")?;
        if id == OPEN {
            a.ready_to_open_profile()?;
        }
        if a.pending_open.is_some() || (id != SAVE && a.runtime.pending_configuration()) {
            return Err("Дождитесь применения параметров".into());
        }
    }
    if id == SAVE {
        return save_dialog(hwnd, state);
    }
    if id == SAVE_PROFILE_COPY {
        let root = state
            .app
            .try_borrow()
            .map_err(|_| "UI занято")?
            .as_ref()
            .and_then(|app| app.installed_profile_root.clone())
            .ok_or("Profile copy is only available in installed mode")?;
        let Some(path) = dialog(hwnd, state.language, true)? else {
            return Ok(None);
        };
        let mut slot = state.app.try_borrow_mut().map_err(|_| "UI занято")?;
        let app = slot.as_mut().ok_or("UI не создан")?;
        app.ready_to_save_installed_profile()?;
        crate::app::installed::save_profile_copy(&root, &path, app.runtime.requested_document())?;
        app.status = app
            .language
            .text("Копия профиля сохранена.", "Profile copy saved.")
            .into();
        return Ok(Some(path));
    }
    if id == EXPORT {
        let Some(path) = profile_dialog(hwnd, state.language, true, true)? else {
            return Ok(None);
        };
        let mut slot = state.app.try_borrow_mut().map_err(|_| "UI занято")?;
        let a = slot.as_mut().ok_or("UI не создан")?;
        let count = a.export_profile(&path)?;
        a.status = format!(
            "Профиль экспортирован. Медиафайлы в ZIP: {count}. «Мои сцены» и локальные привязки хранятся отдельно."
        );
        return Ok(Some(path));
    }
    if id == OPEN {
        if !confirm_discard(hwnd, state)? {
            return Ok(None);
        }
        #[cfg(test)]
        let fixture = webview_recovery_stand::take_profile_import_path();
        #[cfg(not(test))]
        let fixture: Option<PathBuf> = None;
        let selected = match fixture {
            Some(path) => Some(path),
            None => dialog(hwnd, state.language, false)?,
        };
        let Some(path) = selected else {
            return Ok(None);
        };
        let mut slot = state.app.try_borrow_mut().map_err(|_| "UI занято")?;
        let a = slot.as_mut().ok_or("UI не создан")?;
        a.open_profile(&path)?;
        return Ok(Some(path));
    }
    Err("Unknown profile file operation".into())
}
fn modal_command(hwnd: HWND, state: &State, id: i32) -> Result<(), String> {
    if id == sources::MODULE_SELECT {
        return sources::module_dialog(hwnd, state);
    }
    if id == connections::CONFIGURE_PORTABLE_OPENRGB {
        return portable::initial_openrgb_dialog(hwnd, state);
    }
    if id == connections::APPLY_OUTPUTS {
        return connections::confirm_connection_apply(hwnd, state);
    }
    if matches!(id, OPEN | SAVE | SAVE_PROFILE_COPY | EXPORT) {
        return modal_profile_command(hwnd, state, id).map(|_| ());
    }
    {
        let slot = state.app.try_borrow().map_err(|_| "UI занято")?;
        let a = slot.as_ref().ok_or("UI не создан")?;
        if a.pending_open.is_some() || a.runtime.pending_configuration() {
            return Err("Дождитесь применения параметров".into());
        }
    }
    if id == E_FILE {
        let (key, index, device, revision) = {
            let slot = state.app.try_borrow().map_err(|_| "UI занято")?;
            let a = slot.as_ref().ok_or("UI не создан")?;
            if a.runtime.pending_configuration() || a.pending_open.is_some() {
                return Err("Дождитесь применения параметров".into());
            }
            let field = a
                .selected_field()
                .filter(|f| f.file)
                .ok_or("Выберите фон или шрифт")?;
            let e = a.editor.as_ref().ok_or("Нет редактора")?;
            (
                field.key,
                e.index,
                e.document
                    .lcd
                    .get(e.index)
                    .ok_or("Выберите LCD")?
                    .device
                    .clone(),
                a.context_revision,
            )
        };
        let Some(path) = asset_dialog(hwnd, state.language, key == "font")? else {
            return Ok(());
        };
        let mut slot = state.app.try_borrow_mut().map_err(|_| "UI занято")?;
        let a = slot.as_mut().ok_or("UI не создан")?;
        if a.context_revision != revision
            || a.pending_open.is_some()
            || a.runtime.pending_configuration()
            || a.page != Page::Lcd
            || a.editor.as_ref().is_none_or(|e| {
                e.index != index || e.document.lcd.get(index).is_none_or(|l| l.device != device)
            })
        {
            return Err("Выбор LCD изменился. Повторите выбор файла.".into());
        }
        import_asset(a, &path, key)?;
        return Ok(());
    }
    if id == COLOR_EDIT {
        let (index, rgb, revision) = {
            let slot = state.app.try_borrow().map_err(|_| "UI занято")?;
            let a = slot.as_ref().ok_or("UI не создан")?;
            let index = unsafe { SendMessageW(a.h(COLOR_INDEX), CB_GETCURSEL, 0, 0) };
            let rgb = *a
                .runtime
                .project()
                .scene
                .colors
                .get(index as usize)
                .ok_or("Не выбран цвет")?;
            (index as usize, rgb, a.context_revision)
        };
        let mut custom = [0u32; 16];
        let mut color = CHOOSECOLORW {
            lStructSize: size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: hwnd,
            rgbResult: (rgb >> 16) | (rgb & 0xff00) | ((rgb & 0xff) << 16),
            lpCustColors: custom.as_mut_ptr(),
            Flags: CC_FULLOPEN | CC_RGBINIT,
            ..Default::default()
        };
        if unsafe { ChooseColorW(&mut color) } != 0 {
            let mut slot = state.app.try_borrow_mut().map_err(|_| "UI занято")?;
            let a = slot.as_mut().ok_or("UI не создан")?;
            if a.context_revision != revision
                || a.pending_open.is_some()
                || a.runtime.pending_configuration()
                || a.runtime.project().scene.colors.get(index) != Some(&rgb)
            {
                return Err("Профиль или палитра изменились. Повторите выбор цвета.".into());
            }
            let mut s = a.runtime.project().scene.clone();
            let c = color.rgbResult;
            s.colors[index] = (c >> 16) | (c & 0xff00) | ((c & 0xff) << 16);
            a.changed_scene(s)?;
        }
    }
    Ok(())
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| unsafe { dispatch(hwnd, msg, w, l) }).unwrap_or_else(|_| {
        if msg == WM_CLOSE {
            0
        } else {
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
    })
}
unsafe fn dispatch(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = unsafe { &*(l as *const CREATESTRUCTW) };
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const State;
    if raw.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    let state = unsafe { &*raw };
    if msg == WM_NCDESTROY {
        let receipt = state.final_stop_render.get();
        if receipt.hwnd == hwnd {
            // HWND values can be reused; destruction revokes this window's receipt.
            state.final_stop_render.set(FinalStopRender {
                epoch: receipt.epoch,
                ..FinalStopRender::default()
            });
        }
        if state.editor_window.get() == hwnd {
            state.editor_window.set(null_mut());
        }
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    // The editor can exist briefly before its permanent shell has been created.
    if msg == WM_POWERBROADCAST && state.resident.get() && state.shell_window.get().is_null() {
        if matches!(w as u32, PBT_APMSUSPEND | PBT_APMRESUMEAUTOMATIC)
            && let Err(error) = resident::power_message(state, w as u32 == PBT_APMSUSPEND)
        {
            resident::report(state, error);
        }
        return 1;
    }
    if msg == WM_DESTROY {
        modern::close(state);
        if let Ok(mut slot) = state.app.try_borrow_mut()
            && let Some(app) = slot.as_mut()
        {
            app.widgets.clear();
            app.buffer = None;
            app.lcd_image = vec![];
            app.ambient_image = vec![];
            app.lcd_frame = (0, 0);
            app.ambient_frame = (0, 0);
        }
        unsafe {
            KillTimer(hwnd, 1);
            if !state.resident.get() {
                PostQuitMessage(0);
            }
        }
        return 0;
    }
    if msg == WM_CLOSE {
        if state.resident.get() {
            if state.session_action.get() == resident::Action::None
                && let Err(error) = resident::close_editor(state, true)
            {
                modern::close_failed(state, &error);
                resident::report(state, error);
            }
            return 0;
        }
        let active = match state.app.try_borrow() {
            Ok(slot) => slot.as_ref().is_some_and(|a| a.shutdown.active()),
            Err(_) => return 0,
        };
        if !state.snapshot && !active {
            match confirm_discard(hwnd, state) {
                Ok(true) => {}
                Ok(false) => return 0,
                Err(e) => {
                    if let Ok(mut slot) = state.app.try_borrow_mut()
                        && let Some(a) = slot.as_mut()
                    {
                        a.status = e;
                    }
                    unsafe {
                        InvalidateRect(hwnd, null(), 0);
                    }
                    return 0;
                }
            }
        }
        let ready = if let Ok(mut slot) = state.app.try_borrow_mut() {
            if let Some(a) = slot.as_mut() {
                a.request_close();
                a.close_ready()
            } else {
                false
            }
        } else {
            false
        };
        unsafe {
            if ready {
                DestroyWindow(hwnd);
            } else {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        return 0;
    }
    if msg == WM_GETMINMAXINFO {
        if state.snapshot {
            // Off-screen fixtures have a fixed, validated client size and no
            // interactive resizing. Do not inherit the host monitor's minimum.
            return unsafe { DefWindowProcW(hwnd, msg, w, l) };
        }
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let info = unsafe { &mut *(l as *mut MINMAXINFO) };
        // The minimum describes usable content, not the outer frame. Otherwise
        // resizing below the editor's required client height clips its actions.
        let mut minimum = RECT {
            left: 0,
            top: 0,
            right: px(MIN_WIDTH, dpi),
            bottom: px(MIN_HEIGHT, dpi),
        };
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
        let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        if unsafe { AdjustWindowRectExForDpi(&mut minimum, style, 0, ex_style, dpi) } != 0 {
            let mut size = POINT {
                x: minimum.right - minimum.left,
                y: minimum.bottom - minimum.top,
            };
            if let Some(work) = window_placement::work_area(unsafe {
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
            }) {
                size.x = size.x.min(work.right - work.left);
                size.y = size.y.min(work.bottom - work.top);
            }
            info.ptMinTrackSize = size;
        }
        return 0;
    }
    if !state.snapshot
        && (msg == WM_EXITSIZEMOVE
            || msg == WM_DISPLAYCHANGE
            || (msg == WM_SETTINGCHANGE && w as u32 == SPI_SETWORKAREA)
            || (msg == WM_SYSCOMMAND && w as u32 & 0xfff0 == SC_RESTORE))
    {
        let result = unsafe { DefWindowProcW(hwnd, msg, w, l) };
        window_placement::fit_current(hwnd);
        if msg == WM_DISPLAYCHANGE
            && let Ok(mut slot) = state.app.try_borrow_mut()
            && let Some(app) = slot.as_mut()
            && app.web_mode
            && matches!(app.page, Page::Devices | Page::Ambient)
        {
            app.context_revision = app.context_revision.wrapping_add(1);
        }
        return result;
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_PRINT {
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    if msg == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let dc = unsafe { BeginPaint(hwnd, &mut ps) };
        if let Ok(mut slot) = state.app.try_borrow_mut()
            && let Some(a) = slot.as_mut()
            && !a.web_mode
            && let Err(e) = a.render(dc)
        {
            a.status = e;
        }
        unsafe {
            EndPaint(hwnd, &ps);
        }
        return 0;
    }
    if msg == WM_PRINTCLIENT {
        if let Ok(slot) = state.app.try_borrow()
            && let Some(a) = slot.as_ref()
        {
            let receipt = state.final_stop_render.get();
            let rendered = a
                .painter
                .paint(w as HDC, a.width, a.height, &a.view())
                .is_ok();
            if rendered
                && w != 0
                && a.width > 0
                && a.height > 0
                && !a.web_mode
                && receipt.epoch != 0
                && receipt.hwnd == hwnd
                && receipt.invalidated
                && state.session_action.get() == resident::Action::None
                && !a.shutdown.active()
                && a.status
                    .starts_with(shell_text::Text::OutputsStopped.get(a.language))
            {
                let mut current = state.final_stop_render.get();
                if current.epoch == receipt.epoch && current.hwnd == hwnd {
                    current.prints = current.prints.wrapping_add(1).max(1);
                    state.final_stop_render.set(current);
                }
            }
        }
        return 0;
    }
    if msg == WM_SIZE {
        modern::resize(state, (l & 0xffff) as i32, ((l >> 16) & 0xffff) as i32);
    }
    if msg == WM_TIMER {
        modern::maintain(state);
    }
    if msg == WM_COMMAND && (w & 0xffff) as i32 == MODERN_RETURN {
        if let Err(error) = modern::return_to_editor(state) {
            resident::report(state, error);
        }
        return 0;
    }
    if msg == WM_COMMAND && MODAL_COMMANDS.contains(&((w & 0xffff) as i32)) {
        if state.app.try_borrow().map_or(true, |slot| {
            slot.as_ref().is_some_and(|a| a.shutdown.active())
        }) {
            return 0;
        }
        let result = modal_command(hwnd, state, (w & 0xffff) as i32);
        if let Err(e) = result
            && let Ok(mut slot) = state.app.try_borrow_mut()
            && let Some(a) = slot.as_mut()
        {
            a.status = e;
        }
        unsafe {
            InvalidateRect(hwnd, null(), 0);
        }
        return 0;
    }
    if msg == WM_CTLCOLORSTATIC {
        unsafe {
            SetBkMode(w as HDC, TRANSPARENT as i32);
            SetTextColor(w as HDC, 0x2b2723);
        }
        unsafe {
            SetDCBrushColor(w as HDC, 0x00f4f7f8);
        }
        return unsafe { GetStockObject(DC_BRUSH) } as isize;
    }
    // Snapshot fixtures deliberately render an explicit logical DPI. Moving
    // their owned window off-screen must not replace it with the host monitor's
    // DPI. Interactive windows still follow WM_DPICHANGED normally below.
    if msg == WM_DPICHANGED {
        if !state.snapshot {
            let dpi = (w & 0xffff) as u32;
            if let Ok(mut slot) = state.app.try_borrow_mut()
                && let Some(a) = slot.as_mut()
            {
                match Painter::new(dpi) {
                    Ok(painter) => {
                        let old = std::mem::replace(&mut a.painter, painter);
                        a.dpi = dpi;
                        for h in a.widgets.values() {
                            unsafe {
                                SendMessageW(*h, WM_SETFONT, a.painter.body_font() as usize, 1);
                            }
                        }
                        drop(old);
                    }
                    Err(e) => a.status = e,
                }
            }
            // SetWindowPos delivers WM_SIZE synchronously. Release the app
            // borrow first so both the native widgets and WebView can relayout.
            window_placement::apply_dpi_rect(hwnd, unsafe { *(l as *const RECT) });
            let mut client = RECT::default();
            if unsafe { GetClientRect(hwnd, &mut client) } != 0
                && let Ok(mut slot) = state.app.try_borrow_mut()
                && let Some(a) = slot.as_mut()
            {
                a.layout(client.right, client.bottom);
            }
            unsafe { InvalidateRect(hwnd, null(), 0) };
        }
        return 0;
    }
    if let Ok(mut slot) = state.app.try_borrow_mut()
        && let Some(a) = slot.as_mut()
    {
        let result = match msg {
            WM_SIZE => {
                a.layout((l & 0xffff) as i32, ((l >> 16) & 0xffff) as i32);
                Ok(())
            }
            WM_COMMAND => a.command((w & 0xffff) as i32, ((w >> 16) & 0xffff) as u16),
            WM_HSCROLL => a.slider(l as HWND),
            WM_TIMER => match a.tick() {
                Ok(changed) => {
                    if !state.resident.get() && a.close_ready() {
                        unsafe {
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                    }
                    if changed {
                        unsafe {
                            InvalidateRect(hwnd, null(), 0);
                        }
                    }
                    Ok(())
                }
                Err(e) => Err(e),
            },
            WM_POWERBROADCAST => {
                if !state.resident.get()
                    && !a.shutdown.active()
                    && (w as u32 == PBT_APMSUSPEND || w as u32 == PBT_APMRESUMEAUTOMATIC)
                {
                    a.output_runtime_mut()
                        .notify_power(w as u32 == PBT_APMSUSPEND, crate::clock::monotonic_us())
                } else {
                    Ok(())
                }
            }
            _ => {
                // Default handling can synchronously reenter dispatch (e.g. SC_CLOSE).
                drop(slot);
                return unsafe { DefWindowProcW(hwnd, msg, w, l) };
            }
        };
        if let Err(e) = result {
            a.status = e;
        }
        if msg != WM_TIMER {
            unsafe {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        return if msg == WM_POWERBROADCAST { 1 } else { 0 };
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

struct Window(Rc<Cell<HWND>>);
impl Drop for Window {
    fn drop(&mut self) {
        let hwnd = self.0.get();
        if !hwnd.is_null() && unsafe { IsWindow(hwnd) } != 0 {
            unsafe {
                DestroyWindow(hwnd);
            }
        }
    }
}
pub fn run(args: Vec<OsString>) -> Result<(), String> {
    run_with_instance(args, None)
}

pub(crate) fn run_installed(
    args: Vec<OsString>,
    instance: Instance,
    user_root: PathBuf,
) -> Result<(), String> {
    run_with_instance(args, Some((instance, user_root)))
}

pub fn installed_startup_failure_summary(state_dir: Option<&Path>) -> &'static str {
    ShellText::InstalledStartupFailed.get(state_dir.map(Language::load).unwrap_or(Language::En))
}

fn run_with_instance(
    args: Vec<OsString>,
    installed: Option<(Instance, PathBuf)>,
) -> Result<(), String> {
    let diagnostic = args.iter().any(|a| a == "--snapshot" || a == "--selftest");
    let error_dir = args
        .windows(2)
        .find(|pair| pair[0] == "--state-dir")
        .map(|pair| PathBuf::from(&pair[1]));
    let installed_start = installed.is_some();
    let language = Cell::new(error_dir.as_deref().map(Language::load).unwrap_or_default());
    let result = run_inner_with_language(args, installed, &language);
    finish_ui_startup(
        result,
        diagnostic,
        installed_start,
        error_dir.as_deref(),
        |error| {
            let message: String = error.chars().take(1000).collect();
            unsafe {
                MessageBoxW(
                    null_mut(),
                    wide(&message).as_ptr(),
                    wide(ShellText::StandaloneStartupFailed.get(language.get())).as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
        },
    )
}

fn finish_ui_startup(
    result: Result<(), String>,
    diagnostic: bool,
    installed_start: bool,
    error_dir: Option<&Path>,
    show_error: impl FnOnce(&str),
) -> Result<(), String> {
    if !diagnostic && let Err(error) = &result {
        startup_ack::failed(error);
        if let Some(dir) = error_dir {
            let _ = std::fs::write(dir.join("startup-error.txt"), error);
        }
        // The executable also handles errors before the installed UI is dispatched.
        if !installed_start {
            show_error(error);
        }
    }
    result
}
// Keep the runtime status intact for checks that still identify a draft by its IPC text.
fn classic_status_text(status: &str, language: Language) -> &str {
    match (language, status) {
        (Language::En, "Готово") => "Ready",
        (Language::En, "Параметр изменён. Нажмите «Применить».") => {
            "A setting changed. Select Apply."
        }
        (Language::En, "Проверка и применение параметров…") => {
            "Checking and applying settings…"
        }
        (Language::En, "Изменения параметров отменены.") => {
            "Settings changes discarded."
        }
        (Language::En, "Повторная проверка подключений…") => {
            "Checking connections again…"
        }
        (Language::En, "Связь добавлена выключенной. Настройте её и нажмите «Применить».") => {
            "The new route is off. Configure it, then select Apply."
        }
        (
            Language::En,
            "LCD добавлен выключенным. Выберите фон или настройте панель температур.",
        ) => "The new LCD is off. Choose a background or set up the temperature panel.",
        (Language::En, "Связь удалена в черновике; устройство выключено, источник сохранён.") => {
            "Route removed from the draft. The device is off and the source is kept."
        }
        (Language::En, "Захват выбранного экрана запрошен; проверьте статус источника.") => {
            "Capture requested. Check the screen source status."
        }
        (Language::En, "Включён синтетический кадр. Рабочий стол не захватывается.") => {
            "The test pattern is active. Desktop capture is off."
        }
        (Language::En, "Поданы явно тестовые 40°C; они устареют через 5 секунд.") => {
            "Using a test reading of 40 °C for five seconds."
        }
        (Language::En, "Открываю профиль в предпросмотре…") => {
            "Opening the profile in preview…"
        }
        (Language::En, "Сцена изменена и ещё не сохранена.") => {
            "The scene has unsaved changes."
        }
        (Language::En, "Состояние группы изменено. Проверьте статусы устройств.") => {
            "Lighting group updated. Check output status in Devices."
        }
        (Language::En, "Видимость изменена только в предпросмотре.") => {
            "Visibility changed in the preview."
        }
        (Language::En, "Расписание обновлено для подключённых устройств.") => {
            "Schedule updated for the connected devices."
        }
        (Language::En, "Расписание применяется к предпросмотру. Устройства не подключены.") => {
            "The schedule applies to the preview. No devices are connected."
        }
        (Language::En, "Ожидаю завершения поиска метаданных устройств…") => {
            "Waiting for device discovery to finish…"
        }
        (Language::En, "Параметры обновлены. Проверяйте статусы передачи устройств.") => {
            "Settings updated. Check output status in Devices."
        }
        (Language::En, "Параметры обновлены на программном стенде.") => {
            "Settings updated in the software test environment."
        }
        (Language::En, "Профиль сохранён.") => "Profile saved.",
        (Language::En, "Файл добавлен в профиль. Нажмите «Применить».") => {
            "File added to the profile. Select Apply."
        }
        (Language::Ru, "Profile copy saved.") => "Копия профиля сохранена.",
        _ => status,
    }
}

fn device_activity_detail(
    driver: &crate::devices::Driver,
    activity: crate::app::runtime::OutputActivity,
) -> String {
    use crate::{app::runtime::OutputActivity, lcd::hid_policy::TARGET_UNAVAILABLE};
    match activity {
        OutputActivity::Retrying(ref error) | OutputActivity::Unavailable(Some(ref error))
            if matches!(driver, crate::devices::Driver::TtLcd) && error == TARGET_UNAVAILABLE =>
        {
            "Windows не находит LCD по сохранённому подключению. Проверьте питание и USB-кабель экрана. Если экран подключён, откройте его подключение и проверьте привязку.".into()
        }
        OutputActivity::Sent(frames) if matches!(driver, crate::devices::Driver::HomeAssistant) => {
            format!("Отправлено команд: {frames}")
        }
        OutputActivity::Sent(frames) => format!("Отправлено обновлений: {frames}"),
        OutputActivity::Retrying(error) => format!("Ожидает повтора ({error})"),
        OutputActivity::Unavailable(Some(error)) => format!("Недоступно: {error}"),
        _ => output_activity_label(&activity).into(),
    }
}

fn output_activity_label(activity: &crate::app::runtime::OutputActivity) -> &'static str {
    use crate::app::runtime::OutputActivity;
    match activity {
        OutputActivity::Off => "Выключено",
        OutputActivity::TurningOff => "Выключается",
        OutputActivity::OffSubmitted => "Команда выключения отправлена",
        OutputActivity::Connecting => "Подключается",
        OutputActivity::Retrying(_) => "Ожидает повтора",
        OutputActivity::Sent(_) => "Кадры отправлены",
        OutputActivity::Unavailable(_) => "Недоступно",
    }
}

fn native_sources_allowed(snapshot: bool, selftest: bool) -> bool {
    !snapshot && !selftest
}
#[cfg(test)]
fn run_inner(args: Vec<OsString>, installed: Option<(Instance, PathBuf)>) -> Result<(), String> {
    run_inner_with_language(args, installed, &Cell::default())
}

fn run_inner_with_language(
    args: Vec<OsString>,
    installed: Option<(Instance, PathBuf)>,
    language: &Cell<Language>,
) -> Result<(), String> {
    if installed.is_none()
        && args
            .first()
            .is_some_and(|arg| arg == "--reauthorize-portable-openrgb")
    {
        return portable::reauthorize_openrgb(&args[1..]);
    }
    if installed.is_none()
        && args
            .first()
            .is_some_and(|arg| arg == "--configure-portable-openrgb")
    {
        return portable::configure_openrgb(&args[1..]);
    }
    let (args, portable_exe) = if installed.is_none() {
        portable::resolve(args)?
    } else {
        (args, None)
    };
    let mut o = options(args)?;
    let diagnostic = o.snapshot.is_some() || o.selftest;
    let state_dir = if let Some(path) = &o.state_dir {
        path.clone()
    } else if diagnostic {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        std::env::temp_dir().join(format!(
            "prismestra-diagnostic-{}-{stamp}",
            std::process::id()
        ))
    } else {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or("LOCALAPPDATA unavailable; use--state-dir")?
            .join("PcControl")
            .join("Stand")
    };
    let state_dir = if o.native_lighting.is_some() {
        state_dir.join("Lighting")
    } else {
        state_dir
    };
    language.set(Language::load(&state_dir));
    std::fs::create_dir_all(&state_dir).map_err(|e| e.to_string())?;
    if o.start_connected {
        o.native_lighting = Some(state_dir.join("lighting-local.json"));
    }
    if o.selftest && o.snapshot.is_none() && !o.no_snapshot {
        o.snapshot = Some(state_dir.join("diagnostics/selftest.png"));
    }
    let resident_mode = !diagnostic;
    let portable_openrgb_setup = portable_exe
        .as_deref()
        .is_some_and(|exe| portable::supports_openrgb_setup(exe).unwrap_or(false));
    let portable_instance = if let Some(exe) = portable_exe {
        let state = state_dir
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let Some(instance) = resident::Instance::start_installed(
            &state,
            &exe,
            crate::app::installed::Session::Interactive,
        )?
        else {
            startup_ack::ready();
            return Ok(());
        };
        Some(instance)
    } else {
        None
    };
    let _legacy_instance = if resident_mode && installed.is_none() && portable_instance.is_none() {
        Some(resident::Instance::acquire(&state_dir)?)
    } else {
        None
    };
    // This process setting does not change Windows display resolution or other apps.
    if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } == 0 {
        return Err(last("Enable sharp per-monitor native UI"));
    }
    let dpi = o
        .dpi
        .unwrap_or_else(|| unsafe { GetDpiForSystem() }.max(96));
    let asset_root = std::fs::canonicalize(&state_dir)
        .map_err(|e| e.to_string())?
        .join("assets");
    let imported = if let Some(path) = &o.project {
        load_profile(path, &asset_root)?
    } else {
        let (project, document) = project(&o)?;
        crate::app::bundle::Profile {
            document: document.unwrap_or(Document::from_lighting(project)?),
        }
    };
    let document = imported.document;
    let saved_pair = installed.as_ref().and_then(|(_, root)| {
        let profile = crate::app::installed::startup_profile_path(root);
        if o.project.as_deref() != Some(profile.as_path())
            || crate::app::first_run::recovery_is_pending(&state_dir)
        {
            return None;
        }
        match SavedPair::read(&state_dir, &profile, &document) {
            Ok(saved) => Some(saved),
            Err(error) => {
                eprintln!("Prismestra saved profile baseline: {error}");
                None
            }
        }
    });
    let native_lighting = o
        .native_lighting
        .as_ref()
        .map(|path| crate::app::lighting_outputs::Local::read(path, &document))
        .transpose()?;
    let feed = super::stand::Feed::default();
    let journal = journal_path(&state_dir, o.project.as_deref(), &document);
    let mut runtime = Runtime::new(document, Some(journal))?;
    if installed.is_some()
        && let Ok(spec) = std::env::var("PRISMESTRA_QA_LCD_RECEIPT")
        && let Some(filetime) = resident::current_creation_filetime()
        && let Ok(directory) = crate::app::installed::checked_local_path(&state_dir)
        && let Some(request) = crate::app::lcd_worker::receipt::Request::new(
            &spec,
            std::process::id(),
            filetime,
            directory,
        )
    {
        runtime.arm_lcd_receipt(request);
    }
    if o.snapshot.is_none() || o.selftest {
        runtime.enable_autonomous_rgb()?;
    }
    if let Some(local) = &native_lighting {
        let document = runtime.document().clone();
        let outputs = local.prepare(&document, &asset_root)?;
        runtime.request_startup_outputs_for(&state_dir, None, local, document, outputs)?;
        runtime.enable_native_scene_inputs();
    } else {
        #[cfg(test)]
        webview_recovery_stand::attach_retry_lcd(&mut runtime, &asset_root, &feed)?;
        super::stand::attach_missing(&mut runtime, &asset_root, &feed)?;
    }
    runtime.tick(crate::clock::monotonic_us(), wall())?;
    let painter = Painter::new(dpi)?;
    let init = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_BAR_CLASSES,
    };
    if unsafe { InitCommonControlsEx(&init) } == 0 {
        return Err(last("Initialize native controls"));
    }
    let modern_enabled = !o.classic_editor && resident_mode;
    #[cfg(test)]
    let modern_enabled = modern_enabled || webview_recovery_stand::enabled();
    let state = Box::new(State {
        icon: brand_icon::Icon::new()?,
        language: language.get(),
        modern_enabled,
        webview_user_data: match &installed {
            Some((_, user_root)) => web_shell::UserDataFolder::installed(user_root.clone()),
            None => web_shell::UserDataFolder::Standalone,
        },
        webview: RefCell::new(None),
        modern_session: RefCell::new(None),
        sign_in_startup: RefCell::default(),
        app: RefCell::new(None),
        snapshot: diagnostic,
        resident: Cell::new(resident_mode),
        editor_window: Rc::new(Cell::new(null_mut())),
        tray_scene_ready: Cell::new(false),
        shell_window: Cell::new(null_mut()),
        activation_message: Cell::new(0),
        activation_requested: Cell::new(false),
        session_action: Cell::new(resident::Action::None),
        tray_enabled: Cell::new(false),
        tray_registration: Cell::new(resident::TrayRegistration::default()),
        update_schedule: RefCell::new(if resident_mode {
            crate::app::installed::release_version()
                .map(|version| update_schedule::Schedule::load(&state_dir, version))
        } else {
            None
        }),
        pending_power: Cell::new(resident::PowerIntent::default()),
        final_stop_render: Cell::new(FinalStopRender::default()),
    });
    let instance = unsafe { GetModuleHandleW(null()) };
    let class = wide(CLASS);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hIcon: state.icon.handle(),
        hIconSm: state.icon.handle(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: unsafe { GetStockObject(WHITE_BRUSH) } as HBRUSH,
        lpszClassName: class.as_ptr(),
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        return Err(last("Register preview window"));
    }
    let (w, h) = o.size.unwrap_or((1120, 760));
    // A borderless diagnostic window keeps test DPI independent of the host
    // frame metrics while exercising the real controls, layout and event path.
    let style = if diagnostic {
        WS_POPUP
    } else {
        WS_OVERLAPPEDWINDOW
    } | WS_CLIPCHILDREN;
    let ex_style = editor_ex_style(diagnostic);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: px(w, dpi),
        bottom: px(h, dpi),
    };
    if unsafe { AdjustWindowRectExForDpi(&mut rect, style, 0, ex_style, dpi) } == 0 {
        return Err(last("Size native UI"));
    }
    let raw = unsafe {
        CreateWindowExW(
            ex_style,
            class.as_ptr(),
            wide(PRODUCT_NAME).as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            null_mut(),
            null_mut(),
            instance,
            (&*state as *const State).cast(),
        )
    };
    if raw.is_null() {
        return Err(last("Create preview window"));
    }
    if !diagnostic {
        window_placement::fit_current(raw);
    }
    state.editor_window.set(raw);
    let window = Window(state.editor_window.clone());
    let mut app = App {
        installed_profile_root: installed.as_ref().map(|(_, root)| root.clone()),
        saved_pair,
        imported_profile: false,
        language: state.language,
        web_mode: false,
        first_run: first_run::Startup::new(
            resident_mode && crate::app::installed::session().is_some(),
        ),
        connections: connections::Editor::new(
            if installed.is_some() {
                state_dir.join("lighting-draft.json")
            } else {
                o.native_lighting
                    .clone()
                    .unwrap_or_else(|| state_dir.join("lighting-local.json"))
            },
            if o.selftest {
                Some(connections::stand_factory())
            } else if o.snapshot.is_some() {
                None
            } else {
                Some(crate::app::lighting_bindings::discovery::native_factory())
            },
        )
        .activation(o.snapshot.is_some(), o.selftest),
        native_lighting,
        stopped_lighting: None,
        sources: sources::Editor::load(state_dir.join("sensor-sources.json")),
        runtime: Client::new(runtime, o.snapshot.is_none() || o.selftest)?,
        asset_root,
        feed,
        editor: None,
        editor_dirty: false,
        detail: String::new(),
        was_pending: false,
        context_revision: 1,
        profile_revision: 1,
        active_library_scene: None,
        scene_lamp_cancel: None,
        lcd_image: vec![],
        lcd_image_size: (0, 0),
        lcd_frame: (0, 0),
        ambient_image: vec![],
        ambient_frame: (0, 0),
        last_status: Instant::now(),
        pending_open: None,
        preview_owner: None,
        shutdown: crate::app::shutdown::Shutdown::default(),
        painter,
        widgets: BTreeMap::new(),
        page: o.page.unwrap_or(Page::Scene),
        dpi,
        width: px(w, dpi),
        height: px(h, dpi),
        buffer: None,
        dirty: false,
        status: if o.native_lighting.is_some() {
            state
                .language
                .text(
                    "Аппаратная подсветка · проверьте статусы устройств.",
                    "Hardware lighting is enabled. Check output status in Devices.",
                )
                .into()
        } else {
            state
                .language
                .text(
                    "Сцена, карта и расписание · Предпросмотр без подключения устройств",
                    "Preview scenes, layout and schedule without connecting devices.",
                )
                .into()
        },
        path: o.project.clone(),
        state_dir,
        portable_openrgb_setup,
        groups: [true, true],
    };
    let built = app.build(raw, state.language).and_then(|_| {
        if app.page == Page::Connections {
            app.open_connections()?;
        }

        // Preview grants capabilities only; connected startup explicitly starts saved routes.
        let native_sources = native_sources_allowed(o.snapshot.is_some(), o.selftest);
        app.sources.native_allowed = native_sources;
        app.sources.scan_factory = (native_sources || o.allow_sensor_discovery)
            .then(crate::app::sensor_discovery_windows::native_factory);
        if o.source_discovery_page {
            app.select_source_discovery();
        }
        if o.start_connected && !app.source_scope_inputs()?.1.is_empty() {
            app.start_bound_sources()?;
        }
        Ok(())
    });
    // Keep fonts alive until the parent and any partially-created controls
    // are destroyed, including a control-construction failure.
    state.app.replace(Some(app));
    built?;
    #[cfg(test)]
    if let Some(result) = resident::tray_scene_fixture(&state) {
        return result;
    }
    let _shell = if resident_mode {
        Some(resident::Shell::create(&state, true)?)
    } else {
        None
    };
    let mut client = RECT::default();
    unsafe {
        GetClientRect(raw, &mut client);
    }
    state
        .app
        .borrow_mut()
        .as_mut()
        .unwrap()
        .layout(client.right, client.bottom);
    if diagnostic {
        // Some native controls need a realized ancestor. Keep the owned test
        // window off-screen and inactive for both assertions and captures.
        if unsafe {
            SetWindowPos(
                raw,
                null_mut(),
                -32000,
                -32000,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
        } == 0
        {
            return Err(last("Realize isolated diagnostic window"));
        }
        unsafe {
            UpdateWindow(raw);
        }
        if o.selftest {
            #[cfg(test)]
            if resident::session_fixture_enabled() {
                return resident::exercise(&state, o.snapshot.is_some());
            }
            #[cfg(test)]
            if webview_recovery_stand::profile_import_enabled() {
                return webview_recovery_stand::exercise_profile_import(&state);
            }
            #[cfg(test)]
            if webview_recovery_stand::enabled() {
                if webview_recovery_stand::lcd_retry_enabled() {
                    return webview_recovery_stand::exercise_lcd_retry(&state);
                }
                return webview_recovery_stand::exercise(&state);
            }
            selftest(raw, &state, o.snapshot.is_some())?;
            let slot = state.app.borrow();
            let runtime = &slot.as_ref().unwrap().runtime;
            if !runtime.background() {
                return Err("GUI transitions lost the background Runtime".into());
            }
            if !runtime.autonomous_rgb() {
                return Err("GUI transitions lost the autonomous RGB engine".into());
            }
        }
        let raw = state.editor_window.get();
        let Some(path) = &o.snapshot else {
            unsafe {
                DestroyWindow(raw);
            }
            drop(window);
            println!("Native editor software stand PASS");
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        {
            let mut slot = state.app.borrow_mut();
            let app = slot.as_mut().unwrap();
            for _ in 0..40 {
                app.tick()?;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            // GIF/font preparation is asynchronous. Capture the first observed
            // frame (or a real error), rather than an arbitrary 200ms loading
            // placeholder. Interactive startup remains nonblocking.
            let expected_lcd = (app.page == Page::Lcd)
                .then(|| {
                    app.runtime
                        .document()
                        .lcd
                        .get(app.editor.as_ref().map_or(0, |e| e.index))
                        .filter(|lcd| {
                            lcd.config.enabled
                                && app
                                    .runtime
                                    .document()
                                    .lighting
                                    .setup
                                    .devices
                                    .iter()
                                    .any(|d| d.id == lcd.device && d.enabled)
                        })
                        .map(|lcd| lcd.device.clone())
                })
                .flatten();
            if let Some(id) = expected_lcd {
                let until = Instant::now() + std::time::Duration::from_secs(3);
                while app.lcd_image.is_empty()
                    && !app
                        .runtime
                        .lcd_status(&id)
                        .is_some_and(|s| s.error.is_some())
                {
                    if Instant::now() >= until {
                        return Err("Software LCD snapshot did not reach a frame or error".into());
                    }
                    app.tick()?;
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
        }
        let bitmap = Bitmap::new(client.right, client.bottom)?;
        {
            let slot = state.app.borrow();
            let a = slot.as_ref().unwrap();
            a.painter
                .paint(bitmap.dc, client.right, client.bottom, &a.view())?;
            for handle in a.widgets.values() {
                if unsafe { GetWindowLongPtrW(*handle, GWL_STYLE) } & WS_VISIBLE as isize == 0 {
                    continue;
                }
                let mut rect = RECT::default();
                unsafe {
                    GetWindowRect(*handle, &mut rect);
                }
                let mut origin = POINT {
                    x: rect.left,
                    y: rect.top,
                };
                unsafe {
                    ScreenToClient(raw, &mut origin);
                }
                let saved = unsafe { SaveDC(bitmap.dc) };
                if saved == 0 {
                    return Err(last("Save snapshot context"));
                }
                unsafe {
                    SetViewportOrgEx(bitmap.dc, origin.x, origin.y, null_mut());
                    IntersectClipRect(
                        bitmap.dc,
                        0,
                        0,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                    );
                    SendMessageW(
                        *handle,
                        WM_PRINTCLIENT,
                        bitmap.dc as usize,
                        (PRF_CLIENT | PRF_NONCLIENT | PRF_CHILDREN | PRF_ERASEBKGND) as isize,
                    );
                    RestoreDC(bitmap.dc, saved);
                }
            }
        }
        bitmap.save(path)?;
        let background_runtime = state.app.borrow().as_ref().unwrap().runtime.background();
        let autonomous_rgb = state
            .app
            .borrow()
            .as_ref()
            .unwrap()
            .runtime
            .autonomous_rgb();
        println!(
            "{}",
            serde_json::json!({"snapshot":path,"width":client.right,"height":client.bottom,"dpi":dpi,"mode":"software_stand","native_output_factories":0,"autonomous_rgb":autonomous_rgb,"background_runtime":background_runtime,"selftest":o.selftest})
        );
        unsafe {
            DestroyWindow(raw);
        }
        drop(window);
        return Ok(());
    }
    if crate::app::installed::session() == Some(crate::app::installed::Session::Autostart)
        && let Err(error) = resident::close_editor(&state, false)
    {
        resident::report(&state, error);
    }
    if !state.editor_window.get().is_null() {
        // WebView2 initializes in a nested message pump before ShowWindow.
        if unsafe { SetTimer(raw, 1, 16, None) } == 0 {
            return Err(last("Start preview refresh"));
        }
        if let Err(error) = modern::open(&state)
            && let Some(app) = state.app.borrow_mut().as_mut()
        {
            app.web_mode = false;
            app.status = format!(
                "{}: {error}",
                ShellText::ModernEditorUnavailable.get(state.language)
            );
            app.show_page();
        }
        if crate::app::installed::session() == Some(crate::app::installed::Session::Interactive) {
            resident::activate_editor_window(raw)?;
        } else {
            unsafe {
                ShowWindow(raw, SW_SHOWNORMAL);
                UpdateWindow(raw);
            }
        }
    }
    if !o.selftest {
        startup_ack::ready();
    }
    if let Some(instance) = installed
        .as_ref()
        .map(|(instance, _)| instance)
        .or(portable_instance.as_ref())
        && let Err(error) = instance.enable_activation(&state)
    {
        eprintln!("{error}");
    }
    let mut msg = MSG::default();
    loop {
        if let Err(error) = resident::open_requested_editor(&state) {
            resident::report(&state, error);
        }
        let got = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if got == 0 {
            break;
        }
        if got < 0 {
            return Err(last("Read native UI message"));
        }
        let value_enter = msg.message == WM_KEYDOWN
            && msg.wParam == 13
            && state
                .app
                .borrow()
                .as_ref()
                .is_some_and(|a| msg.hwnd == a.h(E_VALUE));
        if value_enter {
            unsafe {
                SendMessageW(state.editor_window.get(), WM_COMMAND, E_SET as usize, 0);
            }
            continue;
        }
        let editor = state.editor_window.get();
        if editor.is_null() || unsafe { IsDialogMessageW(editor, &msg) } == 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        modern::recover_failed_browser(&state);
    }
    drop(window);
    Ok(())
}
fn selftest(hwnd: HWND, state: &State, save_snapshot: bool) -> Result<(), String> {
    {
        let slot = state.app.borrow();
        let app = slot.as_ref().unwrap();
        let start = app
            .runtime
            .owner_ticks()
            .ok_or("GUI selftest requires a background Runtime")?;
        // No App tick, message pumping or engine guard during this interval.
        std::thread::sleep(std::time::Duration::from_millis(160));
        if app.runtime.owner_ticks().unwrap() <= start {
            return Err("Runtime stopped progressing without window ticks".into());
        }
    }
    println!(
        "Background Runtime stand PASS: advances while the window does not tick; no engine lock retained by UI data"
    );
    if !state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .autonomous_rgb()
    {
        return Err("GUI selftest must exercise the autonomous RGB engine".into());
    }
    {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(a.h(SAVE), &mut rect) } == 0 {
            return Err(last("Measure save action"));
        }
        let mut bottom = POINT {
            x: rect.left,
            y: rect.bottom,
        };
        unsafe {
            ScreenToClient(hwnd, &mut bottom);
        }
        if bottom.y > a.height - px(45, a.dpi) {
            return Err("Save action overlaps the status bar".into());
        }
        if unsafe { SendMessageW(a.h(E_LIST), LB_GETITEMHEIGHT, 0, 0) } != px(26, a.dpi) as isize {
            return Err("Property row height does not follow DPI".into());
        }
    }
    let original_page = state.app.borrow().as_ref().unwrap().page;
    let (bright, effect) = {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        (a.h(BRIGHT), a.h(EFFECT))
    };
    unsafe {
        SendMessageW(bright, TBM_SETPOS, 1, 42);
        SendMessageW(hwnd, WM_HSCROLL, 0, bright as isize);
        SendMessageW(effect, CB_SETCURSEL, 1, 0);
        SendMessageW(
            hwnd,
            WM_COMMAND,
            EFFECT as usize | ((CBN_SELCHANGE as usize) << 16),
            effect as isize,
        );
    }
    {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        if a.runtime.project().scene.brightness != 42
            || a.runtime.project().scene.effect != Effect::Breathing
        {
            return Err("Native scene control self-test failed".into());
        }
    }
    let file = {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let path = a.state_dir.join("ui-selftest-project.json");
        a.save(&path)?;
        path
    };
    let (reloaded, _) = load_project(&file)?;
    if reloaded.scene.brightness != 42 {
        return Err("Native project persistence self-test failed".into());
    }
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let parent = a
            .state_dir
            .join(format!("failed-journal-{}", crate::clock::monotonic_us()));
        std::fs::create_dir(&parent).map_err(|e| e.to_string())?;
        let journal = parent.join("journal.json");
        let temporary = Runtime::new(a.runtime.document().clone(), Some(journal.clone()))?;
        std::fs::remove_file(&journal).map_err(|e| e.to_string())?;
        std::fs::create_dir(&journal).map_err(|e| e.to_string())?;
        let temporary = Client::new(temporary, a.runtime.background())?;
        let prior = std::mem::replace(&mut a.runtime, temporary);
        let enabled = a.runtime.group_on(Target::Pc);
        a.set_check(PC_ON, !enabled);
        let failed = a.command(PC_ON, BN_CLICKED as u16).is_err();
        let consistent = a.checked(PC_ON) == enabled && a.runtime.group_on(Target::Pc) == enabled;
        a.runtime = prior;
        a.sync();
        std::fs::remove_dir(&journal).map_err(|e| e.to_string())?;
        std::fs::remove_dir(&parent).map_err(|e| e.to_string())?;
        if !failed || !consistent {
            return Err("Native checkbox rollback self-test failed".into());
        }
    }
    let has_monitor_ambient = state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .document()
        .ambient
        .routes
        .first()
        .is_some_and(|route| !route.scene_edges);
    if has_monitor_ambient {
        native_edit(hwnd, state, NAV_AMBIENT, "gamma", "1.8")?;
        let slot = state.app.borrow();
        let app = slot.as_ref().unwrap();
        if app.runtime.document().ambient.routes[0]
            .processing
            .correction
            .gamma
            != 1.8
        {
            return Err("Native ambient apply self-test failed".into());
        }
        let can_test = app.editor_test_available();
        drop(slot);
        if can_test {
            unsafe {
                SendMessageW(hwnd, WM_COMMAND, E_TEST as usize, 0);
            }
        }
    }
    let has_lcd = !state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .document()
        .lcd
        .is_empty();
    if has_lcd {
        native_edit(hwnd, state, NAV_LCD, "rotation", "90")?;
        if state.app.borrow().as_ref().unwrap().runtime.document().lcd[0]
            .config
            .rotation
            != 90
        {
            return Err("Native LCD apply self-test failed".into());
        }
    }
    let has_temperatures = !state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .document()
        .temperatures
        .sources
        .is_empty();
    if has_temperatures {
        unsafe {
            SendMessageW(hwnd, WM_COMMAND, NAV_TEMPS as usize, 0);
            SendMessageW(hwnd, WM_COMMAND, E_TEST as usize, 0);
        }
    }
    native_device_setup(hwnd, state)?;
    connections::exercise(hwnd, state)?;
    native_ambient_and_lcd_setup(hwnd, state)?;
    native_portable_profile(hwnd, state)?;
    sources::exercise(state)?;
    let nav = match original_page {
        Page::Scene => NAV_SCENE,
        Page::Devices => NAV_DEVICES,
        Page::Schedule => NAV_SCHEDULE,
        Page::Ambient => NAV_AMBIENT,
        Page::Lcd => NAV_LCD,
        Page::Temperatures => NAV_TEMPS,
        Page::Sources => NAV_SOURCES,
        Page::Connections => NAV_CONNECTIONS,
    };
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, nav as usize, 0);
    }
    if original_page == Page::Connections {
        connections::snapshot_scan(state)?;
    }
    resident::exercise(state, save_snapshot)?;
    Ok(())
}

fn native_edit(hwnd: HWND, state: &State, nav: i32, key: &str, value: &str) -> Result<(), String> {
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, nav as usize, 0);
    }
    native_edit_current(hwnd, state, key, value)
}
fn native_edit_current(hwnd: HWND, state: &State, key: &str, value: &str) -> Result<(), String> {
    let (list, value_edit, choice, index, choice_index) = {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        let fields = a
            .editor
            .as_ref()
            .ok_or("Settings page did not open")?
            .fields();
        let index = fields
            .iter()
            .position(|f| f.key == key)
            .ok_or("Native property missing")?;
        (
            a.h(E_LIST),
            a.h(E_VALUE),
            a.h(E_CHOICE),
            index,
            fields[index].choices.iter().position(|(_, v)| v == value),
        )
    };
    unsafe {
        SendMessageW(list, LB_SETCURSEL, index, 0);
        SendMessageW(
            hwnd,
            WM_COMMAND,
            E_LIST as usize | ((LBN_SELCHANGE as usize) << 16),
            list as isize,
        );
        if let Some(index) = choice_index {
            SendMessageW(choice, CB_SETCURSEL, index, 0);
        } else {
            SetWindowTextW(value_edit, wide(value).as_ptr());
        }
        SendMessageW(hwnd, WM_COMMAND, E_SET as usize, 0);
        SendMessageW(hwnd, WM_COMMAND, E_APPLY as usize, 0);
    }
    native_wait_configuration(state)
}
fn native_wait_configuration(state: &State) -> Result<(), String> {
    let until = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.tick()?;
        if let Some(error) = a.runtime.configuration_error() {
            return Err(error.into());
        }
        if !a.runtime.pending_configuration() && a.pending_open.is_none() {
            return Ok(());
        }
        drop(slot);
        if Instant::now() >= until {
            return Err("Native configuration did not drain".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Create/apply/save/remove through the real controls and Runtime. Only injected
/// stand factories are available in this process; no desktop or device access.
fn native_ambient_and_lcd_setup(hwnd: HWND, state: &State) -> Result<(), String> {
    let original = state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .document()
        .clone();
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, NAV_DEVICES as usize, 0);
    }
    {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        let preset = crate::app::device_setup::catalog()
            .iter()
            .position(|p| p.id == "SK0410")
            .ok_or("Ambient native preset missing")?;
        unsafe {
            SendMessageW(a.h(E_PRESET), CB_SETCURSEL, preset, 0);
            SetWindowTextW(a.h(E_LED_COUNT), wide("150").as_ptr());
        }
    }
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, E_ADD as usize, 0);
        SendMessageW(hwnd, WM_COMMAND, E_APPLY as usize, 0);
    }
    native_wait_configuration(state)?;
    let id = state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .document()
        .lighting
        .setup
        .devices
        .last()
        .ok_or("Ambient native device missing")?
        .id
        .clone();
    // The catalog starts RGB strips on the shared canvas. Explicitly select
    // the screen role through the same control a first-time user uses.
    native_edit_current(hwnd, state, "role", "ambient")?;
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, NAV_AMBIENT as usize, 0);
    }
    {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        let candidate = a
            .editor
            .as_ref()
            .unwrap()
            .ambient_candidates()
            .iter()
            .position(|(device, _)| device == &id)
            .ok_or("New ambient candidate not offered")?;
        unsafe {
            SendMessageW(a.h(E_ROUTE_DEVICE), CB_SETCURSEL, candidate, 0);
            SendMessageW(a.h(E_ROUTE_SOURCE), CB_SETCURSEL, 0, 0);
        }
    }
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, E_ADD as usize, 0);
        SendMessageW(hwnd, WM_COMMAND, E_APPLY as usize, 0);
    }
    native_wait_configuration(state)?;
    let source = {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let route = a
            .runtime
            .document()
            .ambient
            .routes
            .iter()
            .find(|r| r.device == id)
            .ok_or("Native route creation did not apply")?;
        if route.enabled || route.zone.leds != 150 {
            return Err("New ambient route was enabled or had incorrect geometry".into());
        }
        let source = route.source.clone();
        if a.editor_test_available() || a.command(E_TEST, BN_CLICKED as u16).is_ok() {
            return Err("Disabled monitor route accepted a capture test action".into());
        }
        source
    };
    native_edit_current(hwnd, state, "enabled", "true")?;
    {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        if !a
            .runtime
            .document()
            .lighting
            .setup
            .devices
            .iter()
            .any(|d| d.id == id && d.enabled)
        {
            return Err("Ambient toggle did not enable its output".into());
        }
    }
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, NAV_AMBIENT as usize, 0);
    }
    {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        let i = a
            .runtime
            .document()
            .ambient
            .routes
            .iter()
            .position(|r| r.device == id)
            .unwrap();
        unsafe {
            SendMessageW(a.h(E_TARGET), CB_SETCURSEL, i, 0);
        }
    }
    unsafe {
        SendMessageW(
            hwnd,
            WM_COMMAND,
            E_TARGET as usize | ((CBN_SELCHANGE as usize) << 16),
            0,
        );
        SendMessageW(hwnd, WM_COMMAND, E_TEST as usize, 0);
    }
    let until = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.tick()?;
        if a.runtime
            .capture_status()
            .is_some_and(|s| s.frames.get(&id).is_some_and(|f| f.len() == 150))
        {
            let path = a.state_dir.join("ui-created-ambient.json");
            a.save(&path)?;
            let saved = Document::load(&path)?;
            if !saved
                .ambient
                .routes
                .iter()
                .any(|r| r.device == id && r.source == source && r.enabled)
            {
                return Err("Created ambient route did not survive save/open".into());
            }
            break;
        }
        drop(slot);
        if Instant::now() >= until {
            return Err("Created ambient route produced no synthetic frame".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let has_web_capture_test = |app: &App| {
        native_forms::aux_snapshot(app, Language::En).is_some_and(|aux| {
            aux["actions"].as_array().is_some_and(|actions| {
                actions
                    .iter()
                    .any(|action| action["id"].as_i64() == Some(i64::from(E_TEST)))
            })
        })
    };
    {
        let slot = state.app.borrow();
        let app = slot.as_ref().unwrap();
        let button = app.h(E_TEST);
        if unsafe { GetWindowLongPtrW(button, GWL_STYLE) } & WS_VISIBLE as isize == 0
            || unsafe { IsWindowEnabled(button) } == 0
            || !has_web_capture_test(app)
        {
            return Err("Monitor route lost its capture test action".into());
        }
    }
    native_edit_current(hwnd, state, "source", "@scene_edges")?;
    {
        let mut slot = state.app.borrow_mut();
        let app = slot.as_mut().unwrap();
        let button = app.h(E_TEST);
        let status = app.status.clone();
        if unsafe { GetWindowLongPtrW(button, GWL_STYLE) } & WS_VISIBLE as isize != 0
            || unsafe { IsWindowEnabled(button) } != 0
            || has_web_capture_test(app)
            || app.command(E_TEST, BN_CLICKED as u16).is_ok()
            || app.status != status
        {
            return Err("Scene edges offered or accepted a stale capture test action".into());
        }
    }
    if native_forms::action(state, E_TEST).is_ok() {
        return Err("Scene edges accepted a stale WebView2 capture command".into());
    }
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, E_REMOVE as usize, 0);
        SendMessageW(hwnd, WM_COMMAND, E_APPLY as usize, 0);
    }
    native_wait_configuration(state)?;
    {
        let slot = state.app.borrow();
        let d = slot.as_ref().unwrap().runtime.document();
        if d.ambient.routes.iter().any(|r| r.device == id)
            || !d.ambient.sources.iter().any(|s| s.key == source)
            || d.lighting
                .setup
                .devices
                .iter()
                .any(|d| d.id == id && d.enabled)
        {
            return Err("Removing ambient route damaged source or left output enabled".into());
        }
    }
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, NAV_LCD as usize, 0);
        SendMessageW(hwnd, WM_COMMAND, E_ADD as usize, 0);
        SendMessageW(hwnd, WM_COMMAND, E_APPLY as usize, 0);
    }
    native_wait_configuration(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let lcd = a
            .runtime
            .document()
            .lcd
            .last()
            .ok_or("Native LCD not created")?;
        if a.runtime.document().lcd.len() != original.lcd.len() + 1
            || lcd.config.enabled
            || lcd.config.media.is_some()
        {
            return Err("Native LCD creation changed the safe initial state".into());
        }
        // Restore this test's exact document through Runtime's drain/apply path.
        let journal = journal_path(&a.state_dir, a.path.as_deref(), &original);
        a.runtime.request_document_at(original.clone(), journal)?;
        a.was_pending = a.runtime.pending_configuration();
    }
    native_wait_configuration(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.runtime.document() != &original {
            return Err("Native setup stand did not restore its document".into());
        }
        a.reset_editor(0);
    }
    Ok(())
}
/// Same file-operation handlers as the dialogs, with isolated explicit paths.
/// The system font is read only for this private stand and never committed.
fn native_portable_profile(hwnd: HWND, state: &State) -> Result<(), String> {
    let (original, old_assets, root) = {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        (
            a.runtime.document().clone(),
            a.asset_root.clone(),
            std::fs::canonicalize(&a.state_dir).map_err(|e| e.to_string())?,
        )
    };
    let (project, _) = project(&Options::default())?;
    let mut editor = super::editor::Editor {
        document: Document::from_lighting(project)?,
        page: Page::Lcd,
        index: 0,
    };
    editor.add_lcd_device()?;
    editor
        .document
        .temperatures
        .sources
        .push(crate::app::sensors::Source {
            key: "cpu".into(),
            value: crate::app::sensors::Value::Sensor {
                input: "stand-cpu".into(),
            },
        });
    editor.document.lcd[0]
        .config
        .sources
        .push(crate::app::lcd::OverlaySource {
            key: "cpu".into(),
            label: "CPU".into(),
        });
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let journal = journal_path(&a.state_dir, None, &editor.document);
        a.runtime.request_document_at(editor.document, journal)?;
        a.was_pending = a.runtime.pending_configuration();
    }
    native_wait_configuration(state)?;
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, NAV_LCD as usize, 0);
    }
    let gif_path = root.join("portable-source.gif");
    {
        let file = File::create(&gif_path).map_err(|e| e.to_string())?;
        let mut encoder = image::codecs::gif::GifEncoder::new(file);
        for rgba in [[255, 64, 0, 255], [128, 16, 0, 255]] {
            encoder
                .encode_frame(image::Frame::from_parts(
                    image::RgbaImage::from_pixel(2, 2, image::Rgba(rgba)),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(100, 1),
                ))
                .map_err(|e| e.to_string())?;
        }
    }
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        import_asset(a, &gif_path, "media")?;
        import_asset(a, Path::new("C:/Windows/Fonts/segoeui.ttf"), "font")?;
    }
    native_edit_current(hwnd, state, "overlay", "true")?;
    native_edit_current(hwnd, state, "enabled", "true")?;
    let archive = root.join("portable-profile.zip");
    let expected = {
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        if a.export_profile(&archive)? != 2 {
            return Err("Portable export did not include GIF and font".into());
        }
        a.runtime.document().clone()
    };
    let fresh_assets = root.join("portable-fresh-assets");
    let alias = root.join("portable-renamed.json");
    std::fs::copy(&archive, &alias).map_err(|e| e.to_string())?;
    let previous_native_lighting = {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let bad = root.join("portable-invalid.zip");
        std::fs::write(&bad, b"invalid-zip").map_err(|e| e.to_string())?;
        if a.open_profile(&bad).is_ok()
            || a.pending_open.is_some()
            || a.runtime.document() != &expected
        {
            return Err("Invalid package changed the active profile".into());
        }
        a.asset_root = fresh_assets.clone();
        // A ZIP must open in preview even when the prior profile has bindings
        // that cannot be used by this document.
        let previous = a
            .native_lighting
            .replace(crate::app::lighting_outputs::Local {
                version: 1,
                devices: Default::default(),
                monitors: Default::default(),
                door_brightness: 60,
            });
        a.open_profile(&alias)?; // Recognize content even after a filename change.
        previous
    };
    native_wait_configuration(state)?;
    let until = Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let now = crate::clock::monotonic_us();
        a.runtime.accept_temperatures(
            &[crate::app::lcd::Sample {
                key: "stand-cpu".into(),
                celsius: 44.5,
                observed_ms: now / 1000,
            }],
            now,
        )?;
        a.tick()?;
        if a.runtime.document() != &expected {
            return Err("Imported portable document differs".into());
        }
        if a.native_lighting.is_some() {
            return Err("Portable import retained active hardware bindings".into());
        }
        if a.runtime
            .lcd_status(&expected.lcd[0].device)
            .is_some_and(|s| s.frames_sent > 0 && !s.preview.is_empty())
        {
            if std::fs::read_dir(&fresh_assets)
                .map_err(|e| e.to_string())?
                .count()
                != 2
            {
                return Err("Portable import installed unexpected files".into());
            }
            let store = crate::app::assets::Store::new(fresh_assets.clone())?;
            let font = store.read(
                expected.lcd[0].config.font.as_ref().unwrap(),
                8 * 1024 * 1024,
            )?;
            crate::lcd::overlay::Renderer::new(font)?;
            break;
        }
        drop(slot);
        if Instant::now() >= until {
            return Err("Imported GIF/font produced no software LCD frame".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    native_import_preview_save(state, &root, &expected, &archive)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.asset_root = old_assets;
        a.native_lighting = previous_native_lighting;
        let journal = journal_path(&a.state_dir, a.path.as_deref(), &original);
        a.runtime.request_document_at(original.clone(), journal)?;
        a.was_pending = a.runtime.pending_configuration();
    }
    native_wait_configuration(state)?;
    let mut slot = state.app.borrow_mut();
    let a = slot.as_mut().unwrap();
    if a.runtime.document() != &original {
        return Err("Portable stand failed to restore its document".into());
    }
    a.reset_editor(0);
    Ok(())
}

fn native_import_preview_save(
    state: &State,
    root: &Path,
    imported: &Document,
    archive: &Path,
) -> Result<(), String> {
    let installed_root = root.join("installed-import");
    let state_dir = installed_root.join("state");
    std::fs::create_dir_all(&state_dir).map_err(|e| e.to_string())?;
    let profile = installed_root.join("profile.json");
    let bindings = state_dir.join("lighting-local.json");
    let mut saved = imported.clone();
    saved.lighting.scene.brightness = if imported.lighting.scene.brightness == 43 {
        44
    } else {
        43
    };
    saved.save(&profile)?;
    let local = crate::app::lighting_outputs::Local {
        version: 1,
        devices: [(
            imported.lcd[0].device.clone(),
            crate::devices::Binding::Hid {
                path: r"\\?\hid#vid_264a&pid_233c&mi_01#stand#{synthetic-interface}".into(),
            },
        )]
        .into(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    local.validate(imported)?;
    let binding_bytes = serde_json::to_vec(&local).map_err(|e| e.to_string())?;
    std::fs::write(&bindings, &binding_bytes).map_err(|e| e.to_string())?;
    let profile_bytes = std::fs::read(&profile).map_err(|e| e.to_string())?;
    let pair = SavedPair::read(&state_dir, &profile, &saved)?;
    let json = root.join("imported-preview.json");
    imported.save(&json)?;
    let (old_root, old_pair, old_state, old_import) = {
        let mut slot = state.app.borrow_mut();
        let app = slot.as_mut().unwrap();
        (
            app.installed_profile_root.replace(installed_root.clone()),
            app.saved_pair.replace(pair),
            std::mem::replace(&mut app.state_dir, state_dir),
            app.imported_profile,
        )
    };
    for (format, path) in [("JSON", json.as_path()), ("ZIP", archive)] {
        state
            .app
            .borrow_mut()
            .as_mut()
            .unwrap()
            .open_profile(path)?;
        native_wait_configuration(state)?;
        let mut slot = state.app.borrow_mut();
        let app = slot.as_mut().unwrap();
        if app.runtime.document() != imported || !app.connection_candidate_ready(&local)? {
            return Err(format!(
                "{format} preview did not retain the test’s saved route identity"
            ));
        }
        if app.save_installed_profile(&profile, None).is_ok() {
            return Err(format!(
                "{format} preview could replace the startup profile before Apply"
            ));
        }
        app.ready_to_save_installed_profile()?;
        let copy = root.join(format!("imported-{format}-copy.json"));
        crate::app::installed::save_profile_copy(&installed_root, &copy, app.runtime.document())?;
        let exported = root.join(format!("imported-{format}-export.zip"));
        if app.export_profile(&exported)? != 2
            || Document::load(&copy)? != *imported
            || std::fs::read(&profile).map_err(|e| e.to_string())? != profile_bytes
            || std::fs::read(&bindings).map_err(|e| e.to_string())? != binding_bytes
        {
            return Err(format!(
                "{format} preview changed the installed profile or its bindings"
            ));
        }
    }
    let mut slot = state.app.borrow_mut();
    let app = slot.as_mut().unwrap();
    if let Some(location) = app.take_preview_owner() {
        app.restore_profile_location(location);
    }
    app.installed_profile_root = old_root;
    app.saved_pair = old_pair;
    app.state_dir = old_state;
    app.imported_profile = old_import;
    Ok(())
}

fn native_device_setup(hwnd: HWND, state: &State) -> Result<(), String> {
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, NAV_DEVICES as usize, 0);
    }
    let original = state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .document()
        .clone();
    for (preset, count) in [("door20", ""), ("SK0410", "150")] {
        let index = crate::app::device_setup::catalog()
            .iter()
            .position(|p| p.id == preset)
            .ok_or("Native preset missing")?;
        {
            let slot = state.app.borrow();
            let a = slot.as_ref().unwrap();
            unsafe {
                SendMessageW(a.h(E_PRESET), CB_SETCURSEL, index, 0);
                SetWindowTextW(a.h(E_LED_COUNT), wide(count).as_ptr());
            }
        }
        unsafe {
            SendMessageW(hwnd, WM_COMMAND, E_ADD as usize, 0);
            SendMessageW(hwnd, WM_COMMAND, E_APPLY as usize, 0);
        }
        native_wait_configuration(state)?;
        {
            let slot = state.app.borrow();
            let d = slot.as_ref().unwrap().runtime.document();
            if d.lighting.setup.devices.len() != original.lighting.setup.devices.len() + 1 {
                return Err("Native add device failed".into());
            }
            let added = d
                .lighting
                .setup
                .devices
                .last()
                .ok_or("New device missing")?;
            if added.enabled || (!count.is_empty() && added.leds != 150) {
                return Err("New device state or explicit LED count mismatch".into());
            }
        }
        unsafe {
            SendMessageW(hwnd, WM_COMMAND, E_REMOVE as usize, 0);
            SendMessageW(hwnd, WM_COMMAND, E_APPLY as usize, 0);
        }
        native_wait_configuration(state)?;
        if state.app.borrow().as_ref().unwrap().runtime.document() != &original {
            return Err("Native remove device changed unrelated configuration".into());
        }
    }
    Ok(())
}
#[cfg(test)]
mod webview_recovery_stand;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_dialog_translations_keep_the_same_extensions() {
        fn filters(filter: &str) -> Vec<&str> {
            assert!(filter.ends_with("\0\0"));
            filter.split_terminator('\0').skip(1).step_by(2).collect()
        }
        for (restricted, full) in [(false, false), (true, false), (true, true)] {
            let en = profile_dialog_filter(Language::En, restricted, full);
            let ru = profile_dialog_filter(Language::Ru, restricted, full);
            assert_ne!(en, ru);
            assert_eq!(filters(en), filters(ru));
        }
        for font in [true, false] {
            let en = asset_dialog_filter(Language::En, font);
            let ru = asset_dialog_filter(Language::Ru, font);
            assert_ne!(en, ru);
            assert_eq!(filters(en), filters(ru));
        }
    }

    #[test]
    fn installed_startup_preserves_diagnostics_and_leaves_the_dialog_to_the_executable() {
        let dir = std::env::temp_dir().join(format!(
            "prismestra-startup-error-{}-{}",
            std::process::id(),
            crate::clock::monotonic_us()
        ));
        std::fs::create_dir(&dir).unwrap();
        let error_file = dir.join("startup-error.txt");
        let mut native_dialogs = Vec::new();
        let mut run = |result, diagnostic, installed| {
            finish_ui_startup(result, diagnostic, installed, Some(&dir), |message| {
                native_dialogs.push(message.to_owned());
            })
        };
        assert_eq!(run(Ok(()), false, true), Ok(()));
        assert!(!error_file.exists());
        assert_eq!(
            run(Err("Diagnostic".into()), true, false),
            Err("Diagnostic".into())
        );
        assert!(!error_file.exists());
        assert_eq!(
            run(Err("Installed detail".into()), false, true),
            Err("Installed detail".into())
        );
        assert_eq!(
            std::fs::read_to_string(&error_file).unwrap(),
            "Installed detail"
        );
        assert_eq!(
            run(Err("Standalone detail".into()), false, false),
            Err("Standalone detail".into())
        );
        assert_eq!(native_dialogs, ["Standalone detail"]);
        std::fs::remove_file(error_file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn missing_bound_lcd_explains_how_to_check_its_connection() {
        use crate::{app::runtime::OutputActivity, devices::Driver, lcd::hid_policy};

        let path =
            r"\\?\hid#vid_264a&pid_233c&mi_01#fixture#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let missing =
            hid_policy::select(hid_policy::Kind::Display, &[], Some(path), false).unwrap_err();
        let unavailable = |error| OutputActivity::Unavailable(Some(error));
        let detail = device_activity_detail(&Driver::TtLcd, unavailable(missing.clone()));
        assert!(detail.starts_with("Windows не находит LCD по сохранённому подключению."));
        assert!(detail.contains("питание и USB-кабель"));
        assert!(detail.contains("проверьте привязку"));
        assert_eq!(
            device_activity_detail(&Driver::TtLcd, OutputActivity::Retrying(missing.clone())),
            detail
        );
        assert_eq!(
            device_activity_detail(&Driver::OpenRgb, unavailable(missing.clone())),
            format!("Недоступно: {missing}")
        );
        assert_eq!(
            device_activity_detail(&Driver::TtLcd, unavailable("Other failure".into())),
            "Недоступно: Other failure"
        );
        assert_eq!(
            device_activity_detail(&Driver::TtLcd, OutputActivity::Sent(3)),
            "Отправлено обновлений: 3"
        );
    }

    #[test]
    fn no_snapshot_only_selects_the_image_free_software_stand() {
        let args = |flags: &[&str]| options(flags.iter().copied().map(OsString::from).collect());
        let stand = args(&["--selftest", "--no-snapshot"]).unwrap();
        assert!(stand.selftest && stand.no_snapshot && stand.snapshot.is_none());
        assert!(!args(&["--selftest"]).unwrap().no_snapshot);
        assert!(args(&["--no-snapshot"]).is_err());
        assert!(args(&["--selftest", "--no-snapshot", "--snapshot", "screen.png"]).is_err());
        assert!(
            args(&[
                "--selftest",
                "--no-snapshot",
                "--native-lighting",
                "local.json"
            ])
            .is_err()
        );
        assert!(args(&["--selftest", "--no-snapshot", "--allow-sensor-discovery"]).is_err());
    }

    #[test]
    fn connected_startup_requires_a_profile_and_excludes_diagnostics_and_legacy_mode() {
        assert!(!options(vec![]).unwrap().start_connected);
        assert!(options(vec!["--start-connected".into()]).is_err());
        let args = vec![
            "--start-connected".into(),
            "--project".into(),
            "profile.json".into(),
        ];
        assert!(options(args.clone()).unwrap().start_connected);
        for tail in [
            vec!["--selftest"],
            vec!["--snapshot", "screen.png"],
            vec!["--native-lighting", "local.json"],
            vec!["--start-connected"],
        ] {
            let mut rejected = args.clone();
            rejected.extend(tail.into_iter().map(OsString::from));
            assert!(options(rejected).is_err());
        }
    }
    #[test]
    fn native_lighting_requires_explicit_private_file_and_cannot_run_in_capture_tests() {
        for flag in ["--allow-nvidia-discovery", "--allow-sensor-discovery"] {
            assert!(options(vec![flag.into(), "--selftest".into()]).is_err());
            assert!(options(vec![flag.into(), "--snapshot".into(), "screen.png".into()]).is_err());
        }
        assert!(options(vec![]).unwrap().native_lighting.is_none());
        assert!(options(vec!["--native-lighting".into()]).is_err());
        assert!(options(vec!["--native-lighting".into(), "--selftest".into()]).is_err());
        let enabled = options(vec!["--native-lighting".into(), "local.json".into()]).unwrap();
        assert_eq!(enabled.native_lighting, Some(PathBuf::from("local.json")));
        for tail in [
            vec!["--selftest"],
            vec!["--snapshot", "screen.png"],
            vec!["--native-lighting", "other.json"],
        ] {
            let mut args = vec!["--native-lighting".into(), "local.json".into()];
            args.extend(tail.into_iter().map(OsString::from));
            assert!(options(args).is_err());
        }
    }

    #[test]
    fn discovery_page_selection_does_not_grant_native_metadata_access() {
        let preview = options(vec!["--page".into(), "source-discovery".into()]).unwrap();
        assert_eq!(preview.page, Some(Page::Sources));
        assert!(preview.source_discovery_page);
        assert!(!preview.allow_sensor_discovery);
        let explicit = options(vec![
            "--allow-sensor-discovery".into(),
            "--page".into(),
            "source-discovery".into(),
        ])
        .unwrap();
        assert!(explicit.allow_sensor_discovery);
    }
    #[test]
    fn journal_key_separates_unsaved_topology_but_not_scene() {
        let (p, _) = project(&Options::default()).unwrap();
        let mut d = Document::from_lighting(p).unwrap();
        let root = Path::new("stand");
        let before = journal_path(root, None, &d);
        d.lighting.scene.brightness = 42;
        assert_eq!(before, journal_path(root, None, &d));
        d.lighting.setup.canvas.width += 1;
        assert_ne!(before, journal_path(root, None, &d));
        assert_ne!(
            journal_path(root, Some(Path::new("a.json")), &d),
            journal_path(root, Some(Path::new("b.json")), &d)
        );
    }
    #[test]
    fn hints_wrap_at_words_and_keep_paragraphs() {
        assert_eq!(
            wrap_words("Один два три\nЧетыре пять", |s| s
                .chars()
                .count()
                <= 8),
            "Один два\r\nтри\r\nЧетыре\r\nпять"
        );
    }
    #[test]
    fn time_inputs_are_explicit_and_bounded() {
        for (s, m) in [
            ("00:00", 0),
            ("10:00", 600),
            ("17:00", 1020),
            ("02:00", 120),
            ("23:59", 1439),
        ] {
            assert_eq!(parse_time(s).unwrap(), m);
        }
        for s in ["24:00", "10:60", "-1:10", "now", "", ":"] {
            assert!(parse_time(s).is_err());
        }
    }
    #[test]
    fn snapshot_options_cannot_enable_hardware() {
        assert!(options(vec!["--allow-sensor-discovery".into(), "--selftest".into()]).is_err());
        assert!(
            options(vec![
                "--allow-sensor-discovery".into(),
                "--snapshot".into(),
                "never-created.png".into()
            ])
            .is_err()
        );
        assert!(
            options(vec!["--allow-sensor-discovery".into()])
                .unwrap()
                .allow_sensor_discovery
        );
        assert!(options(vec!["--native".into(), "yes".into()]).is_err());
        assert!(options(vec!["--dpi".into(), "0".into()]).is_err());
        assert!(options(vec!["--size".into(), "2x2".into()]).is_err());
        let o = options(vec![
            "--page".into(),
            "schedule".into(),
            "--dpi".into(),
            "144".into(),
        ])
        .unwrap();
        assert_eq!(o.page, Some(Page::Schedule));
        assert_eq!(o.dpi, Some(144));
    }
    #[test]
    fn uncommon_valid_rate_is_displayed_without_rounding() {
        let values = rates(49);
        assert_eq!(values, [15, 25, 30, 48, 49, 60, 144]);
        assert_eq!(rates(48), [15, 25, 30, 48, 60, 144]);
    }
    #[test]
    fn editing_scene_keeps_extended_lighting_document_fields() {
        let (project, _) = project(&Options::default()).unwrap();
        let mut document = Document::from_lighting(project.clone()).unwrap();
        document
            .temperatures
            .sources
            .push(crate::app::sensors::Source {
                key: "cpu".into(),
                value: crate::app::sensors::Value::Sensor {
                    input: "package".into(),
                },
            });
        let mut edited = project;
        edited.scene.brightness = 31;
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("work/app-lighting-stand");
        std::fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!(
            "ui-document-{}-{}.json",
            std::process::id(),
            crate::clock::monotonic_us()
        ));
        save_project(&path, &edited, Some(&document)).unwrap();
        let (read, extended) = load_project(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(read.scene.brightness, 31);
        assert_eq!(extended.unwrap().temperatures, document.temperatures);
        assert_eq!(document.lighting.scene.brightness, 60);
    }
}

#[cfg(test)]
mod sensor_access_tests {
    #[test]
    fn only_ordinary_mode_grants_dormant_native_source_capabilities() {
        assert!(super::native_sources_allowed(false, false));
        for (snapshot, selftest) in [(true, false), (false, true), (true, true)] {
            assert!(!super::native_sources_allowed(snapshot, selftest));
        }
    }
}
