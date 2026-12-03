use super::{ActiveSceneSelection, App, Runtime, Scene, Session, current_active_scene_id};
use serde_json::{Value, json};

pub(super) struct Previous {
    pub(super) scene: Scene,
    pub(super) applied_revision: u64,
}

pub(super) struct Undo {
    previous: Scene,
    previous_id: Option<String>,
    applied_id: Option<String>,
    profile: u64,
    revision: u64,
    token: String,
    kind: &'static str,
}

fn revision(profile: u64, document: u64) -> String {
    format!("{profile:x}:{document:x}")
}

impl Undo {
    pub(super) fn discard_deleted(pending: &mut Option<Self>, id: &str) {
        if pending.as_ref().is_some_and(|undo| {
            undo.previous_id.as_deref() == Some(id) || undo.applied_id.as_deref() == Some(id)
        }) {
            *pending = None;
        }
    }

    pub(super) fn record(
        app: &App,
        session: &mut Session,
        request: Option<u32>,
        kind: &'static str,
        previous: Previous,
        previous_id: Option<String>,
    ) {
        let current = &app.runtime.project().scene;
        let applied_id = current_active_scene_id(app, session).map(str::to_owned);
        session.scene_undo = request
            .filter(|_| previous.scene != *current || previous_id != applied_id)
            .filter(|_| {
                previous.scene.effect == current.effect
                    || !previous.scene.effect.needs_explicit_capture()
            })
            .map(|request| {
                let profile = app.profile_revision;
                let revision = previous.applied_revision;
                Self {
                    previous: previous.scene,
                    previous_id,
                    applied_id,
                    profile,
                    revision,
                    token: format!("{profile:x}:{revision:x}:{request:x}"),
                    kind,
                }
            });
    }

    fn available(&self, app: &App, session: &Session, active_id: Option<&str>) -> bool {
        self.profile == app.profile_revision
            && self.revision == app.runtime.document_revision()
            && self.applied_id.as_deref() == active_id
            && self.previous_id.as_ref().is_none_or(|id| {
                session.catalog.entries.iter().any(|entry| &entry.id == id)
                    || session
                        .built_in_cards
                        .iter()
                        .any(|card| card["id"].as_str() == Some(id))
            })
            && !app.editor_dirty
            && !app.runtime.pending_configuration()
            && app.pending_open.is_none()
            && !app.shutdown.active()
    }

    fn restore_local(&self, runtime: &mut Runtime, stale: &str) -> Result<(), String> {
        if runtime.document_revision() != self.revision {
            return Err(stale.into());
        }
        runtime.set_scene(self.previous.clone())
    }
}

pub(super) fn snapshot(app: &App, session: &Session, active_id: Option<&str>) -> Value {
    session.scene_undo.as_ref().filter(|undo| undo.available(app, session, active_id)).map_or(Value::Null, |undo| {
        json!({"token":undo.token,"revision":revision(undo.profile, undo.revision),"kind":undo.kind})
    })
}

pub(super) fn apply(app: &mut App, scene: Scene, native: bool) -> Result<Previous, String> {
    let previous = app.runtime.with(|runtime, _| {
        let previous = runtime.project().scene.clone();
        if native {
            runtime.apply_native_scene(scene)?;
        } else {
            runtime.set_scene(scene)?;
        }
        Ok(Previous {
            scene: previous,
            applied_revision: runtime.document_revision(),
        })
    })?;
    app.mark_scene_edited();
    Ok(previous)
}

pub(super) fn restore(
    app: &mut App,
    session: &mut Session,
    token: &str,
    expected_revision: &str,
) -> Result<(), String> {
    let stale = app.language.text(
        "Активная сцена изменилась. Возврат недоступен.",
        "The active scene changed. Undo is unavailable.",
    );
    app.runtime.refresh();
    let undo = session
        .scene_undo
        .as_ref()
        .filter(|undo| {
            undo.available(app, session, current_active_scene_id(app, session))
                && undo.token == token
                && revision(undo.profile, undo.revision) == expected_revision
        })
        .ok_or(stale)?;
    app.runtime
        .with(|runtime, _| undo.restore_local(runtime, stale))?;
    let undo = session.scene_undo.take().expect("undo was just restored");
    app.mark_scene_edited();
    app.active_library_scene = Some((
        app.profile_revision,
        ActiveSceneSelection::AppliedSnapshot {
            id: undo.previous_id,
            scene: undo.previous,
        },
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::windows::modern::{Command, scene_activation_request};
    use crate::{
        app::document::Document,
        lighting::scene::Effect,
        ui::windows::{Options, project},
    };

    fn runtime() -> Runtime {
        let (project, _) = project(&Options::default()).unwrap();
        Runtime::new(Document::from_lighting(project).unwrap(), None).unwrap()
    }

    fn saved(runtime: &Runtime, previous: Scene) -> Undo {
        let revision = runtime.document_revision();
        Undo {
            previous,
            previous_id: Some("first".into()),
            applied_id: Some("second".into()),
            profile: 1,
            revision,
            token: format!("1:{revision:x}:1"),
            kind: "scene",
        }
    }

    #[test]
    fn undo_restores_the_original_scene_only_on_the_recorded_document_revision() {
        let mut runtime = runtime();
        let original = runtime.project().scene.clone();
        let applied = Scene {
            brightness: (original.brightness + 1) % 101,
            ..original.clone()
        };
        runtime.set_scene(applied.clone()).unwrap();
        let undo = saved(&runtime, original.clone());
        undo.restore_local(&mut runtime, "stale").unwrap();
        assert_eq!(runtime.project().scene, original);
        assert_eq!(
            undo.restore_local(&mut runtime, "stale").unwrap_err(),
            "stale"
        );

        runtime.set_scene(applied.clone()).unwrap();
        let undo = saved(&runtime, original);
        runtime.set_scene(applied.clone()).unwrap();
        assert_eq!(
            undo.restore_local(&mut runtime, "stale").unwrap_err(),
            "stale"
        );
        assert_eq!(runtime.project().scene, applied);
    }

    #[test]
    fn local_undo_never_grants_new_capture_permission() {
        let mut runtime = runtime();
        let previous = Scene {
            effect: Effect::CameraColor,
            ..runtime.project().scene.clone()
        };
        let undo = saved(&runtime, previous);
        undo.restore_local(&mut runtime, "stale").unwrap();
        assert_eq!(runtime.project().scene.effect, Effect::CameraColor);
        assert!(!runtime.capture_authorized());
    }

    #[test]
    fn undo_uses_the_same_request_correlation_as_scene_apply() {
        let raw =
            r#"{"op":"undo_active_scene","request":19,"token":"1:2:5","expectedRevision":"1:2"}"#;
        let command = serde_json::from_str::<Command>(raw).unwrap();
        assert!(
            matches!(&command, Command::UndoActiveScene { expected_revision, .. } if expected_revision == "1:2")
        );
        assert_eq!(scene_activation_request(Some(&command), raw), Some(19));
        let invalid = r#"{"op":"undo_active_scene","request":20,"token":false}"#;
        assert!(serde_json::from_str::<Command>(invalid).is_err());
        assert_eq!(scene_activation_request(None, invalid), Some(20));
    }

    #[test]
    fn deleting_the_original_scene_invalidates_undo_even_if_the_id_is_reused() {
        use crate::ui::catalog::Catalog;
        let mut runtime = runtime();
        let original = runtime.project().scene.clone();
        let applied = Scene {
            brightness: (original.brightness + 1) % 101,
            ..original.clone()
        };
        let replacement = Scene {
            brightness: (original.brightness + 2) % 101,
            ..original.clone()
        };
        let path = std::env::temp_dir().join(format!(
            "prismestra-undo-{}-{}.json",
            std::process::id(),
            crate::clock::monotonic_us()
        ));
        let mut catalog = Catalog::seeded(&original);
        let original_id = catalog
            .save_entry(&path, None, "A".into(), original.clone())
            .unwrap();
        let applied_id = catalog
            .save_entry(&path, None, "B".into(), applied.clone())
            .unwrap();
        runtime.set_scene(applied.clone()).unwrap();
        let mut undo = Some(Undo {
            previous_id: Some(original_id.clone()),
            applied_id: Some(applied_id),
            ..saved(&runtime, original)
        });
        Undo::discard_deleted(&mut undo, "unrelated");
        assert!(undo.is_some());
        catalog.remove(&path, &original_id).unwrap();
        Undo::discard_deleted(&mut undo, &original_id);
        let reused = catalog
            .save_entry(&path, None, "C".into(), replacement)
            .unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(reused, original_id);
        assert!(undo.is_none());
        assert_eq!(runtime.project().scene, applied);
    }
}
