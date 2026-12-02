//! Local installed-helper transport adapted from the split-token fixture at 75389d3.
mod pipe;
pub(super) mod protocol;
mod receipt;
#[cfg(test)]
mod tests;

use super::{
    BackendControl, FRESH_MS, HelperChannels, Identity, InstalledStateHistory, Request, Snapshot,
    Status, clock, identity_from_handle, ipc_offer::Offer, parse_control_record, retry, write_json,
    write_live_record,
};
use crate::transport::openrgb::{ConfirmedZoneSize, ZoneSizeRequest};
use pipe::{AttestedPeer, PeerIdentity, Pipe, PipeError, Side, active_ms};
use protocol::{Backend, Command, Control, Frame, Phase, ZoneCommand, ZoneReport};
use serde::{Deserialize, Serialize};
use std::{
    io,
    net::SocketAddr,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr::{null, null_mut},
    sync::Mutex,
    sync::mpsc::SyncSender,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
        WAIT_OBJECT_0,
    },
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
        PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_MESSAGE, SetNamedPipeHandleState,
        },
        Threading::{
            CreateEventW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            WaitForMultipleObjects,
        },
    },
};

pub(super) const OFFER_FILE: &str = "helper-ipc-offer.json";
const RETIREMENT_FILE: &str = "helper-ipc-retirement.json";
const RETIREMENT_WAIT: Duration = Duration::from_secs(35);

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ExitCommand {
    sequence: u64,
    sent_at: u64,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CloseTicket {
    pub(super) nonce: String,
    pub(super) owner: Identity,
    pub(super) helper: Identity,
    command: ExitCommand,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TerminalRetirement {
    exit: CloseTicket,
    finished_at: u64,
}

impl TerminalRetirement {
    fn confirms(&self, ticket: &CloseTicket, now: u64) -> bool {
        self.exit.nonce == ticket.nonce
            && self.exit.owner == ticket.owner
            && self.exit.helper == ticket.helper
            && self.exit.command == ticket.command
            && (ticket.command.sent_at..=now).contains(&self.finished_at)
    }
}

impl CloseTicket {
    pub(super) fn matches_request(&self, request: &Request) -> bool {
        request.version == clock::PROTOCOL
            && request.clock_domain == clock::DOMAIN
            && request.nonce == self.nonce
            && request.parent == self.owner
            && request.timestamp_ms <= self.command.sent_at
            && self.owner.pid != self.helper.pid
            && self.owner.executable == self.helper.executable
            && self.command.sequence != 0
    }

    fn matches_offer(&self, offer: &Offer) -> bool {
        offer.nonce == self.nonce
            && offer.owner == self.owner
            && offer.helper == self.helper
            && offer.epoch == self.helper.created
            && offer.owner_tick <= self.command.sent_at
    }
}

pub(super) fn publish_retirement(
    outbox: &Path,
    request: &Request,
    helper: &Identity,
    command: ExitCommand,
) -> Result<(), String> {
    write_json(
        &outbox.join(RETIREMENT_FILE),
        &TerminalRetirement {
            exit: CloseTicket {
                nonce: request.nonce.clone(),
                owner: request.parent.clone(),
                helper: helper.clone(),
                command,
            },
            finished_at: active_ms().map_err(|error| error.to_string())?,
        },
    )
}

pub(super) fn retirement_observed(outbox: &Path, ticket: &CloseTicket) -> bool {
    let record = super::super::installed_policy::open_ipc_offer(&outbox.join(RETIREMENT_FILE))
        .ok()
        .flatten()
        .and_then(|file| parse_control_record::<TerminalRetirement>(file).ok());
    record.is_some_and(|record| active_ms().is_ok_and(|now| record.confirms(ticket, now)))
}

pub(super) fn prior_retirement_observed(outbox: &Path, ticket: &CloseTicket) -> bool {
    read_offer(&outbox.join(OFFER_FILE))
        .is_ok_and(|offer| offer.is_some_and(|offer| ticket.matches_offer(&offer)))
        && retirement_observed(outbox, ticket)
        && retry::old_processes_absent([ticket.owner.pid, ticket.helper.pid])
}

pub(super) fn confirms_retirement(outbox: &Path, ticket: &CloseTicket) -> bool {
    let deadline = Instant::now() + RETIREMENT_WAIT;
    while Instant::now() < deadline {
        if retirement_observed(outbox, ticket)
            && retry::old_processes_absent([ticket.helper.pid; 2])
        {
            return true;
        }
        thread::sleep(Duration::from_millis(100));
    }
    false
}

const CLIENT_RIGHTS: u32 = 0x0010_0183;
const EXCHANGE_MS: u64 = 600;
const REPLY_BUDGET_MS: u64 = 1_600;

fn next_command(
    now: u64,
    next_heartbeat: u64,
    expected: Option<(u64, Command)>,
    restarting: bool,
    paused: bool,
) -> Option<Command> {
    let waiting = expected.filter(|(sent, _)| now.saturating_sub(*sent) < REPLY_BUDGET_MS);
    if !restarting && !paused {
        return waiting
            .is_none_or(|(_, command)| command != Command::Pause)
            .then_some(Command::Pause);
    }
    (waiting.is_none() && now >= next_heartbeat).then_some(Command::Heartbeat)
}

pub(super) fn read_offer(path: &Path) -> Result<Option<Offer>, String> {
    super::super::installed_policy::open_ipc_offer(path)?
        .map(parse_control_record)
        .transpose()
        .map_err(super::control_error)
}

fn name(offer: &Offer) -> Vec<u16> {
    format!(
        r"\\.\pipe\PrismestraInstalled-{}-{}-{}-{}",
        offer.owner.pid, offer.owner.created, offer.helper.pid, offer.helper.created
    )
    .encode_utf16()
    .chain([0])
    .collect()
}

fn handle(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn process(pid: u32) -> io::Result<OwnedHandle> {
    handle(unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    })
}

fn exact_process(process: &OwnedHandle, pid: u32) -> io::Result<Identity> {
    identity_from_handle(process.as_raw_handle(), pid, |_, _| Ok(())).map_err(io::Error::other)
}

fn attested(process: OwnedHandle, identity: &Identity) -> AttestedPeer {
    AttestedPeer {
        process,
        identity: PeerIdentity {
            pid: identity.pid,
            creation: identity.created,
        },
    }
}

fn pipe_error(error: PipeError) -> io::Error {
    match error {
        PipeError::Policy(error) | PipeError::Io(error) => error,
        error => io::Error::other(format!("{error:?}")),
    }
}

fn create_server(offer: &Offer, logon_sid: &str) -> io::Result<OwnedHandle> {
    if !logon_sid.starts_with("S-1-5-5-")
        || !logon_sid
            .bytes()
            .skip(2)
            .all(|c| c.is_ascii_digit() || c == b'-')
    {
        return Err(io::Error::other("invalid Limited logon SID"));
    }
    let sddl: Vec<_> =
        format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x{CLIENT_RIGHTS:08x};;;{logon_sid})")
            .encode_utf16()
            .chain([0])
            .collect();
    let mut descriptor = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let pipe = handle(unsafe {
        CreateNamedPipeW(
            name(offer).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            128,
            128,
            0,
            &attrs,
        )
    });
    unsafe { LocalFree(descriptor) };
    pipe
}

fn open_client(offer: &Offer) -> io::Result<OwnedHandle> {
    let pipe = handle(unsafe {
        CreateFileW(
            name(offer).as_ptr(),
            CLIENT_RIGHTS,
            0,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            null_mut(),
        )
    })?;
    if unsafe {
        SetNamedPipeHandleState(pipe.as_raw_handle(), &PIPE_READMODE_MESSAGE, null(), null())
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(pipe)
}

fn wait_connect(
    pipe: &OwnedHandle,
    owner: &OwnedHandle,
    deadline: u64,
    stop: impl Fn(),
) -> io::Result<()> {
    let event = handle(unsafe { CreateEventW(null(), 1, 0, null()) })?;
    let mut op = OVERLAPPED {
        hEvent: event.as_raw_handle(),
        ..Default::default()
    };
    if unsafe { ConnectNamedPipe(pipe.as_raw_handle(), &mut op) } != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error().map(|code| code as u32) {
        Some(ERROR_PIPE_CONNECTED) => return Ok(()),
        Some(ERROR_IO_PENDING) => {}
        _ => return Err(error),
    }
    let remaining = active_ms()
        .ok()
        .map_or(0, |now| deadline.saturating_sub(now));
    let handles = [owner.as_raw_handle(), event.as_raw_handle()];
    let ready = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, remaining as u32) }
        == WAIT_OBJECT_0 + 1;
    if !ready {
        stop();
        unsafe { CancelIoEx(pipe.as_raw_handle(), &op) };
    }
    let mut bytes = 0;
    let completed = unsafe { GetOverlappedResult(pipe.as_raw_handle(), &op, &mut bytes, 1) };
    if ready && completed != 0 {
        Ok(())
    } else {
        Err(io::Error::other(
            "Installed IPC connect ended before admission",
        ))
    }
}

pub(super) fn supervise(
    channels: &HelperChannels<'_>,
    request: &Request,
    helper: &Identity,
    start: impl FnOnce(&dyn Fn() -> Result<(), String>) -> Result<(), String>,
    snapshot: impl Fn() -> super::super::managed_backend::Snapshot,
    backend_control: impl Fn(BackendControl),
    zones: impl Fn(Option<(u64, ZoneCommand)>) -> Option<ZoneReport>,
) -> Result<ExitCommand, String> {
    let authority = channels
        .authority
        .ok_or("Installed helper authority unavailable")?;
    let sid = authority.ipc_logon_sid()?;
    let history = std::cell::RefCell::new(InstalledStateHistory::default());
    let snapshot = || {
        let value = snapshot();
        history.borrow_mut().observe(
            channels,
            request.parent.pid,
            (
                value.backend_pid,
                value.ready,
                value.ready_generation,
                value.detail.clone(),
            ),
        );
        value
    };
    let checking_bootstrap = std::cell::Cell::new(true);
    let verify = |pid| {
        if authority.parent_identity(pid)? != request.parent
            || (checking_bootstrap.replace(false)
                && (channels.admission_control("owner-cancel.json", request)?
                    || channels.admission_control("owner-pause.json", request)?))
        {
            return Err("Installed owner changed, paused or cancelled before IPC".into());
        }
        Ok(())
    };
    serve(
        channels.output,
        make_offer(request, helper),
        &sid,
        verify,
        start,
        BackendHooks {
            snapshot: &snapshot,
            control: &backend_control,
            zones: &zones,
        },
    )
    .map_err(|error| error.to_string())
}

fn make_offer(request: &Request, helper: &Identity) -> Offer {
    Offer {
        nonce: request.nonce.clone(),
        owner: request.parent.clone(),
        helper: helper.clone(),
        epoch: helper.created,
        owner_tick: request.timestamp_ms,
    }
}

type ZoneHandler<'a> = dyn Fn(Option<(u64, ZoneCommand)>) -> Option<ZoneReport> + 'a;

struct BackendHooks<'a> {
    snapshot: &'a dyn Fn() -> super::super::managed_backend::Snapshot,
    control: &'a dyn Fn(BackendControl),
    zones: &'a ZoneHandler<'a>,
}

fn serve(
    outbox: &Path,
    offer: Offer,
    logon_sid: &str,
    verify: impl Fn(u32) -> Result<(), String>,
    start: impl FnOnce(&dyn Fn() -> Result<(), String>) -> Result<(), String>,
    hooks: BackendHooks<'_>,
) -> io::Result<ExitCommand> {
    let stop = || (hooks.control)(BackendControl::Stop);
    let mut control = Control::new(offer.epoch, offer.owner_tick, active_ms()?)
        .ok_or_else(|| io::Error::other("Installed IPC bootstrap expired"))?;
    let parent = offer.owner.clone();
    let owner = process(offer.owner.pid)?;
    let server = create_server(&offer, logon_sid)?;
    let path = outbox.join(OFFER_FILE);
    // At most one bounded record per helper. Lease and peer wait do not
    // depend on filesystem completion, even during bootstrap.
    thread::Builder::new()
        .name("backend-helper-ipc-offer".into())
        .spawn(move || {
            let _ = write_live_record(&path, &offer);
        })?;
    wait_connect(&server, &owner, control.deadline(), stop)?;
    let mut pipe = Pipe::admit(
        server,
        Side::Helper,
        |pid| {
            verify(pid).map_err(io::Error::other)?;
            if exact_process(&owner, pid)? != parent {
                return Err(io::Error::other("Installed IPC owner process changed"));
            }
            Ok(attested(owner, &parent))
        },
        stop,
    )
    .map_err(pipe_error)?;
    let mut start = Some(start);
    let mut rejected_zone = None;
    loop {
        let frame = pipe.receive(control.deadline()).map_err(pipe_error)?;
        verify(parent.pid).map_err(io::Error::other)?;
        let current = if matches!(
            frame,
            Frame::Command {
                command: Command::Heartbeat,
                ..
            }
        ) {
            (hooks.snapshot)()
        } else {
            Default::default()
        };
        let report = Backend {
            pid: current.backend_pid.unwrap_or(0),
            generation: current.ready_generation,
            ready: current.ready,
            inventory_confirmed: current.has_recent_inventory(),
            zone: rejected_zone.or_else(|| (hooks.zones)(None)),
        };
        let reply = control
            .accept(frame, active_ms()?, report)
            .ok_or_else(|| io::Error::other("Installed IPC command denied"))?;
        if let Some(start_manager) = start.take() {
            if !matches!(
                frame,
                Frame::Command {
                    command: Command::Heartbeat,
                    ..
                }
            ) {
                return Err(io::Error::other(
                    "Installed IPC stopped before the first Heartbeat",
                ));
            }
            start_manager(&|| {
                pipe.check_start(control.deadline())
                    .map_err(|error| pipe_error(error).to_string())
            })
            .map_err(io::Error::other)?;
        }
        if let Frame::Command {
            command: Command::ConfigureZone(zone),
            seq,
            ..
        } = frame
            && matches!(
                reply,
                Frame::Ack {
                    phase: Phase::Active,
                    ..
                }
            )
        {
            rejected_zone = (hooks.zones)(Some((seq, zone)));
        }
        if let Frame::Ack { phase, .. } = reply {
            match phase {
                Phase::Paused => (hooks.control)(BackendControl::Pause),
                Phase::Closed => stop(),
                Phase::Active => {}
            }
        }
        pipe.offer(reply).map_err(pipe_error)?;
        if let Frame::Command {
            command: Command::Exit,
            seq,
            tick,
            ..
        } = frame
        {
            // Stop was requested before even attempting to publish the ACK.
            let _ = pipe.flush(
                control
                    .deadline()
                    .min(active_ms()?.saturating_add(EXCHANGE_MS)),
            );
            return Ok(ExitCommand {
                sequence: seq,
                sent_at: tick,
            });
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drain {
    helper: u32,
    backend: Option<u32>,
}

impl Drain {
    pub(super) fn complete(self, endpoint: SocketAddr) -> bool {
        retry::old_processes_absent([self.helper, self.backend.unwrap_or(self.helper)])
            && matches!(
                super::super::managed_backend::reserve_listener_conflict(endpoint),
                Ok(None)
            )
    }
}

pub(super) struct Resident<'a> {
    pub(super) retired: Option<Drain>,
    pub(super) highest_epoch: u64,
    retirement_ambiguous: bool,
    pub(super) session: Option<Session<'a>>,
}

pub(super) enum Retirement {
    Unused,
    Acknowledged(CloseTicket),
    Unconfirmed,
}

pub(super) struct Session<'a> {
    pipe: Pipe<'a>,
    epoch: u64,
    sequence: u64,
    expected: Option<(u64, Command)>,
    deadline: u64,
    next_heartbeat: u64,
    heartbeat_attempted: bool,
    paused: bool,
    helper: Identity,
    receipt: receipt::Receipt,
    backend: Option<Backend>,
    zone: Option<(u64, ZoneJob)>,
}

pub(super) struct ZoneJob {
    pub request: ZoneSizeRequest,
    pub pid: u32,
    pub generation: u64,
    pub send_until: Instant,
    pub reply: SyncSender<Result<ConfirmedZoneSize, String>>,
}

pub(super) type ZoneInbox = Mutex<Option<ZoneJob>>;

impl<'a> Resident<'a> {
    pub(super) fn new() -> Self {
        Self {
            retired: None,
            highest_epoch: 0,
            retirement_ambiguous: false,
            session: None,
        }
    }

    pub(super) fn open(
        &mut self,
        offer: Offer,
        request: &Request,
        output: &'a Mutex<Snapshot>,
    ) -> io::Result<()> {
        if offer.epoch <= self.highest_epoch || offer.epoch != offer.helper.created {
            return Err(io::Error::other(
                "Installed IPC offer epoch is retired or invalid",
            ));
        }
        let self_process = process(request.parent.pid)?;
        let owner = exact_process(&self_process, request.parent.pid)?;
        let helper = process(offer.helper.pid)?;
        let helper_identity = exact_process(&helper, offer.helper.pid)?;
        let now = active_ms()?;
        let deadline = offer
            .admit(request, &owner, &helper_identity, offer.epoch, now)
            .ok_or_else(|| {
                io::Error::other("Installed IPC offer does not match the live helper")
            })?;
        // Retire this offer epoch even if connecting to its pipe fails.
        self.highest_epoch = offer.epoch;
        self.retired = Some(Drain {
            helper: helper_identity.pid,
            backend: None,
        });
        invalidate(output);
        let client = open_client(&offer)?;
        let pipe = Pipe::admit(
            client,
            Side::Resident,
            |pid| {
                if pid != offer.helper.pid || exact_process(&helper, pid)? != offer.helper {
                    return Err(io::Error::other(
                        "Installed IPC kernel server differs from offer",
                    ));
                }
                Ok(attested(helper, &offer.helper))
            },
            move || invalidate(output),
        )
        .map_err(pipe_error)?;
        self.session = Some(Session {
            pipe,
            epoch: offer.epoch,
            sequence: 0,
            expected: None,
            deadline,
            next_heartbeat: now,
            heartbeat_attempted: false,
            paused: false,
            helper: offer.helper,
            receipt: receipt::Receipt::default(),
            backend: None,
            zone: None,
        });
        Ok(())
    }

    pub(super) fn tick(
        &mut self,
        request: &Request,
        restarting: bool,
        argb: &ZoneInbox,
        current: &Mutex<Snapshot>,
    ) -> io::Result<Option<Status>> {
        let session = self.session.as_mut().expect("installed IPC session");
        let status = session.tick(request, restarting, argb, current)?;
        if let Some(pid) = status.as_ref().and_then(|status| status.backend_pid)
            && let Some(drain) = &mut self.retired
        {
            drain.backend = Some(pid);
        }
        Ok(status)
    }

    pub(super) fn record_published(
        &mut self,
        status: &Status,
        observed: u64,
        resident_generation: u64,
    ) {
        let session = self.session.as_mut().expect("installed IPC session");
        if status.ready
            && let Some(backend) = status.backend_pid
        {
            session.receipt.ready(
                session.epoch,
                session.helper.pid,
                receipt::Sample {
                    seq: session.sequence,
                    tick: status.timestamp_ms,
                    observed,
                    backend,
                    manager_generation: status.ready_generation,
                },
                resident_generation,
            );
        } else {
            session.receipt.not_ready();
        }
    }

    pub(super) fn exit(
        &mut self,
        request: &Request,
        persist: impl FnOnce(&CloseTicket),
    ) -> Retirement {
        let mut confirmed = None;
        let mut acknowledged = false;
        let heartbeat_attempted = self.retirement_ambiguous
            || self
                .session
                .as_ref()
                .is_some_and(|session| session.heartbeat_attempted);
        if let Some(session) = self.session.as_mut()
            && let Ok(now) = active_ms()
        {
            let until = session.deadline.min(now.saturating_add(EXCHANGE_MS));
            if session.pipe.flush(until).is_ok()
                && let Ok(now) = active_ms()
                && session.send(Command::Exit, now).is_ok()
            {
                while let Ok(frame) = session.pipe.receive(until) {
                    if active_ms().is_ok_and(|at| {
                        frame.ack_for(session.epoch, session.sequence, at) == Some(Phase::Closed)
                    }) {
                        acknowledged = true;
                        if session.heartbeat_attempted && !self.retirement_ambiguous {
                            let ticket = CloseTicket {
                                nonce: request.nonce.clone(),
                                owner: request.parent.clone(),
                                helper: session.helper.clone(),
                                command: ExitCommand {
                                    sequence: session.sequence,
                                    sent_at: now,
                                },
                            };
                            persist(&ticket);
                            confirmed = Some(ticket);
                        }
                        break;
                    }
                }
            }
        }
        if let Some(mut session) = self.session.take() {
            session.pipe.close();
            session.receipt.finish(session.epoch, session.helper.pid);
            receipt::event(
                "ipc_exit",
                session.epoch,
                session.helper.pid,
                format_args!(
                    "seq={} ack={acknowledged} retirement_candidate={}",
                    session.sequence,
                    confirmed.is_some()
                ),
            );
        }
        match confirmed {
            Some(ticket) => Retirement::Acknowledged(ticket),
            None if !heartbeat_attempted => Retirement::Unused,
            None => Retirement::Unconfirmed,
        }
    }

    pub(super) fn lost(&mut self) {
        if let Some(mut session) = self.session.take() {
            // A later helper's Exit cannot prove retirement of a manager that
            // could have started on this connection.
            self.retirement_ambiguous |= session.heartbeat_attempted;
            session.pipe.close();
            session.receipt.finish(session.epoch, session.helper.pid);
            receipt::event(
                "ipc_loss",
                session.epoch,
                session.helper.pid,
                format_args!("last_sent_seq={}", session.sequence),
            );
        }
    }
}

fn invalidate(output: &Mutex<Snapshot>) {
    let mut snapshot = output.lock().unwrap_or_else(|p| p.into_inner());
    snapshot.ready = false;
    snapshot.backend_pid = None;
    snapshot.detail = "Waiting for authenticated backend IPC".into();
}

impl Session<'_> {
    fn send(&mut self, command: Command, now: u64) -> Result<(), PipeError> {
        // Even a failed attempt may have put the first Heartbeat in flight.
        self.heartbeat_attempted |= command == Command::Heartbeat;
        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Installed IPC sequence overflow"))?;
        self.pipe.offer(Frame::Command {
            epoch: self.epoch,
            seq: sequence,
            tick: now,
            command,
        })?;
        self.sequence = sequence;
        self.expected = Some((now, command));
        Ok(())
    }

    fn tick(
        &mut self,
        request: &Request,
        restarting: bool,
        argb: &ZoneInbox,
        current: &Mutex<Snapshot>,
    ) -> io::Result<Option<Status>> {
        let now = active_ms()?;
        if now >= self.deadline {
            return Err(io::Error::other("Installed IPC deadline expired"));
        }
        if let Some(command) = next_command(
            now,
            self.next_heartbeat,
            self.expected,
            restarting,
            self.paused,
        ) {
            let request = if command == Command::Heartbeat && restarting && self.zone.is_none() {
                let job = argb.lock().unwrap_or_else(|p| p.into_inner()).take();
                job.and_then(|job| {
                    let snapshot = current.lock().unwrap_or_else(|p| p.into_inner());
                    let valid = Instant::now() < job.send_until
                        && snapshot.ready
                        && (snapshot.backend_pid, snapshot.ready_generation)
                            == (Some(job.pid), job.generation);
                    let command = self
                        .backend
                        .filter(|backend| valid && backend.ready && backend.pid == job.pid)
                        .and_then(|backend| {
                            ZoneCommand::new(backend.pid, backend.generation, &job.request)
                        });
                    if let Some(command) = command {
                        Some((job, Command::ConfigureZone(command)))
                    } else {
                        let _ = job.reply.send(Err(
                            "Владелец OpenRGB изменился. Откройте настройки снова.".into(),
                        ));
                        None
                    }
                })
            } else {
                None
            };
            let to_send = request.as_ref().map_or(command, |(_, command)| *command);
            match self.send(to_send, now) {
                Ok(()) => {
                    self.next_heartbeat = now.saturating_add(EXCHANGE_MS);
                    if let Some((job, _)) = request {
                        self.zone = Some((self.sequence, job));
                    }
                }
                // Pause remains requested until acknowledged. Let the
                // overlapped poll finish the prior write before retrying it.
                Err(PipeError::Busy) => {
                    if let Some((job, _)) = request {
                        let mut inbox = argb.lock().unwrap_or_else(|p| p.into_inner());
                        if inbox.is_none() {
                            *inbox = Some(job);
                        }
                    }
                }
                Err(error) => return Err(pipe_error(error)),
            }
        }
        let Some(frame) = self
            .pipe
            .poll(self.deadline.min(now.saturating_add(200)))
            .map_err(pipe_error)?
        else {
            return Ok(None);
        };
        let observed = active_ms()?;
        let Some((sent, command)) = self.expected else {
            return Ok(None);
        };
        if command == Command::Pause
            && frame.ack_for(self.epoch, self.sequence, observed) == Some(Phase::Paused)
        {
            self.paused = true;
            self.expected = None;
            self.receipt.finish(self.epoch, self.helper.pid);
            receipt::event(
                "ipc_pause",
                self.epoch,
                self.helper.pid,
                format_args!("seq={} observed_ms={observed}", self.sequence),
            );
            return Ok(None);
        }
        if matches!(command, Command::ConfigureZone(_))
            && frame.ack_for(self.epoch, self.sequence, observed) == Some(Phase::Active)
        {
            self.expected = None;
            self.next_heartbeat = observed;
            return Ok(None);
        }
        let Some(reply) = frame.reply_for(self.epoch, self.sequence, observed) else {
            return Ok(None);
        };
        let Frame::Ready { tick, .. } = frame else {
            return Ok(None);
        };
        if command != Command::Heartbeat
            || tick < sent
            || !clock::fresh(tick, observed, FRESH_MS)
            || observed.saturating_sub(sent) >= REPLY_BUDGET_MS
        {
            return Ok(None);
        }
        self.expected = None;
        self.deadline = sent
            .checked_add(clock::LEASE_MS)
            .ok_or_else(|| io::Error::other("IPC deadline overflow"))?;
        self.backend = Some(reply.backend);
        if let Some(report) = reply.backend.zone
            && self
                .zone
                .as_ref()
                .is_some_and(|(sequence, _)| *sequence == report.sequence)
        {
            let (_, job) = self.zone.take().unwrap();
            let result = report
                .observed()
                .map(|topology| ConfirmedZoneSize {
                    controller: job.request.controller,
                    topology,
                    zone: job.request.zone,
                    leds: job.request.leds,
                })
                .ok_or_else(|| {
                    "OpenRGB не подтвердил сохранение. Проверьте текущий размер канала.".into()
                });
            let _ = job.reply.send(result);
        }
        Ok(Some(Status {
            version: request.version,
            clock_domain: request.clock_domain.clone(),
            nonce: request.nonce.clone(),
            parent: request.parent.clone(),
            helper: self.helper.clone(),
            timestamp_ms: tick,
            ready_generation: reply.backend.generation,
            ready: restarting && reply.backend.ready,
            backend_pid: (reply.backend.pid != 0).then_some(reply.backend.pid),
            inventory_confirmed: reply.backend.inventory_confirmed,
            detail: "Authenticated backend IPC".into(),
        }))
    }
}
