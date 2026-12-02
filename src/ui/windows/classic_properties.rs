//! Language-specific presentation for the classic property editor.
use super::{Language, Page, native_forms};
use crate::ui::editor::Field;

pub(super) fn for_display(mut field: Field, page: Page, language: Language) -> Field {
    if language == Language::Ru {
        return field;
    }
    let (label, hint) = match (page, field.key) {
        (Page::Devices, "name") => ("Name", "Name in the profile."),
        (Page::Devices, "enabled") => ("Enabled", "Allows output when the device is connected."),
        (Page::Devices, "rate") => (
            "Refresh rate",
            "The supported refresh rate depends on the device.",
        ),
        (Page::Devices, "group") => (
            "Lighting group",
            "Devices in the same group can be turned on or off together.",
        ),
        (Page::Devices, "preset") => (
            "Device family",
            "To change the LED count, use Replace device and layout. The new family starts disabled.",
        ),
        (Page::Devices, "role") => (
            "Output mode",
            "Changing the output mode turns off the device and clears its previous layout or assignment.",
        ),
        (Page::Devices, "screen_source") => (
            "Screen lighting source",
            "Choose a monitor with an active binding, or use shared scene edges without screen capture.",
        ),
        (Page::Devices, "layout_line") => (
            "Arrange in a line",
            "x0,y0,x1,y1. Replaces the existing layout.",
        ),
        (Page::Devices, "layout_grid") => (
            "Arrange in a grid",
            "x,y,width,height,columns,serpentine (true/false).",
        ),
        (Page::Devices, "point") => ("Move an LED", "index,x,y. LED indices start at zero."),
        (Page::Devices, "leds_line") => (
            "LED count and layout",
            "count;x0,y0,x1,y1. Use a count supported by the driver.",
        ),
        (Page::Devices, "replace_line") => (
            "Replace device and layout",
            "preset_id;x0,y0,x1,y1. The new family starts disabled.",
        ),
        (Page::Devices, "headers") => (
            "LEDs per header",
            "1–256,1–256. To change the total, use Headers and layout.",
        ),
        (Page::Devices, "headers_line") => (
            "Headers and layout",
            "N,N;x0,y0,x1,y1. Replaces the existing layout.",
        ),
        (Page::Ambient, "enabled") => (
            "Enabled",
            "Turns the route and its lighting output on or off in the profile.",
        ),
        (Page::Ambient, "source") => (
            "Source",
            "Scene edges run clockwise from the top left and work without display capture.",
        ),
        (Page::Ambient, "mode") => ("Mode", "Match screen colors or use one average color."),
        (Page::Ambient, "output_rate") => (
            "Output rate, Hz",
            "1–144 Hz. The limit depends on the device.",
        ),
        (Page::Ambient, "capture_rate") => (
            "Capture rate, Hz",
            "1–144 Hz. Shared by outputs using this source.",
        ),
        (Page::Ambient, "brightness") => ("Brightness, %", "0–100%."),
        (Page::Ambient, "smoothness") => (
            "Smoothing, %",
            "0–100%. Higher values slow down color changes.",
        ),
        (Page::Ambient, "reverse") => ("Reverse direction", "Mirrors the horizontal LED mapping."),
        (Page::Ambient, "gamma") => ("Gamma", "0.1–4."),
        (Page::Ambient, "saturation") => ("Saturation", "0–3. Use 1 for the original saturation."),
        (Page::Ambient, "kelvin") => (
            "White point, K",
            "2000–10000 K. Use 6500 K for neutral white.",
        ),
        (Page::Ambient, "gain_r") => ("Red channel", "Multiplier from 0 to 2."),
        (Page::Ambient, "gain_g") => ("Green channel", "Multiplier from 0 to 2."),
        (Page::Ambient, "gain_b") => ("Blue channel", "Multiplier from 0 to 2."),
        (Page::Ambient, "temperature") => ("Warm / cool", "−100 to 100."),
        (Page::Ambient, "tint") => ("Tint", "−100 to 100."),
        (Page::Ambient, "blur") => ("Blur", "0–10."),
        (Page::Ambient, "borders") => (
            "Detect black bars",
            "Automatically excludes persistent black edges.",
        ),
        (Page::Ambient, "threshold") => ("Black threshold, %", "0–100%."),
        (Page::Ambient, "stable") => ("Frames to confirm bars", "1–200 frames."),
        (Page::Ambient, "unknown") => (
            "Frames to reset bars",
            "1–2000 frames when the image is entirely black.",
        ),
        (Page::Ambient, "crop") => (
            "Crop",
            "Enter x, y, width and height. Leave blank for the full screen. Shared by outputs using this source.",
        ),
        (Page::Ambient, "stale") => (
            "Return to the base scene after signal loss, ms",
            "100–60000 ms. The base scene plays until a fresh frame arrives.",
        ),
        (Page::Lcd, "enabled") => (
            "LCD playback",
            "Turns on LCD output. Choose a background, enable temperature readings, or use both.",
        ),
        (Page::Lcd, "media") => (
            "LCD background",
            "Choose an image or animation up to 32 MiB. Clear this field for temperatures on a black background.",
        ),
        (Page::Lcd, "rotation") => (
            "Rotation, °",
            "Rotates the display while keeping the temperature panel readable.",
        ),
        (Page::Lcd, "overlay") => (
            "Temperature panel",
            "Enable this panel, then add a reading to display it on the LCD.",
        ),
        (Page::Lcd, "gauge_style") => (
            "Gauge style",
            "The scale, bar and flame change with the temperature.",
        ),
        (Page::Lcd, "card_position") => (
            "Card position",
            "Enter X (0–292) and Y (0–404), separated by a comma. Leave blank for the default position.",
        ),
        (Page::Lcd, "font") => (
            "Panel font",
            "Choose a TTF or OTF file up to 8 MiB. The built-in font is used by default.",
        ),
        (Page::Lcd, "interval") => (
            "Reading rotation interval, s",
            "How long each reading stays on screen before the next one. Enter 2–60 seconds.",
        ),
        (Page::Lcd, "sources") => (
            "Readings and labels",
            "Add a temperature source in Temperatures first.",
        ),
        (Page::Lcd, "add_source") => (
            "Add a reading",
            "Adds the selected source to the draft. Edit its display label in the list above.",
        ),
        (Page::Lcd, "sources_json") => (
            "Readings and labels",
            "Add a temperature source, then edit its display label.",
        ),
        (Page::Temperatures, "key") => (
            "Profile name",
            "Use up to 64 Latin letters, digits, hyphens or underscores.",
        ),
        (Page::Temperatures, "kind") => (
            "Type",
            "A direct reading or the average of all selected fresh readings.",
        ),
        (Page::Temperatures, "input") => (
            "Reading input",
            "The input must be connected to a provider to receive readings.",
        ),
        (Page::Temperatures, "members") => (
            "Sensors to average",
            "Enter direct sensor names separated by commas. The average requires every reading to be fresh.",
        ),
        _ => return field,
    };
    field.label = label;
    field.hint = hint.into();
    if page == Page::Lcd && field.file {
        if field.value == "Встроенный" {
            field.value = "Built-in".into();
        } else if let Some(asset) = field.value.strip_prefix("Выбран · ") {
            field.value = format!("Selected · {asset}");
        }
    }
    for (label, value) in &mut field.choices {
        let translated = match (field.key, value.as_str(), label.as_str()) {
            (_, "true", "Да") => Some("Yes"),
            (_, "false", "Нет") => Some("No"),
            ("preset", "current", _) => Some("Current"),
            ("preset", value, _) => native_forms::english_device_preset_label(value),
            ("group", "pc", _) => Some("Primary lighting"),
            ("group", "door", _) => Some("Secondary lighting"),
            ("role", "canvas", _) => Some("Shared canvas"),
            ("role", "ambient", _) => Some("Screen lighting"),
            ("source" | "screen_source", "@scene_edges", _) => Some("Scene edges"),
            ("screen_source" | "add_source", "", "Выберите источник…") => {
                Some("Choose a source…")
            }
            ("add_source", "", "Достигнут предел показателей") => {
                Some("Reading limit reached")
            }
            ("add_source", "", "Все источники добавлены") => {
                Some("All sources added")
            }
            ("kind", "sensor", _) => Some("Sensor"),
            ("kind", "mean", _) => Some("Average"),
            ("mode", "screen_copy", _) => Some("Match screen colors"),
            ("mode", "average", _) => Some("Average color"),
            ("gauge_style", "reading", _) => Some("Number and icon"),
            ("gauge_style", "arc", _) => Some("Arc gauge"),
            ("gauge_style", "bar", _) => Some("Bar gauge"),
            ("gauge_style", "flame", _) => Some("Flame height"),
            _ => None,
        };
        if let Some(translated) = translated {
            *label = translated.into();
        }
    }
    field
}

#[test]
fn classic_property_translation_preserves_values_and_profile_names() {
    let field = Field {
        key: "source",
        label: "Источник",
        value: "office-screen".into(),
        choices: vec![
            ("Края общей сцены".into(), "@scene_edges".into()),
            ("Мой экран".into(), "office-screen".into()),
        ],
        hint: "Края идут по часовой стрелке".into(),
        file: false,
    };
    let english = for_display(field.clone(), Page::Ambient, Language::En);
    assert_eq!(english.label, "Source");
    assert_eq!(english.value, "office-screen");
    assert_eq!(
        english.choices[0],
        ("Scene edges".into(), "@scene_edges".into())
    );
    assert_eq!(english.choices[1], field.choices[1]);
    let russian = for_display(field.clone(), Page::Ambient, Language::Ru);
    assert_eq!(russian.label, field.label);
    assert_eq!(russian.choices, field.choices);
}

#[test]
fn classic_feedback_uses_the_selected_language() {
    use super::classic_status_text;
    for (ru, en) in [
        ("Профиль сохранён.", "Profile saved."),
        (
            "Проверка и применение параметров…",
            "Checking and applying settings…",
        ),
        (
            "Изменения параметров отменены.",
            "Settings changes discarded.",
        ),
    ] {
        assert_eq!(classic_status_text(ru, Language::En), en);
        assert_eq!(classic_status_text(ru, Language::Ru), ru);
    }
    assert_eq!(
        classic_status_text("Profile copy saved.", Language::Ru),
        "Копия профиля сохранена."
    );
}
