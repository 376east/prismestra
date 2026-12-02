//! Fresh logical temperature choices for the selected LCD draft.
use super::*;
use crate::{app::lcd, ui::editor::Editor};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Offer<'a> {
    device: &'a str,
    availability: &'static str,
    choices: Vec<Choice<'a>>,
    assigned: Vec<Assignment<'a>>,
}

#[derive(serde::Serialize)]
struct Assignment<'a> {
    key: &'a str,
    celsius: Option<f64>,
}

#[derive(serde::Serialize)]
struct Choice<'a> {
    key: &'a str,
    celsius: f64,
}

fn offer<'a>(
    editor: &'a Editor,
    applied: &Document,
    samples: &[lcd::Sample],
    now_ms: u64,
) -> Option<Offer<'a>> {
    if editor.page != Page::Lcd {
        return None;
    }
    let output = editor.document.lcd.get(editor.index)?;
    let sources = &editor.document.temperatures.sources;
    let mut choices = Vec::new();
    let availability = if output.config.sources.len() >= lcd::MAX_SOURCES {
        "full"
    } else if sources.is_empty() {
        "noSources"
    } else {
        let mut has_unassigned = false;
        for source in sources {
            if output
                .config
                .sources
                .iter()
                .any(|entry| entry.key == source.key)
            {
                continue;
            }
            has_unassigned = true;
            if applied.temperatures.sources.contains(source)
                && let Some(sample) = samples.iter().find(|sample| {
                    sample.key == source.key && crate::app::sensors::fresh_sample(sample, now_ms)
                })
            {
                choices.push(Choice {
                    key: &source.key,
                    celsius: sample.celsius,
                });
            }
        }
        if !choices.is_empty() {
            "ready"
        } else if has_unassigned {
            "noReadings"
        } else {
            "allAdded"
        }
    };
    let assigned = output
        .config
        .sources
        .iter()
        .map(|entry| Assignment {
            key: &entry.key,
            celsius: samples
                .iter()
                .find(|sample| {
                    sample.key == entry.key
                        && crate::app::sensors::fresh_sample(sample, now_ms)
                        && sources.iter().any(|source| {
                            source.key == entry.key && applied.temperatures.sources.contains(source)
                        })
                })
                .map(|sample| sample.celsius),
        })
        .collect();
    Some(Offer {
        device: &output.device,
        availability,
        choices,
        assigned,
    })
}

pub(super) fn snapshot(app: &App) -> Value {
    let Some(editor) = app.editor.as_ref() else {
        return Value::Null;
    };
    let mut value = app.runtime.read(|runtime| {
        json!(offer(
            editor,
            runtime.document(),
            runtime.temperature_samples(),
            crate::clock::monotonic_ms()
        ))
    });
    if value.is_object() {
        value["sensors"] = json!(app.sources.lcd_sensor_choices());
        value["scanState"] = json!(app.sources.lcd_sensor_scan_state());
        value["scanAvailable"] =
            json!(app.sources.scan_factory.is_some() && app.preview_owner.is_none());
        value["bindingPending"] = json!(app.sources.lcd_sensor_pending());
        value["readingState"] = json!(if app.sources.lcd_sensor_pending()
            && app.runtime.configuration_error().is_some()
        {
            "unavailable"
        } else {
            app.sources.lcd_sensor_reading_state()
        });
    }
    value
}

pub(super) fn find(app: &mut App, device: &str) -> Result<(), String> {
    if busy(app) || app.editor.as_ref().and_then(Editor::selected_output_id) != Some(device) {
        return Err(app
            .language
            .text("Выберите текущий LCD.", "Select the current LCD.")
            .into());
    }
    app.begin_lcd_sensor_discovery()
}

pub(super) fn bind(
    app: &mut App,
    device: &str,
    sensor: &str,
    fields: &[EditValue],
) -> Result<(), String> {
    if busy(app) {
        return Err(app
            .language
            .text(
                "Дождитесь завершения текущей операции.",
                "Wait for the current operation to finish.",
            )
            .into());
    }
    let mut staged = edited_fields(app.editor.as_ref().ok_or("Нет параметров LCD")?, fields)?;
    app.stage_lcd_sensor(&mut staged, device, sensor)?;
    stage_editor(app, staged);
    Ok(())
}

fn add_if_fresh(
    editor: &mut Editor,
    applied: &Document,
    samples: &[lcd::Sample],
    now_ms: u64,
    requested: (&str, &str),
    language: Language,
) -> Result<(), String> {
    let (device, key) = requested;
    if !offer(editor, applied, samples, now_ms).is_some_and(|offer| {
        offer.device == device && offer.choices.iter().any(|choice| choice.key == key)
    }) {
        return Err(language
            .text(
                "Показание больше недоступно для этого LCD. Обновите выбор датчика.",
                "This reading is no longer available for this LCD. Choose a sensor again.",
            )
            .into());
    }
    editor.set("add_source", key)
}

pub(super) fn add(
    app: &mut App,
    device: &str,
    key: &str,
    fields: &[EditValue],
) -> Result<(), String> {
    if busy(app) {
        return Err(app
            .language
            .text(
                "Дождитесь завершения текущей операции.",
                "Wait for the current operation to finish.",
            )
            .into());
    }
    let mut staged = edited_fields(app.editor.as_ref().ok_or("Нет параметров LCD")?, fields)?;
    app.runtime.read(|runtime| {
        add_if_fresh(
            &mut staged,
            runtime.document(),
            runtime.temperature_samples(),
            crate::clock::monotonic_ms(),
            (device, key),
            app.language,
        )
    })?;
    stage_editor(app, staged);
    Ok(())
}

fn stage_editor(app: &mut App, staged: Editor) {
    app.editor = Some(staged);
    app.editor_dirty = true;
    app.dirty = true;
    app.refresh_editor(false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sensors::{Source, Value as SourceValue};

    #[test]
    fn lcd_picker_uses_fresh_readings_in_the_applied_profile_and_stages_only_the_selected_output() {
        let (_fixture, file, _, _) = crate::app::installed::tests::fresh_profile();
        let mut editor = Editor {
            document: Document::load(&file).unwrap(),
            page: Page::Lcd,
            index: 0,
        };
        editor.add_lcd_device().unwrap();
        let device = editor.selected_output_id().unwrap().to_owned();
        let empty = editor.document.clone();
        assert_eq!(
            json!(offer(&editor, &empty, &[], 10_000))["availability"],
            "noSources"
        );
        editor
            .document
            .temperatures
            .sources
            .extend(["cpu", "gpu", "ram", "future"].map(|key| Source {
                key: key.into(),
                value: SourceValue::Sensor { input: key.into() },
            }));
        let applied = editor.document.clone();
        let samples = [
            lcd::Sample {
                key: "cpu".into(),
                celsius: 42.0,
                observed_ms: 9_999,
            },
            lcd::Sample {
                key: "gpu".into(),
                celsius: 55.0,
                observed_ms: 4_999,
            },
            lcd::Sample {
                key: "ram".into(),
                celsius: f64::NAN,
                observed_ms: 10_000,
            },
            lcd::Sample {
                key: "future".into(),
                celsius: 25.0,
                observed_ms: 10_001,
            },
        ];
        let offer_before = json!(offer(&editor, &applied, &samples, 10_000));
        assert_eq!(
            offer_before,
            json!({"device":device,"availability":"ready","choices":[{"key":"cpu","celsius":42.0}],"assigned":[]})
        );
        let rejected = [
            (&device as &str, "gpu"),
            ("other-lcd", "cpu"),
            (&device, "missing"),
        ];
        for binding in rejected {
            assert!(
                add_if_fresh(
                    &mut editor,
                    &applied,
                    &samples,
                    10_000,
                    binding,
                    Language::En
                )
                .is_err()
            );
            assert_eq!(editor.document, applied);
        }
        assert_eq!(
            json!(offer(&editor, &empty, &samples, 10_000))["availability"],
            "noReadings"
        );
        add_if_fresh(
            &mut editor,
            &applied,
            &samples,
            10_000,
            (&device, "cpu"),
            Language::Ru,
        )
        .unwrap();
        assert_eq!(editor.page, Page::Lcd);
        assert_eq!(
            editor.document.lcd[editor.index].config.sources[0].key,
            "cpu"
        );
        assert!(applied.lcd[editor.index].config.sources.is_empty());
        assert_eq!(
            editor.merged(&applied).unwrap().temperatures,
            applied.temperatures
        );
        assert_eq!(
            json!(offer(&editor, &applied, &samples, 10_000))["availability"],
            "noReadings"
        );
    }
}
