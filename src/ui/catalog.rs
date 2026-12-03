//! Named native scenes. This catalog never contains bindings or credentials.
pub(crate) mod draft;
#[cfg(any(windows, test))]
mod library;
#[cfg(windows)]
pub(crate) use library::{built_in, first_light_scene};

use crate::{
    lighting::scene::Effect,
    runtime::scene::{NoisePalette, NoiseSettings, Scene},
    storage,
};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::Path};

const MAX_BYTES: usize = 256 * 1024;
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub scene: Scene,
}
/// A library template, outside the ID namespace of saved user scenes.
pub fn plum_dawn() -> Entry {
    Entry {
        id: "builtin:plum-dawn".into(),
        name: "Сливовый рассвет".into(),
        scene: Scene {
            effect: Effect::NoiseMap,
            colors: vec![0x243467, 0x7452a4, 0xcc9dd5, 0xfdb87d],
            brightness: 72,
            speed: 24,
            fps: 25,
            temperature: 0,
            tint: 0,
            noise: NoiseSettings {
                frequency: 0.039,
                amplitude: 1.0,
                lacunarity: 0.78,
                persistence: 0.5,
                octaves: 2,
                motion: 2,
                motion_speed: 2,
            },
            noise_palette: NoisePalette::Custom,
            rainbow_width: 10,
            device_looks: Default::default(),
        },
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    version: u32,
    pub entries: Vec<Entry>,
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && name.chars().count() <= 128
        && !name.chars().any(char::is_control)
}
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
impl Catalog {
    pub fn seeded(current: &Scene) -> Self {
        let mut entries = Vec::new();
        for (id, name, effect) in [
            ("noise", "Мягкий свет", Effect::NoiseMap),
            ("breathing", "Дыхание", Effect::Breathing),
            ("rainbow", "Радуга", Effect::RainbowWave),
        ] {
            let mut scene = current.clone();
            scene.effect = effect;
            let (lo, hi) = effect.limits();
            scene.speed = scene.speed.clamp(lo, hi);
            entries.push(Entry {
                id: id.into(),
                name: name.into(),
                scene,
            });
        }
        Self {
            version: 1,
            entries,
        }
    }
    fn validate(&self) -> Result<(), String> {
        if self.version != 1 || self.entries.len() > 100 {
            return Err("Некорректная библиотека сцен".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        for entry in &self.entries {
            if !valid_name(&entry.name) || !valid_id(&entry.id) || !ids.insert(&entry.id) {
                return Err("Некорректное имя или идентификатор сцены".into());
            }
            entry.scene.validate()?;
        }
        Ok(())
    }
    pub fn load(path: &Path, current: &Scene) -> Result<Self, String> {
        Ok(Self::load_saved(path)?.unwrap_or_else(|| Self::seeded(current)))
    }

    pub(crate) fn load_saved(path: &Path) -> Result<Option<Self>, String> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES as u64 {
            return Err("Библиотека сцен слишком большая".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let catalog: Self = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Не удалось прочитать библиотеку сцен: {e}"))?;
        catalog.validate()?;
        Ok(Some(catalog))
    }
    pub fn save_entry(
        &mut self,
        path: &Path,
        id: Option<&str>,
        name: String,
        scene: Scene,
    ) -> Result<String, String> {
        if !valid_name(&name) {
            return Err("Введите название от 1 до 128 символов без управляющих знаков".into());
        }
        scene.validate()?;
        let mut next = self.clone();
        let id = if let Some(id) = id {
            let entry = next
                .entries
                .iter_mut()
                .find(|e| e.id == id)
                .ok_or("Сцена не найдена")?;
            entry.name = name;
            entry.scene = scene;
            id.to_owned()
        } else {
            if next.entries.len() >= 100 {
                return Err("В библиотеке может быть до 100 сцен".into());
            }
            let mut n = 1;
            while next.entries.iter().any(|e| e.id == format!("scene-{n}")) {
                n += 1;
            }
            let id = format!("scene-{n}");
            next.entries.push(Entry {
                id: id.clone(),
                name,
                scene,
            });
            id
        };
        next.persist(path)?;
        *self = next;
        Ok(id)
    }
    pub fn remove(&mut self, path: &Path, id: &str) -> Result<(), String> {
        let mut next = self.clone();
        let index = next
            .entries
            .iter()
            .position(|e| e.id == id)
            .ok_or("Сцена не найдена")?;
        next.entries.remove(index);
        next.persist(path)?;
        *self = next;
        Ok(())
    }
    pub(crate) fn persist(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        storage::atomic_write(path, &bytes, MAX_BYTES).map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_device_look_round_trips_without_rewriting_the_original_scene() {
        use crate::{lighting::scene::Effect, runtime::scene::DeviceLook};
        let base = plum_dawn().scene;
        let legacy = serde_json::to_value(&base).unwrap();
        assert!(legacy.get("device_looks").is_none());
        assert_eq!(serde_json::from_value::<Scene>(legacy).unwrap(), base);
        let mut changed = base.clone();
        changed.device_looks.insert(
            "board-a".into(),
            DeviceLook {
                effect: Some(Effect::Breathing),
                colors: Some(vec![0x123456]),
            },
        );
        let path = std::env::temp_dir().join(format!(
            "prismestra-device-look-{}-{}.json",
            std::process::id(),
            crate::clock::monotonic_us(),
        ));
        let mut catalog = Catalog::seeded(&base);
        let original = catalog.entries.clone();
        let id = catalog
            .save_entry(&path, None, "Device look".into(), changed.clone())
            .unwrap();
        let reopened = Catalog::load_saved(&path).unwrap().unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            reopened
                .entries
                .iter()
                .find(|entry| entry.id == id)
                .unwrap()
                .scene,
            changed
        );
        for entry in original {
            assert!(reopened.entries.iter().find(|saved| saved.id == entry.id) == Some(&entry));
        }
        assert!(base.device_looks.is_empty());
    }

    #[test]
    fn fresh_catalog_has_no_current_placeholder() {
        let scene = plum_dawn().scene;
        assert_eq!(
            Catalog::seeded(&scene)
                .entries
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["noise", "breathing", "rainbow"]
        );
    }

    #[test]
    fn plum_dawn_is_a_valid_template_with_stable_previews() {
        use crate::devices::{Canvas, Point};
        use crate::lighting::color::Rgb;
        use crate::runtime::scene::Renderer;

        let preset = plum_dawn();
        assert!(valid_name(&preset.name));
        assert!(
            !valid_id(&preset.id),
            "template IDs cannot enter the user catalog"
        );
        assert!(
            !Catalog::seeded(&preset.scene)
                .entries
                .iter()
                .any(|entry| entry.id == preset.id)
        );
        preset.scene.validate().unwrap();

        let luma = |color: Rgb| {
            (54 * u16::from(color.r) + 183 * u16::from(color.g) + 19 * u16::from(color.b)) / 256
        };
        for (width, height, strip_leds) in [(24, 12, 16), (72, 48, 30), (96, 48, 72)] {
            let mut points: Vec<_> = (0..5)
                .flat_map(|row| {
                    (0..8).map(move |col| Point {
                        device: "pc".into(),
                        led: (8 * row + col) as usize,
                        x: 1 + col * (width - 3) / 7,
                        y: 1 + row * (height * 2 / 3 - 2) / 4,
                    })
                })
                .collect();
            points.extend((0..strip_leds).map(|led| Point {
                device: "strip".into(),
                led,
                x: (width - 1) * led as u32 / (strip_leds as u32 - 1),
                y: height - 2,
            }));
            let canvas = Canvas {
                width,
                height,
                points,
            };
            let mut reference = Vec::new();

            for fps in [preset.scene.fps, 20, 50] {
                let scene = Scene {
                    fps,
                    ..preset.scene.clone()
                };
                let mut renderer = Renderer::new(scene).unwrap();
                let mut samples = Vec::new();
                let mut previous: Option<Vec<Rgb>> = None;
                let mut pc_luma = (255, 0);
                let mut strip_luma = pc_luma;

                for frame_index in 0..=8 * fps / 5 {
                    let frame = renderer.step(&canvas).unwrap();
                    assert_eq!(frame.len(), 40 + strip_leds);
                    for (index, &color) in frame.iter().enumerate() {
                        let bounds = if index < 40 {
                            &mut pc_luma
                        } else {
                            &mut strip_luma
                        };
                        bounds.0 = bounds.0.min(luma(color));
                        bounds.1 = bounds.1.max(luma(color));
                    }
                    if let Some(previous) = &previous {
                        assert!(frame.iter().zip(previous).all(|(a, b)| {
                            [a.r.abs_diff(b.r), a.g.abs_diff(b.g), a.b.abs_diff(b.b)]
                                .into_iter()
                                .all(|delta| delta <= 10)
                        }));
                    }
                    if [0, 4 * fps / 5, 8 * fps / 5].contains(&frame_index) {
                        samples.push(frame.clone());
                    }
                    previous = Some(frame);
                }

                assert!(pc_luma.1 - pc_luma.0 >= 40 && strip_luma.1 - strip_luma.0 >= 40);
                assert_ne!(samples[0][..40], samples[2][..40]);
                assert_ne!(samples[0][40..], samples[2][40..]);
                if reference.is_empty() {
                    reference = samples;
                } else {
                    assert_eq!(samples, reference, "{width}x{height} at {fps} fps");
                }
            }

            let mut normal = Renderer::new(preset.scene.clone()).unwrap();
            let mut faster = Renderer::new(preset.scene.clone()).unwrap();
            for _ in 0..8 {
                assert_eq!(normal.step(&canvas).unwrap(), faster.step(&canvas).unwrap());
            }
            faster
                .configure(Scene {
                    speed: 42,
                    ..preset.scene.clone()
                })
                .unwrap();
            assert_eq!(normal.step(&canvas).unwrap(), faster.step(&canvas).unwrap());
            assert!((0..8).any(|_| normal.step(&canvas).unwrap() != faster.step(&canvas).unwrap()));
        }
    }

    #[test]
    fn failed_save_keeps_memory_and_native_values() {
        let scene = crate::runtime::scene::example();
        let mut catalog = Catalog::seeded(&scene);
        assert_eq!(catalog.entries[0].scene, scene);
        let original = serde_json::to_string(&catalog).unwrap();
        assert!(
            catalog
                .save_entry(Path::new(""), None, "bad\tname".into(), scene.clone())
                .is_err()
        );
        assert!(
            catalog
                .save_entry(Path::new(""), None, "Valid".into(), scene)
                .is_err()
        );
        assert_eq!(serde_json::to_string(&catalog).unwrap(), original);
    }
}
