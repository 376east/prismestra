//! One shared animation state for all canvas points; native step math lives in lighting.
mod procedural;
mod reactive_audio;
mod reactive_context;
mod reactive_events;
use crate::{
    capture::audio_features::AudioFeatures,
    devices::Canvas,
    lighting::{
        color::Rgb,
        patterns::{Breathing, NoiseColors, NoiseMap, Playback, RainbowWave},
        scene::Effect,
        simplex::Fractal,
    },
};
pub use reactive_context::Input as ContextInput;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoiseSettings {
    pub frequency: f32,
    pub amplitude: f32,
    pub lacunarity: f32,
    pub persistence: f32,
    pub octaves: u8,
    pub motion: u8,
    pub motion_speed: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoisePalette {
    Custom,
    Rainbow,
    InverseRainbow,
}
impl NoiseSettings {
    fn fractal(&self) -> Fractal {
        Fractal {
            frequency: self.frequency,
            amplitude: self.amplitude,
            lacunarity: self.lacunarity,
            persistence: self.persistence,
            octaves: self.octaves,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceLook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<Effect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<u32>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub effect: Effect,
    /// Portable RRGGBB values, independent of OpenRGB's low-byte red encoding.
    pub colors: Vec<u32>,
    pub brightness: u8,
    /// Native effect speed, preserving imported values without a percentage round trip.
    pub speed: i32,
    pub fps: u32,
    pub temperature: i32,
    pub tint: i32,
    pub noise: NoiseSettings,
    pub noise_palette: NoisePalette,
    pub rainbow_width: i32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub device_looks: BTreeMap<String, DeviceLook>,
}

impl Scene {
    /// Import only the supported native NoiseMap subset, without retaining any
    /// controller identities or changing native speed through percentage controls.
    pub fn from_native_noise(pattern: &serde_json::Value) -> Result<Self, String> {
        use serde_json::Value;
        crate::lighting::profile::safe_pattern(pattern)?;
        if pattern["EffectClassName"] != "NoiseMap"
            || pattern["RandomColors"].as_bool().unwrap_or(false)
            || pattern["AllowOnlyFirst"].as_bool().unwrap_or(false)
        {
            return Err("Unsupported native scene behavior".into());
        }
        let int = |v: &Value, key: &str| {
            v[key]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| format!("Missing/invalid native scene {key}"))
        };
        let custom = &pattern["CustomSettings"];
        let float = |key: &str| {
            custom[key]
                .as_f64()
                .map(|v| v as f32)
                .ok_or_else(|| format!("Missing native noise {key}"))
        };
        let colors = custom["colors"]
            .as_array()
            .ok_or("Missing native noise palette")?
            .iter()
            .map(|v| {
                v.as_u64()
                    .filter(|v| *v <= 0xffffff)
                    .map(|v| Rgb::from_native(v as u32).rrggbb())
                    .ok_or_else(|| "Invalid native palette color".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let to_u8 = |v: i32| {
            u8::try_from(v).map_err(|_| "Native scene value outside byte range".to_owned())
        };
        let scene = Self {
            effect: Effect::NoiseMap,
            colors,
            brightness: to_u8(int(pattern, "Brightness")?)?,
            speed: int(pattern, "Speed")?,
            fps: u32::try_from(int(pattern, "FPS")?).map_err(|_| "Invalid native FPS")?,
            temperature: int(pattern, "Temperature")?,
            tint: int(pattern, "Tint")?,
            noise: NoiseSettings {
                frequency: float("frequency")?,
                amplitude: float("amplitude")?,
                lacunarity: float("lacunarity")?,
                persistence: float("persistence")?,
                octaves: to_u8(int(custom, "octaves")?)?,
                motion: to_u8(int(custom, "motion")?)?,
                motion_speed: to_u8(int(custom, "motion_speed")?)?,
            },
            noise_palette: match int(custom, "colors_choice")? {
                0 => NoisePalette::Rainbow,
                1 => NoisePalette::InverseRainbow,
                2 => NoisePalette::Custom,
                _ => return Err("Unknown native noise color mode".into()),
            },
            rainbow_width: int(pattern, "Slider2Val")?,
            device_looks: BTreeMap::new(),
        };
        scene.validate()?;
        Ok(scene)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.device_looks.len() > crate::devices::MAX_DEVICES
            || self.device_looks.iter().any(|(id, look)| {
                !crate::devices::identifier(id)
                    || (look.effect.is_none() && look.colors.is_none())
                    || look
                        .effect
                        .is_some_and(|effect| !effect.supports_device_look())
                    || look.colors.as_ref().is_some_and(|colors| {
                        colors.is_empty()
                            || colors.len() > 8
                            || colors.iter().any(|&color| color > 0xffffff)
                    })
            })
        {
            return Err("Invalid scene appearance for a logical device".into());
        }

        let (lo, hi) = self.effect.limits();
        if !(lo..=hi).contains(&self.speed)
            || !(1..=144).contains(&self.fps)
            || self.brightness > 100
            || self.colors.is_empty()
            || self.colors.len() > 8
            || self.colors.iter().any(|c| *c > 0xffffff)
            || !(1..=50).contains(&self.rainbow_width)
        {
            return Err("Invalid scene settings".into());
        }
        Rgb::default()
            .adjusted(self.brightness as f32 / 100., self.temperature, self.tint)
            .map_err(str::to_owned)?;
        NoiseMap::new(
            self.noise.fractal(),
            self.noise.motion,
            self.noise.motion_speed,
            NoiseColors::from_palette(&self.palette()).map_err(str::to_owned)?,
        )
        .map_err(str::to_owned)?;
        Ok(())
    }
    fn palette(&self) -> Vec<Rgb> {
        self.colors.iter().map(|c| Rgb::from_rrggbb(*c)).collect()
    }
    fn noise_colors(&self) -> Result<NoiseColors, String> {
        match self.noise_palette {
            NoisePalette::Custom => {
                NoiseColors::from_palette(&self.palette()).map_err(str::to_owned)
            }
            NoisePalette::Rainbow => Ok(NoiseColors::Rainbow),
            NoisePalette::InverseRainbow => Ok(NoiseColors::InverseRainbow),
        }
    }
    fn resolve_look(&self, look: &DeviceLook) -> Result<Self, String> {
        let mut scene = self.clone();
        if let Some(effect) = look.effect.filter(|&effect| effect != self.effect) {
            let percent = self.effect.normalized_speed(self.speed)?;
            scene.speed = effect.native_speed(percent)?;
            scene.effect = effect;
        }
        if let Some(colors) = &look.colors {
            scene.colors.clone_from(colors);
            scene.noise_palette = NoisePalette::Custom;
        }
        Ok(scene)
    }

    fn playback(&self) -> Playback {
        Playback {
            speed: self.speed,
            fps: self.fps,
            brightness: self.brightness as f32 / 100.,
            temperature: self.temperature,
            tint: self.tint,
        }
    }
}

fn shade(
    palette: &[Rgb],
    playback: Playback,
    position: f64,
    intensity: f64,
) -> Result<Rgb, String> {
    let index = position.clamp(0.0, 1.0) * (palette.len() - 1) as f64;
    let left = palette[index.floor() as usize];
    let right = palette[index.ceil() as usize];
    let mix =
        |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * index.fract()).round() as u8;
    Rgb::new(
        mix(left.r, right.r),
        mix(left.g, right.g),
        mix(left.b, right.b),
    )
    .adjusted(
        playback.brightness * intensity.clamp(0.0, 1.0) as f32,
        playback.temperature,
        playback.tint,
    )
    .map_err(str::to_owned)
}
// One state per host, not per LED: retain its inline palette LUT without another allocation.
#[allow(clippy::large_enum_variant)]
enum State {
    Noise(NoiseMap),
    Breathing(Breathing),
    Rainbow(RainbowWave),
    Procedural(f64),
    Audio(Box<reactive_audio::State>),
    Context(f64, ContextInput),
    Events {
        phase: f64,
        input: crate::capture::reactive::Snapshot,
        now: u64,
    },
}
pub struct Renderer {
    scene: Scene,
    state: State,
    device_renderers: BTreeMap<String, Renderer>,
}
impl Renderer {
    pub fn new(scene: Scene) -> Result<Self, String> {
        scene.validate()?;
        let state = match scene.effect {
            Effect::NoiseMap => State::Noise(
                NoiseMap::new(
                    scene.noise.fractal(),
                    scene.noise.motion,
                    scene.noise.motion_speed,
                    scene.noise_colors()?,
                )
                .map_err(str::to_owned)?,
            ),
            Effect::Breathing => State::Breathing(Breathing::default()),
            Effect::RainbowWave => State::Rainbow(RainbowWave::default()),
            effect if effect.uses_audio() => State::Audio(Box::default()),
            effect if effect.uses_context() => State::Context(0.0, ContextInput::default()),
            effect if effect.uses_reactive() => State::Events {
                phase: 0.0,
                input: Default::default(),
                now: 0,
            },
            _ => State::Procedural(0.0),
        };
        let device_renderers = Self::configure_devices(&scene, BTreeMap::new())?;
        Ok(Self {
            scene,
            state,
            device_renderers,
        })
    }

    fn configure_devices(
        scene: &Scene,
        mut previous: BTreeMap<String, Renderer>,
    ) -> Result<BTreeMap<String, Renderer>, String> {
        if scene.device_looks.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut base = scene.clone();
        base.device_looks.clear();
        scene
            .device_looks
            .iter()
            .map(|(id, look)| {
                let resolved = base.resolve_look(look)?;
                let renderer = if let Some(mut renderer) = previous.remove(id) {
                    renderer.configure(resolved)?;
                    renderer
                } else {
                    Self::new(resolved)?
                };
                Ok((id.clone(), renderer))
            })
            .collect()
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    pub fn set_audio(&mut self, frame: Option<(u64, AudioFeatures)>) {
        if let State::Audio(audio) = &mut self.state {
            audio.set_frame(frame);
        }
        for renderer in self.device_renderers.values_mut() {
            renderer.set_audio(frame);
        }
    }
    pub fn set_context(&mut self, input: ContextInput) {
        if let State::Context(_, current) = &mut self.state {
            *current = input;
        }
        for renderer in self.device_renderers.values_mut() {
            renderer.set_context(input);
        }
    }
    pub fn set_reactive(&mut self, sample: crate::capture::reactive::Snapshot, now_us: u64) {
        for renderer in self.device_renderers.values_mut() {
            if renderer.scene.effect.uses_reactive() {
                renderer.set_reactive(sample.clone(), now_us);
            }
        }
        if let State::Events { input, now, .. } = &mut self.state {
            *input = sample;
            *now = now_us;
        }
    }

    pub(super) fn set_reactive_time(&mut self, now_us: u64) {
        if let State::Events { now, .. } = &mut self.state {
            *now = now_us;
        }
        for renderer in self.device_renderers.values_mut() {
            renderer.set_reactive_time(now_us);
        }
    }
    /// Palette/speed/brightness edits retain progress; structural noise/effect changes restart it.
    pub fn configure(&mut self, scene: Scene) -> Result<(), String> {
        scene.validate()?;
        if scene.effect != self.scene.effect || scene.noise != self.scene.noise {
            *self = Self::new(scene)?;
        } else {
            if (scene.colors != self.scene.colors
                || scene.noise_palette != self.scene.noise_palette)
                && let State::Noise(noise) = &mut self.state
            {
                noise.colors = scene.noise_colors()?;
            }
            self.device_renderers =
                Self::configure_devices(&scene, std::mem::take(&mut self.device_renderers))?;
            self.scene = scene;
        }
        Ok(())
    }
    pub fn step(&mut self, canvas: &Canvas) -> Result<Vec<Rgb>, String> {
        self.step_preview(canvas, 1.0)
    }

    pub(crate) fn step_preview(
        &mut self,
        canvas: &Canvas,
        coordinate_scale: f32,
    ) -> Result<Vec<Rgb>, String> {
        self.step_preview_after_skips(canvas, coordinate_scale, 0)
    }

    pub(crate) fn step_preview_after_skips(
        &mut self,
        canvas: &Canvas,
        coordinate_scale: f32,
        skipped: u64,
    ) -> Result<Vec<Rgb>, String> {
        if canvas.points.len() > crate::devices::MAX_POINTS {
            return Err("Invalid render canvas".into());
        }
        self.step_scaled(canvas, skipped, coordinate_scale)
    }

    pub(super) fn step_after_skips(
        &mut self,
        canvas: &Canvas,
        skipped: u64,
    ) -> Result<Vec<Rgb>, String> {
        self.step_scaled(canvas, skipped, 1.0)
    }

    fn step_scaled(
        &mut self,
        canvas: &Canvas,
        skipped: u64,
        coordinate_scale: f32,
    ) -> Result<Vec<Rgb>, String> {
        if canvas.width == 0
            || canvas.height == 0
            // The host can append one shared perimeter to a validated canvas.
            || canvas.points.len() > crate::devices::MAX_POINTS + 4 * (crate::devices::MAX_AXIS as usize - 1)
            || canvas
                .points
                .iter()
                .any(|p| p.x >= canvas.width || p.y >= canvas.height)
        {
            return Err("Invalid render canvas".into());
        }
        let mut colors = self.render_base(canvas, skipped, coordinate_scale)?;
        if self.device_renderers.is_empty() {
            return Ok(colors);
        }

        let mut assigned = BTreeMap::<&str, (Vec<usize>, Vec<crate::devices::Point>)>::new();
        for (index, point) in canvas.points.iter().enumerate() {
            if self.device_renderers.contains_key(&point.device) {
                let (indices, points) = assigned.entry(&point.device).or_default();
                indices.push(index);
                points.push(point.clone());
            }
        }
        for (id, (indices, points)) in assigned {
            let local = Canvas {
                width: canvas.width,
                height: canvas.height,
                points,
            };
            let renderer = self
                .device_renderers
                .get_mut(id)
                .expect("known device renderer");
            let rendered = renderer.render_base(&local, skipped, coordinate_scale)?;
            for (index, color) in indices.into_iter().zip(rendered) {
                colors[index] = color;
            }
        }
        Ok(colors)
    }

    fn render_base(
        &mut self,
        canvas: &Canvas,
        skipped: u64,
        coordinate_scale: f32,
    ) -> Result<Vec<Rgb>, String> {
        let p = self.scene.playback();
        match &mut self.state {
            State::Noise(noise) => noise
                .step_scaled(
                    p,
                    &canvas.points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>(),
                    coordinate_scale,
                )
                .map_err(str::to_owned),
            State::Breathing(breathing) => {
                let color = breathing
                    .step(p, &self.scene.palette())
                    .map_err(str::to_owned)?;
                Ok(vec![color; canvas.points.len()])
            }
            State::Rainbow(rainbow) => {
                rainbow.advance_frames(p, skipped);
                let columns = rainbow
                    .step_scaled(
                        p,
                        self.scene.rainbow_width,
                        canvas.width as usize,
                        false,
                        false,
                        coordinate_scale,
                    )
                    .map_err(str::to_owned)?;
                Ok(canvas
                    .points
                    .iter()
                    .map(|point| columns[point.x as usize])
                    .collect())
            }
            State::Procedural(phase) => {
                let cycles_per_second = f64::from(self.scene.speed) / 160.0;
                let step = cycles_per_second / f64::from(self.scene.fps);
                *phase = (*phase + step * (skipped as f64 + 1.0)).rem_euclid(1.0);
                procedural::frame(&self.scene, canvas, *phase)
            }
            State::Audio(audio) => audio.render(&self.scene, canvas),
            State::Context(phase, input) => {
                let step = f64::from(self.scene.speed) / (160.0 * f64::from(self.scene.fps));
                *phase = (*phase + step * (skipped as f64 + 1.0)).rem_euclid(1.0);
                reactive_context::render(&self.scene, canvas, *phase, *input)
            }
            State::Events { phase, input, now } => {
                let step = f64::from(self.scene.speed) / (160.0 * f64::from(self.scene.fps));
                *phase = (*phase + step * (skipped as f64 + 1.0)).rem_euclid(1.0);
                reactive_events::render(&self.scene, canvas, input, *now, *phase)
            }
        }
    }
}
#[cfg(test)]
pub(crate) fn example() -> Scene {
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
            amplitude: 1.,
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::Point;

    #[test]
    fn device_look_keeps_other_points_on_their_existing_animation() {
        let canvas = Canvas {
            width: 20,
            height: 20,
            points: ["a", "b"]
                .into_iter()
                .map(|device| Point {
                    device: device.into(),
                    led: 0,
                    x: 2,
                    y: 3,
                })
                .collect(),
        };
        let mut scene = example();
        let mut baseline = Renderer::new(scene.clone()).unwrap();
        let mut edited = Renderer::new(scene.clone()).unwrap();
        for _ in 0..4 {
            assert_eq!(
                edited.step(&canvas).unwrap(),
                baseline.step(&canvas).unwrap()
            );
        }

        scene.device_looks.insert(
            "a".into(),
            DeviceLook {
                effect: Some(Effect::ColorCycle),
                colors: Some(vec![0]),
            },
        );
        edited.configure(scene.clone()).unwrap();
        let mut changed = false;
        for _ in 0..5 {
            let original = baseline.step(&canvas).unwrap();
            let frame = edited.step(&canvas).unwrap();
            assert_eq!(frame[1], original[1]);
            assert_eq!(frame[0].rrggbb(), 0);
            changed |= frame[0] != original[0];
        }
        assert!(changed);

        scene.device_looks.clear();
        edited.configure(scene).unwrap();
        assert_eq!(
            edited.step(&canvas).unwrap(),
            baseline.step(&canvas).unwrap()
        );
    }

    #[test]
    fn device_look_rejects_invalid_keys_palettes_and_local_capture() {
        for (id, effect, colors) in [
            ("bad id", Some(Effect::Breathing), None),
            ("a", None, None),
            ("a", None, Some(vec![])),
            ("a", None, Some(vec![0; 9])),
            ("a", None, Some(vec![0x1000000])),
            ("a", Some(Effect::AudioLevel), None),
            ("a", Some(Effect::ThermalTint), None),
        ] {
            let mut scene = example();
            scene
                .device_looks
                .insert(id.into(), DeviceLook { effect, colors });
            assert!(Renderer::new(scene).is_err());
        }

        let mut scene = example();
        scene.effect = Effect::AudioLevel;
        scene.device_looks.insert(
            "a".into(),
            DeviceLook {
                effect: None,
                colors: Some(vec![0x123456]),
            },
        );
        assert!(Renderer::new(scene).is_ok());
    }

    #[test]
    fn one_state_shared_positions_and_invalid_edit_preserves_progress() {
        let canvas = Canvas {
            width: 20,
            height: 20,
            points: vec![
                Point {
                    device: "a".into(),
                    led: 0,
                    x: 2,
                    y: 3,
                },
                Point {
                    device: "b".into(),
                    led: 0,
                    x: 2,
                    y: 3,
                },
            ],
        };
        let mut a = Renderer::new(example()).unwrap();
        let mut b = Renderer::new(example()).unwrap();
        assert_eq!(a.step(&canvas).unwrap(), b.step(&canvas).unwrap());
        let mut invalid = example();
        invalid.noise.frequency = f32::NAN;
        assert!(a.configure(invalid).is_err());
        let frame = a.step(&canvas).unwrap();
        assert_eq!(frame, b.step(&canvas).unwrap());
        assert_eq!(frame[0], frame[1]);
    }
}
