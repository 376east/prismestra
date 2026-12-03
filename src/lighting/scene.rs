// SPDX-License-Identifier: GPL-2.0-or-later
// Typed control math from effects-source/SceneEffects.cpp; no JSON profile mutation.
use super::color::Rgb;
// Keep serde IDs, the editor list and legacy class names tied to the same enum.
macro_rules! effects {
    ($( $kind:ident => $label:literal, $en:literal ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Effect { $( $kind ),+ }

        impl Effect {
            #[cfg(any(windows, test))]
            pub(crate) const ALL: &'static [Self] = &[$( Self::$kind ),+];

            #[cfg(any(windows, test))]
            pub(crate) fn label(self) -> &'static str {
                match self { $( Self::$kind => $label ),+ }
            }

            #[cfg(any(windows, test))]
            pub(crate) fn english_label(self) -> &'static str {
                match self { $( Self::$kind => $en ),+ }
            }

            pub(crate) fn class_name(self) -> &'static str {
                match self { $( Self::$kind => stringify!($kind) ),+ }
            }
        }
    };
}

effects! {
    NoiseMap => "Карта шума", "Noise map",
    Breathing => "Дыхание", "Breathing",
    RainbowWave => "Радужная волна", "Rainbow wave",
    GradientWave => "Градиентная волна", "Gradient wave",
    CrossingBeams => "Встречные лучи", "Crossing beams",
    TidalRings => "Кольца", "Tidal rings",
    HorizonSweep => "Бегущая полоса", "Sweeping band",
    EmberDrift => "Тлеющие островки", "Drifting embers",
    PrismLattice => "Световая решётка", "Light lattice",
    CometTrail => "Комета", "Comet trail",
    Fireflies => "Светлячки", "Fireflies",
    DigitalRain => "Цифровой дождь", "Digital rain",
    Flame => "Пламя", "Flame",
    Snowfall => "Снегопад", "Snowfall",
    Lightning => "Молния", "Lightning",
    OceanCaustics => "Блики под водой", "Underwater caustics",
    Waterfall => "Водопад", "Waterfall",
    CloudBank => "Облачный фронт", "Cloud bank",
    Pollen => "Пыльца", "Pollen",
    RainSplash => "Капли дождя", "Rain splash",
    PolarCurtain => "Полярное сияние", "Aurora",
    Pinwheel => "Ветряное колесо", "Pinwheel",
    Orbit => "Орбиты", "Orbit",
    Pendulum => "Маятник", "Pendulum",
    SlidingBlocks => "Сдвиг блоков", "Sliding blocks",
    TileFlip => "Переворот плиток", "Flipping tiles",
    StarTunnel => "Звёздный тоннель", "Star tunnel",
    InkDiffusion => "Чернила в воде", "Diffusing ink",
    BouncingBalls => "Прыгающие шары", "Bouncing balls",
    CellularGarden => "Клеточный сад", "Cellular garden",
    MovingCells => "Подвижные ячейки", "Moving cells",
    Kaleidoscope => "Калейдоскоп", "Kaleidoscope",
    BraidedRibbons => "Плетение лент", "Braided ribbons",
    FillDrain => "Наполнение", "Fill and drain",
    Plasma => "Плазма", "Plasma",
    Fireworks => "Фейерверк", "Fireworks",
    Shutter => "Диафрагма", "Iris",
    Seismogram => "Сейсмограмма", "Seismogram",
    SparkCircuit => "Импульс по цепи", "Circuit sparks",
    OrbitalEclipse => "Затмение", "Orbital eclipse",
    Lissajous => "Световой осциллограф", "Lissajous curves",
    GrowingBranches => "Рост ветвей", "Growing branches",
    SpiralDrain => "Спиральный сток", "Spiral drain",
    GlassDrops => "Капли на стекле", "Drops on glass",
    MagneticFlux => "Магнитные линии", "Magnetic flux",
    SandCascade => "Песчаный каскад", "Sand cascade",
    TectonicFault => "Разлом", "Tectonic fault",
    LensDistortion => "Движущаяся линза", "Moving lens",
    FlowerBloom => "Раскрытие бутонов", "Blooming flowers",
    Gyroscope => "Гироскоп", "Gyroscope",
    DiffractionGrating => "Дифракция", "Diffraction",
    Zipper => "Застёжка", "Zipper",
    FractalZoom => "Приближение фрактала", "Fractal zoom",
    ReactionDiffusion => "Реакция и диффузия", "Reaction diffusion",
    RotatingPrism => "Вращающийся куб", "Rotating cube",
    Counter => "Обратный отсчёт", "Countdown",
    ParticleFlock => "Движение стаи", "Particle flock",
    Radar => "Радар", "Radar",
    Bubbles => "Подъём пузырьков", "Rising bubbles",
    DigitalInterference => "Помехи сигнала", "Digital interference",
    Sunrise => "Восход солнца", "Sunrise",
    Helix => "Двойная спираль", "Double helix",
    PixelPacking => "Заполнение мозаики", "Pixel mosaic",
    Aquarium => "Рыбки", "Aquarium",
    AlternatingZones => "Чередование зон", "Alternating zones",
    ColorCycle => "Плавная смена цвета", "Color cycle",
    AudioLevel => "Уровень звука", "Audio level",
    AudioSpectrum => "Спектр звука", "Audio spectrum",
    AudioWaveform => "Звуковая волна", "Audio waveform",
    AudioBeatZones => "Удар в звуковых зонах", "Audio beat zones",
    AudioSpectrogram => "Спектрограмма", "Audio spectrogram",
    ThermalTint => "Температура и цвет", "Temperature and color",
    ThermalGauge => "Шкала температуры", "Temperature gauge",
    DayNight => "День и ночь", "Day and night",
    CpuPulse => "Пульс нагрузки CPU", "CPU pulse",
    ParticleNetwork => "Связи частиц", "Particle network",
    ShoreBreak => "Прибой", "Shore break",
    LavaMetaballs => "Лавовая лампа", "Lava metaballs",
    RadialDischarge => "Плазменные разряды", "Radial discharge",
    ImpactFragments => "Капли и осколки", "Drops and fragments",
    MaintenanceDrones => "Рой ремонтников", "Maintenance drones",
    FallingStack => "Падающие блоки", "Falling blocks",
    PaintSpatters => "Брызги краски", "Paint spatters",
    MorphingRebound => "Фигура с отскоком", "Bouncing shape",
    MergingVortices => "Слияние вихрей", "Merging vortices",
    DriftingIceSheets => "Льдины", "Drifting ice",
    JellyfishPulse => "Пульс медуз", "Jellyfish pulse",
    DoublePendulum => "Двойной маятник", "Double pendulum",
    KeyRipple => "Волны от клавиш", "Key ripple",
    KeyHeatmap => "Карта нажатий", "Keystroke heatmap",
    KeyLightning => "Разряд от клавиши", "Keystroke lightning",
    KeyColumns => "Световые столбцы от клавиш", "Keystroke columns",
    CameraColor => "Цвет с камеры", "Camera color",
    CameraMotion => "Движение с камеры", "Camera motion",
    GameResources => "Ресурсы в игре", "Game resources",
    GameEvents => "Импульсы от событий игры", "Game events",
    GameRound => "Состояние раунда", "Game round status",
    ExternalMetric => "Кольцевая шкала данных", "External metric gauge",
    ExternalAlert => "Световое оповещение", "External alert",
    WeatherScene => "Свет по погоде", "Weather lighting",
    MediaAmbience => "Цвет и ход воспроизведения", "Media ambience",
    BrowserPulse => "События браузера", "Browser pulse",
    CollidingWavefronts => "Столкновение колец", "Colliding waves",
    MarbleFlow => "Мраморные прожилки", "Marble flow",
    SpiralEmitter => "Спиральный выброс", "Spiral emitter",
    FoamRafts => "Пенные завихрения", "Foam rafts",
    HexConduction => "Импульсы по сотам", "Hexagon pulses",
    SerpentineChain => "Змеиный след", "Serpentine chain",
    SmokePlumes => "Дымовые клубы", "Smoke plumes",
    RiftEruption => "Выброс из трещины", "Rift eruption",
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReactiveSource {
    Keys,
    Camera,
    Game,
    External,
}

impl Effect {
    pub(crate) fn reactive_source(self) -> Option<ReactiveSource> {
        Some(match self {
            Self::KeyRipple | Self::KeyHeatmap | Self::KeyLightning | Self::KeyColumns => {
                ReactiveSource::Keys
            }
            Self::CameraColor | Self::CameraMotion => ReactiveSource::Camera,
            Self::GameResources | Self::GameEvents | Self::GameRound => ReactiveSource::Game,
            Self::ExternalMetric
            | Self::ExternalAlert
            | Self::WeatherScene
            | Self::MediaAmbience
            | Self::BrowserPulse => ReactiveSource::External,
            _ => return None,
        })
    }

    pub(crate) fn uses_reactive(self) -> bool {
        self.reactive_source().is_some()
    }
    #[cfg(windows)]
    pub(crate) fn needs_explicit_capture(self) -> bool {
        matches!(
            self.reactive_source(),
            Some(ReactiveSource::Keys | ReactiveSource::Camera)
        )
    }
    pub(crate) fn uses_keys(self) -> bool {
        self.reactive_source() == Some(ReactiveSource::Keys)
    }
    pub(crate) fn uses_game(self) -> bool {
        self.reactive_source() == Some(ReactiveSource::Game)
    }

    pub(crate) fn uses_context(self) -> bool {
        matches!(
            self,
            Self::ThermalTint | Self::ThermalGauge | Self::DayNight | Self::CpuPulse
        )
    }

    pub(crate) fn uses_audio(self) -> bool {
        matches!(
            self,
            Self::AudioLevel
                | Self::AudioSpectrum
                | Self::AudioWaveform
                | Self::AudioBeatZones
                | Self::AudioSpectrogram
        )
    }

    #[cfg(any(windows, test))]
    pub(crate) fn uses_normalized_canvas(self) -> bool {
        !matches!(self, Self::NoiseMap | Self::Breathing | Self::RainbowWave)
    }

    pub(crate) fn supports_device_look(self) -> bool {
        !(self.uses_audio() || self.uses_context() || self.uses_reactive())
    }

    pub fn limits(self) -> (i32, i32) {
        match self {
            Self::Breathing => (10, 200),
            _ => (1, 100),
        }
    }
    pub fn native_speed(self, normalized: i32) -> Result<i32, &'static str> {
        if !(0..=100).contains(&normalized) {
            return Err("invalid speed");
        };
        let (lo, hi) = self.limits();
        Ok(lo + (normalized as f64 * (hi - lo) as f64 / 100.0).round() as i32)
    }
    pub fn normalized_speed(self, native: i32) -> Result<i32, &'static str> {
        let (lo, hi) = self.limits();
        if !(lo..=hi).contains(&native) {
            return Err("invalid native speed");
        };
        Ok((100.0 * (native - lo) as f64 / (hi - lo) as f64).round() as i32)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Controls {
    pub effect: Effect,
    pub brightness: u8,
    pub speed: u8,
    pub colors: Vec<Rgb>,
    pub screen_brightness: u8,
}
impl Controls {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.brightness > 100
            || self.speed > 100
            || self.screen_brightness > 100
            || self.colors.is_empty()
            || self.colors.len() > 8
        {
            Err("invalid scene controls")
        } else {
            Ok(())
        }
    }
}
#[test]
fn speed() {
    assert_eq!(Effect::Breathing.native_speed(50), Ok(105));
    assert_eq!(Effect::NoiseMap.native_speed(50), Ok(51));
    assert_eq!(Effect::RainbowWave.normalized_speed(51), Ok(51));
    assert!(Effect::Breathing.native_speed(101).is_err());
}

#[test]
fn effect_names_cover_both_editor_languages() {
    let mut english = std::collections::BTreeSet::new();
    for &effect in Effect::ALL {
        assert!(
            effect
                .label()
                .chars()
                .any(|letter| ('А'..='я').contains(&letter)),
            "{effect:?}"
        );
        let label = effect.english_label();
        assert!(
            label.is_ascii() && label.chars().any(|letter| letter.is_ascii_alphabetic()),
            "{effect:?}"
        );
        assert!(english.insert(label), "Duplicate effect name: {label}");
    }
    assert_eq!(Effect::NoiseMap.english_label(), "Noise map");
}
