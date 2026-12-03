use super::App;
use crate::{
    app::{ambient_windows::Binding, document::Document, lighting_outputs::Local},
    capture::{Monitor, windows},
    devices::Driver,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub(super) const CHANGED: &str =
    "Screen monitor suggestion changed. Review the current source and try again.";
pub(super) const OUTPUT_ON: &str =
    "Turn off the screen output before applying a suggested monitor.";

struct Display {
    monitor: Monitor,
    identity: Option<(String, String)>,
}
fn inventory() -> Result<Vec<Display>, String> {
    Ok(windows::monitors()?
        .into_iter()
        .map(|monitor| Display {
            identity: windows::monitor_identity(&monitor.device_name),
            monitor,
        })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    Applied,
    Unavailable,
    ChoiceRequired,
    Suggested,
}
#[derive(Serialize)]
pub(super) struct Snapshot<'a> {
    source: &'a str,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    offer: Option<String>,
}
struct Target<'a> {
    device: &'a str,
    source: &'a str,
    output_off: bool,
}
fn target<'a>(document: &'a Document, device: &str) -> Option<Target<'a>> {
    let device = document
        .lighting
        .setup
        .devices
        .iter()
        .find(|d| d.id == device)?;
    if !matches!(device.driver, Driver::SkydimoSerial { .. }) {
        return None;
    }
    let route = document
        .ambient
        .routes
        .iter()
        .find(|route| route.device == device.id && !route.scene_edges)?;
    Some(Target {
        device: &device.id,
        source: &route.source,
        output_off: !device.enabled
            && !document
                .ambient
                .routes
                .iter()
                .any(|entry| entry.source == route.source && entry.enabled && !entry.scene_edges),
    })
}
fn binding<'a>(local: &'a Local, source: &str) -> Option<&'a Binding> {
    local
        .monitors
        .monitors
        .iter()
        .find(|entry| entry.source == source)
}
fn label(display: &Display) -> String {
    let name = display
        .identity
        .as_ref()
        .map(|(_, label)| label.trim())
        .filter(|label| !label.is_empty())
        .unwrap_or(&display.monitor.device_name);
    format!(
        "{} · {}×{}",
        name, display.monitor.width, display.monitor.height
    )
}
fn token(profile: u64, target: &Target<'_>, display: &Display, identity: &str) -> String {
    let mut sha = Sha256::new();
    sha.update(profile.to_le_bytes());
    for field in [
        target.device,
        target.source,
        &display.monitor.device_name,
        identity,
    ] {
        sha.update(field.as_bytes());
        sha.update([0]);
    }
    sha.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn choose<'a>(
    profile: u64,
    target: &Target<'a>,
    applied: Option<&Binding>,
    manual_pending: bool,
    displays: &[Display],
) -> Snapshot<'a> {
    let mut result = Snapshot {
        source: target.source,
        status: Status::Unavailable,
        label: None,
        offer: None,
    };
    if let Some(applied) = applied {
        let mut matching = displays.iter().filter(|display| {
            display
                .monitor
                .device_name
                .eq_ignore_ascii_case(&applied.device_name)
                && applied.fingerprint.as_ref().is_none_or(|expected| {
                    display
                        .identity
                        .as_ref()
                        .is_some_and(|(current, _)| current == expected)
                })
        });
        if let Some(display) = matching.next()
            && matching.next().is_none()
        {
            result.status = Status::Applied;
            result.label = Some(label(display));
        }
    } else if let [display] = displays
        && let Some((identity, _)) = &display.identity
        && !manual_pending
        && target.output_off
    {
        result.status = Status::Suggested;
        result.label = Some(label(display));
        result.offer = Some(token(profile, target, display, identity));
    } else if !displays.is_empty() {
        result.status = Status::ChoiceRequired;
    }
    result
}

fn confirm(
    profile: u64,
    target: &Target<'_>,
    local: &Local,
    manual_pending: bool,
    displays: &[Display],
    offer: &str,
) -> Result<Local, String> {
    if !target.output_off {
        return Err(OUTPUT_ON.into());
    }
    let choice = choose(
        profile,
        target,
        binding(local, target.source),
        manual_pending,
        displays,
    );
    if choice.offer.as_deref() != Some(offer) {
        return Err(CHANGED.into());
    }
    let display = &displays[0];
    let mut candidate = local.clone();
    candidate.monitors.monitors.push(Binding {
        source: target.source.into(),
        device_name: display.monitor.device_name.clone(),
        fingerprint: display.identity.as_ref().map(|(id, _)| id.clone()),
    });
    Ok(candidate)
}

impl App {
    fn pending_manual_monitor(&self, document: &Document, source: &str) -> bool {
        self.saved_pair
            .as_ref()
            .and_then(|saved| saved.local.as_ref())
            .is_some_and(|saved| binding(saved, source).is_some())
            || self
                .connections
                .monitor_draft_blocks_offer(document, source)
    }

    pub(super) fn screen_binding_snapshot(&self) -> Option<Snapshot<'_>> {
        let local = self.native_lighting.as_ref()?;
        self.installed_profile_root.as_ref()?;
        if self.preview_owner.is_some() {
            return None;
        }
        let editor = self.editor.as_ref()?;
        let target = target(&editor.document, editor.selected_connection_device()?)?;
        let displays = inventory().unwrap_or_default();
        let applied = binding(local, target.source);
        let manual_pending = applied.is_none()
            && target.output_off
            && displays.len() == 1
            && self.pending_manual_monitor(&editor.document, target.source);
        Some(choose(
            self.profile_revision,
            &target,
            applied,
            manual_pending,
            &displays,
        ))
    }

    pub(super) fn confirm_screen_binding(
        &self,
        document: &Document,
        offer: &str,
    ) -> Result<Local, String> {
        let local = self.native_lighting.as_ref().ok_or(CHANGED)?;
        let device = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selected_connection_device())
            .ok_or(CHANGED)?;
        if self.installed_profile_root.is_none()
            || self.preview_owner.is_some()
            || offer.len() != 64
        {
            return Err(CHANGED.into());
        }
        let target = target(document, device).ok_or(CHANGED)?;
        let displays = inventory().map_err(|_| CHANGED)?;
        confirm(
            self.profile_revision,
            &target,
            local,
            self.pending_manual_monitor(document, target.source),
            &displays,
            offer,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(name: &str, fingerprint: char) -> Display {
        Display {
            monitor: Monitor {
                device_name: name.into(),
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
            },
            identity: Some((fingerprint.to_string().repeat(64), "Fixture display".into())),
        }
    }
    fn target() -> Target<'static> {
        Target {
            device: "skydimo",
            source: "screen-1",
            output_off: true,
        }
    }
    fn local() -> Local {
        Local {
            version: 1,
            devices: Default::default(),
            monitors: crate::app::ambient_windows::Bindings {
                monitors: vec![Binding {
                    source: "other-screen".into(),
                    device_name: r"\\.\DISPLAY3".into(),
                    fingerprint: None,
                }],
            },
            door_brightness: 75,
        }
    }

    #[test]
    fn one_monitor_is_suggested_then_applied_on_reopen_with_the_same_map() {
        let target = target();
        let displays = [display(r"\\.\DISPLAY7", 'a')];
        let before = local();
        let suggested = choose(3, &target, None, false, &displays);
        assert!(matches!(suggested.status, Status::Suggested));
        assert_eq!(
            suggested.label.as_deref(),
            Some("Fixture display · 1920×1080")
        );
        let accepted = confirm(
            3,
            &target,
            &before,
            false,
            &displays,
            suggested.offer.as_deref().unwrap(),
        )
        .unwrap();
        let decoded: Local =
            serde_json::from_slice(&serde_json::to_vec(&accepted).unwrap()).unwrap();
        assert_eq!(decoded.monitors.monitors[0], before.monitors.monitors[0]);
        let applied = binding(&decoded, target.source).unwrap();
        assert_eq!(applied.device_name, r"\\.\DISPLAY7");
        assert_eq!(
            applied.fingerprint.as_deref(),
            Some("a".repeat(64).as_str())
        );
        let reopened = choose(3, &target, Some(applied), false, &displays);
        let wire = serde_json::to_value(reopened).unwrap();
        assert_eq!(wire["source"], "screen-1");
        assert_eq!(wire["status"], "applied");
        assert!(wire.get("offer").is_none());
        assert!(wire.get("fingerprint").is_none());
    }

    #[test]
    fn stale_offer_cannot_switch_profile_source_or_display_even_with_same_gdi_name() {
        let mut target = target();
        let original = [display(r"\\.\DISPLAY7", 'a')];
        let offered = choose(3, &target, None, false, &original).offer.unwrap();
        let before = local();
        for displays in [
            vec![],
            vec![display(r"\\.\DISPLAY7", 'b')],
            vec![display(r"\\.\DISPLAY8", 'a')],
            vec![display(r"\\.\DISPLAY7", 'a'), display(r"\\.\DISPLAY8", 'b')],
        ] {
            assert_eq!(
                confirm(3, &target, &before, false, &displays, &offered),
                Err(CHANGED.into())
            );
        }
        assert_eq!(
            confirm(4, &target, &before, false, &original, &offered),
            Err(CHANGED.into())
        );
        assert_eq!(
            confirm(3, &target, &before, true, &original, &offered),
            Err(CHANGED.into())
        );
        target.source = "other-screen";
        assert_eq!(
            confirm(3, &target, &before, false, &original, &offered),
            Err(CHANGED.into())
        );
        target.source = "screen-1";
        target.output_off = false;
        assert_eq!(
            confirm(3, &target, &before, false, &original, &offered),
            Err(OUTPUT_ON.into())
        );
        assert_eq!(before, local());
    }

    #[test]
    fn manual_binding_takes_precedence_and_ambiguous_or_unidentified_inventory_never_offers() {
        let target = target();
        let original = [display(r"\\.\DISPLAY7", 'a')];
        let manual = Binding {
            source: target.source.into(),
            device_name: r"\\.\DISPLAY8".into(),
            fingerprint: None,
        };
        let available = [display(r"\\.\DISPLAY7", 'a'), display(r"\\.\DISPLAY8", 'b')];
        assert!(matches!(
            choose(3, &target, Some(&manual), false, &available).status,
            Status::Applied
        ));
        let missing = choose(3, &target, Some(&manual), false, &original);
        assert!(matches!(missing.status, Status::Unavailable));
        assert!(missing.offer.is_none());
        assert!(matches!(
            choose(3, &target, None, false, &available).status,
            Status::ChoiceRequired
        ));
        let unidentified = Display {
            identity: None,
            monitor: display(r"\\.\DISPLAY9", 'c').monitor,
        };
        assert!(matches!(
            choose(3, &target, None, false, &[unidentified]).status,
            Status::ChoiceRequired
        ));
        let guarded = Binding {
            fingerprint: Some("b".repeat(64)),
            ..manual
        };
        let same_alias_wrong_monitor = [display(r"\\.\DISPLAY8", 'c')];
        assert!(matches!(
            choose(3, &target, Some(&guarded), false, &same_alias_wrong_monitor).status,
            Status::Unavailable
        ));
    }
}
