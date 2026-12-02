use super::*;
use crate::{
    devices::Binding,
    runtime::output::SocketGuard,
    transport::openrgb::{ChannelInventory, OpenRgbSession, ZoneSizeWriter},
};
use std::thread::JoinHandle;

pub(super) mod save;

pub(super) struct Pending {
    device: String,
    request: u32,
    context: u64,
    target: Target,
    writer: Option<ZoneSizeWriter>,
    thread: JoinHandle<Result<ChannelInventory, String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Bound(Binding),
    Discovered { identity: String, topology: String },
}

impl Target {
    fn identity(&self) -> &str {
        match self {
            Self::Bound(Binding::OpenRgb { identity, .. }) | Self::Discovered { identity, .. } => {
                identity
            }
            Self::Bound(_) => unreachable!("only OpenRGB bindings are accepted"),
        }
    }

    fn accepts_topology(&self, current: &str) -> bool {
        match self {
            Self::Bound(_) => true,
            Self::Discovered { topology, .. } => topology == current,
        }
    }
}

fn target(app: &App, device: &str) -> Option<Target> {
    if device.starts_with("argb-discovery:") {
        if app.page != Page::Devices || app.native_lighting.is_none() || app.first_run.configuring()
        {
            return None;
        }
        let mut matches = app
            .startup_unconfigured_argb()
            .iter()
            .filter(|entry| entry.setup_ref.as_deref() == Some(device));
        let entry = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        Some(Target::Discovered {
            identity: entry.identity.clone(),
            topology: entry.topology.clone(),
        })
    } else {
        binding(app, device).cloned().map(Target::Bound)
    }
}

fn binding<'a>(app: &'a App, device: &str) -> Option<&'a Binding> {
    if selected_map_device(app) != Some(device) {
        return None;
    }
    let binding = app.native_lighting.as_ref()?.devices.get(device)?;
    matches!(binding, Binding::OpenRgb { .. }).then_some(binding)
}

pub(super) fn available(app: &App) -> Option<&str> {
    let device = selected_map_device(app)?;
    let Binding::OpenRgb { endpoint, .. } = binding(app, device)? else {
        return None;
    };
    app.runtime
        .read(|runtime| runtime.managed_argb_reader(device, *endpoint))
        .map(|_| device)
}

pub(super) fn request(state: &State, device: String, request: u32) -> Result<(), String> {
    let result = start(state, &device, request);
    if let Err(message) = result {
        send(state, &failure(&device, request, &message))?;
    }
    Ok(())
}

fn start(state: &State, device: &str, request: u32) -> Result<(), String> {
    let slot = state.app.try_borrow().map_err(|_| "Редактор занят")?;
    let app = slot.as_ref().ok_or("Нет сессии")?;
    if app.shutdown.active() || app.pending_open.is_some() {
        return Err("Дождитесь завершения текущей операции.".into());
    }
    let target =
        target(app, device).ok_or("Выбранный выход изменился. Откройте настройки снова.")?;
    let (endpoint, access) = match &target {
        Target::Bound(Binding::OpenRgb { endpoint, .. }) => (
            *endpoint,
            app.runtime.read(|runtime| {
                runtime
                    .managed_argb_reader(device, *endpoint)
                    .map(|guard| (guard, runtime.managed_argb_writer(device, *endpoint)))
            }),
        ),
        Target::Discovered { .. } => (
            crate::app::installed::BUNDLED_ENDPOINT,
            app.runtime.read(Runtime::discovered_argb_access),
        ),
        Target::Bound(_) => unreachable!("only OpenRGB bindings are accepted"),
    };
    let (guard, writer) = access.ok_or("Управляемый OpenRGB пока недоступен. Повторите поиск.")?;
    let mut slot = state
        .modern_session
        .try_borrow_mut()
        .map_err(|_| "Интерфейс занят")?;
    let session = slot.as_mut().ok_or("Нет интерфейса")?;
    if session.argb_channels.is_some() || session.argb_save.pending() {
        return Err("Предыдущий запрос ещё завершается. Откройте настройки снова.".into());
    }
    session.argb_save.invalidate();
    let identity = target.identity().to_owned();
    let thread = std::thread::Builder::new()
        .name("openrgb-argb-inventory".into())
        .spawn(move || inventory(endpoint, &identity, guard))
        .map_err(|error| error.to_string())?;
    session.argb_channels = Some(Pending {
        device: device.into(),
        request,
        context: app.context_revision,
        target,
        writer,
        thread,
    });
    Ok(())
}

fn inventory(
    endpoint: std::net::SocketAddr,
    identity: &str,
    guard: SocketGuard,
) -> Result<ChannelInventory, String> {
    guard(None)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut session =
        OpenRgbSession::connect_checked(endpoint, deadline, &|| false, |local, peer| {
            guard(Some((local, peer)))
        })?;
    let channels = session.read_channels(identity, deadline, &|| false)?;
    guard(None)?;
    Ok(channels)
}

fn failure(device: &str, request: u32, message: &str) -> Value {
    json!({"kind":"argb_channels","device":device,"request":request,"status":"failed","message":message})
}

pub(super) fn maintain(state: &State) {
    let pending = {
        let Ok(mut slot) = state.modern_session.try_borrow_mut() else {
            return;
        };
        let Some(session) = slot.as_mut() else { return };
        if !session
            .argb_channels
            .as_ref()
            .is_some_and(|job| job.thread.is_finished())
        {
            return;
        }
        session.argb_channels.take().unwrap()
    };
    let Pending {
        device,
        request,
        context,
        target: expected,
        writer,
        thread,
    } = pending;
    let result = thread
        .join()
        .unwrap_or_else(|_| Err("Не удалось прочитать каналы OpenRGB.".into()));
    let current = state.app.try_borrow().ok().is_some_and(|slot| {
        slot.as_ref().is_some_and(|app| {
            app.context_revision == context && target(app, &device).as_ref() == Some(&expected)
        })
    });
    let reply = match result {
        _ if !current => failure(
            &device,
            request,
            "Выбранный выход изменился. Откройте настройки снова.",
        ),
        Err(message) => failure(&device, request, &message),
        Ok(inventory) => {
            let mut slot = state.modern_session.borrow_mut();
            let Some(session) = slot.as_mut() else { return };
            session
                .argb_save
                .inventory(device, request, context, expected, inventory, writer)
        }
    };
    let _ = send(state, &reply);
}
