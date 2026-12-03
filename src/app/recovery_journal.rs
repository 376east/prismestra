//! Bounded, read-only view of the local RGB recovery receipts.
use super::assets::digest;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    mem::size_of,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, ERROR_TIMEOUT, GetLastError},
        System::EventLog::*,
    },
    core::w,
};

pub(crate) const EVENT_ID: u32 = 6;
const MAX_ENTRIES: usize = 48;
const MAX_EVENTS: usize = 256;
const MAX_MESSAGE: usize = 256;
const MAX_QUERY_TIME: Duration = Duration::from_millis(750);
const FILETIME_EPOCH: u64 = 116_444_736_000_000_000;

pub(crate) type KnownOutputs = BTreeMap<String, String>;

pub(crate) fn output_token(id: &str, binding: &crate::devices::Binding) -> Result<String, String> {
    let input = serde_json::to_vec(&("prismestra-rgb-journal-v2", id, binding))
        .map_err(|error| error.to_string())?;
    Ok(digest(&input).as_str()[..16].to_owned())
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    attribution: &'static str,
    device_id: String,
    occurred_at_utc_ms: u64,
    event: &'static str,
    incident_id: String,
    from_generation: String,
    generation: String,
    build_version: String,
    revision: Option<String>,
}

fn decode(outputs: &KnownOutputs, filetime: u64, message: &str) -> Option<Entry> {
    if message.len() > MAX_MESSAGE || !message.is_ascii() {
        return None;
    }
    let mut fields = BTreeMap::new();
    for field in message.split_ascii_whitespace() {
        let (key, value) = field.split_once('=')?;
        if fields.insert(key, value).is_some() {
            return None;
        }
    }
    let read = |key| fields.get(key).copied();
    if read("v") != Some("2") {
        return None;
    }
    let hex = |key| u64::from_str_radix(read(key)?, 16).ok();
    let device_id = outputs.get(read("output")?)?.clone();
    let pid: u32 = read("pid")?.parse().ok().filter(|pid| *pid != 0)?;
    let (incident, lost, generation, now) =
        (hex("incident")?, hex("from")?, hex("gen")?, hex("at_us")?);
    let event = match read("event")? {
        "rgb_frame_lost" if lost != 0 && lost == generation && incident == now => "frame_lost",
        "rgb_frame_resumed" if lost != 0 && generation > lost && now >= incident => "frame_resumed",
        _ => return None,
    };
    let version = read("ver")?;
    if version.len() > 24
        || version.split('.').count() != 3
        || !version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let revision = match read("revision")? {
        "unavailable" => None,
        value if value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            Some(value.to_ascii_lowercase())
        }
        _ => return None,
    };
    let key = format!(
        "{pid:x}:{}:{incident:x}:{lost:x}:{}",
        read("output")?,
        revision.as_deref().unwrap_or(version)
    );
    Some(Entry {
        attribution: "verified",
        device_id,
        occurred_at_utc_ms: filetime.checked_sub(FILETIME_EPOCH)? / 10_000,
        event,
        incident_id: digest(key.as_bytes()).as_str()[..24].to_owned(),
        from_generation: lost.to_string(),
        generation: generation.to_string(),
        build_version: version.into(),
        revision,
    })
}

#[cfg(test)]
pub(crate) fn decode_fixture(outputs: &KnownOutputs, message: &str) -> Option<Entry> {
    decode(outputs, FILETIME_EPOCH, message)
}

struct LogHandle(EVT_HANDLE);
impl LogHandle {
    fn new(raw: EVT_HANDLE) -> Option<Self> {
        (raw != 0).then(|| Self(raw))
    }
}
impl Drop for LogHandle {
    fn drop(&mut self) {
        // The query, context and individual events are all owned by this worker.
        unsafe { EvtClose(self.0) };
    }
}

// Align the EVT_VARIANT array and cap unusually large records.
#[repr(align(8))]
struct RenderBuffer([u8; 4096]);

fn render_values<'a>(
    context: &LogHandle,
    event: &LogHandle,
    buffer: &'a mut RenderBuffer,
) -> Option<(&'a [u8], usize)> {
    let mut used = 0;
    let mut count = 0;
    let ok = unsafe {
        EvtRender(
            context.0,
            event.0,
            EvtRenderEventValues,
            buffer.0.len() as u32,
            buffer.0.as_mut_ptr().cast(),
            &mut used,
            &mut count,
        )
    };
    let data = buffer.0.get(..used as usize)?;
    let count = count as usize;
    if ok == 0 || count > data.len() / size_of::<EVT_VARIANT>() {
        return None;
    }
    Some((data, count))
}

struct RenderContexts {
    system: LogHandle,
    user: LogHandle,
}

fn render(context: &RenderContexts, event: &LogHandle) -> Option<(u64, String)> {
    let mut buffer = RenderBuffer([0; 4096]);
    let (data, count) = render_values(&context.system, event, &mut buffer)?;
    let index = EvtSystemTimeCreated as usize;
    if index >= count {
        return None;
    }
    let timestamp = unsafe { data.as_ptr().cast::<EVT_VARIANT>().add(index).read() };
    let (data, count) = render_values(&context.user, event, &mut buffer)?;
    if count != 1 {
        return None;
    }
    let message = unsafe { data.as_ptr().cast::<EVT_VARIANT>().read() };
    if timestamp.Type != EvtVarTypeFileTime as u32 || message.Type != EvtVarTypeString as u32 {
        return None;
    }
    // EvtRender places the string in its caller-owned buffer. Validate its bounds
    // before treating that part of the buffer as UTF-16.
    let (time, string) = unsafe { (timestamp.Anonymous.FileTimeVal, message.Anonymous.StringVal) };
    let offset = string.addr().checked_sub(data.as_ptr().addr())?;
    if offset % 2 != 0 || offset < size_of::<EVT_VARIANT>() {
        return None;
    }
    let words = data
        .get(offset..)?
        .as_chunks::<2>()
        .0
        .iter()
        .take(MAX_MESSAGE + 1)
        .copied()
        .map(u16::from_le_bytes)
        .collect::<Vec<_>>();
    let end = words.iter().position(|unit| *unit == 0)?;
    Some((time, String::from_utf16(&words[..end]).ok()?))
}

type LogError = (&'static str, u32);

fn query(id: u32) -> Result<LogHandle, LogError> {
    let expression =
        format!("*[System[Provider[@Name='Prismestra Installed Backend'] and EventID={id}]]");
    let expression = expression.encode_utf16().chain([0]).collect::<Vec<_>>();
    LogHandle::new(unsafe {
        EvtQuery(
            0,
            w!("Application"),
            expression.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        )
    })
    .ok_or_else(|| ("EvtQuery", unsafe { GetLastError() }))
}

fn render_context() -> Result<RenderContexts, LogError> {
    let open = |flags| {
        LogHandle::new(unsafe { EvtCreateRenderContext(0, std::ptr::null(), flags) })
            .ok_or_else(|| ("EvtCreateRenderContext", unsafe { GetLastError() }))
    };
    Ok(RenderContexts {
        system: open(EvtRenderContextSystem)?,
        user: open(EvtRenderContextUser)?,
    })
}

fn next_event(query: &LogHandle, remaining: Duration) -> Result<LogHandle, u32> {
    let mut raw = 0;
    let mut returned = 0;
    if unsafe {
        EvtNext(
            query.0,
            1,
            &mut raw,
            remaining.as_millis() as u32,
            0,
            &mut returned,
        )
    } == 0
    {
        return Err(unsafe { GetLastError() });
    }
    LogHandle::new(raw).ok_or(0)
}

pub(crate) fn read(outputs: &KnownOutputs) -> Result<(Vec<Entry>, bool), LogError> {
    if outputs.is_empty() {
        return Ok((Vec::new(), false));
    }
    let query = query(EVENT_ID)?;
    let context = render_context()?;
    let mut entries = Vec::new();
    let start = Instant::now();
    for _ in 0..MAX_EVENTS {
        let Some(remaining) = MAX_QUERY_TIME.checked_sub(start.elapsed()) else {
            break;
        };
        let event = match next_event(&query, remaining) {
            Ok(event) => event,
            Err(ERROR_NO_MORE_ITEMS) => return Ok((entries, false)),
            Err(ERROR_TIMEOUT) => return Ok((entries, true)),
            Err(code) => return Err(("EvtNext", code)),
        };
        if let Some(entry) =
            render(&context, &event).and_then(|(time, message)| decode(outputs, time, &message))
        {
            if entries.len() == MAX_ENTRIES {
                break;
            }
            entries.push(entry);
        }
    }
    Ok((entries, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wled(endpoint: &str) -> crate::devices::Binding {
        crate::devices::Binding::WledDdp {
            endpoint: endpoint.parse().unwrap(),
            controller: None,
        }
    }

    #[test]
    fn recovery_journal_projects_only_paired_events_for_known_outputs() {
        let output = output_token("fixture-rgb", &wled("127.0.0.1:4048")).unwrap();
        let outputs = KnownOutputs::from([(output.clone(), "fixture-rgb".into())]);
        let first = format!(
            "event=rgb_frame_lost pid=20 output={output} incident=20 from=2 gen=2 at_us=20 ver=0.2.4 revision=unavailable v=2"
        );
        let second = format!(
            "event=rgb_frame_resumed pid=20 output={output} incident=20 from=2 gen=10 at_us=40 ver=0.2.4 revision=unavailable v=2 queue_dropped=1"
        );
        let lost = decode(&outputs, FILETIME_EPOCH + 100_000, &first).unwrap();
        let resumed = decode(&outputs, FILETIME_EPOCH + 350_000, &second).unwrap();
        assert_eq!(lost.incident_id, resumed.incident_id);
        assert_eq!(lost.event, "frame_lost");
        assert_eq!(resumed.event, "frame_resumed");
        assert_eq!(resumed.generation, "16");
        assert_eq!(resumed.from_generation, "2");
        assert_eq!(resumed.occurred_at_utc_ms, 35);
        assert_eq!(resumed.device_id, "fixture-rgb");
        let result = serde_json::to_value(resumed).unwrap();
        assert!(result.get("pid").is_none());
        assert!(result.get("output").is_none());
        assert!(result["revision"].is_null());
        assert_eq!(result["attribution"], "verified");
        assert!(decode(&KnownOutputs::new(), FILETIME_EPOCH, &first).is_none());
        for invalid in [
            format!("{first} pid=21"),
            first.replace(" v=2", ""),
            second.replace("gen=10", "gen=2"),
            first.replace("ver=0.2.4", r"ver=C:\Private\build"),
        ] {
            assert!(decode(&outputs, FILETIME_EPOCH, &invalid).is_none());
        }
    }

    #[test]
    fn recovery_journal_never_attributes_same_id_from_a_different_binding() {
        let id = "rgb";
        let a = output_token(id, &wled("127.0.0.1:4048")).unwrap();
        let b = output_token(id, &wled("127.0.0.2:4048")).unwrap();
        assert_ne!(a, b);
        let event_a = format!(
            "event=rgb_frame_lost pid=20 output={a} incident=20 from=2 gen=2 at_us=20 ver=0.2.4 revision=unavailable v=2"
        );
        let current = KnownOutputs::from([(b, id.into())]);
        assert!(decode(&current, FILETIME_EPOCH, &event_a).is_none());
        let original = KnownOutputs::from([(a, id.into())]);
        assert_eq!(
            decode(&original, FILETIME_EPOCH, &event_a)
                .unwrap()
                .device_id,
            id
        );
        let legacy = event_a.replace(" v=2", "");
        assert!(decode(&original, FILETIME_EPOCH, &legacy).is_none());

        // OpenRGB's lease key deliberately ignores the server endpoint. The
        // diagnostic identity still needs to distinguish those bindings.
        let openrgb = |endpoint: &str| crate::devices::Binding::OpenRgb {
            endpoint: endpoint.parse().unwrap(),
            identity: "1".repeat(64),
            topology: "2".repeat(64),
        };
        let a = openrgb("127.0.0.1:6742");
        let b = openrgb("127.0.0.2:6742");
        assert_eq!(a.endpoint_keys(), b.endpoint_keys());
        assert_ne!(output_token(id, &a).unwrap(), output_token(id, &b).unwrap());
    }

    #[test]
    #[ignore = "Read-only local Windows Application journal smoke test"]
    fn native_recovery_journal_can_query_an_unknown_output_without_writing_events() {
        let outputs = KnownOutputs::from([(
            output_token("fixture-no-such-output", &wled("127.0.0.1:4048")).unwrap(),
            "fixture-no-such-output".into(),
        )]);
        let (rows, _) = read(&outputs).expect("Application log query available");
        assert!(rows.is_empty());
    }

    #[test]
    #[ignore = "Requires an existing event 3 from the same classic provider"]
    fn native_recovery_journal_renders_the_provider_timestamp_and_insertion_string() {
        let query = query(3).unwrap();
        let context = render_context().unwrap();
        let event = next_event(&query, MAX_QUERY_TIME).expect("an existing backend event");
        let (time, message) = render(&context, &event).expect("the expected two event fields");
        assert!(time > FILETIME_EPOCH);
        assert!(!message.is_empty());
    }
}
