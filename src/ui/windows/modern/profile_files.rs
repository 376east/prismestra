use super::super::modal_profile_command;
use super::{App, Command, EXPORT, HWND, OPEN, SAVE, SAVE_PROFILE_COPY, State, send};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn format(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    ["json", "zip"]
        .into_iter()
        .find(|value| ext.eq_ignore_ascii_case(value))
}

pub(super) fn selected(path: &Path) -> Value {
    json!({
        "name": path.file_name().map(|name| name.to_string_lossy()),
        "format": format(path),
    })
}

fn identity(path: &Path) -> Value {
    let mut file = selected(path);
    file["id"] = json!(crate::app::assets::digest(path.as_os_str().as_encoded_bytes()).as_str());
    file
}

pub(super) fn snapshot(app: &App) -> Value {
    let edited = app.path.as_deref();
    let output = if let Some(owner) = &app.preview_owner {
        if owner.local.is_some() || owner.stopped.is_some() {
            owner.location.path.as_deref()
        } else {
            None
        }
    } else if app.native_lighting.is_some() || app.stopped_lighting.is_some() {
        edited
    } else {
        None
    };
    let startup = app
        .installed_profile_root
        .as_deref()
        .filter(|_| app.saved_pair.is_some())
        .map(crate::app::installed::startup_profile_path);
    json!({"edited": edited.map(identity), "output": output.map(identity), "startup": startup.as_deref().map(identity)})
}

pub(super) struct PendingOpen {
    request: u32,
    prior_revision: u64,
    path: PathBuf,
}

impl PendingOpen {
    pub(super) fn finish(self, revision: u64, edited: Option<&Path>, error: &str) -> Value {
        if revision != self.prior_revision && edited == Some(self.path.as_path()) {
            reply(self.request, "open", Ok(Some(&self.path)))
        } else {
            reply(self.request, "open", Err(error))
        }
    }
}

fn reply(request: u32, action: &str, result: Result<Option<&Path>, &str>) -> Value {
    let mut value = json!({"kind":"profile_file_action","request":request,"action":action});
    match result {
        Ok(Some(path)) => {
            value["outcome"] = json!("ok");
            value["file"] = selected(path);
        }
        Ok(None) => value["outcome"] = json!("cancelled"),
        Err(message) => {
            value["outcome"] = json!("error");
            value["message"] = json!(message);
        }
    }
    value
}

pub(super) fn operation(command: &Command) -> Option<(i32, &'static str, Option<u32>)> {
    match *command {
        Command::Open { request } => Some((OPEN, "open", request)),
        Command::Save { request } => Some((SAVE, "save", request)),
        Command::SaveProfileCopy { request } => {
            Some((SAVE_PROFILE_COPY, "save_profile_copy", request))
        }
        Command::Export { request } => Some((EXPORT, "export", request)),
        _ => None,
    }
}

pub(super) fn rejection(action: &str, request: u32, message: &str) -> Value {
    reply(request, action, Err(message))
}

pub(super) fn execute(
    state: &State,
    hwnd: HWND,
    id: i32,
    action: &str,
    request: Option<u32>,
) -> Result<(), String> {
    let Some(request) = request else {
        return modal_profile_command(hwnd, state, id).map(|_| ());
    };
    match modal_profile_command(hwnd, state, id) {
        Ok(Some(path)) if id == OPEN => {
            let prior_revision = state
                .app
                .try_borrow()
                .map_err(|_| "Редактор занят")?
                .as_ref()
                .ok_or("Нет приложения")?
                .profile_revision;
            let mut sessions = state
                .modern_session
                .try_borrow_mut()
                .map_err(|_| "Интерфейс занят")?;
            sessions
                .as_mut()
                .ok_or("Нет интерфейса")?
                .pending_profile_open = Some(PendingOpen {
                request,
                prior_revision,
                path,
            });
            Ok(())
        }
        result => send(
            state,
            &reply(
                request,
                action,
                result
                    .as_ref()
                    .map(|path| path.as_deref())
                    .map_err(String::as_str),
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_file_rejection_keeps_the_request_even_before_the_dialog_dispatch() {
        for action in ["open", "save", "save_profile_copy", "export"] {
            let command: Command =
                serde_json::from_value(json!({"op":action,"request":29})).unwrap();
            let (_, correlated_action, request) = operation(&command).unwrap();
            let message = "Wait for the current operation to finish";
            assert_eq!(
                rejection(correlated_action, request.unwrap(), message),
                json!({
                    "kind":"profile_file_action","action":action,"request":29,"outcome":"error","message":message,
                })
            );
        }
    }

    #[test]
    fn profile_file_requests_keep_the_original_command_names() {
        assert!(matches!(
            serde_json::from_str::<Command>(r#"{"op":"open"}"#).unwrap(),
            Command::Open { request: None }
        ));
        for (command, request) in [
            (r#"{"op":"open","request":11}"#, 11),
            (r#"{"op":"save","request":12}"#, 12),
            (r#"{"op":"save_profile_copy","request":13}"#, 13),
            (r#"{"op":"export","request":14}"#, 14),
        ] {
            let decoded = serde_json::from_str::<Command>(command).unwrap();
            let received = match decoded {
                Command::Open { request }
                | Command::Save { request }
                | Command::SaveProfileCopy { request }
                | Command::Export { request } => request,
                _ => panic!("expected a profile file operation"),
            };
            assert_eq!(received, Some(request));
        }
    }

    #[test]
    fn file_id_separates_same_named_profiles_and_never_exposes_directory() {
        let a = identity(Path::new(r"C:\private-a\profile.JSON"));
        let b = identity(Path::new(r"C:\private-b\profile.JSON"));
        assert_eq!(a["name"], b["name"]);
        assert_eq!(a["format"], "json");
        assert_ne!(a["id"], b["id"]);
        assert_eq!(a, identity(Path::new(r"C:\private-a\profile.JSON")));
        assert!(!a.to_string().contains("private-a"));
        assert_eq!(
            selected(Path::new(r"C:\hidden\copy.ZIP")),
            json!({"name":"copy.ZIP","format":"zip"})
        );
    }

    #[test]
    fn profile_open_acknowledges_the_selected_file_only_after_preview_commits() {
        let path = PathBuf::from(r"C:\other\profile.JSON");
        let pending = || PendingOpen {
            request: 17,
            prior_revision: 20,
            path: path.clone(),
        };
        let wrong_path = Path::new(r"C:\active\profile.JSON");
        let rejected = pending().finish(21, Some(wrong_path), "Load failed");
        assert_eq!(
            rejected,
            json!({"kind":"profile_file_action","request":17,"action":"open","outcome":"error","message":"Load failed"})
        );
        assert_eq!(
            pending().finish(20, Some(&path), "Load failed")["outcome"],
            "error"
        );
        assert_eq!(
            pending().finish(21, Some(&path), "")["file"],
            json!({"name":"profile.JSON","format":"json"})
        );
        assert_eq!(
            reply(18, "save", Ok(None)),
            json!({"kind":"profile_file_action","request":18,"action":"save","outcome":"cancelled"})
        );
    }
}
