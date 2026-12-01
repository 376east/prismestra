use super::*;

type Outcome = (Option<bool>, Option<String>);

#[derive(Default)]
pub(in crate::ui::windows) struct Preference {
    outcome: Outcome,
    worker: Option<std::thread::JoinHandle<Outcome>>,
}

pub(super) fn snapshot(state: &State, app: &App) -> Value {
    if !available(app) {
        return Value::Null;
    }
    let preference = state.sign_in_startup.borrow();
    let (enabled, error) = &preference.outcome;
    json!({"enabled": enabled, "error": error, "pending": preference.worker.is_some()})
}

fn available(app: &App) -> bool {
    app.installed_profile_root.is_some() && crate::app::installed::release_version().is_some()
}

pub(super) fn request(state: &State, enabled: Option<bool>) -> bool {
    let slot = state.app.borrow();
    if !slot.as_ref().is_some_and(available) {
        return false;
    }
    let mut preference = state.sign_in_startup.borrow_mut();
    if preference.worker.is_some() {
        return true;
    }
    let window = state.editor_window.get() as usize;
    preference.outcome.1 = None;
    match std::thread::Builder::new()
        .name("sign-in-startup".into())
        .spawn(move || crate::app::installed::sign_in_startup_preference(window, enabled))
    {
        Ok(worker) => preference.worker = Some(worker),
        Err(error) => preference.outcome.1 = Some(error.to_string()),
    }
    true
}

pub(super) fn maintain(state: &State) -> bool {
    let mut preference = state.sign_in_startup.borrow_mut();
    let Some(worker) = preference.worker.take_if(|worker| worker.is_finished()) else {
        return false;
    };
    preference.outcome = worker.join().unwrap_or_else(|_| {
        (
            None,
            Some("The sign-in startup request did not complete.".into()),
        )
    });
    true
}
