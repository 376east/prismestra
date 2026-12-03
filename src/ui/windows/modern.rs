//! Local editor bridge. Hardware stays behind the existing validated Runtime.
use super::*;
use crate::ui::catalog::{
    Catalog,
    draft::{Draft, Origin},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

mod argb_channels;
mod lcd_temperature;
mod output_preview;
mod placement;
mod retry_output;
pub(super) mod sign_in_startup;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum MapSource {
    Applied,
    Draft,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditValue {
    key: String,
    value: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeValue {
    id: i32,
    value: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LampSelection {
    ticket: String,
    lamp: usize,
    brightness: u8,
    allow_power_on: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Snapshot,
    RetryStartupDiscovery,
    ReadSignInStartup,
    SetSignInStartup {
        enabled: bool,
    },
    SetUiLanguage {
        language: locale::Language,
    },
    Alice {
        sequence: u32,
        request: super::alice::Action,
    },
    ArgbChannels {
        request: u32,
        device: String,
    },
    FindBleConnection {
        request: u32,
        device: String,
        #[serde(rename = "profileRevision")]
        profile_revision: String,
    },
    SelectBleConnection {
        request: u32,
        device: String,
        index: usize,
    },
    ArgbChannelSave {
        request: u32,
        device: String,
        revision: String,
        zone: usize,
        leds: usize,
    },
    PreviewOutput {
        request: u32,
        device: String,
        offset: usize,
        source: Option<MapSource>,
        revision: Option<String>,
        #[serde(default)]
        fields: Vec<EditValue>,
    },
    PreviewCanvasDevice {
        request: u32,
        device: String,
        revision: String,
        offset: usize,
        scene: Option<Scene>,
    },
    NativeField {
        id: i32,
        value: String,
        #[serde(default)]
        fields: Vec<NativeValue>,
        #[serde(default)]
        editor_fields: Vec<EditValue>,
    },
    NativeAction {
        id: i32,
        #[serde(default)]
        fields: Vec<NativeValue>,
        #[serde(default)]
        editor_fields: Vec<EditValue>,
        #[serde(default)]
        request: Option<u32>,
    },
    CloseReady {
        id: u32,
        scene: Option<Scene>,
        origin: Option<Origin>,
        #[serde(default)]
        form_dirty: bool,
        #[serde(default)]
        blocked: bool,
    },
    ApplyScene {
        scene: Scene,
        request: Option<u32>,
        id: Option<String>,
    },
    ApplyActiveBrightness {
        brightness: u8,
        expected_scene: Scene,
        expected_id: Option<String>,
        profile_revision: String,
        request: u32,
    },
    UndoActiveScene {
        token: String,
        #[serde(rename = "expectedRevision")]
        expected_revision: String,
        request: u32,
    },
    ConfigureSceneLamp {
        id: String,
        selection: Option<LampSelection>,
    },
    PreviewScene {
        scene: Scene,
        origin: Option<Origin>,
    },
    EditorPreviewVisible {
        visible: bool,
    },
    CardPreview {
        id: String,
        request: u32,
        #[serde(default)]
        start: bool,
        #[serde(default)]
        high_detail: bool,
        #[serde(default)]
        poster: bool,
    },
    SaveScene {
        id: Option<String>,
        name: String,
        scene: Scene,
    },
    DeleteScene {
        id: String,
    },
    SceneFile {
        request: u32,
        operation: scene_files::Operation,
    },
    Groups {
        pc: bool,
        door: bool,
    },
    Open {
        #[serde(default)]
        request: Option<u32>,
    },
    Save {
        #[serde(default)]
        request: Option<u32>,
    },
    SaveProfileCopy {
        #[serde(default)]
        request: Option<u32>,
    },
    Export {
        #[serde(default)]
        request: Option<u32>,
    },
    ExportEventSource {
        format: crate::capture::event_bridge::ExportFormat,
    },
    Page {
        page: String,
        device: Option<String>,
    },
    SelectItem {
        index: usize,
    },
    SelectDevice {
        id: String,
    },
    MoveCanvasDevice {
        device: String,
        revision: String,
        dx: i32,
        dy: i32,
    },
    ScaleCanvasDevice {
        device: String,
        revision: String,
        percent: u32,
    },
    RotateCanvasDevice {
        device: String,
        revision: String,
        quarter_turns: i32,
    },
    RetryOutput {
        id: String,
        request: u32,
        ticket: String,
    },
    RecoveryJournal {
        request: std::num::NonZeroU32,
        device: Option<String>,
    },
    PreviewSchedule {
        request: std::num::NonZeroU32,
        #[serde(rename = "profileRevision")]
        profile_revision: String,
        #[serde(default)]
        fields: Vec<NativeValue>,
    },
    LcdFindSensors {
        device: String,
    },
    LcdBindSensor {
        device: String,
        sensor: String,
        #[serde(default)]
        fields: Vec<EditValue>,
    },
    LcdAddTemperature {
        device: String,
        key: String,
        #[serde(default)]
        fields: Vec<EditValue>,
    },
    SetField {
        key: String,
        value: String,
        #[serde(default)]
        fields: Vec<EditValue>,
    },
    ApplyFields {
        fields: Vec<EditValue>,
        #[serde(rename = "monitorOffer")]
        monitor_offer: Option<String>,
    },
    ApplyDocument {
        #[serde(rename = "monitorOffer")]
        monitor_offer: Option<String>,
    },
    RevertDocument,
    RetryDocument,
    Asset {
        key: String,
        #[serde(default)]
        fields: Vec<EditValue>,
    },
    Classic {
        page: String,
    },
}

struct CloseRequest {
    id: u32,
    exit: bool,
    confirm: bool,
    started: Instant,
}

mod profile_files;
mod recovery_journal;
mod scene_files;
mod scene_undo;

const CARD_FRAME_INTERVAL: Duration = Duration::from_millis(42);
const CARD_PREVIEW_FPS: u32 = 24;
const CARD_LEGACY_FPS: u32 = 8;
const CARD_LEGACY_INTERVAL: Duration = Duration::from_millis(125);
const CARD_PREVIEW_SCALE: u32 = 3;

struct CardMotion {
    id: String,
    renderer: crate::runtime::scene::Renderer,
    started: Instant,
    frame: u64,
    high_detail: bool,
}

#[derive(Clone, Copy)]
struct CloseReady {
    exit: bool,
    confirm: bool,
    clean_draft: bool,
}

pub(super) struct Session {
    alice: super::alice::Session,
    scene_lamp_profile: Option<u64>,
    alice_bindings: Result<super::alice::Bindings, String>,
    manual_apply: super::alice::ManualApply,
    scene_undo: Option<scene_undo::Undo>,
    close_request: Option<CloseRequest>,
    close_id: u32,
    close_ready: Option<CloseReady>,
    close_deciding: bool,
    catalog: Catalog,
    catalog_view: BTreeMap<String, Value>,
    built_in_cards: Vec<Value>,
    card_motion: Option<CardMotion>,
    card_next_frame: Option<Instant>,
    card_canvas: crate::devices::Canvas,
    detailed_card_canvas: crate::devices::Canvas,
    catalog_path: PathBuf,
    draft: Option<Draft>,
    draft_path: PathBuf,
    portable_preview: Option<scene_files::Running>,
    pending_profile_open: Option<profile_files::PendingOpen>,
    recovery_journal: Option<recovery_journal::Pending>,
    lcd_layout_preview: Option<scene_files::Layout>,
    preview: Option<crate::runtime::scene::Renderer>,
    editor_preview_visible: bool,
    footer_preview: Option<(Scene, FooterFrames)>,
    footer_canvas: crate::devices::Canvas,
    canvas: crate::devices::Canvas,
    detailed_canvas: crate::devices::Canvas,
    last_send: Instant,
    last_native_send: Instant,
    context: u64,
    pending: bool,
    configuration_error: Option<String>,
    snapshot_requested: bool,
    draft_map: output_preview::DraftRevision,
    output_retries: BTreeMap<String, retry_output::Pending>,
    argb_channels: Option<argb_channels::Pending>,
    argb_save: argb_channels::save::Session,
}
impl Session {
    fn new(app: &App) -> Result<Self, String> {
        Self::load(&app.state_dir, &app.runtime.project().scene)
    }

    fn load(state_dir: &std::path::Path, current: &Scene) -> Result<Self, String> {
        let catalog_path = state_dir.join("scene-library.json");
        let catalog = Catalog::load(&catalog_path, current)?;
        let draft_path = state_dir.join("editor-scene-draft.json");
        let draft = Draft::load(&draft_path)?;
        let catalog_view = catalog
            .entries
            .iter()
            .map(|entry| (entry.id.clone(), scene_card(entry)))
            .collect();
        let built_in_cards = crate::ui::catalog::built_in()
            .into_iter()
            .map(|entry| {
                let mut card = scene_card(&entry);
                card["builtIn"] = json!(true);
                card
            })
            .collect();
        let mut result = Self {
            alice: Default::default(),
            scene_lamp_profile: None,
            alice_bindings: super::alice::Bindings::load(state_dir),
            manual_apply: Default::default(),
            scene_undo: None,
            catalog_view,
            built_in_cards,
            card_motion: None,
            card_next_frame: None,
            card_canvas: preview_canvas(48, 24),
            detailed_card_canvas: preview_canvas(48 * CARD_PREVIEW_SCALE, 24 * CARD_PREVIEW_SCALE),
            close_request: None,
            close_id: 0,
            close_ready: None,
            close_deciding: false,
            catalog,
            catalog_path,
            draft,
            draft_path,
            portable_preview: None,
            pending_profile_open: None,
            recovery_journal: None,
            lcd_layout_preview: None,
            preview: None,
            editor_preview_visible: false,
            footer_preview: None,
            footer_canvas: preview_canvas(32, 24),
            canvas: preview_canvas(36, 18),
            detailed_canvas: preview_canvas(96, 48),
            last_send: Instant::now(),
            last_native_send: Instant::now(),
            context: u64::MAX,
            pending: false,
            configuration_error: None,
            snapshot_requested: false,
            draft_map: Default::default(),
            output_retries: BTreeMap::new(),
            argb_channels: None,
            argb_save: Default::default(),
        };
        let scene = result
            .draft
            .as_ref()
            .map(|draft| draft.scene.clone())
            .unwrap_or_else(|| current.clone());
        result.configure_preview(scene)?;
        Ok(result)
    }

    fn configure_scene_lamp(
        &mut self,
        id: &str,
        selection: Option<LampSelection>,
    ) -> Result<(), String> {
        let entry = self
            .catalog
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .ok_or("Сохранённая сцена не найдена.")?;
        let bindings = self
            .alice_bindings
            .as_mut()
            .map_err(|error| error.clone())?;
        let binding = selection
            .map(|selection| {
                self.alice
                    .binding(
                        &selection.ticket,
                        selection.lamp,
                        selection.brightness,
                        selection.allow_power_on,
                    )?
                    .for_entry(entry)
            })
            .transpose()?;
        let adding = binding.is_some();
        if adding && !self.catalog_path.try_exists().map_err(|e| e.to_string())? {
            // Seeded scenes must become durable before saving a reference to one.
            self.catalog.persist(&self.catalog_path)?;
        }
        let state_dir = self
            .catalog_path
            .parent()
            .ok_or("Нет папки библиотеки сцен.")?;
        bindings.set(state_dir, id, binding)?;
        if adding {
            self.alice.keep_for_scenes();
        }
        Ok(())
    }

    fn take_scene_lamp_result(&mut self, profile_revision: Option<u64>) -> Option<(u32, String)> {
        let expected = self.scene_lamp_profile?;
        if Some(expected) != profile_revision {
            self.scene_lamp_profile = None;
            self.alice.cancel_scene();
            return None;
        }
        let result = self.alice.take_scene_result()?;
        self.scene_lamp_profile = None;
        Some(result)
    }

    fn persist_draft(&mut self, scene: Scene, origin: Option<Origin>) -> Result<(), String> {
        self.close_ready = None;
        let draft = Draft::new(scene, origin)?;
        draft.save(&self.draft_path)?;
        self.configure_preview(draft.scene.clone())?;
        self.draft = Some(draft);
        Ok(())
    }
    fn configure_preview(&mut self, scene: Scene) -> Result<(), String> {
        let mut preview_scene = scene;
        preview_scene.fps = 20;
        if let Some(renderer) = self.preview.as_mut() {
            renderer.configure(preview_scene)?;
        } else {
            self.preview = Some(crate::runtime::scene::Renderer::new(preview_scene)?);
        }
        Ok(())
    }

    fn card_scene(&self, id: &str) -> Option<Scene> {
        if let Some(entry) = self.catalog.entries.iter().find(|entry| entry.id == id) {
            return Some(entry.scene.clone());
        }
        let card = self
            .built_in_cards
            .iter()
            .find(|card| card["id"].as_str() == Some(id))?;
        Scene::deserialize(&card["scene"]).ok()
    }

    fn card_poster(&self, id: &str) -> Option<Value> {
        let scene = self.card_scene(id)?;
        if !card_can_move(&scene) {
            return None;
        }
        render_card_poster(
            &scene,
            &self.detailed_card_canvas,
            1.0 / CARD_PREVIEW_SCALE as f32,
        )
    }

    fn card_frame(
        &mut self,
        id: &str,
        start: bool,
        high_detail: bool,
        now: Instant,
    ) -> Option<Value> {
        if self.card_next_frame.is_some_and(|next| now < next) {
            return None;
        }
        let (canvas, scale, fps, interval) = if high_detail {
            (
                &self.detailed_card_canvas,
                1.0 / CARD_PREVIEW_SCALE as f32,
                CARD_PREVIEW_FPS,
                CARD_FRAME_INTERVAL,
            )
        } else {
            (
                &self.card_canvas,
                1.0,
                CARD_LEGACY_FPS,
                CARD_LEGACY_INTERVAL,
            )
        };
        if start {
            self.card_motion = None;
            let mut scene = self.card_scene(id)?;
            if !card_can_move(&scene) {
                return None;
            }
            scene.fps = fps;
            self.card_motion = Some(CardMotion {
                id: id.into(),
                renderer: crate::runtime::scene::Renderer::new(scene).ok()?,
                started: now,
                frame: 0,
                high_detail,
            });
        }
        let motion = self
            .card_motion
            .as_mut()
            .filter(|motion| motion.id == id && motion.high_detail == high_detail)?;
        let effect = motion.renderer.scene().effect;
        // Demo audio and legacy stateful effects advance per delivered frame.
        // An elapsed-time effect must also wait for its next timeline slot.
        let skipped = if effect.uses_audio()
            || matches!(
                effect,
                crate::lighting::scene::Effect::NoiseMap
                    | crate::lighting::scene::Effect::Breathing
            ) {
            0
        } else {
            let elapsed = now.saturating_duration_since(motion.started);
            let slot = (elapsed.as_nanos() / interval.as_nanos()) as u64;
            slot.checked_sub(motion.frame)?
        };
        // Carry the deadline across short Win32 timer delays without serving
        // a catch-up burst after the UI has been blocked or the card was idle.
        self.card_next_frame =
            Some((self.card_next_frame.unwrap_or(now) + interval).max(now + interval / 2));
        feed_card_demo_audio(&mut motion.renderer, motion.frame, fps);
        let pixels = motion
            .renderer
            .step_preview_after_skips(canvas, scale, skipped)
            .ok()?;
        motion.frame = motion.frame.saturating_add(skipped).saturating_add(1);
        let colors = pixels
            .into_iter()
            .map(|pixel| pixel.rrggbb())
            .collect::<Vec<_>>();
        Some(json!({"width":canvas.width,"height":canvas.height,"colors":colors}))
    }
}
fn preview_canvas(width: u32, height: u32) -> crate::devices::Canvas {
    crate::devices::Canvas {
        width,
        height,
        points: (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| crate::devices::Point {
                    device: "preview".into(),
                    led: (y * width + x) as usize,
                    x,
                    y,
                })
            })
            .collect(),
    }
}

fn card_can_move(scene: &Scene) -> bool {
    !(scene.effect.uses_context() || scene.effect.uses_reactive())
}

fn feed_card_demo_audio(renderer: &mut crate::runtime::scene::Renderer, frame: u64, fps: u32) {
    use crate::capture::audio_features::AudioFeatures;
    if !renderer.scene().effect.uses_audio() {
        return;
    }
    // Prime the spectrum history for a readable poster without rendering extra pixels.
    let first = if frame == 0 { 0 } else { frame + 31 };
    for sample in first..=frame + 31 {
        // The pre-roll fills the poster history. Live imagery keeps the same
        // two-second synthetic phase cycle regardless of the preview FPS.
        let position = if sample < 31 {
            sample % 16
        } else {
            (sample - 31 + u64::from(fps) * 15 / 8) % (u64::from(fps) * 2)
        };
        let samples_per_cycle = if sample < 31 { 16 } else { fps * 2 };
        let phase = position as f32 * std::f32::consts::TAU / samples_per_cycle as f32;
        let beat = (0.5 + 0.5 * (phase * 2.0).cos()).powi(3);
        let amplitude = 0.35 + 0.45 * beat;
        renderer.set_audio(Some((
            sample + 1,
            AudioFeatures {
                rms: amplitude * 0.65,
                peak: amplitude,
                beat,
                bands: std::array::from_fn(|bin| {
                    let wave = 0.5 + 0.5 * (bin as f32 * 0.68 - phase).cos();
                    (0.14 + 0.66 * wave) * (1.0 - bin as f32 * 0.039)
                }),
                waveform: std::array::from_fn(|point| {
                    (point as f32 * 0.24 + phase).sin() * amplitude
                }),
            },
        )));
    }
}

fn scene_card(entry: &crate::ui::catalog::Entry) -> Value {
    if !card_can_move(&entry.scene) {
        return json!({"id":entry.id,"name":entry.name,"scene":entry.scene});
    }
    let audio_demo = entry.scene.effect.uses_audio();
    let (width, height) = if audio_demo || entry.scene.effect.uses_normalized_canvas() {
        (48, 24)
    } else {
        (24, 12)
    };
    let preview = render_card_poster(&entry.scene, &preview_canvas(width, height), 1.0);
    json!({"id":entry.id,"name":entry.name,"scene":entry.scene,"audioDemo":audio_demo,"preview":preview})
}

fn render_card_poster(scene: &Scene, canvas: &crate::devices::Canvas, scale: f32) -> Option<Value> {
    render_scene_poster(scene, canvas, scale, |renderer| {
        feed_card_demo_audio(renderer, 0, CARD_LEGACY_FPS);
    })
}

fn render_scene_poster(
    scene: &Scene,
    canvas: &crate::devices::Canvas,
    scale: f32,
    prepare: impl FnOnce(&mut crate::runtime::scene::Renderer),
) -> Option<Value> {
    let mut thumbnail_scene = scene.clone();
    let steps = if scene.effect.uses_audio() {
        1
    } else if thumbnail_scene.effect.uses_normalized_canvas() {
        // Sample a representative phase with one render, including brief effects like Lightning.
        thumbnail_scene.speed = 22;
        thumbnail_scene.fps = 1;
        1
    } else if thumbnail_scene.effect == crate::lighting::scene::Effect::Breathing {
        // A 1.57 radian step samples the first breath near its peak.
        // Only the thumbnail clock changes; the card still stores the original scene.
        thumbnail_scene.speed = 157;
        thumbnail_scene.fps = 1;
        1
    } else {
        8
    };
    let mut renderer = crate::runtime::scene::Renderer::new(thumbnail_scene).ok()?;
    prepare(&mut renderer);
    if steps > 1 {
        // Noise and rainbow advance their clocks independently of the canvas.
        // Warm up on one point, then render the representative frame at full detail.
        let warmup = preview_canvas(1, 1);
        for _ in 1..steps {
            renderer.step(&warmup).ok()?;
        }
    }
    let frame = renderer.step_preview(canvas, scale).ok()?;
    let colors = frame
        .into_iter()
        .map(|color| color.rrggbb())
        .collect::<Vec<_>>();
    Some(json!({"width":canvas.width,"height":canvas.height,"colors":colors}))
}
fn sync_preview_inputs(app: &App, renderer: &mut crate::runtime::scene::Renderer) {
    let effect = renderer.scene().effect;
    sample_preview_inputs(app, effect)(renderer);
}

fn sample_preview_inputs(
    app: &App,
    effect: crate::lighting::scene::Effect,
) -> impl Fn(&mut crate::runtime::scene::Renderer) {
    let (audio, reactive, context) = (
        effect.uses_audio(),
        effect.uses_reactive(),
        effect.uses_context(),
    );
    let now = crate::clock::monotonic_us();
    let sampled = (audio || reactive || context).then(|| {
        app.runtime.read(|runtime| {
            (
                audio.then(|| runtime.audio_input()),
                reactive.then(|| runtime.reactive_input()),
                context.then(|| runtime.scene_context(effect, now, super::wall())),
            )
        })
    });
    move |renderer| {
        if let Some((audio, reactive, context)) = &sampled {
            if let Some(input) = audio {
                renderer.set_audio(*input);
            }
            if let Some(input) = reactive {
                renderer.set_reactive(input.clone(), now);
            }
            if let Some(input) = context {
                renderer.set_context(*input);
            }
        }
    }
}

#[derive(PartialEq)]
struct FooterFrames {
    applied: Value,
    full: Value,
}

fn render_footer_frames(
    scene: &Scene,
    canvas: &crate::devices::Canvas,
    prepare: impl Fn(&mut crate::runtime::scene::Renderer),
) -> FooterFrames {
    let applied = render_scene_poster(scene, canvas, 1.0, &prepare).unwrap_or(Value::Null);
    let full = if scene.brightness == 100 {
        applied.clone()
    } else {
        let full = Scene {
            brightness: 100,
            ..scene.clone()
        };
        render_scene_poster(&full, canvas, 1.0, prepare).unwrap_or(Value::Null)
    };
    FooterFrames { applied, full }
}

impl Session {
    fn set_footer_preview(&mut self, app: &App, value: &mut Value, snapshot: bool) {
        let scene = &app.runtime.project().scene;
        let scene_changed = self
            .footer_preview
            .as_ref()
            .is_none_or(|(shown, _)| shown != scene);
        let effect = scene.effect;
        let refresh_inputs = effect.uses_audio() || effect.uses_reactive() || effect.uses_context();
        let mut frame_changed = false;
        if scene_changed
            || refresh_inputs && self.last_native_send.elapsed() >= Duration::from_millis(250)
        {
            let frame = render_footer_frames(
                scene,
                &self.footer_canvas,
                sample_preview_inputs(app, effect),
            );
            frame_changed = scene_changed
                || self
                    .footer_preview
                    .as_ref()
                    .is_some_and(|(_, shown)| *shown != frame);
            self.footer_preview = Some((scene.clone(), frame));
        }
        if (snapshot || frame_changed)
            && let Some((_, frame)) = &self.footer_preview
        {
            value["state"]["footerPreview"] = frame.applied.clone();
            value["state"]["footerPreviewFull"] = frame.full.clone();
        }
    }
}

fn assets(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        "/" | "/index.html" => ("text/html; charset=utf-8", include_bytes!("web/index.html")),
        "/app.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("web/app.js"),
        ),
        "/scene-file.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("web/scene-file.js"),
        ),
        "/scene-file.css" => (
            "text/css; charset=utf-8",
            include_bytes!("web/scene-file.css"),
        ),
        "/theme.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("web/theme.js"),
        ),
        "/output-map.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("web/output-map.js"),
        ),
        "/argb-channel.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("web/argb-channel.js"),
        ),
        "/ui.css" => ("text/css; charset=utf-8", include_bytes!("web/ui.css")),
        "/assets/SourceSans3.ttf" => ("font/ttf", include_bytes!("web/assets/SourceSans3.ttf")),
        "/assets/favicon.svg" => ("image/svg+xml", include_bytes!("web/assets/favicon.svg")),
        "/assets/logo.svg" => ("image/svg+xml", include_bytes!("web/assets/logo.svg")),
        _ => return None,
    })
}
pub(super) fn open(state: &State) -> Result<(), String> {
    if !state.modern_enabled {
        return Ok(());
    }
    let hwnd = state.editor_window.get();
    if hwnd.is_null() {
        return Ok(());
    }
    if state.webview.borrow().is_some() {
        return Ok(());
    }
    let state_dir = {
        let mut slot = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
        let app = slot.as_mut().ok_or("Нет сессии")?;
        if state.modern_session.borrow().is_none() {
            state.modern_session.replace(Some(Session::new(app)?));
        }
        app.state_dir.clone()
    };
    // WebView initialization pumps COM/Win32 messages. No App borrow is held here.
    #[cfg(debug_assertions)]
    let _ = std::fs::write(state_dir.join("webview-stage.txt"), "initializing");
    let shell = web_shell::WebShell::new(
        hwnd,
        &state.webview_user_data,
        &state_dir,
        assets,
        state.language,
    )
    .inspect_err(|_error| {
        #[cfg(debug_assertions)]
        let _ = std::fs::write(
            state_dir.join("webview-stage.txt"),
            format!("failed: {_error}"),
        );
    })?;
    // WebView creation pumps Win32 messages, including a pending editor close.
    if state.editor_window.get() != hwnd {
        return Err("Окно было закрыто при открытии редактора".into());
    }
    if shell.browser_failed() {
        return Err("Процесс WebView2 завершился при открытии редактора".into());
    }
    #[cfg(debug_assertions)]
    let _ = std::fs::write(state_dir.join("webview-stage.txt"), "ready");
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rect);
    }
    shell.resize(rect.right, rect.bottom)?;
    state.webview.replace(Some(shell));
    if let Some(app) = state.app.borrow_mut().as_mut() {
        app.web_mode = true;
        app.show_page();
    }
    Ok(())
}
pub(super) fn prepare_close(state: &State, exit: bool, confirm: bool) -> Result<bool, String> {
    if state.webview.borrow().is_none() {
        return Ok(true);
    }
    let id = {
        let mut slot = state.modern_session.borrow_mut();
        let Some(session) = slot.as_mut() else {
            return Ok(true);
        };
        if session.close_deciding {
            return Ok(false);
        }
        if let Some(intent) = session.close_ready {
            return Ok(intent.exit == exit && intent.confirm == confirm);
        }
        if let Some(request) = session.close_request.as_mut() {
            if exit && request.confirm == confirm {
                request.exit = true;
            }
            if request.started.elapsed() > Duration::from_secs(2) {
                session.close_request = None;
                return Err("Редактор не подтвердил сохранение черновика. Закрытие отменено; повторите попытку.".into());
            }
            return Ok(false);
        }
        session.close_id = session.close_id.wrapping_add(1);
        let id = session.close_id;
        session.close_request = Some(CloseRequest {
            id,
            exit,
            confirm,
            started: Instant::now(),
        });
        id
    };
    if let Err(error) = send(state, &json!({"kind":"flush","id":id})) {
        if let Some(session) = state.modern_session.borrow_mut().as_mut() {
            session.close_request = None;
        }
        return Err(error);
    }
    Ok(false)
}
pub(super) fn clean_draft_before_tray_close(state: &State) -> bool {
    state
        .modern_session
        .borrow()
        .as_ref()
        .is_some_and(|session| {
            session
                .close_ready
                .is_some_and(|receipt| !receipt.exit && receipt.clean_draft)
        })
}

#[cfg(test)]
pub(super) fn fixture_flush_tray_draft(state: &State, draft: Draft) -> Result<(), String> {
    let mut session = {
        let slot = state.app.borrow();
        Session::new(slot.as_ref().unwrap())?
    };
    session.close_request = Some(CloseRequest {
        id: 1,
        exit: false,
        confirm: false,
        started: Instant::now(),
    });
    state.modern_session.replace(Some(session));
    execute(
        state,
        Command::CloseReady {
            id: 1,
            scene: Some(draft.scene),
            origin: draft.origin,
            form_dirty: false,
            blocked: false,
        },
    )?;
    Ok(())
}

pub(super) fn close_failed(state: &State, message: &str) {
    if let Some(session) = state.modern_session.borrow_mut().as_mut() {
        session.close_ready = None;
        session.close_request = None;
    }
    let _ = send(state, &json!({"kind":"error","message":message}));
}

fn confirm_unapplied_close(hwnd: HWND, exit: bool, language: Language) -> Result<bool, String> {
    use windows_sys::Win32::UI::Controls::{
        TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TDF_ALLOW_DIALOG_CANCELLATION,
    };
    use windows_sys::Win32::{
        Foundation::FreeLibrary,
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    };
    const DISCARD: i32 = 100;
    let title = if exit {
        ShellText::ExitTitle
    } else {
        ShellText::CloseEditorTitle
    };
    let discard = if exit {
        ShellText::ExitWithoutApplying
    } else {
        ShellText::CloseWithoutApplying
    };
    let title = wide(title.get(language));
    let content = wide(ShellText::EditsWillBeLost.get(language));
    let keep = wide(ShellText::ReturnToEdits.get(language));
    let discard = wide(discard.get(language));
    let buttons = [
        TASKDIALOG_BUTTON {
            nButtonID: IDCANCEL,
            pszButtonText: keep.as_ptr(),
        },
        TASKDIALOG_BUTTON {
            nButtonID: DISCARD,
            pszButtonText: discard.as_ptr(),
        },
    ];
    let dialog = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: hwnd,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION,
        pszWindowTitle: title.as_ptr(),
        pszContent: content.as_ptr(),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: IDCANCEL,
        ..Default::default()
    };
    let mut button = IDCANCEL;
    // Only the GUI executable has the v6 Common Controls manifest. An eager
    // import would prevent the ordinary Rust test executable from starting.
    let status = unsafe {
        let module = LoadLibraryExW(
            wide("comctl32.dll").as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            None
        } else {
            let result =
                GetProcAddress(module, c"TaskDialogIndirect".as_ptr().cast()).map(|entry| {
                    let task_dialog: unsafe extern "system" fn(
                        *const TASKDIALOGCONFIG,
                        *mut i32,
                        *mut i32,
                        *mut i32,
                    ) -> i32 = std::mem::transmute(entry);
                    task_dialog(&dialog, &mut button, null_mut(), null_mut())
                });
            FreeLibrary(module);
            result
        }
    };
    if status.is_none_or(|status| status < 0) {
        return Err("Не удалось показать подтверждение. Правки сохранены в редакторе.".into());
    }
    Ok(button == DISCARD)
}

fn needs_discard_confirmation(
    blocked: bool,
    form_dirty: bool,
    interactive: bool,
) -> Result<bool, String> {
    if blocked {
        return Err("Сначала завершите действие в открытом диалоге сцены.".into());
    }
    if form_dirty && !interactive {
        return Err(
            "Завершите ввод или отмените незавершённые значения перед закрытием редактора".into(),
        );
    }
    Ok(form_dirty)
}
pub(super) fn close(state: &State) {
    // Drop outside all RefCell borrows: controller.Close may reenter the HWND.
    let shell = state.webview.borrow_mut().take();
    drop(shell);
    let session = state.modern_session.borrow_mut().take();
    drop(session);
}
pub(super) fn recover_failed_browser(state: &State) {
    let failed = state
        .webview
        .borrow()
        .as_ref()
        .is_some_and(web_shell::WebShell::browser_failed);
    if !failed {
        return;
    }
    let was_visible = state.app.borrow().as_ref().is_some_and(|app| app.web_mode);
    let had_snapshot = state
        .modern_session
        .borrow()
        .as_ref()
        .is_some_and(|session| session.snapshot_requested);
    // Release the dead controller and its UI-only state before rebuilding.
    // The next session reads the already committed draft from disk.
    close(state);
    if !was_visible
        || state.editor_window.get().is_null()
        || state.session_action.get() == resident::Action::Exit
    {
        return;
    }
    // One automatic attempt per working editor. A replacement that crashes
    // before its initial snapshot falls back to the classic controls.
    let error = if had_snapshot {
        match open(state) {
            Ok(()) => return,
            Err(error) => error,
        }
    } else {
        "Процесс WebView2 завершился до загрузки редактора".into()
    };
    if let Some(app) = state.app.borrow_mut().as_mut() {
        app.web_mode = false;
        app.show_page();
    }
    resident::report(state, format!("Новый интерфейс недоступен: {error}"));
}
pub(super) fn resize(state: &State, width: i32, height: i32) {
    if let Ok(slot) = state.webview.try_borrow()
        && let Some(shell) = slot.as_ref()
    {
        let _ = shell.resize(width, height);
    }
}
fn page(value: &str) -> Result<(Page, i32), String> {
    Ok(match value {
        "settings" => (Page::Scene, NAV_SCENE),
        "devices" => (Page::Devices, NAV_DEVICES),
        "lcd" => (Page::Lcd, NAV_LCD),
        "ambient" => (Page::Ambient, NAV_AMBIENT),
        "temperatures" => (Page::Temperatures, NAV_TEMPS),
        "connections" => (Page::Connections, NAV_CONNECTIONS),
        "sources" => (Page::Sources, NAV_SOURCES),
        "schedule" => (Page::Schedule, NAV_SCHEDULE),
        _ => return Err("Неизвестный раздел".into()),
    })
}
fn page_name(page: Page) -> &'static str {
    match page {
        Page::Devices => "devices",
        Page::Lcd => "lcd",
        Page::Ambient => "ambient",
        Page::Temperatures => "temperatures",
        Page::Connections => "connections",
        Page::Sources => "sources",
        Page::Schedule => "schedule",
        Page::Scene => "scene",
    }
}
pub(super) fn busy(app: &App) -> bool {
    app.runtime.pending_configuration()
        || app.pending_open.is_some()
        || app.connection_switching()
        || app.shutdown.active()
}
fn device_candidates(app: &App) -> Vec<first_run::DeviceCandidate<'_>> {
    app.newly_found_devices()
        .map(first_run::DeviceCandidate::from)
        .collect()
}

fn device_activity(app: &App) -> Value {
    let active = app.native_lighting.is_some();
    let mut value = app.runtime.read(|runtime| {
        device_activity_for(runtime, active, active && busy(app), app.context_revision)
    });
    value["found"] = json!(
        app.newly_found_devices()
            .map(|d| &d.label)
            .collect::<Vec<_>>()
    );
    value
}

pub(crate) fn device_activity_for(
    runtime: &crate::app::runtime::Runtime,
    active: bool,
    busy: bool,
    context: u64,
) -> Value {
    use crate::app::runtime::{OutputActivity, OutputFailureReason};

    let mut labels = BTreeMap::new();
    let mut reasons = BTreeMap::new();
    let mut frames_sent = BTreeMap::new();
    let mut tickets = BTreeMap::new();
    for device in &runtime.document().lighting.setup.devices {
        let activity = runtime.output_activity(device);
        let reason = active
            .then(|| runtime.output_failure_reason(device, &activity))
            .flatten();
        let label = if !active && device.enabled {
            "Предпросмотр"
        } else if matches!(
            reason,
            Some(OutputFailureReason::HomeAssistantAccessRequired)
        ) {
            "Проверьте доступ Home Assistant"
        } else {
            output_activity_label(&activity)
        };
        labels.insert(&device.id, label);
        if active && let OutputActivity::Sent(count) = &activity {
            frames_sent.insert(&device.id, count.to_string());
        }
        if let Some(reason) = reason {
            reasons.insert(&device.id, reason);
        }
        if active
            && !busy
            && let Some(ticket) = retry_output::wire_ticket(runtime, &device.id, context)
        {
            tickets.insert(&device.id, ticket);
        }
    }
    json!({
        "labels": labels,
        "reasons": reasons,
        "framesSent": frames_sent,
        "retryScope": context.to_string(),
        "retryTickets": tickets,
    })
}

fn draft_map_input(app: &App) -> Option<(u64, &crate::devices::Setup, &Scene)> {
    let editor = app
        .editor
        .as_ref()
        .filter(|editor| editor.page == Page::Devices)?;
    Some((
        app.context_revision,
        &editor.document.lighting.setup,
        &editor.document.lighting.scene,
    ))
}
fn selected_map_device(app: &App) -> Option<&str> {
    app.editor.as_ref()?.selected_device_id()
}

fn check_placement_revision(
    app: &App,
    revisions: &mut output_preview::DraftRevision,
    requested: &str,
) -> bool {
    !busy(app) && revisions.observe(draft_map_input(app)).as_deref() == Some(requested)
}

fn edit_placement(
    state: &State,
    app: &mut App,
    revision: &str,
    change: impl FnOnce(&Document) -> Result<Document, String>,
) -> Result<(), String> {
    {
        let mut session = state.modern_session.borrow_mut();
        let session = session.as_mut().ok_or("Нет интерфейса")?;
        if !check_placement_revision(app, &mut session.draft_map, revision) {
            return Err(app
                .language
                .text(
                    "Раскладка изменилась или занята. Повторите правку.",
                    "The layout changed or is busy. Try editing it again.",
                )
                .into());
        }
    }
    let editor = app.editor.as_mut().ok_or("Нет черновика устройств")?;
    let document = change(&editor.document)?;
    if editor.document != document {
        editor.document = document;
        app.editor_dirty = true;
        app.dirty = true;
        app.refresh_editor(false);
    }
    Ok(())
}

fn canvas_placement(setup: &crate::devices::Setup) -> Value {
    let mut bounds = std::collections::BTreeMap::new();
    for p in &setup.canvas.points {
        let bounds = bounds
            .entry(p.device.as_str())
            .or_insert([p.x, p.y, p.x, p.y]);
        *bounds = [
            bounds[0].min(p.x),
            bounds[1].min(p.y),
            bounds[2].max(p.x),
            bounds[3].max(p.y),
        ];
    }
    let objects = setup
        .devices
        .iter()
        .filter_map(|device| {
            let bounds = bounds.get(device.id.as_str())?;
            (device.role == crate::devices::Role::Canvas)
                .then(|| json!({"id":device.id,"label":device.label,"bounds":bounds}))
        })
        .collect::<Vec<_>>();
    json!({"width":setup.canvas.width,"height":setup.canvas.height,"objects":objects})
}

fn map_connection(app: &App) -> Value {
    let Some(device) = selected_map_device(app) else {
        return Value::Null;
    };
    let connection = app.runtime.read(|runtime| {
        output_preview::connection(&runtime.document().lighting.setup, device, || {
            runtime.host().status(device).map(|status| status.phase)
        })
    });
    json!({"device":device,"state":connection})
}

fn editor_field(field: &super::super::editor::Field, page: Page, language: Language) -> Value {
    let english_temperature = page == Page::Temperatures && language == Language::En;
    let (label, hint) = if english_temperature {
        match field.key {
            "key" => (
                "Name in profile",
                "Use up to 64 Latin letters, digits, hyphens or underscores.",
            ),
            "kind" => (
                "Type",
                "A direct sensor reading or the average of all selected recent readings.",
            ),
            "input" => (
                "Sensor input",
                "The sensor input name. Readings are available after it is linked to a provider.",
            ),
            "members" => (
                "Sensors to average",
                "Enter direct sensor names separated by commas. The average requires a recent reading from each sensor.",
            ),
            _ => (field.label, field.hint.as_ref()),
        }
    } else {
        (field.label, field.hint.as_ref())
    };
    let choices = field
        .choices
        .iter()
        .map(|(label, value)| {
            let label = match (field.key, value.as_str()) {
                ("preset", _) if language == Language::En => {
                    native_forms::english_device_preset_label(value).unwrap_or(label)
                }
                ("group", "pc") => "Основной свет",
                ("group", "door") => "Дополнительный свет",
                ("kind", "sensor") if english_temperature => "Sensor",
                ("kind", "mean") if english_temperature => "Average",
                _ => label.as_str(),
            };
            json!({"label":label,"value":value})
        })
        .collect::<Vec<_>>();
    json!({"key":field.key,"label":label,"value":field.value,"hint":hint,"file":field.file,"choices":choices})
}

fn default_legacy_scene(
    entry: &crate::ui::catalog::Entry,
    bindings: &Result<super::alice::Bindings, String>,
) -> bool {
    entry.id == "current"
        && entry.name == "Моя сцена"
        && bindings
            .as_ref()
            .is_ok_and(|bindings| bindings.lookup(entry).is_none())
}

fn active_scene_id<'a>(
    session: &'a Session,
    scene: &Scene,
    selected: Option<&'a ActiveSceneSelection>,
) -> Option<&'a str> {
    if let Some(ActiveSceneSelection::AppliedSnapshot { id, scene: applied }) = selected
        && applied == scene
    {
        return id.as_deref().filter(|id| {
            session.catalog.entries.iter().any(|entry| entry.id == *id)
                || session
                    .built_in_cards
                    .iter()
                    .any(|card| card["id"].as_str() == Some(*id))
        });
    }
    let matching = || {
        session
            .catalog
            .entries
            .iter()
            .filter(|entry| entry.scene == *scene)
    };
    if let Some(ActiveSceneSelection::Saved(id)) = selected
        && let Some(entry) = matching().find(|entry| entry.id == *id)
    {
        return Some(&entry.id);
    }
    if let Some(entry) = matching()
        .find(|entry| entry.id != "current")
        .or_else(|| matching().next())
    {
        return Some(&entry.id);
    }
    let scene = json!(scene);
    session
        .built_in_cards
        .iter()
        .find(|card| card["scene"] == scene)
        .and_then(|card| card["id"].as_str())
}

fn detach_deleted_brightness_scene(
    selection: &mut Option<(u64, ActiveSceneSelection)>,
    deleted: &str,
) {
    if let Some((_, ActiveSceneSelection::AppliedSnapshot { id, .. })) = selection
        && id.as_deref() == Some(deleted)
    {
        *id = None;
    }
}

fn current_active_scene_id<'a>(app: &'a App, session: &'a Session) -> Option<&'a str> {
    let selected = app
        .active_library_scene
        .as_ref()
        .filter(|(profile, _)| *profile == app.profile_revision)
        .map(|(_, selection)| selection);
    active_scene_id(session, &app.runtime.project().scene, selected)
}

fn scene_output(app: &App) -> &'static str {
    if app.native_lighting.is_none() {
        "preview_only"
    } else if app.runtime.read(Runtime::has_active_scene_rgb) {
        "active_rgb"
    } else {
        "no_active_rgb"
    }
}

fn snapshot(state: &State) -> Result<Value, String> {
    let slot = state.app.try_borrow().map_err(|_| "Редактор занят")?;
    let app = slot.as_ref().ok_or("Нет сессии")?;
    let mut session = state.modern_session.borrow_mut();
    let session = session.as_mut().ok_or("Нет интерфейса")?;
    let draft_map_revision = session.draft_map.observe(draft_map_input(app));
    let editor = app.editor.as_ref().map(|editor| {
        let fields = editor
            .web_fields()
            .iter()
            .map(|field| editor_field(field, editor.page, state.language))
            .collect::<Vec<_>>();
        json!({
            "page": page_name(editor.page),
            "index": editor.index,
            "deviceId": editor.selected_connection_device(),
            "deviceBinding": app.editor_device_binding(editor),
            "screenBinding": app.screen_binding_snapshot(),
            "targets": super::super::editor::Editor::targets(&editor.document, editor.page),
            "fields": fields,
            "dirty": app.editor_dirty
        })
    });
    let library = session
        .catalog
        .entries
        .iter()
        .filter_map(|entry| {
            let card = session.catalog_view.get(&entry.id)?;
            let mut card = card.clone();
            if default_legacy_scene(entry, &session.alice_bindings) {
                card["seededCurrent"] = json!(true);
            }
            match session.alice_bindings.as_ref().ok().and_then(|bindings| bindings.lookup(entry)) {
                Some((binding, true)) => {
                    card["aliceLamp"] = json!({"label":binding.label(),"brightness":binding.brightness,"allowPowerOn":binding.allow_power_on});
                }
                Some((_, false)) => card["aliceLampStale"] = json!(true),
                None => {}
            }
            Some(card)
        })
        .chain(session.built_in_cards.iter().cloned())
        .collect::<Vec<_>>();
    let mut value = json!({"kind":"snapshot","state":{"scene":app.runtime.project().scene,"draftScene":session.draft.as_ref().map(|draft| &draft.scene),"draftOrigin":session.draft.as_ref().and_then(|draft| draft.origin.as_ref()),"library":library,"devices":app.runtime.document().lighting.setup.devices,"deviceCandidates":device_candidates(app),"deviceActivity":device_activity(app),"groups":{"pc":app.runtime.group_on(Target::Pc),"door":app.runtime.group_on(Target::Door)},"native":app.native_lighting.is_some(),"pending":busy(app),"dirty":app.dirty,"status":app.status,"detail":app.detail,"error":app.runtime.configuration_error().or_else(||app.runtime.error()),"profilePath":app.path.as_ref().map(|p|p.to_string_lossy()),"editor":editor,"nativeForm":native_forms::snapshot(app, state.language),"nativeAux":native_forms::aux_snapshot(app, state.language),"draftDevices":app.editor.as_ref().filter(|e|e.page==Page::Devices).map(|e|&e.document.lighting.setup.devices)}});
    if app.page == Page::Lcd {
        value["state"]["lcdTemperature"] = lcd_temperature::snapshot(app);
    }
    value["state"]["installedProfile"] = json!(app.installed_profile_root.is_some());
    value["state"]["signInStartup"] = sign_in_startup::snapshot(state, app);
    let active_id = current_active_scene_id(app, session);
    value["state"]["activeSceneId"] = json!(active_id);
    value["state"]["sceneUndo"] = scene_undo::snapshot(app, session, active_id);
    value["state"]["cardPreviewIntervalMs"] = json!(CARD_FRAME_INTERVAL.as_millis());
    value["state"]["cardPosterVersion"] = json!(1);
    session.set_footer_preview(app, &mut value, true);
    value["state"]["preferredUiLanguage"] = json!(locale::Language::load(&app.state_dir));
    value["state"]["startupDiscoveryRetry"] = json!(app.can_retry_startup_discovery());
    value["state"]["startupEmptySearchResult"] = json!(app.startup_empty_search_result());
    value["state"]["startupStatus"] = json!(app.first_run_status_label());
    value["state"]["startupDiscoveryUnknownController"] =
        json!(app.startup_discovery_unknown_controller());
    value["state"]["discoveryDiagnostics"] = json!(app.startup_discovery_diagnostics());
    value["state"]["lastSceneApplyRequest"] = json!(session.manual_apply.last());
    value["state"]["profileRevision"] = json!(app.profile_revision.to_string());
    value["state"]["profileFiles"] = profile_files::snapshot(app);
    value["state"]["recoveryJournal"] = json!(true);
    value["state"]["bleConnectionSearch"] = json!(app.ble_connection_search_available());
    let effects = Effect::ALL
        .iter()
        .copied()
        .map(|effect| json!({
            "id":effect,"name":effect.label(),"audio":effect.uses_audio(),"context":effect.uses_context(),
            "reactive":effect.reactive_source(),
            "perDevice":effect.supports_device_look(),
            "directColor":matches!(effect, Effect::CameraColor | Effect::CameraMotion | Effect::MediaAmbience)
        }))
        .collect::<Vec<_>>();
    value["state"]["effects"] = json!(effects);
    value["state"]["sceneDeviceLooks"] = json!(true);
    value["state"]["draftMapRevision"] = json!(draft_map_revision);
    let placement_setup = draft_map_input(app).map_or_else(
        || &app.runtime.document().lighting.setup,
        |(_, setup, _)| setup,
    );
    value["state"]["canvasPlacement"] = canvas_placement(placement_setup);
    value["state"]["captureAuthorized"] = json!(app.runtime.read(Runtime::capture_authorized));
    value["state"]["mapConnection"] = map_connection(app);
    value["state"]["argbDevice"] = json!(argb_channels::available(app));
    value["state"]["unconfiguredArgb"] = json!(app.startup_unconfigured_argb());
    let schedule = &app.runtime.project().schedule;
    value["state"]["schedule"] = json!({"enabled":schedule.enabled,"paused":schedule.paused});
    value["state"]["schedulePreview"] = json!(true);
    Ok(value)
}
fn send(state: &State, value: &Value) -> Result<(), String> {
    let slot = state.webview.try_borrow().map_err(|_| "Интерфейс занят")?;
    if let Some(shell) = slot.as_ref() {
        shell.send(value)?;
    }
    Ok(())
}
fn stage_fields(app: &mut App, fields: &[EditValue]) -> Result<(), String> {
    if fields.is_empty() {
        return Ok(());
    }
    if app.runtime.pending_configuration() {
        return Err("Дождитесь применения параметров".into());
    }
    let current = app.editor.as_ref().ok_or("Нет параметров")?;
    app.editor = Some(binding_checked_fields(
        current,
        fields,
        app.runtime.document(),
        app.native_lighting.as_ref(),
        app.language,
    )?);
    app.editor_dirty = true;
    app.dirty = true;
    app.refresh_editor(false);
    Ok(())
}
fn binding_checked_fields(
    current: &super::super::editor::Editor,
    fields: &[EditValue],
    applied: &Document,
    local: Option<&crate::app::lighting_outputs::Local>,
    language: Language,
) -> Result<super::super::editor::Editor, String> {
    let next = edited_fields(current, fields)?;
    if fields
        .iter()
        .any(|field| field.key == "enabled" && field.value == "true")
        && let Some(binding) = connections::editor_device_binding(&next, applied, local)
    {
        binding.guard_enable(language)?;
    }
    Ok(next)
}

fn edited_fields(
    current: &super::super::editor::Editor,
    fields: &[EditValue],
) -> Result<super::super::editor::Editor, String> {
    if fields.len() > 64 {
        return Err("Слишком много полей".into());
    }
    let mut next = super::super::editor::Editor {
        document: current.document.clone(),
        page: current.page,
        index: current.index,
    };
    let mut keys = std::collections::BTreeSet::new();
    for field in fields {
        let field_limit = if field.key == "sources_json" {
            // Up to 32 entries with a portable key and a 128-character UTF-8 label.
            24 * 1024
        } else {
            4096
        };
        let uniqueness_key = if field.key == "sources_json" {
            "sources"
        } else {
            &field.key
        };
        if field.key.len() > 64
            || field.value.len() > field_limit
            || field.value.contains('\0')
            || !keys.insert(uniqueness_key)
        {
            return Err("Некорректный набор полей".into());
        }
        if !next
            .web_fields()
            .iter()
            .any(|item| item.key == field.key && !item.file)
        {
            return Err("Недоступное поле".into());
        }
        next.set(&field.key, &field.value)?;
    }
    Ok(next)
}
fn stage_native(app: &mut App, fields: &[NativeValue]) -> Result<(), String> {
    let fields = fields
        .iter()
        .map(|field| (field.id, field.value.clone()))
        .collect::<Vec<_>>();
    native_forms::apply_text_fields(app, &fields)
}

fn schedule_preview_reply(
    state: &State,
    request: std::num::NonZeroU32,
    profile_revision: &str,
    fields: Vec<NativeValue>,
) -> Value {
    let impact = (|| {
        let slot = state.app.try_borrow().map_err(|_| "unavailable")?;
        let app = slot.as_ref().ok_or("unavailable")?;
        if app.page != Page::Schedule
            || busy(app)
            || app.profile_revision.to_string() != profile_revision
        {
            return Err("unavailable");
        }
        let fields = fields
            .into_iter()
            .map(|field| (field.id, field.value))
            .collect::<Vec<_>>();
        let config = native_forms::schedule_config(app, &fields).map_err(|_| "invalid")?;
        schedule::Schedule::new(config.clone()).map_err(|_| "invalid")?;
        app.runtime
            .read(|runtime| runtime.preview_schedule(config, wall()))
            .map_err(|_| "unavailable")
    })();
    let (status, mut value) = match impact {
        Ok(impact) => ("ok", json!(impact)),
        Err(status) => (status, json!({"immediate":[],"next":null})),
    };
    value["kind"] = json!("schedule_preview");
    value["request"] = json!(request);
    value["profileRevision"] = json!(profile_revision);
    value["status"] = json!(status);
    value
}

fn execute(state: &State, command: Command) -> Result<bool, String> {
    let hwnd = state.editor_window.get();
    if let Command::ArgbChannels { request, device } = command {
        argb_channels::request(state, device, request)?;
        return Ok(false);
    }
    if let Command::ArgbChannelSave {
        request,
        device,
        revision,
        zone,
        leds,
    } = command
    {
        argb_channels::save::request(
            state,
            argb_channels::save::Request {
                request,
                device,
                revision,
                zone,
                leds,
            },
        )?;
        return Ok(false);
    }
    if let Command::RetryOutput {
        id,
        request,
        ticket,
    } = command
    {
        retry_output::request(state, id, request, &ticket)?;
        return Ok(false);
    }
    if let Command::SceneFile { request, operation } = command {
        scene_files::execute(state, hwnd, request, operation)?;
        return Ok(false);
    }
    if let Command::RecoveryJournal { request, device } = command {
        recovery_journal::request(state, request, device.as_deref())?;
        return Ok(false);
    }
    if let Command::PreviewSchedule {
        request,
        profile_revision,
        fields,
    } = command
    {
        send(
            state,
            &schedule_preview_reply(state, request, &profile_revision, fields),
        )?;
        return Ok(false);
    }
    if !matches!(
        &command,
        Command::Snapshot
            | Command::PreviewOutput { .. }
            | Command::PreviewCanvasDevice { .. }
            | Command::PreviewScene { .. }
            | Command::EditorPreviewVisible { .. }
            | Command::CardPreview { .. }
            | Command::CloseReady { .. }
            | Command::Alice {
                request: super::alice::Action::Status
                    | super::alice::Action::Open
                    | super::alice::Action::Cancel,
                ..
            }
    ) {
        let slot = state.app.try_borrow().map_err(|_| "Редактор занят")?;
        if slot
            .as_ref()
            .is_some_and(|app| app.shutdown.active() || app.pending_open.is_some())
        {
            if let Command::Alice { sequence, .. } = &command {
                send(
                    state,
                    &json!({"kind":"alice","sequence":sequence,"error":"Дождитесь завершения текущей операции."}),
                )?;
                return Ok(false);
            }
            if let Command::ConfigureSceneLamp { id, .. } = &command {
                send(
                    state,
                    &json!({"kind":"alice_binding","id":id,"error":"Дождитесь завершения текущей операции."}),
                )?;
                return Ok(false);
            }
            return Err("Дождитесь завершения текущей операции".into());
        }
    }
    match command {
        Command::Alice { sequence, request } => {
            let result = {
                let mut slot = state.modern_session.borrow_mut();
                slot.as_mut().ok_or("Нет интерфейса")?.alice.handle(request)
            };
            let message = match result {
                Ok(value) => json!({"kind":"alice","sequence":sequence,"state":value}),
                Err(error) => json!({"kind":"alice","sequence":sequence,"error":error}),
            };
            send(state, &message)?;
            return Ok(false);
        }
        Command::ConfigureSceneLamp { id, selection } => {
            let result = (|| {
                let slot = state.app.try_borrow().map_err(|_| "Редактор занят")?;
                let app = slot.as_ref().ok_or("Нет сессии")?;
                let mut sessions = state.modern_session.borrow_mut();
                let session = sessions.as_mut().ok_or("Нет интерфейса")?;
                if selection.is_some() && app.native_lighting.is_none() {
                    return Err(
                        "Привязка лампы доступна в основном режиме, вне предпросмотра.".into(),
                    );
                }
                session.configure_scene_lamp(&id, selection)
            })();
            let reply = match &result {
                Ok(()) => json!({"kind":"alice_binding","id":id}),
                Err(error) => json!({"kind":"alice_binding","id":id,"error":error}),
            };
            send(state, &reply)?;
            return Ok(result.is_ok());
        }
        Command::CloseReady {
            id,
            scene,
            origin,
            form_dirty,
            blocked,
        } => {
            let (request, ask, clean_draft) = {
                let mut slot = state.modern_session.borrow_mut();
                let session = slot.as_mut().ok_or("Нет интерфейса")?;
                if session
                    .close_request
                    .as_ref()
                    .is_none_or(|request| request.id != id)
                {
                    return Err("Устаревшее подтверждение закрытия".into());
                }
                let request = session.close_request.take().ok_or("Закрытие отменено")?;
                let draft_flushed = scene.is_some();
                if let Some(scene) = scene {
                    session.persist_draft(scene, origin)?;
                }
                let ask = needs_discard_confirmation(blocked, form_dirty, request.confirm)?;
                session.close_deciding = ask;
                let clean_draft = draft_flushed
                    && !form_dirty
                    && session
                        .draft
                        .as_ref()
                        .is_some_and(|draft| !draft.has_unsaved_changes());
                (request, ask, clean_draft)
            };
            if ask {
                let discard = confirm_unapplied_close(hwnd, request.exit, state.language);
                let mut sessions = state.modern_session.borrow_mut();
                let Some(session) = sessions
                    .as_mut()
                    .filter(|session| session.close_deciding && session.close_id == id)
                else {
                    return Ok(false);
                };
                session.close_deciding = false;
                drop(sessions);
                if !discard? {
                    send(state, &json!({"kind":"close_cancelled"}))?;
                    return Ok(false);
                }
            }
            if let Some(session) = state.modern_session.borrow_mut().as_mut() {
                session.close_ready = Some(CloseReady {
                    exit: request.exit,
                    confirm: request.confirm,
                    clean_draft,
                });
            }
            if request.exit {
                let result = resident::request(state, resident::Action::Exit, request.confirm);
                if result.is_err() || state.session_action.get() == resident::Action::None {
                    if let Some(session) = state.modern_session.borrow_mut().as_mut() {
                        session.close_ready = None;
                    }
                    let _ = send(state, &json!({"kind":"close_cancelled"}));
                }
                result?;
            } else {
                unsafe {
                    if PostMessageW(hwnd, WM_CLOSE, 0, 0) == 0 {
                        close_failed(state, "Не удалось закрыть редактор. Повторите попытку.");
                    }
                }
            }
            return Ok(false);
        }
        Command::NativeAction {
            id,
            fields,
            editor_fields,
            request,
        } => {
            {
                let mut slot = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
                let app = slot.as_mut().ok_or("Нет сессии")?;
                stage_fields(app, &editor_fields)?;
                stage_native(app, &fields)?;
            }
            native_forms::action(state, id)?;
            if let Some(request) = request.filter(|_| id == connections::SAVE_BINDING) {
                let mut saved = snapshot(state)?;
                saved["connectionBindingSaved"] = json!(request);
                send(state, &saved)?;
                return Ok(false);
            }
        }
        Command::ReadSignInStartup => return Ok(sign_in_startup::request(state, None)),
        Command::SetSignInStartup { enabled } => {
            return Ok(sign_in_startup::request(state, Some(enabled)));
        }
        Command::SetUiLanguage { language } => {
            let slot = state.app.try_borrow().map_err(|_| "Editor is busy")?;
            let app = slot.as_ref().ok_or("No editor session")?;
            language
                .save(&app.state_dir)
                .map_err(|error| error.to_string())?;
        }
        Command::Snapshot => {
            if let Some(session) = state.modern_session.borrow_mut().as_mut() {
                session.snapshot_requested = true;
            }
        }
        Command::RetryStartupDiscovery => {
            let mut slot = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
            slot.as_mut()
                .ok_or("Нет сессии")?
                .retry_startup_discovery()?;
        }
        Command::PreviewCanvasDevice {
            request,
            device,
            revision,
            offset,
            scene,
        } => {
            let result = {
                let slot = state.app.try_borrow().map_err(|_| "Редактор занят")?;
                let app = slot.as_ref().ok_or("Нет сессии")?;
                let mut session = state.modern_session.borrow_mut();
                let session = session.as_mut().ok_or("Нет интерфейса")?;
                if check_placement_revision(app, &mut session.draft_map, &revision)
                    && let Some((_, setup, active)) = draft_map_input(app)
                {
                    let scene = scene
                        .as_ref()
                        .or_else(|| session.draft.as_ref().map(|draft| &draft.scene))
                        .unwrap_or(active);
                    placement::draft_snapshot(setup, scene, &device, offset)
                } else {
                    Err((
                        "stale",
                        app.language
                            .text(
                                "Раскладка изменилась или занята. Повторите просмотр.",
                                "The layout changed or is busy. Request its preview again.",
                            )
                            .into(),
                    ))
                }
            };
            let mut reply = json!({"kind":"canvas_device_preview","request":request,"device":device,"revision":revision});
            match result {
                Ok(preview) => {
                    reply["availability"] = json!("ready");
                    reply["preview"] = json!(preview);
                }
                Err((availability, error)) => {
                    reply["availability"] = json!(availability);
                    reply["error"] = json!(error);
                }
            }
            send(state, &reply)?;
            return Ok(false);
        }
        Command::PreviewOutput {
            request,
            device,
            offset,
            source,
            revision,
            fields,
        } => {
            let slot = state.app.try_borrow().map_err(|_| "Редактор занят")?;
            let app = slot.as_ref().ok_or("Нет сессии")?;
            if matches!(source, Some(MapSource::Draft)) {
                let mut session = state.modern_session.borrow_mut();
                let session = session.as_mut().ok_or("Нет интерфейса")?;
                let current = session.draft_map.observe(draft_map_input(app));
                let mut reply = json!({"kind":"output_preview","request":request,"source":"draft","device":device,"revision":revision});
                let (availability, error) = if busy(app)
                    || current.is_none()
                    || current != revision
                    || selected_map_device(app) != Some(device.as_str())
                {
                    (
                        "stale",
                        "Черновик изменился. Откройте предпросмотр снова.".into(),
                    )
                } else if let Some(editor) = app.editor.as_ref() {
                    match edited_fields(editor, &fields)
                        .map_err(|error| ("invalid_draft", error))
                        .and_then(|edited| {
                            let input = &edited.document.lighting;
                            output_preview::draft_snapshot(
                                &input.setup,
                                &input.scene,
                                &device,
                                offset,
                            )
                        }) {
                        Ok(preview) => {
                            reply["availability"] = json!("ready");
                            reply["preview"] = json!(preview);
                            send(state, &reply)?;
                            return Ok(false);
                        }
                        Err(error) => error,
                    }
                } else {
                    ("no_map", "Нет LED-карты черновика".into())
                };
                reply["availability"] = json!(availability);
                reply["error"] = json!(error);
                send(state, &reply)?;
                return Ok(false);
            }
            let mut value = json!({"kind":"output_preview","request":request,"source":"applied","device":device});
            if selected_map_device(app) != Some(device.as_str()) {
                value["error"] = json!("Выбран другой выход. Откройте предпросмотр снова.");
            } else {
                app.runtime.read(|runtime| {
                    use output_preview::Connection;
                    let setup = &runtime.document().lighting.setup;
                    let result = match output_preview::connection(setup, &device, || {
                        runtime.host().status(&device).map(|status| status.phase)
                    }) {
                        Connection::Ready => output_preview::snapshot(
                            setup,
                            &device,
                            runtime.host().frame(&device),
                            offset,
                        ),
                        Connection::Connecting => Err("Выход подключается…"),
                        Connection::Offline => Err("Выход отключён. Применённый кадр недоступен."),
                        Connection::Disabled => Err("Выход выключен в применённом профиле."),
                        Connection::NoMap => Err("У выбранного выхода нет применённой LED-карты."),
                    };
                    match result {
                        Ok(preview) => value["preview"] = json!(preview),
                        Err(error) => value["error"] = json!(error),
                    }
                });
            }
            send(state, &value)?;
            return Ok(false);
        }
        Command::Open { .. }
        | Command::Save { .. }
        | Command::SaveProfileCopy { .. }
        | Command::Export { .. } => {
            let (id, action, request) =
                profile_files::operation(&command).expect("profile file command");
            profile_files::execute(state, hwnd, id, action, request)?;
        }
        Command::ExportEventSource { format } => {
            use crate::capture::event_bridge::ExportFormat;
            let game = format != ExportFormat::Connection;
            let (filter, extension, name) = if game {
                (
                    "Game State Integration (*.cfg)\0*.cfg\0\0",
                    "cfg",
                    "gamestate_integration_prismestra.cfg",
                )
            } else {
                (
                    "JSON (*.json)\0*.json\0\0",
                    "json",
                    "prismestra-local-input.json",
                )
            };
            if let Some(path) =
                super::file_dialog_named(hwnd, state.language, true, filter, extension, name)?
            {
                if game {
                    let valid_name = path
                        .file_name()
                        .and_then(|value| value.to_str())
                        .is_some_and(|value| {
                            value
                                .to_ascii_lowercase()
                                .starts_with("gamestate_integration_")
                        });
                    let valid_extension = path
                        .extension()
                        .and_then(|value| value.to_str())
                        .is_some_and(|value| value.eq_ignore_ascii_case("cfg"));
                    if !valid_name || !valid_extension {
                        return Err("Имя файла должно иметь вид gamestate_integration_*.cfg".into());
                    }
                }
                let mut slot = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
                let app = slot.as_mut().ok_or("Нет сессии")?;
                let content = app
                    .runtime
                    .read(|runtime| runtime.export_event_source(format))?;
                crate::storage::atomic_write(&path, content.as_bytes(), 8192)
                    .map_err(|e| e.to_string())?;
                if format == ExportFormat::Connection {
                    app.runtime.read(|runtime| runtime.allow_media_bridge())?;
                }
                app.status = "Настройки локального входа экспортированы.".into();
            }
        }
        Command::CardPreview {
            id,
            request,
            start,
            high_detail,
            poster,
        } => {
            let frame = {
                let mut slot = state.modern_session.borrow_mut();
                slot.as_mut()
                    .filter(|session| session.close_request.is_none())
                    .and_then(|session| {
                        if poster {
                            session.card_poster(&id)
                        } else {
                            session.card_frame(&id, start, high_detail, Instant::now())
                        }
                    })
            };
            let mut reply = json!({"kind":"card_preview","id":id,"request":request,"frame":frame});
            if poster {
                reply["poster"] = json!(true);
            }
            send(state, &reply)?;
            return Ok(false);
        }
        Command::EditorPreviewVisible { visible } => {
            if let Some(session) = state.modern_session.borrow_mut().as_mut() {
                session.editor_preview_visible = visible;
            }
            return Ok(false);
        }
        Command::PreviewScene { scene, origin } => {
            let result = state
                .modern_session
                .borrow_mut()
                .as_mut()
                .ok_or("Нет интерфейса")?
                .persist_draft(scene, origin);
            if let Err(message) = result {
                send(state, &json!({"kind":"draft_error","message":message}))?;
            }
            return Ok(false);
        }
        Command::SaveScene { id, name, scene } => {
            let mut s = state.modern_session.borrow_mut();
            let s = s.as_mut().ok_or("Нет интерфейса")?;
            let id = s
                .catalog
                .save_entry(&s.catalog_path, id.as_deref(), name, scene)?;
            if let Some(entry) = s.catalog.entries.iter().find(|entry| entry.id == id) {
                s.catalog_view.insert(id, scene_card(entry));
            }
        }
        Command::DeleteScene { id } => {
            let mut app = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
            let app = app.as_mut().ok_or("Нет сессии")?;
            let mut s = state.modern_session.borrow_mut();
            let s = s.as_mut().ok_or("Нет интерфейса")?;
            let state_dir = s
                .catalog_path
                .parent()
                .ok_or("Нет папки библиотеки сцен.")?;
            // Scene IDs can be reused. Remove the permission before releasing an ID.
            s.alice_bindings
                .as_mut()
                .map_err(|error| error.clone())?
                .set(state_dir, &id, None)?;
            s.catalog.remove(&s.catalog_path, &id)?;
            s.catalog_view.remove(&id);
            detach_deleted_brightness_scene(&mut app.active_library_scene, &id);
            scene_undo::Undo::discard_deleted(&mut s.scene_undo, &id);
        }
        Command::Classic { page: requested } => {
            let (_, id) = page(&requested)?;
            {
                let mut slot = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
                let a = slot.as_mut().ok_or("Нет сессии")?;
                a.command(id, 0)?;
                a.web_mode = false;
                a.show_page();
            }
            if let Some(shell) = state.webview.borrow().as_ref() {
                shell.set_visible(false)?;
            }
        }
        Command::Asset { key, fields } => {
            {
                let mut slot = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
                let a = slot.as_mut().ok_or("Нет сессии")?;
                stage_fields(a, &fields)?;
                let index = a
                    .editor
                    .as_ref()
                    .ok_or("Откройте параметры LCD")?
                    .fields()
                    .iter()
                    .position(|f| f.file && f.key == key)
                    .ok_or("Недоступное поле файла")?;
                unsafe {
                    SendMessageW(a.h(E_LIST), LB_SETCURSEL, index, 0);
                }
            }
            modal_command(hwnd, state, E_FILE)?;
        }
        other => {
            let mut slot = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
            let a = slot.as_mut().ok_or("Нет сессии")?;
            if a.shutdown.active() || a.pending_open.is_some() {
                return Err("Дождитесь завершения операции".into());
            }
            match other {
                Command::NativeField {
                    id,
                    value,
                    fields,
                    editor_fields,
                } => {
                    if id == connections::LIST && a.has_explicit_ble_search() {
                        return Err(a
                            .language
                            .text(
                                "Выберите результат текущего поиска Bluetooth.",
                                "Select a Bluetooth result from the current search.",
                            )
                            .into());
                    }
                    stage_fields(a, &editor_fields)?;
                    stage_native(a, &fields)?;
                    native_forms::set_field(a, id, &value)?;
                }
                Command::FindBleConnection {
                    request,
                    device,
                    profile_revision,
                } => {
                    if profile_revision != a.profile_revision.to_string() || busy(a) {
                        return Err(a
                            .language
                            .text(
                                "Профиль или подключения изменились. Повторите поиск.",
                                "The profile or connections have changed. Search again.",
                            )
                            .into());
                    }
                    a.find_ble_connection(request, device)?;
                }
                Command::SelectBleConnection {
                    request,
                    device,
                    index,
                } => {
                    if busy(a) {
                        return Err("Wait for the current operation to finish.".into());
                    }
                    a.select_ble_connection(request, &device, index)?;
                }
                Command::ApplyScene { scene, request, id } => {
                    let mut sessions = state.modern_session.borrow_mut();
                    let session = sessions.as_mut().ok_or("Нет интерфейса")?;
                    let native = a.native_lighting.is_some();
                    let previous_selection = a
                        .active_library_scene
                        .as_ref()
                        .filter(|(profile, _)| *profile == a.profile_revision)
                        .map(|(_, selection)| selection.clone());
                    let mut previous = None;
                    let ManualScene::Applied(binding) = apply_manual_scene(
                        session,
                        request,
                        id.as_deref(),
                        scene,
                        native,
                        |scene| {
                            if a.editor_dirty {
                                return Err("Примените или сбросьте параметры устройств".into());
                            }
                            previous = Some(scene_undo::apply(a, scene, native)?);
                            Ok(())
                        },
                    )?
                    else {
                        return Ok(false);
                    };
                    a.active_library_scene =
                        id.map(|id| (a.profile_revision, ActiveSceneSelection::Saved(id)));
                    let previous = previous.expect("scene applied");
                    let previous_id =
                        active_scene_id(session, &previous.scene, previous_selection.as_ref())
                            .map(str::to_owned);
                    scene_undo::Undo::record(a, session, request, "scene", previous, previous_id);
                    if let Some(request) = request {
                        let output = scene_output(a);
                        let lamp = match binding {
                            Ok(Some(binding)) => {
                                match session.alice.apply_bound(request, binding) {
                                    Ok(cancel) => {
                                        a.scene_lamp_cancel = Some(cancel);
                                        session.scene_lamp_profile = Some(a.profile_revision);
                                        Some("Применяем яркость лампы сцены…".to_owned())
                                    }
                                    Err(error) => Some(error),
                                }
                            }
                            Ok(None) => None,
                            Err(error) => Some(error),
                        };
                        send(
                            state,
                            &json!({"kind":"scene_activation","request":request,"status":"applied","output":output,"lamp":lamp}),
                        )?;
                    }
                }
                Command::Groups { pc, door } => {
                    a.set_lighting_group(Target::Pc, pc)?;
                    a.set_lighting_group(Target::Door, door)?;
                    a.sync();
                }
                Command::Page {
                    page: requested,
                    device,
                } => {
                    let (next, id) = page(&requested)?;
                    if let Some(device) = device.as_deref() {
                        let document = a.runtime.document();
                        let available = match next {
                            Page::Connections => document
                                .lighting
                                .setup
                                .devices
                                .iter()
                                .any(|output| output.id == device),
                            Page::Lcd => document.lcd.iter().any(|lcd| lcd.device == device),
                            _ => false,
                        };
                        if !available {
                            return Err("Выход недоступен для настройки подключения".into());
                        }
                    }
                    if next != a.page {
                        native_forms::guard_close(a)?;
                        a.command(id, 0)?;
                    }
                    if let Some(device) = device.as_deref() {
                        if next == Page::Lcd {
                            a.editor
                                .as_mut()
                                .ok_or("Нет параметров")?
                                .select_lcd(device)?;
                            a.refresh_editor(true);
                        } else {
                            a.select_connection_device(device)?;
                        }
                    }
                }
                Command::SelectItem { index } => {
                    if a.runtime.pending_configuration() {
                        return Err("Дождитесь применения".into());
                    }
                    let e = a.editor.as_mut().ok_or("Нет параметров")?;
                    if index >= super::super::editor::Editor::targets(&e.document, e.page).len() {
                        return Err("Объект не найден".into());
                    }
                    e.index = index;
                    a.refresh_editor(true);
                }
                Command::SelectDevice { id } => {
                    if a.runtime.pending_configuration() {
                        return Err("Дождитесь применения".into());
                    }
                    a.editor
                        .as_mut()
                        .ok_or("Нет параметров")?
                        .select_device(&id)?;
                    a.refresh_editor(true);
                }
                Command::MoveCanvasDevice {
                    device,
                    revision,
                    dx,
                    dy,
                } => edit_placement(state, a, &revision, |document| {
                    crate::app::device_setup::translate_canvas_device(document, &device, dx, dy)
                })?,
                Command::ScaleCanvasDevice {
                    device,
                    revision,
                    percent,
                } => edit_placement(state, a, &revision, |document| {
                    use crate::app::device_setup::{CanvasTransform, transform_canvas_device};
                    transform_canvas_device(
                        document,
                        &device,
                        CanvasTransform::ScalePercent(percent),
                    )
                })?,
                Command::RotateCanvasDevice {
                    device,
                    revision,
                    quarter_turns,
                } => edit_placement(state, a, &revision, |document| {
                    use crate::app::device_setup::{CanvasTransform, transform_canvas_device};
                    transform_canvas_device(
                        document,
                        &device,
                        CanvasTransform::QuarterTurns(quarter_turns),
                    )
                })?,
                Command::LcdFindSensors { device } => lcd_temperature::find(a, &device)?,
                Command::LcdBindSensor {
                    device,
                    sensor,
                    fields,
                } => {
                    lcd_temperature::bind(a, &device, &sensor, &fields)?;
                }
                Command::LcdAddTemperature {
                    device,
                    key,
                    fields,
                } => {
                    lcd_temperature::add(a, &device, &key, &fields)?;
                }
                Command::SetField {
                    key,
                    value,
                    mut fields,
                } => {
                    fields.push(EditValue { key, value });
                    stage_fields(a, &fields)?;
                }
                Command::ApplyFields {
                    fields,
                    monitor_offer,
                } => {
                    stage_fields(a, &fields)?;
                    a.editor_command_with_monitor_offer(E_APPLY, 0, monitor_offer.as_deref())?;
                }
                Command::ApplyDocument { monitor_offer } => {
                    a.editor_command_with_monitor_offer(E_APPLY, 0, monitor_offer.as_deref())?;
                }
                Command::ApplyActiveBrightness {
                    brightness,
                    expected_scene,
                    expected_id,
                    profile_revision,
                    request,
                } => {
                    let mut sessions = state.modern_session.borrow_mut();
                    let session = sessions.as_mut().ok_or("Нет интерфейса")?;
                    if !session.manual_apply.claim(request) {
                        return Ok(false);
                    }
                    let changed = a.language.text(
                        "Активная сцена изменилась. Выберите яркость заново.",
                        "The active scene changed. Set the brightness again.",
                    );
                    a.runtime.refresh();
                    if a.profile_revision.to_string() != profile_revision
                        || current_active_scene_id(a, session) != expected_id.as_deref()
                    {
                        return Err(changed.into());
                    }
                    if a.editor_dirty {
                        return Err(a
                            .language
                            .text(
                                "Примените или сбросьте параметры устройств",
                                "Apply or discard device settings first.",
                            )
                            .into());
                    }
                    let (scene, previous) = a.runtime.with(|runtime, _| {
                        let previous = runtime.project().scene.clone();
                        let scene = adjusted_active_scene(&previous, &expected_scene, brightness)
                            .ok_or(changed)?;
                        runtime.set_scene(scene.clone())?;
                        Ok((
                            scene,
                            scene_undo::Previous {
                                scene: previous,
                                applied_revision: runtime.document_revision(),
                            },
                        ))
                    })?;
                    a.active_library_scene = Some((
                        a.profile_revision,
                        ActiveSceneSelection::AppliedSnapshot {
                            id: expected_id.clone(),
                            scene,
                        },
                    ));
                    a.dirty = true;
                    a.sync();
                    scene_undo::Undo::record(
                        a,
                        session,
                        Some(request),
                        "brightness",
                        previous,
                        expected_id,
                    );
                    let output = scene_output(a);
                    send(
                        state,
                        &json!({"kind":"scene_activation","request":request,"status":"applied","output":output}),
                    )?;
                }
                Command::UndoActiveScene {
                    token,
                    expected_revision,
                    request,
                } => {
                    let mut sessions = state.modern_session.borrow_mut();
                    let session = sessions.as_mut().ok_or("Нет интерфейса")?;
                    if !session.manual_apply.claim(request) {
                        return Ok(false);
                    }
                    scene_undo::restore(a, session, &token, &expected_revision)?;
                    let output = scene_output(a);
                    send(
                        state,
                        &json!({"kind":"scene_activation","request":request,"status":"applied","output":output}),
                    )?;
                }
                Command::RevertDocument => {
                    a.editor_command(E_RESET, 0)?;
                }
                Command::RetryDocument => {
                    a.editor_command(E_RETRY, 0)?;
                }
                _ => unreachable!(),
            }
        }
    }

    Ok(true)
}

enum ManualScene {
    Duplicate,
    Applied(Result<Option<super::alice::Binding>, String>),
}

fn adjusted_active_scene(current: &Scene, expected: &Scene, brightness: u8) -> Option<Scene> {
    if current != expected || brightness > 100 {
        return None;
    }
    let mut scene = current.clone();
    scene.brightness = brightness;
    Some(scene)
}

fn apply_manual_scene(
    session: &mut Session,
    request: Option<u32>,
    id: Option<&str>,
    scene: Scene,
    native: bool,
    local_apply: impl FnOnce(Scene) -> Result<(), String>,
) -> Result<ManualScene, String> {
    if let Some(request) = request
        && !session.manual_apply.claim(request)
    {
        return Ok(ManualScene::Duplicate);
    }
    let saved = match id {
        Some(id) if request.is_some() => Some(
            session
                .catalog
                .entries
                .iter()
                .find(|entry| entry.id == id && entry.scene == scene)
                .ok_or("Сцена изменилась. Откройте её из библиотеки и примените снова.")?,
        ),
        _ => None,
    };
    local_apply(scene)?;
    let binding = match saved.filter(|_| native) {
        Some(entry) => session
            .alice_bindings
            .as_ref()
            .map(|bindings| bindings.get(entry).cloned())
            .map_err(Clone::clone),
        None => Ok(None),
    };
    Ok(ManualScene::Applied(binding))
}

fn scene_activation_request(command: Option<&Command>, raw: &str) -> Option<u32> {
    match command {
        Some(Command::ApplyScene { request, .. }) => *request,
        Some(Command::ApplyActiveBrightness { request, .. }) => Some(*request),
        Some(Command::UndoActiveScene { request, .. }) => Some(*request),
        Some(_) => None,
        None => {
            // A valid envelope can still carry an invalid scene.
            let envelope: Value = serde_json::from_str(raw).ok()?;
            if !matches!(
                envelope.get("op")?.as_str()?,
                "apply_scene" | "apply_active_brightness" | "undo_active_scene"
            ) {
                return None;
            }
            u32::try_from(envelope.get("request")?.as_u64()?).ok()
        }
    }
}

pub(super) fn maintain(state: &State) {
    let messages = match state.webview.try_borrow() {
        Ok(slot) => match slot.as_ref() {
            Some(shell) if shell.browser_failed() => return,
            Some(shell) => shell.drain(),
            None => Vec::new(),
        },
        Err(_) => return,
    };
    let timed_out = if let Ok(mut sessions) = state.modern_session.try_borrow_mut() {
        if let Some(session) = sessions.as_mut() {
            if session
                .close_request
                .as_ref()
                .is_some_and(|request| request.started.elapsed() > Duration::from_secs(2))
            {
                session.close_request = None;
                session.close_ready = None;
                true
            } else {
                false
            }
        } else {
            false
        }
    } else {
        false
    };
    if timed_out {
        let _ = send(
            state,
            &json!({"kind":"error","message":"Редактор не подтвердил сохранение черновика. Закрытие отменено; повторите попытку."}),
        );
    }
    let mut snapshot_needed = sign_in_startup::maintain(state);
    for message in messages {
        let command = serde_json::from_str::<Command>(&message);
        let request = scene_activation_request(command.as_ref().ok(), &message);
        let profile_operation = command.as_ref().ok().and_then(profile_files::operation);
        let retries_discovery = matches!(&command, Ok(Command::RetryStartupDiscovery));
        let changes_language = matches!(&command, Ok(Command::SetUiLanguage { .. }));
        let ble_search = match &command {
            Ok(Command::FindBleConnection {
                request, device, ..
            }) => Some((*request, device.clone())),
            _ => None,
        };
        let binding_save_request = match &command {
            Ok(Command::NativeAction {
                id: connections::SAVE_BINDING,
                request,
                ..
            }) => *request,
            _ => None,
        };
        let result = command
            .map_err(|e| format!("Некорректная команда интерфейса: {e}"))
            .and_then(|c| execute(state, c));
        match result {
            Ok(value) => snapshot_needed |= value,
            Err(message) => {
                snapshot_needed = true;
                let reply = if let Some(request) = request {
                    json!({"kind":"scene_activation","request":request,"status":"failed","message":message})
                } else if let Some((_, action, Some(request))) = profile_operation {
                    profile_files::rejection(action, request, &message)
                } else if let Some(request) = binding_save_request {
                    json!({"kind":"connection_binding_save_failed","request":request,"message":message})
                } else if let Some((request, device)) = ble_search {
                    json!({"kind":"ble_connection_search_failed","request":request,"device":device,"message":message})
                } else if changes_language {
                    json!({"kind":"error","code":"uiLanguage","message":message})
                } else if retries_discovery {
                    json!({"kind":"error","code":"startupDiscoveryRetry","message":message})
                } else {
                    json!({"kind":"error","message":message})
                };
                let _ = send(state, &reply);
            }
        }
    }
    retry_output::maintain(state);
    recovery_journal::maintain(state);
    argb_channels::maintain(state);
    argb_channels::save::maintain(state);
    let mut lamp_result = None;
    let mut profile_reply = None;
    if let (Ok(slot), Ok(mut sessions)) = (
        state.app.try_borrow(),
        state.modern_session.try_borrow_mut(),
    ) && let (Some(app), Some(session)) = (slot.as_ref(), sessions.as_mut())
    {
        let pending = busy(app);
        let error = app.runtime.configuration_error().map(str::to_owned);
        if app.context_revision != session.context
            || (session.pending && !pending)
            || error != session.configuration_error
        {
            snapshot_needed = true;
        }
        session.context = app.context_revision;
        session.pending = pending;
        session.configuration_error = error;
        lamp_result = session.take_scene_lamp_result(
            (app.pending_open.is_none() && !app.shutdown.active()).then_some(app.profile_revision),
        );
        if app.pending_open.is_none()
            && let Some(open) = session.pending_profile_open.take()
        {
            profile_reply =
                Some(open.finish(app.profile_revision, app.path.as_deref(), &app.status));
        }
    }
    if snapshot_needed {
        match snapshot(state) {
            Ok(value) => {
                let _ = send(state, &value);
            }
            Err(message) => {
                let _ = send(state, &json!({"kind":"error","message":message}));
            }
        }
    }
    if let Some((request, message)) = lamp_result {
        let _ = send(
            state,
            &json!({"kind":"scene_lamp","request":request,"message":message}),
        );
    }
    if let Some(reply) = profile_reply {
        let _ = send(state, &reply);
    }
    let value = (|| -> Result<Option<Value>, String> {
        let mut sessions = state
            .modern_session
            .try_borrow_mut()
            .map_err(|_| "Интерфейс занят")?;
        let Some(session) = sessions.as_mut() else {
            return Ok(None);
        };
        if session.last_send.elapsed() < Duration::from_millis(50) {
            return Ok(None);
        }
        let slot = state.app.try_borrow().map_err(|_| "Редактор занят")?;
        let Some(app) = slot.as_ref() else {
            return Ok(None);
        };
        if !app.web_mode {
            return Ok(None);
        }
        let frames = (session.last_send.elapsed().as_millis() / 50).min(1000) as u32;
        session.last_send += Duration::from_millis(u64::from(frames) * 50);
        let preview = if session.editor_preview_visible
            && let Some(renderer) = session.preview.as_mut()
        {
            let mut pixels = Vec::new();
            let mut canvas = &session.canvas;
            sync_preview_inputs(app, renderer);
            if renderer.scene().effect.uses_normalized_canvas() {
                canvas = &session.detailed_canvas;
            }
            for _ in 0..frames.clamp(1, 8) {
                pixels = renderer.step(canvas)?;
            }
            let colors = pixels.iter().map(|c| c.rrggbb()).collect::<Vec<_>>();
            Some(json!({"width":canvas.width,"height":canvas.height,"colors":colors}))
        } else {
            None
        };
        let mut value = json!({"kind":"status","state":{"scene":app.runtime.project().scene,"profileRevision":app.profile_revision.to_string(),"groups":{"pc":app.runtime.group_on(Target::Pc),"door":app.runtime.group_on(Target::Door)},"native":app.native_lighting.is_some(),"pending":busy(app),"dirty":app.dirty,"status":app.status,"detail":app.detail,"error":app.runtime.configuration_error().or_else(||app.runtime.error())}});
        value["state"]["startupStatus"] = json!(app.first_run_status_label());
        let active_id = current_active_scene_id(app, session);
        value["state"]["activeSceneId"] = json!(active_id);
        value["state"]["sceneUndo"] = scene_undo::snapshot(app, session, active_id);
        if let Some(preview) = preview {
            value["state"]["preview"] = preview;
        }
        if app.runtime.project().scene.effect.uses_audio() {
            value["state"]["audioError"] = app.runtime.read(|runtime| json!(runtime.audio_error()));
        }
        value["state"]["reactiveError"] = if app.runtime.project().scene.effect.uses_reactive() {
            app.runtime.read(|runtime| json!(runtime.reactive_error()))
        } else {
            Value::Null
        };
        value["state"]["captureAuthorized"] = json!(app.runtime.read(Runtime::capture_authorized));
        session.set_footer_preview(app, &mut value, false);
        if session.last_native_send.elapsed() >= Duration::from_millis(250) {
            session.last_native_send = Instant::now();
            value["state"]["profileFiles"] = profile_files::snapshot(app);
            value["state"]["deviceCandidates"] = json!(device_candidates(app));
            value["state"]["startupDiscoveryRetry"] = json!(app.can_retry_startup_discovery());
            value["state"]["startupEmptySearchResult"] = json!(app.startup_empty_search_result());
            if app.page == Page::Devices {
                value["state"]["startupDiscoveryUnknownController"] =
                    json!(app.startup_discovery_unknown_controller());
                value["state"]["discoveryDiagnostics"] = json!(app.startup_discovery_diagnostics());
                value["state"]["deviceActivity"] = device_activity(app);
                value["state"]["argbDevice"] = json!(argb_channels::available(app));
                value["state"]["unconfiguredArgb"] = json!(app.startup_unconfigured_argb());
            }
            if app.page == Page::Lcd {
                value["state"]["lcdTemperature"] = lcd_temperature::snapshot(app);
            }
            value["state"]["mapConnection"] = map_connection(app);
            if let Some(form) = native_forms::snapshot(app, state.language) {
                value["state"]["nativeForm"] = form;
            }
        }
        Ok(Some(value))
    })();
    if let Ok(Some(value)) = value {
        let _ = send(state, &value);
    }
    scene_files::publish(state);
}
pub(super) fn return_to_editor(state: &State) -> Result<(), String> {
    if !state.modern_enabled {
        return Err(
            "Запустите приложение без --classic-editor, чтобы открыть новый интерфейс".into(),
        );
    }
    {
        let mut slot = state.app.try_borrow_mut().map_err(|_| "Редактор занят")?;
        let a = slot.as_mut().ok_or("Нет сессии")?;
        a.guard_connections_exit()?;
        a.guard_sources_exit()?;
        if a.editor_dirty || a.runtime.pending_configuration() {
            return Err("Примените или сбросьте параметры".into());
        }
    }
    if state.webview.borrow().is_none() {
        open(state)?;
    }
    if let Some(shell) = state.webview.borrow().as_ref() {
        shell.set_visible(true)?;
        shell.focus()?;
    }
    if let Some(app) = state.app.borrow_mut().as_mut() {
        app.web_mode = true;
        app.show_page();
    }
    send(state, &snapshot(state)?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn schedule_preview_accepts_only_a_positive_correlated_request() {
        use super::Command;
        let payload = r#"{"op":"preview_schedule","request":7,"profileRevision":"12","fields":[{"id":403,"value":"09:30"}]}"#;
        let command = serde_json::from_str::<Command>(payload).unwrap();
        assert!(
            matches!(command, Command::PreviewSchedule { request, profile_revision, fields }
            if request.get() == 7 && profile_revision == "12" && fields[0].id == 403 && fields[0].value == "09:30")
        );
        assert!(
            serde_json::from_str::<Command>(&payload.replace("\"request\":7", "\"request\":0"))
                .is_err()
        );
    }

    #[test]
    fn screen_binding_offer_is_optional_and_supported_by_both_apply_paths() {
        use super::Command;
        let old = serde_json::from_str::<Command>(r#"{"op":"apply_document"}"#).unwrap();
        assert!(matches!(
            old,
            Command::ApplyDocument {
                monitor_offer: None
            }
        ));
        let request =
            serde_json::from_str::<Command>(r#"{"op":"apply_document","monitorOffer":"fixture"}"#)
                .unwrap();
        assert!(
            matches!(request, Command::ApplyDocument { monitor_offer: Some(ref offer) } if offer == "fixture")
        );
        let request = serde_json::from_str::<Command>(
            r#"{"op":"apply_fields","fields":[],"monitorOffer":"fixture"}"#,
        )
        .unwrap();
        assert!(
            matches!(request, Command::ApplyFields { fields, monitor_offer: Some(ref offer) } if fields.is_empty() && offer == "fixture")
        );
    }

    #[test]
    fn footer_preview_renders_applied_effect_and_brightness_on_a_small_canvas() {
        let canvas = preview_canvas(32, 24);
        let mut scene = crate::ui::catalog::plum_dawn().scene;
        scene.effect = crate::lighting::scene::Effect::RainbowWave;
        let rainbow = render_scene_poster(&scene, &canvas, 1.0, |_| {}).unwrap();
        let pixels = rainbow["colors"].as_array().unwrap();
        assert_eq!(pixels.len(), 32 * 24);
        assert!(pixels.iter().any(|pixel| {
            !scene
                .colors
                .iter()
                .any(|color| Some(u64::from(*color)) == pixel.as_u64())
        }));
        scene.effect = crate::lighting::scene::Effect::Breathing;
        let breathing = render_scene_poster(&scene, &canvas, 1.0, |_| {}).unwrap();
        assert_ne!(rainbow, breathing);
        scene.brightness = 0;
        let unchanged = scene.clone();
        let FooterFrames {
            applied: dark,
            full,
        } = render_footer_frames(&scene, &canvas, |_| {});
        assert_ne!(breathing, dark);
        assert!(
            dark["colors"]
                .as_array()
                .unwrap()
                .iter()
                .all(|pixel| pixel.as_u64() == Some(0))
        );
        assert_eq!(scene, unchanged);
        assert_eq!(full["width"], dark["width"]);
        assert_eq!(full["height"], dark["height"]);
        assert!(
            full["colors"]
                .as_array()
                .unwrap()
                .iter()
                .any(|pixel| pixel.as_u64().unwrap() > 0)
        );

        scene.brightness = 100;
        let full_brightness = render_footer_frames(&scene, &canvas, |_| {});
        assert_eq!(full_brightness.applied, full);
        assert_eq!(full_brightness.full, full);
    }

    #[test]
    fn manual_fusion_can_be_removed_after_rejection_and_enabled_after_binding_apply() {
        use crate::app::lighting_bindings::{Draft, Workspace};
        use crate::ui::editor::Editor;

        let (_fixture, path, _, _) = crate::app::installed::tests::fresh_profile();
        let saved = Document::load(&path).unwrap();
        let mut editor = Editor {
            document: saved.clone(),
            page: Page::Devices,
            index: 0,
        };
        let path = path.with_file_name("fusion-binding-fixture.json");
        let empty = Workspace::open(&path, &saved).unwrap();
        editor.add_device("fusion2-27-27").unwrap();
        let id = editor.selected_device_id().unwrap().to_owned();
        assert_eq!(
            json!(connections::editor_device_binding(
                &editor,
                &saved,
                Some(&empty.local)
            )),
            "draftOnly"
        );
        let enable = [EditValue {
            key: "enabled".into(),
            value: "true".into(),
        }];
        assert!(
            binding_checked_fields(&editor, &enable, &saved, Some(&empty.local), Language::Ru)
                .err()
                .unwrap()
                .contains("добавление выключенного")
        );
        editor.select_device(&id).unwrap();
        assert!(!editor.document.lighting.setup.devices[editor.index].enabled);
        let added = editor.merged(&saved).unwrap();
        empty.local.validate(&added).unwrap();
        editor.remove_device().unwrap();
        assert!(editor.select_device(&id).is_err());
        assert_eq!(editor.merged(&saved).unwrap(), saved);

        let mut editor = Editor {
            document: added.clone(),
            page: Page::Devices,
            index: 0,
        };
        editor.select_device(&id).unwrap();
        let mut workspace = Workspace::open(&path, &added).unwrap();
        let device = &added.lighting.setup.devices[editor.index];
        assert_eq!(
            json!(connections::editor_device_binding(
                &editor,
                &added,
                Some(&empty.local)
            )),
            "unbound"
        );
        assert!(
            binding_checked_fields(&editor, &enable, &added, Some(&empty.local), Language::En)
                .err()
                .unwrap()
                .contains("apply its binding")
        );
        workspace
            .assign(
                &added,
                device,
                &Draft {
                    endpoint:
                        r"\\?\hid#vid_048d&pid_5702#fixture#{4d1e55b2-f16f-11cf-88cb-001111000030}"
                            .into(),
                    ..Default::default()
                },
            )
            .unwrap();
        workspace.save(&added).unwrap();
        assert!(
            binding_checked_fields(&editor, &enable, &added, Some(&empty.local), Language::En)
                .is_err()
        );
        let applied = Workspace::open(&path, &added).unwrap();
        assert_eq!(
            json!(connections::editor_device_binding(
                &editor,
                &added,
                Some(&applied.local)
            )),
            "bound"
        );
        let enabled =
            binding_checked_fields(&editor, &enable, &added, Some(&applied.local), Language::En)
                .unwrap();
        let enabled = enabled.merged(&added).unwrap();
        assert!(enabled.lighting.setup.devices[editor.index].enabled);
        applied.local.validate(&enabled).unwrap();
    }

    #[test]
    fn deleting_a_brightness_adjusted_scene_does_not_activate_a_reused_id() {
        let path =
            std::env::temp_dir().join(format!("prismestra-active-deleted-{}", std::process::id()));
        let mut applied = crate::ui::catalog::plum_dawn().scene;
        applied.brightness = 22;
        let mut session = Session::load(&path, &applied).unwrap();
        let mut selection = Some((
            1,
            ActiveSceneSelection::AppliedSnapshot {
                id: Some("reuse".into()),
                scene: applied.clone(),
            },
        ));
        let entry = crate::ui::catalog::Entry {
            id: "reuse".into(),
            name: "Before delete".into(),
            scene: applied.clone(),
        };
        session.catalog.entries = vec![entry];
        assert_eq!(
            active_scene_id(&session, &applied, selection.as_ref().map(|(_, item)| item)),
            Some("reuse")
        );
        session.catalog.entries.clear();
        assert_eq!(
            active_scene_id(&session, &applied, selection.as_ref().map(|(_, item)| item)),
            None
        );
        detach_deleted_brightness_scene(&mut selection, "reuse");
        let mut replacement = applied.clone();
        replacement.effect = crate::lighting::scene::Effect::Breathing;
        session.catalog.entries.push(crate::ui::catalog::Entry {
            id: "reuse".into(),
            name: "After delete".into(),
            scene: replacement,
        });
        assert_eq!(
            active_scene_id(&session, &applied, selection.as_ref().map(|(_, item)| item)),
            None
        );
        assert!(
            matches!(selection, Some((1, ActiveSceneSelection::AppliedSnapshot { id: None, scene })) if scene == applied)
        );
    }

    #[test]
    fn active_library_identity_prefers_the_applied_entry_among_identical_scenes() {
        let path = std::env::temp_dir().join(format!(
            "prismestra-active-library-test-{}",
            std::process::id()
        ));
        let scene = crate::ui::catalog::plum_dawn().scene;
        let mut session = Session::load(&path, &scene).unwrap();
        let legacy = crate::ui::catalog::Entry {
            id: "current".into(),
            name: "Моя сцена".into(),
            scene: scene.clone(),
        };
        assert!(default_legacy_scene(&legacy, &session.alice_bindings));
        let renamed = crate::ui::catalog::Entry {
            name: "My edited scene".into(),
            ..legacy.clone()
        };
        assert!(!default_legacy_scene(&renamed, &session.alice_bindings));
        assert!(!default_legacy_scene(
            &legacy,
            &Err("bindings unavailable".into())
        ));
        session.catalog.entries = vec![
            legacy,
            crate::ui::catalog::Entry {
                id: "desk-a".into(),
                name: "Desk A".into(),
                scene: scene.clone(),
            },
            crate::ui::catalog::Entry {
                id: "desk-b".into(),
                name: "Desk B".into(),
                scene: scene.clone(),
            },
        ];
        assert_eq!(active_scene_id(&session, &scene, None), Some("desk-a"));
        let selection = ActiveSceneSelection::Saved("desk-b".into());
        assert_eq!(
            active_scene_id(&session, &scene, Some(&selection)),
            Some("desk-b")
        );
        let mut adjusted = adjusted_active_scene(&scene, &scene, 17).unwrap();
        assert_eq!(adjusted.brightness, 17);
        let pinned = ActiveSceneSelection::AppliedSnapshot {
            id: Some("desk-b".into()),
            scene: adjusted.clone(),
        };
        assert_eq!(
            active_scene_id(&session, &adjusted, Some(&pinned)),
            Some("desk-b")
        );
        let anonymous = ActiveSceneSelection::AppliedSnapshot {
            id: None,
            scene: scene.clone(),
        };
        assert_eq!(active_scene_id(&session, &scene, Some(&anonymous)), None);
        assert!(adjusted_active_scene(&adjusted, &scene, 10).is_none());
        assert!(adjusted_active_scene(&scene, &scene, 101).is_none());
        adjusted.brightness = scene.brightness;
        assert_eq!(adjusted, scene);
        session.catalog.entries.pop();
        assert_eq!(
            active_scene_id(&session, &scene, Some(&selection)),
            Some("desk-a")
        );
    }

    #[test]
    fn card_preview_resumes_at_the_current_slot_without_replaying_frames() {
        let path =
            std::env::temp_dir().join(format!("prismestra-card-phase-test-{}", std::process::id()));
        let scene = crate::ui::catalog::plum_dawn().scene;
        let id = "builtin:quiet-shore";
        for (high_detail, interval, pause) in [
            (true, CARD_FRAME_INTERVAL, Duration::from_millis(200)),
            (false, CARD_LEGACY_INTERVAL, Duration::from_millis(600)),
        ] {
            let mut reference = Session::load(&path, &scene).unwrap();
            let mut delayed = Session::load(&path, &scene).unwrap();
            let start = Instant::now();
            let initial = reference.card_frame(id, true, high_detail, start).unwrap();
            assert_eq!(
                delayed.card_frame(id, true, high_detail, start),
                Some(initial.clone())
            );
            let second = reference
                .card_frame(id, false, high_detail, start + interval)
                .unwrap();
            let resumed = start + pause;
            let mut latest = second.clone();
            for slot in 2.. {
                let at = start + interval * slot;
                if at > resumed {
                    break;
                }
                latest = reference.card_frame(id, false, high_detail, at).unwrap();
            }
            assert_ne!(latest, second);
            assert_eq!(
                delayed.card_frame(id, false, high_detail, resumed),
                Some(latest)
            );
            assert!(
                delayed
                    .card_frame(id, false, high_detail, resumed)
                    .is_none()
            );
            assert!(
                delayed
                    .card_frame(id, false, high_detail, resumed + Duration::from_millis(1))
                    .is_none()
            );
            assert_eq!(
                delayed.card_frame(id, true, high_detail, resumed + interval),
                Some(initial)
            );
        }
    }

    #[test]
    fn card_preview_keeps_the_next_phase_slot_after_a_late_frame() {
        let path = std::env::temp_dir().join(format!(
            "prismestra-card-phase-boundary-{}",
            std::process::id()
        ));
        let scene = crate::ui::catalog::plum_dawn().scene;
        let id = "builtin:quiet-shore";
        let mut reference = Session::load(&path, &scene).unwrap();
        let mut delayed = Session::load(&path, &scene).unwrap();
        let start = Instant::now();
        reference.card_frame(id, true, true, start).unwrap();
        delayed.card_frame(id, true, true, start).unwrap();
        for slot in 1..5 {
            reference
                .card_frame(id, false, true, start + CARD_FRAME_INTERVAL * slot)
                .unwrap();
        }
        let resumed = start + CARD_FRAME_INTERVAL * 5;
        assert_eq!(
            delayed.card_frame(id, false, true, resumed),
            reference.card_frame(id, false, true, resumed)
        );
        assert!(
            delayed
                .card_frame(id, false, true, resumed + CARD_FRAME_INTERVAL / 2)
                .is_none(),
            "the next phase slot is not due during the same timeline interval"
        );
        let next = resumed + CARD_FRAME_INTERVAL;
        assert_eq!(
            delayed.card_frame(id, false, true, next),
            reference.card_frame(id, false, true, next)
        );
        let restart = start + Duration::from_secs(2);
        let delivered = (0..=62)
            .filter(|&tick| {
                delayed
                    .card_frame(
                        id,
                        tick == 0,
                        true,
                        restart + Duration::from_millis(tick * 16),
                    )
                    .is_some()
            })
            .count();
        assert_eq!(delivered, 24);
    }

    #[test]
    fn card_preview_keeps_legacy_and_reports_dense_frames_at_win32_timer_cadence() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("prismestra-card-test-{}", std::process::id()));
        let scene = crate::ui::catalog::plum_dawn().scene;
        let start = Instant::now();
        let mut legacy = Session::load(&path, &scene).unwrap();
        let legacy_frame = legacy.card_frame("noise", true, false, start).unwrap();
        assert_eq!(legacy_frame["width"], 48);
        assert_eq!(legacy_frame["height"], 24);
        assert!(
            legacy
                .card_frame("noise", false, false, start + Duration::from_millis(124))
                .is_none()
        );
        assert!(
            legacy
                .card_frame("noise", false, false, start + Duration::from_millis(125))
                .is_some()
        );

        let mut dense = Session::load(&path, &scene).unwrap();
        let dense_frame = dense.card_frame("noise", true, true, start).unwrap();
        let dense_colors = dense_frame["colors"].as_array().unwrap();
        let legacy_colors = legacy_frame["colors"].as_array().unwrap();
        for y in 0..24 {
            for x in 0..48 {
                assert_eq!(dense_colors[y * 3 * 144 + x * 3], legacy_colors[y * 48 + x]);
            }
        }
        assert_eq!(dense_frame["width"], 144);
        assert_eq!(dense_frame["height"], 72);
        let delivered = (1..=62)
            .filter(|tick| {
                dense
                    .card_frame(
                        "noise",
                        false,
                        true,
                        start + Duration::from_millis(tick * 16),
                    )
                    .is_some()
            })
            .count()
            + 1;
        assert_eq!(delivered, 24);
        let resumed = start + Duration::from_secs(30);
        assert!(dense.card_frame("noise", false, true, resumed).is_some());
        assert!(
            dense
                .card_frame("noise", false, true, resumed + Duration::from_millis(1))
                .is_none()
        );
    }

    #[test]
    fn dense_card_poster_is_available_before_hover_and_keeps_animation_clock() {
        let path = std::env::temp_dir().join(format!(
            "prismestra-card-poster-test-{}",
            std::process::id()
        ));
        let scene = crate::ui::catalog::plum_dawn().scene;
        let mut session = Session::load(&path, &scene).unwrap();
        let measured = Instant::now();
        let noise_poster = session.card_poster("noise").unwrap();
        eprintln!(
            "dense noise poster: {} us, {} bytes JSON",
            measured.elapsed().as_micros(),
            noise_poster.to_string().len(),
        );
        let mut reference =
            crate::runtime::scene::Renderer::new(session.card_scene("noise").unwrap()).unwrap();
        let mut dense_frame = Vec::new();
        for _ in 0..8 {
            dense_frame = reference
                .step_preview(
                    &session.detailed_card_canvas,
                    1.0 / CARD_PREVIEW_SCALE as f32,
                )
                .unwrap();
        }
        let expected = dense_frame
            .into_iter()
            .map(|color| color.rrggbb())
            .collect::<Vec<_>>();
        assert_eq!(noise_poster["colors"], json!(expected));
        let poster = session.card_poster("breathing").unwrap();
        assert_eq!(poster["width"], 144);
        assert_eq!(poster["height"], 72);
        let pixels = poster["colors"].as_array().unwrap();
        assert_eq!(pixels.len(), 144 * 72);
        assert!(pixels.iter().all(|pixel| pixel.as_u64().unwrap() != 0));
        assert!(session.card_motion.is_none());
        assert!(session.card_next_frame.is_none());
        assert!(session.card_poster("unknown").is_none());
        assert!(session.card_poster("builtin:thermal-tint").is_none());
        assert!(session.card_poster("builtin:camera-motion").is_none());
        assert_eq!(
            session.card_poster("builtin:blue-hour").unwrap()["width"],
            144
        );

        let mut uninterrupted = Session::load(&path, &scene).unwrap();
        let start = Instant::now();
        let next = start + CARD_FRAME_INTERVAL;
        assert_eq!(
            session.card_frame("noise", true, true, start),
            uninterrupted.card_frame("noise", true, true, start)
        );
        assert_eq!(session.card_poster("breathing"), Some(poster));
        assert_eq!(session.card_next_frame, uninterrupted.card_next_frame);
        assert_eq!(
            session.card_frame("noise", false, true, next).unwrap(),
            uninterrupted
                .card_frame("noise", false, true, next)
                .unwrap()
        );
    }

    #[test]
    fn card_preview_render_and_serialization_sample() {
        let path = std::env::temp_dir().join(format!(
            "prismestra-card-measurement-{}",
            std::process::id()
        ));
        let mut scene = crate::ui::catalog::plum_dawn().scene;
        scene.noise.octaves = 20;
        let mut session = Session::load(&path, &scene).unwrap();
        for id in ["noise", "builtin:lightning", "builtin:audio-spectrum"] {
            let start = Instant::now();
            let mut timings = Vec::new();
            let mut maximum_bytes = 0;
            for frame in 0..24 {
                let before = Instant::now();
                let value = session
                    .card_frame(id, frame == 0, true, start + CARD_FRAME_INTERVAL * frame)
                    .unwrap();
                let reply = json!({"kind":"card_preview","id":id,"request":frame,"frame":value})
                    .to_string();
                timings.push(before.elapsed().as_micros());
                maximum_bytes = maximum_bytes.max(reply.len());
            }
            timings.sort_unstable();
            println!(
                "{id}: p50={} us, p95={} us, max={} bytes JSON",
                timings[11], timings[22], maximum_bytes
            );
            assert!(maximum_bytes < 90_000);
            session.card_next_frame = None;
        }
    }

    #[test]
    fn canvas_device_move_requires_explicit_id_revision_and_integer_delta() {
        use super::Command;
        let valid = r#"{"op":"move_canvas_device","device":"left","revision":"7","dx":-1,"dy":0}"#;
        assert!(
            matches!(serde_json::from_str::<Command>(valid).unwrap(), Command::MoveCanvasDevice {
            device, revision, dx: -1, dy: 0
        } if device == "left" && revision == "7")
        );
        for invalid in [
            valid.replace(",\"device\":\"left\"", ""),
            valid.replace(",\"revision\":\"7\"", ""),
            valid.replace("-1", "1.5"),
            valid.replace("-1", "2147483648"),
        ] {
            assert!(serde_json::from_str::<Command>(&invalid).is_err());
        }
    }

    #[test]
    fn canvas_device_preview_and_transforms_require_revision_and_typed_values() {
        use super::Command;
        let preview = r#"{"op":"preview_canvas_device","request":3,"device":"left","revision":"7","offset":0}"#;
        assert!(matches!(
            serde_json::from_str::<Command>(preview).unwrap(),
            Command::PreviewCanvasDevice {
                request: 3,
                offset: 0,
                scene: None,
                ..
            }
        ));
        let scale = r#"{"op":"scale_canvas_device","device":"left","revision":"7","percent":125}"#;
        assert!(matches!(
            serde_json::from_str::<Command>(scale).unwrap(),
            Command::ScaleCanvasDevice { percent: 125, .. }
        ));
        assert!(serde_json::from_str::<Command>(&scale.replace("125", "1.25")).is_err());
        let rotation =
            r#"{"op":"rotate_canvas_device","device":"left","revision":"7","quarter_turns":-1}"#;
        assert!(matches!(
            serde_json::from_str::<Command>(rotation).unwrap(),
            Command::RotateCanvasDevice {
                quarter_turns: -1,
                ..
            }
        ));
        for request in [preview, scale, rotation] {
            assert!(
                serde_json::from_str::<Command>(&request.replace(r#","revision":"7""#, ""))
                    .is_err()
            );
        }
    }

    #[test]
    fn temperature_fields_follow_language_without_changing_provider_values() {
        use super::super::super::editor::Field;
        let field = Field {
            key: "kind",
            label: "Тип",
            value: "sensor".into(),
            hint: "Прямое показание".into(),
            file: false,
            choices: vec![
                ("Датчик".into(), "sensor".into()),
                ("Среднее".into(), "mean".into()),
            ],
        };
        let en = editor_field(&field, Page::Temperatures, Language::En);
        let ru = editor_field(&field, Page::Temperatures, Language::Ru);
        assert_eq!(en["label"], "Type");
        assert_eq!(en["choices"][1], json!({"label":"Average","value":"mean"}));
        assert_eq!(ru["choices"][1], json!({"label":"Среднее","value":"mean"}));
        assert_eq!(en["value"], ru["value"]);
        let input = Field {
            key: "input",
            label: "Вход показаний",
            value: "Датчик CPU".into(),
            choices: vec![],
            ..field
        };
        assert_eq!(
            editor_field(&input, Page::Temperatures, Language::En)["value"],
            "Датчик CPU"
        );
        assert_eq!(
            temperature_detail(Language::En, "cpu", Some(48.5)),
            "cpu: 48.5°C · temperature source"
        );
        assert!(temperature_detail(Language::Ru, "cpu", None).contains("нет свежих"));
    }

    #[test]
    fn audio_cards_show_distinct_demo_posters_and_motion() {
        let canvas = super::preview_canvas(48, 24);
        let mut posters = Vec::new();
        for id in [
            "audio-level",
            "audio-spectrum",
            "audio-waveform",
            "audio-beat-zones",
            "audio-spectrogram",
        ] {
            let entry = crate::ui::catalog::built_in()
                .into_iter()
                .find(|entry| entry.id == format!("builtin:{id}"))
                .unwrap();
            let card = super::scene_card(&entry);
            assert_eq!(card["audioDemo"], true);
            let colors = card["preview"]["colors"].as_array().unwrap();
            assert_eq!(colors.len(), 48 * 24);
            assert!(
                colors.iter().any(|pixel| pixel.as_u64().unwrap() > 0),
                "{id}"
            );
            assert!(!posters.contains(colors), "{id}");
            posters.push(colors.clone());
            let mut renderer = crate::runtime::scene::Renderer::new(entry.scene).unwrap();
            super::feed_card_demo_audio(&mut renderer, 0, CARD_PREVIEW_FPS);
            let first = renderer.step(&canvas).unwrap();
            super::feed_card_demo_audio(&mut renderer, 1, CARD_PREVIEW_FPS);
            assert_ne!(first, renderer.step(&canvas).unwrap(), "{id}");
        }
    }
    use super::*;
    use crate::lighting::scene::Effect;

    #[test]
    fn scene_activation_request_survives_a_rejected_scene_payload() {
        let scene = crate::ui::catalog::plum_dawn().scene;
        let valid = json!({"op":"apply_scene","scene":scene,"request":42}).to_string();
        let command = serde_json::from_str::<Command>(&valid).unwrap();
        assert_eq!(scene_activation_request(Some(&command), &valid), Some(42));

        let invalid = r#"{"op":"apply_scene","scene":false,"request":42}"#;
        assert!(serde_json::from_str::<Command>(invalid).is_err());
        assert_eq!(scene_activation_request(None, invalid), Some(42));
        assert_eq!(
            scene_activation_request(None, r#"{"op":"preview_scene","request":42}"#),
            None
        );
        assert_eq!(
            scene_activation_request(None, r#"{"op":"apply_scene","request":"42"}"#),
            None
        );
    }

    #[test]
    fn saved_scene_lamp_uses_the_manual_ipc_path_once_after_local_apply() {
        use crate::ui::windows::alice::lamp_fixture;
        use std::{cell::Cell, sync::mpsc};

        let dir = std::env::temp_dir().join(format!(
            "prismestra-alice-scene-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&dir).unwrap();
        let scene = crate::ui::catalog::plum_dawn().scene;
        // Existing catalogs can contain an edited or bound original entry.
        let mut catalog = Catalog::seeded(&scene);
        catalog.entries.push(crate::ui::catalog::Entry {
            id: "current".into(),
            name: "Моя сцена".into(),
            scene: scene.clone(),
        });
        catalog.persist(&dir.join("scene-library.json")).unwrap();
        let mut editor = Session::load(&dir, &scene).unwrap();
        editor.alice.synthetic_login();
        let configure = json!({"op":"configure_scene_lamp","id":"current","selection":{
            "ticket":"fixture-ticket","lamp":1,"brightness":40,"allow_power_on":true}});
        let Command::ConfigureSceneLamp { id, selection } =
            serde_json::from_value(configure).unwrap()
        else {
            panic!("expected scene lamp configuration");
        };
        editor.configure_scene_lamp(&id, selection).unwrap();
        assert!(!default_legacy_scene(
            editor
                .catalog
                .entries
                .iter()
                .find(|entry| entry.id == "current")
                .unwrap(),
            &editor.alice_bindings
        ));
        let modal_closed = editor
            .alice
            .handle(super::super::alice::Action::Cancel)
            .unwrap();
        assert_eq!(modal_closed["ticket"], "fixture-ticket");
        let raw = std::fs::read_to_string(dir.join("alice-scene-bindings.json")).unwrap();
        assert!(!raw.contains("fixture-token") && !raw.contains("fixture-ticket"));
        assert!(
            !std::fs::read_to_string(dir.join("scene-library.json"))
                .unwrap()
                .contains("allow_power_on")
        );
        drop(editor);

        // Reloading the catalog and draft at startup cannot start a lamp operation.
        let mut editor = Session::load(&dir, &scene).unwrap();
        assert!(editor.alice.take_scene_result().is_none());
        editor.alice.synthetic_login();
        let plain = editor
            .catalog
            .entries
            .iter()
            .find(|entry| entry.id == "noise")
            .unwrap()
            .scene
            .clone();
        let local_calls = Cell::new(0);
        let local = |_: Scene| {
            local_calls.set(local_calls.get() + 1);
            Ok(())
        };
        assert!(matches!(
            apply_manual_scene(&mut editor, Some(1), Some("noise"), plain, true, local),
            Ok(ManualScene::Applied(Ok(None)))
        ));
        assert!(matches!(
            apply_manual_scene(
                &mut editor,
                Some(2),
                Some("current"),
                scene.clone(),
                false,
                local
            ),
            Ok(ManualScene::Applied(Ok(None)))
        ));
        assert!(matches!(
            apply_manual_scene(&mut editor, None, None, scene.clone(), true, local),
            Ok(ManualScene::Applied(Ok(None)))
        ));
        assert!(
            apply_manual_scene(
                &mut editor,
                Some(3),
                Some("current"),
                scene.clone(),
                true,
                |_| Err("local failure".into())
            )
            .is_err()
        );
        assert!(matches!(
            apply_manual_scene(
                &mut editor,
                Some(3),
                Some("current"),
                scene.clone(),
                true,
                |_| unreachable!()
            ),
            Ok(ManualScene::Duplicate)
        ));

        let envelope = json!({"op":"apply_scene","id":"current","scene":scene,"request":4});
        let Command::ApplyScene {
            scene: requested,
            id,
            request,
        } = serde_json::from_value(envelope).unwrap()
        else {
            panic!("expected manual apply");
        };
        let ManualScene::Applied(Ok(Some(binding))) =
            apply_manual_scene(&mut editor, request, id.as_deref(), requested, true, local)
                .unwrap()
        else {
            panic!("expected approval for current scene");
        };
        assert_eq!(local_calls.get(), 4);
        let (sender, received) = mpsc::channel();
        editor.alice.apply_bound_with(4, binding, || unreachable!(), move |path, token, body, _| {
            assert_eq!(token, "fixture-token");
                match path {
                    "/v1.0/user/info" => Ok(lamp_fixture()),
                    "/v1.0/devices/b" => Ok(json!({"status":"ok","id":"b","room":"r","state":"online",
                        "capabilities":[{"type":"devices.capabilities.on_off","state":{"value":false}},
                            {"type":"devices.capabilities.range","state":{"instance":"brightness","value":70}}]})),
                    "/v1.0/devices/actions" => {
                        sender.send(serde_json::from_slice::<Value>(body.unwrap()).unwrap()).unwrap();
                        Ok(json!({"status":"ok","devices":[{"id":"b","capabilities":[
                            {"type":"devices.capabilities.on_off","state":{"instance":"on","action_result":{"status":"DONE"}}},
                            {"type":"devices.capabilities.range","state":{"instance":"brightness","action_result":{"status":"DONE"}}}
                        ]}]}))
                    }
                    _ => panic!("unexpected lamp request: {path}"),
                }
        }).unwrap();
        let body = received.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(body["devices"].as_array().unwrap().len(), 1);
        assert_eq!(body["devices"][0]["id"], "b");
        assert_eq!(body["devices"][0]["actions"][0]["state"]["value"], true);
        assert_eq!(body["devices"][0]["actions"][1]["state"]["value"], 40);
        assert!(matches!(
            apply_manual_scene(
                &mut editor,
                Some(4),
                Some("current"),
                scene.clone(),
                true,
                |_| unreachable!()
            ),
            Ok(ManualScene::Duplicate)
        ));
        assert!(matches!(
            received.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        editor.scene_lamp_profile = Some(1);
        let lamp_reply = |editor: &mut Session| {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if let Some(result) = editor.take_scene_lamp_result(Some(1)) {
                    break result;
                }
                assert!(Instant::now() < deadline, "scene lamp reply");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let (request, message) = lamp_reply(&mut editor);
        assert_eq!(request, 4);
        assert!(message.contains("подтвердил"));
        assert!(editor.take_scene_lamp_result(Some(1)).is_none());

        let entry = editor
            .catalog
            .entries
            .iter()
            .find(|entry| entry.id == "current")
            .unwrap();
        let binding = editor
            .alice_bindings
            .as_ref()
            .unwrap()
            .get(entry)
            .unwrap()
            .clone();
        for (request, opening_profile) in [(5, true), (6, false)] {
            let (catalog_started, started) = mpsc::channel();
            let (release_catalog, catalog_reply) = mpsc::channel();
            let (next_request, issued) = mpsc::channel();
            editor
                .alice
                .apply_bound_with(
                    request,
                    binding.clone(),
                    || unreachable!(),
                    move |path, _, body, cancel| {
                        if path == "/v1.0/user/info" {
                            assert!(body.is_none());
                            catalog_started.send(false).unwrap();
                            catalog_reply.recv_timeout(Duration::from_secs(2)).unwrap();
                            catalog_started
                                .send(cancel.load(std::sync::atomic::Ordering::Acquire))
                                .unwrap();
                            Ok(lamp_fixture())
                        } else {
                            next_request.send(path.to_owned()).unwrap();
                            Err("fixture received a network request after cancellation".into())
                        }
                    },
                )
                .unwrap();
            editor.scene_lamp_profile = Some(1);
            assert!(!started.recv_timeout(Duration::from_secs(2)).unwrap());
            if opening_profile {
                assert!(editor.take_scene_lamp_result(None).is_none());
            } else {
                editor.alice.sign_out_with(|| Ok(())).unwrap();
            }
            release_catalog.send(()).unwrap();
            assert!(started.recv_timeout(Duration::from_secs(2)).unwrap());
            assert!(matches!(
                issued.recv_timeout(Duration::from_secs(2)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ));
            let deadline = Instant::now() + Duration::from_secs(2);
            while editor
                .alice
                .handle(super::super::alice::Action::Status)
                .unwrap()["busy"]
                == true
            {
                assert!(Instant::now() < deadline, "cancelled worker must finish");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(editor.take_scene_lamp_result(Some(2)).is_none());
        }
        assert_eq!(
            editor
                .alice
                .handle(super::super::alice::Action::Status)
                .unwrap()["needsLogin"],
            true
        );

        for (request, saved) in [(5, None), (6, Some("1:fixture-token".to_owned()))] {
            let ManualScene::Applied(Ok(Some(binding))) = apply_manual_scene(
                &mut editor,
                Some(request),
                Some("current"),
                scene.clone(),
                true,
                local,
            )
            .unwrap() else {
                panic!("expected local apply with a saved lamp binding");
            };
            editor
                .alice
                .apply_bound_with(
                    request,
                    binding,
                    move || Ok(saved),
                    |_, _, _, _| panic!("missing or expired access must not contact Yandex"),
                )
                .unwrap();
            editor.scene_lamp_profile = Some(1);
            let (result_request, message) = lamp_reply(&mut editor);
            assert_eq!(result_request, request);
            assert!(message.to_lowercase().contains("войдите через яндекс id"));
        }
        assert_eq!(
            local_calls.get(),
            6,
            "local RGB still applies without Alice access"
        );
        let mut edited = scene.clone();
        edited.brightness = 32;
        editor
            .catalog
            .save_entry(
                &editor.catalog_path,
                Some("current"),
                "Моя сцена".into(),
                edited.clone(),
            )
            .unwrap();
        assert!(
            apply_manual_scene(
                &mut editor,
                Some(7),
                Some("current"),
                scene.clone(),
                true,
                |_| unreachable!()
            )
            .is_err()
        );
        assert!(matches!(
            apply_manual_scene(
                &mut editor,
                Some(8),
                Some("current"),
                edited.clone(),
                true,
                local
            ),
            Ok(ManualScene::Applied(Ok(None)))
        ));
        let entry = editor
            .catalog
            .entries
            .iter()
            .find(|entry| entry.id == "current")
            .unwrap();
        assert!(matches!(
            editor.alice_bindings.as_ref().unwrap().lookup(entry),
            Some((_, false))
        ));
        editor.alice = Default::default();
        editor.configure_scene_lamp("current", None).unwrap();
        assert_eq!(
            editor
                .alice
                .handle(super::super::alice::Action::Status)
                .unwrap()["busy"],
            false
        );
        let mut editor = Session::load(&dir, &scene).unwrap();
        assert!(matches!(
            apply_manual_scene(&mut editor, Some(1), Some("current"), edited, true, local),
            Ok(ManualScene::Applied(Ok(None)))
        ));
        std::fs::remove_file(dir.join("alice-scene-bindings.json")).unwrap();
        std::fs::remove_file(dir.join("scene-library.json")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn only_interactive_close_can_offer_to_discard_fields() {
        assert_eq!(needs_discard_confirmation(false, false, false), Ok(false));
        assert_eq!(needs_discard_confirmation(false, false, true), Ok(false));
        assert_eq!(needs_discard_confirmation(false, true, true), Ok(true));
        assert!(needs_discard_confirmation(false, true, false).is_err());
        assert!(needs_discard_confirmation(true, false, true).is_err());
    }

    #[test]
    fn procedural_card_uses_a_dense_canvas_and_preserves_scene_settings() {
        let mut entry = crate::ui::catalog::plum_dawn();
        entry.scene.effect = Effect::PrismLattice;
        let card = scene_card(&entry);
        assert_eq!(card["preview"]["width"], 48);
        assert_eq!(card["preview"]["height"], 24);
        assert_eq!(card["preview"]["colors"].as_array().unwrap().len(), 48 * 24);
        assert_eq!(card["scene"], serde_json::to_value(&entry.scene).unwrap());
    }

    #[test]
    fn slow_breathing_card_shows_its_lit_phase_without_changing_scene_settings() {
        let mut entry = crate::ui::catalog::plum_dawn();
        entry.scene.effect = Effect::Breathing;
        entry.scene.speed = 10;
        entry.scene.fps = 144;
        entry.scene.colors = vec![0x526681];
        let saved = serde_json::to_value(&entry.scene).unwrap();
        let card = scene_card(&entry);
        let colors = card["preview"]["colors"].as_array().unwrap();
        assert_eq!(colors.len(), 24 * 12);
        assert!(colors.iter().all(|color| color.as_u64().unwrap() != 0));
        assert_eq!(card["scene"], saved);

        entry.scene.brightness = 0;
        assert!(
            scene_card(&entry)["preview"]["colors"]
                .as_array()
                .unwrap()
                .iter()
                .all(|color| color.as_u64().unwrap() == 0)
        );
    }
}
