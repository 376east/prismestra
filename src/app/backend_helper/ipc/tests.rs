use super::*;
use crate::app::backend_helper::{
    Backend as BackendOwner, ControlRead, Inner, NEXT, Polled, Proxy, StatusPoll, identity,
    read_json_typed,
};
use std::{
    fs::{self, OpenOptions},
    net::TcpListener,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::PathBuf,
    process::{Child, Command as Program, Stdio},
    sync::{Arc, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

#[test]
fn terminal_retirement_must_follow_the_acknowledged_exit_of_the_exact_helper() {
    let owner = Identity {
        pid: 10,
        created: 11,
        executable: PathBuf::from("fixture.exe"),
    };
    let helper = Identity {
        pid: 20,
        created: 21,
        executable: owner.executable.clone(),
    };
    let request = Request {
        version: clock::PROTOCOL,
        clock_domain: clock::DOMAIN.into(),
        nonce: "current-owner-lease".into(),
        parent: owner.clone(),
        timestamp_ms: 200,
        previous_timestamp_ms: None,
        restarting: true,
    };
    let ticket = CloseTicket {
        nonce: request.nonce.clone(),
        owner: owner.clone(),
        helper: helper.clone(),
        command: ExitCommand {
            sequence: 5,
            sent_at: 400,
        },
    };
    let mut record = TerminalRetirement {
        exit: ticket.clone(),
        finished_at: 450,
    };
    assert!(ticket.matches_request(&request));
    assert!(record.confirms(&ticket, 500));
    assert!(!record.confirms(&ticket, 449));
    record.finished_at = 399;
    assert!(!record.confirms(&ticket, 500));
    record.finished_at = 450;
    record.exit.command.sequence += 1;
    assert!(!record.confirms(&ticket, 500));
    record.exit.command = ticket.command;
    record.exit.helper.created += 1; // Same PID reused by another helper.
    assert!(!record.confirms(&ticket, 500));
    record.exit.helper = helper;
    record.exit.owner.created += 1;
    assert!(!record.confirms(&ticket, 500));
    record.exit.owner = owner;
    record.exit.nonce = "prior-owner-lease".into();
    assert!(!record.confirms(&ticket, 500));
    assert!(!record.exit.matches_request(&request));
}

const CHILD_DIRECTORY: &str = "PRISMESTRA_TEST_IPC_DIRECTORY";
const CHILD_ENDPOINT: &str = "PRISMESTRA_TEST_IPC_ENDPOINT";
const CHILD_OFFER_ONLY: &str = "PRISMESTRA_TEST_IPC_OFFER_ONLY";

fn zone_request() -> ZoneSizeRequest {
    ZoneSizeRequest {
        controller: "a".repeat(64),
        expected_topology: "b".repeat(64),
        zone: 0,
        leds: 8,
        min: 1,
        max: 64,
    }
}

#[test]
fn argb_control_rejects_bad_wire_bounds_replays_and_paused_admission() {
    let zone = ZoneCommand::new(27, 4, &zone_request()).unwrap();
    let frame = |seq, command| Frame::Command {
        epoch: 5,
        seq,
        tick: 100,
        command,
    };
    let save = frame(2, Command::ConfigureZone(zone));
    assert_eq!(Frame::decode(save.encode()), Some(save));
    let mut invalid = save.encode();
    invalid[106..108].copy_from_slice(&0u16.to_le_bytes());
    assert!(Frame::decode(invalid).is_none());
    let mut control = Control::new(5, 100, 100).unwrap();
    assert_eq!(
        control
            .accept(save, 100, Backend::default())
            .unwrap()
            .ack_for(5, 2, 100),
        Some(Phase::Active)
    );
    assert!(control.accept(save, 100, Backend::default()).is_none());
    assert!(
        control
            .accept(frame(3, Command::Pause), 100, Backend::default())
            .is_some()
    );
    assert_eq!(
        control
            .accept(
                frame(4, Command::ConfigureZone(zone)),
                100,
                Backend::default()
            )
            .unwrap()
            .ack_for(5, 4, 100),
        Some(Phase::Paused)
    );
}

struct FixtureSdk {
    child: Child,
    ready: PathBuf,
}

impl FixtureSdk {
    fn start(directory: &Path, endpoint: SocketAddr) -> io::Result<Self> {
        let child = Program::new(std::env::current_exe()?)
            .args([
                "--exact",
                "app::backend_helper::ipc::tests::inert_sdk_child",
                "--ignored",
            ])
            .env(CHILD_DIRECTORY, directory)
            .env(CHILD_ENDPOINT, endpoint.to_string())
            .stdin(Stdio::piped())
            .creation_flags(0x0800_0000)
            .spawn()?;
        let ready = directory.join(format!("sdk-ready-{}", child.id()));
        Ok(Self { child, ready })
    }

    fn ready_pid(&mut self) -> Option<u32> {
        if self.ready.is_file() && self.child.try_wait().ok()?.is_none() {
            Some(self.child.id())
        } else {
            None
        }
    }
}

impl Drop for FixtureSdk {
    fn drop(&mut self) {
        // The listener's input closes even if the helper is killed.
        drop(self.child.stdin.take());
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.ready);
    }
}

#[test]
#[ignore = "launched only by the synthetic installed IPC proxy test"]
fn inert_sdk_child() {
    let directory = PathBuf::from(std::env::var_os(CHILD_DIRECTORY).unwrap());
    let endpoint: SocketAddr = std::env::var(CHILD_ENDPOINT).unwrap().parse().unwrap();
    let listener = TcpListener::bind(endpoint).unwrap();
    let ready = directory.join(format!("sdk-ready-{}", std::process::id()));
    fs::write(&ready, []).unwrap();
    assert_eq!(
        io::copy(&mut io::stdin().lock(), &mut io::sink()).unwrap(),
        0
    );
    drop(listener);
    fs::remove_file(ready).unwrap();
}

#[test]
fn heartbeat_waits_for_a_reply_past_the_normal_send_interval() {
    let pending = Some((100, Command::Heartbeat));
    for now in [700, 750, 1_100] {
        assert_eq!(next_command(now, 700, pending, true, false), None);
        let frame = Frame::Ready {
            epoch: 5,
            seq: 1,
            tick: now,
            reply: protocol::Reply {
                phase: Phase::Active,
                backend: Backend {
                    pid: 42,
                    generation: 1,
                    ready: true,
                    inventory_confirmed: true,
                    zone: None,
                },
            },
        };
        assert!(frame.reply_for(5, 1, now).is_some());
        assert!(frame.reply_for(6, 1, now).is_none());
        assert!(frame.reply_for(5, 2, now).is_none());
    }
    assert_eq!(
        next_command(1_100, 700, None, true, false),
        Some(Command::Heartbeat)
    );
    assert_eq!(
        next_command(1_700, 700, pending, true, false),
        Some(Command::Heartbeat)
    );
    assert_eq!(
        next_command(750, 700, pending, false, false),
        Some(Command::Pause)
    );
}

#[test]
fn rejected_offer_cannot_create_a_ready_receipt_session() {
    let owner = identity(std::process::id()).unwrap();
    let now = active_ms().unwrap();
    let request = Request {
        version: clock::PROTOCOL,
        clock_domain: clock::DOMAIN.into(),
        nonce: "receipt-test".into(),
        parent: owner.clone(),
        timestamp_ms: now,
        previous_timestamp_ms: None,
        restarting: true,
    };
    let mut helper = owner.clone();
    helper.created += 1;
    let offer = make_offer(&request, &helper);
    let output = Mutex::new(Snapshot::default());
    let mut resident = Resident::new();

    assert_eq!(
        resident
            .open(offer, &request, &output)
            .unwrap_err()
            .to_string(),
        "Installed IPC offer does not match the live helper"
    );
    assert!(resident.session.is_none());
    assert!(!output.lock().unwrap().ready);
}

#[test]
#[ignore = "launched only by the synthetic installed IPC proxy test"]
fn inert_helper_child() {
    let directory = PathBuf::from(std::env::var_os(CHILD_DIRECTORY).unwrap());
    let endpoint: SocketAddr = std::env::var(CHILD_ENDPOINT).unwrap().parse().unwrap();
    let request: Request = read_json_typed(&directory.join("owner-request.json"))
        .ok()
        .unwrap();
    assert!(
        super::super::live_request(&request, active_ms().unwrap()),
        "fixture helper initial request {} is stale at {}",
        request.timestamp_ms,
        active_ms().unwrap(),
    );
    let helper = identity(std::process::id()).unwrap();
    let output = directory.join("outbox");
    let offer = make_offer(&request, &helper);
    if std::env::var_os(CHILD_OFFER_ONLY).is_some() {
        write_live_record(&output.join(OFFER_FILE), &offer).unwrap();
        assert_eq!(
            io::copy(&mut io::stdin().lock(), &mut io::sink()).unwrap(),
            0
        );
        return;
    }
    let sdk = std::cell::RefCell::new(None::<FixtureSdk>);
    let dropped_sdk = std::cell::Cell::new(false);
    let replaced_sdk = std::cell::Cell::new(false);
    let paused = std::cell::Cell::new(false);
    let started = |before_launch: &dyn Fn() -> Result<(), String>| {
        before_launch()?;
        *sdk.borrow_mut() =
            Some(FixtureSdk::start(&directory, endpoint).map_err(|error| error.to_string())?);
        Ok(())
    };
    let observe = || {
        let mut sdk = sdk.borrow_mut();
        if !dropped_sdk.get() && directory.join("fixture-drop-sdk").is_file() {
            sdk.take();
            dropped_sdk.set(true);
        }
        if dropped_sdk.get()
            && !replaced_sdk.get()
            && directory.join("fixture-replace-sdk").is_file()
        {
            *sdk = Some(FixtureSdk::start(&directory, endpoint).unwrap());
            replaced_sdk.set(true);
        }
        let backend_pid = sdk.as_mut().and_then(FixtureSdk::ready_pid);
        let ready = backend_pid.is_some();
        if ready {
            thread::sleep(Duration::from_millis(850));
        }
        crate::app::managed_backend::Snapshot {
            ready_generation: u64::from(ready),
            ready,
            backend_pid,
            ..Default::default()
        }
    };
    let verify = |pid| {
        if identity(pid)? == request.parent {
            Ok(())
        } else {
            Err("foreign parent".into())
        }
    };
    let control = |command| match command {
        BackendControl::Pause => {
            paused.set(true);
            fs::write(directory.join("fixture-paused"), []).unwrap();
        }
        BackendControl::Stop => {
            sdk.borrow_mut().take();
        }
    };
    let argb_result = std::cell::Cell::new(None);
    let zones = |command: Option<(u64, ZoneCommand)>| {
        if let Some((sequence, zone)) = command {
            let valid = directory.join("fixture-argb").is_file()
                && !paused.get()
                && sdk.borrow_mut().as_mut().and_then(FixtureSdk::ready_pid) == Some(zone.pid)
                && zone.generation == 1
                && zone.request() == zone_request();
            if valid {
                argb_result.set(Some(ZoneReport::new(sequence, Some(&"c".repeat(64)))));
                return None;
            }
            return Some(ZoneReport::new(sequence, None));
        }
        argb_result.get()
    };
    let exit = serve(
        &output,
        offer,
        &crate::app::installed_policy::fixture_logon_sid().unwrap(),
        verify,
        started,
        BackendHooks {
            snapshot: &observe,
            control: &control,
            zones: &zones,
        },
    )
    .unwrap();
    assert!(paused.get());
    assert!(sdk.borrow().is_none());
    publish_retirement(&output, &request, &helper, exit).unwrap();
}

#[test]
fn argb_save_round_trips_over_the_attested_resident_pipe() {
    let fixture = Fixtures::new();
    fs::write(fixture.directory.join("fixture-argb"), []).unwrap();
    let reservation =
        crate::app::backend_helper::reservation::Reservation::acquire(&fixture.directory).unwrap();
    let endpoint = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let request = Request {
        version: clock::PROTOCOL,
        clock_domain: clock::DOMAIN.into(),
        nonce: reservation.token().unwrap().into(),
        parent: identity(std::process::id()).unwrap(),
        timestamp_ms: active_ms().unwrap(),
        previous_timestamp_ms: None,
        restarting: true,
    };
    write_live_record(&fixture.directory.join("owner-request.json"), &request).unwrap();
    fixture
        .children
        .lock()
        .unwrap()
        .push(fixture.spawn_helper(endpoint).unwrap());
    let path = fixture.directory.join("outbox").join(OFFER_FILE);
    let mut offer = None;
    until(|| {
        offer = read_json_typed::<Offer>(&path).ok();
        offer.is_some()
    });
    let output = Mutex::new(Snapshot::default());
    let inbox = ZoneInbox::default();
    let mut resident = Resident::new();
    resident.open(offer.unwrap(), &request, &output).unwrap();
    let mut pid = None;
    until(|| {
        let status = resident.tick(&request, true, &inbox, &output).unwrap();
        pid = status
            .filter(|status| status.ready)
            .and_then(|status| status.backend_pid);
        pid.is_some()
    });
    *output.lock().unwrap() = Snapshot {
        ready: true,
        ready_generation: 7, // The resident and helper generation counters differ.
        backend_pid: pid,
        ..Default::default()
    };
    for generation in [6, 7] {
        let (reply, result) = mpsc::sync_channel(1);
        *inbox.lock().unwrap() = Some(ZoneJob {
            request: zone_request(),
            pid: pid.unwrap(),
            generation,
            send_until: Instant::now() + Duration::from_secs(8),
            reply,
        });
        let mut received = None;
        until(|| {
            resident.tick(&request, true, &inbox, &output).unwrap();
            received = result.try_recv().ok();
            received.is_some()
        });
        if generation == 7 {
            let confirmed = received.unwrap().unwrap();
            assert_eq!(confirmed.topology, "c".repeat(64));
            assert_eq!((confirmed.zone, confirmed.leds), (0, 8));
        } else {
            assert!(received.unwrap().is_err());
        }
    }
    until(|| {
        resident.tick(&request, false, &inbox, &output).unwrap();
        resident.session.as_ref().unwrap().paused
    });
    assert!(matches!(
        resident.exit(&request, |_| {}),
        Retirement::Acknowledged(_)
    ));
    until(|| {
        fixture.children.lock().unwrap()[0]
            .try_wait()
            .unwrap()
            .is_some_and(|status| status.success())
    });
}

struct Fixtures {
    children: Mutex<Vec<Child>>,
    directory: PathBuf,
}

impl Fixtures {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "prismestra-installed-ipc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        fs::create_dir(directory.join("outbox")).unwrap();
        Self {
            directory,
            children: Mutex::new(Vec::new()),
        }
    }

    fn spawn_helper(&self, endpoint: SocketAddr) -> io::Result<Child> {
        self.helper_program(endpoint)?.spawn()
    }

    fn helper_program(&self, endpoint: SocketAddr) -> io::Result<Program> {
        let mut program = Program::new(std::env::current_exe()?);
        program
            .args([
                "--exact",
                "app::backend_helper::ipc::tests::inert_helper_child",
                "--ignored",
            ])
            .env(CHILD_DIRECTORY, &self.directory)
            .env(CHILD_ENDPOINT, endpoint.to_string())
            .creation_flags(0x0800_0000);
        Ok(program)
    }
}

impl Drop for Fixtures {
    fn drop(&mut self) {
        for child in self.children.get_mut().unwrap() {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        for path in [
            "outbox/helper-ipc-offer.json",
            "outbox/helper-ipc-retirement.json",
            "managed-rgb-reservation",
            "managed-rgb-reservation.lock",
            "owner-request.json",
            "backend-client.lock",
            "fixture-paused",
            "fixture-drop-sdk",
            "fixture-replace-sdk",
        ] {
            let _ = fs::remove_file(self.directory.join(path));
        }
        let _ = fs::remove_dir(self.directory.join("outbox"));
        let _ = fs::remove_dir(&self.directory);
    }
}

#[track_caller]
fn until(mut ready: impl FnMut() -> bool) {
    let limit = Instant::now() + Duration::from_secs(12);
    while !ready() {
        assert!(Instant::now() < limit, "IPC fixture timed out");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn failed_installed_proxy_bootstrap_retires_only_its_unstarted_reservation() {
    use crate::app::backend_helper::{Backend as Owner, ProxyMode, client_lock, reservation};

    let fixture = Fixtures::new();
    let reservation = reservation::PendingIpcReservation::new(
        reservation::Reservation::acquire(&fixture.directory).unwrap(),
    );
    let _busy = client_lock(&fixture.directory).unwrap();
    let (polls, _requests) = mpsc::sync_channel(0);
    let attempted = Proxy::start_with(
        &fixture.directory,
        &fixture.directory.join("outbox"),
        "never launched".into(),
        None,
        polls,
        |_, _| panic!("A failed bootstrap cannot launch"),
        ProxyMode {
            live_ipc: true,
            reservation: Some(reservation),
        },
    );
    assert!(attempted.is_err());
    assert!(!Owner::blocks_direct_rgb(&fixture.directory));
    assert!(!fixture.directory.join("owner-request.json").exists());
}

#[test]
fn installed_proxy_shutdown_before_first_heartbeat_retires_its_reservation() {
    use crate::app::backend_helper::{ProxyMode, reservation};

    let fixture = Fixtures::new();
    let reservation = reservation::PendingIpcReservation::new(
        reservation::Reservation::acquire(&fixture.directory).unwrap(),
    );
    let (polls, requests) = mpsc::sync_channel(0);
    let mut proxy = Proxy::start_with(
        &fixture.directory,
        &fixture.directory.join("outbox"),
        "never launched".into(),
        None,
        polls,
        |_, _| panic!("There is no offer reply to trigger a launch"),
        ProxyMode {
            live_ipc: true,
            reservation: Some(reservation),
        },
    )
    .unwrap();
    // Keep the offer read pending. This proves the worker took ownership
    // of the reservation without giving it a chance to send Heartbeat.
    let _pending = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(BackendOwner::blocks_direct_rgb(&fixture.directory));
    assert!(proxy.shutdown());
    assert!(!BackendOwner::blocks_direct_rgb(&fixture.directory));
    assert!(!fixture.directory.join("owner-cancel.json").exists());
}

#[test]
fn failed_first_heartbeat_keeps_retirement_unconfirmed_after_session_loss() {
    let fixture = Fixtures::new();
    let endpoint = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let request = Request {
        version: clock::PROTOCOL,
        clock_domain: clock::DOMAIN.into(),
        nonce: "failed-first-heartbeat".into(),
        parent: identity(std::process::id()).unwrap(),
        timestamp_ms: active_ms().unwrap(),
        previous_timestamp_ms: None,
        restarting: true,
    };
    write_live_record(&fixture.directory.join("owner-request.json"), &request).unwrap();
    let helper = fixture.spawn_helper(endpoint).unwrap();
    fixture.children.lock().unwrap().push(helper);
    let path = fixture.directory.join("outbox").join(OFFER_FILE);
    let mut offer = None;
    until(|| {
        offer = read_json_typed::<Offer>(&path).ok();
        offer.is_some()
    });
    let output = Mutex::new(Snapshot::default());
    let mut resident = Resident::new();
    resident.open(offer.unwrap(), &request, &output).unwrap();
    // Force send to fail before it can advance the sequence or see any reply.
    resident.session.as_mut().unwrap().sequence = u64::MAX;
    assert!(
        resident
            .tick(&request, true, &ZoneInbox::default(), &Mutex::default())
            .is_err()
    );
    {
        let mut children = fixture.children.lock().unwrap();
        children[0].kill().unwrap();
        children[0].wait().unwrap();
    }
    resident.lost();
    assert!(matches!(
        resident.exit(&request, |_| panic!("No Exit was acknowledged")),
        Retirement::Unconfirmed
    ));
}

#[test]
fn failed_pipe_admission_does_not_block_a_later_helpers_retirement() {
    let fixture = Fixtures::new();
    let mut reservation =
        crate::app::backend_helper::reservation::Reservation::acquire(&fixture.directory).unwrap();
    let endpoint = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut request = Request {
        version: clock::PROTOCOL,
        clock_domain: clock::DOMAIN.into(),
        nonce: reservation.token().unwrap().into(),
        parent: identity(std::process::id()).unwrap(),
        timestamp_ms: active_ms().unwrap(),
        previous_timestamp_ms: None,
        restarting: true,
    };
    let owner = fixture.directory.join("owner-request.json");
    write_live_record(&owner, &request).unwrap();
    let first = fixture
        .helper_program(endpoint)
        .unwrap()
        .env(CHILD_OFFER_ONLY, "1")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let first_pid = first.id();
    fixture.children.lock().unwrap().push(first);
    let outbox = fixture.directory.join("outbox");
    let path = outbox.join(OFFER_FILE);
    let wait_for_offer = |pid| {
        let mut offer = None;
        until(|| {
            offer = read_json_typed::<Offer>(&path)
                .ok()
                .filter(|offer| offer.helper.pid == pid);
            offer.is_some()
        });
        offer.unwrap()
    };
    let output = Mutex::new(Snapshot::default());
    let mut resident = Resident::new();
    let offer = wait_for_offer(first_pid);
    let first_epoch = offer.epoch;
    assert!(resident.open(offer, &request, &output).is_err());
    assert_eq!(resident.highest_epoch, first_epoch);
    assert!(resident.session.is_none());
    let replay = resident
        .open(wait_for_offer(first_pid), &request, &output)
        .unwrap_err();
    assert_eq!(
        replay.to_string(),
        "Installed IPC offer epoch is retired or invalid"
    );

    drop(fixture.children.lock().unwrap()[0].stdin.take());
    until(|| {
        fixture.children.lock().unwrap()[0]
            .try_wait()
            .unwrap()
            .is_some_and(|status| status.success())
    });
    assert!(resident.retired.unwrap().complete(endpoint));
    request.timestamp_ms = active_ms().unwrap();
    write_live_record(&owner, &request).unwrap();
    let second = fixture.spawn_helper(endpoint).unwrap();
    let second_pid = second.id();
    fixture.children.lock().unwrap().push(second);
    resident
        .open(wait_for_offer(second_pid), &request, &output)
        .unwrap();
    until(|| {
        resident
            .tick(&request, true, &ZoneInbox::default(), &Mutex::default())
            .unwrap()
            .is_some_and(|status| status.ready)
    });
    until(|| {
        resident
            .tick(&request, false, &ZoneInbox::default(), &Mutex::default())
            .unwrap();
        resident.session.as_ref().unwrap().paused
    });
    let Retirement::Acknowledged(ticket) =
        resident.exit(&request, |ticket| reservation.record_exit(ticket).unwrap())
    else {
        panic!("A replaced offer without Heartbeat must not block authenticated retirement");
    };
    assert_eq!(ticket.helper.pid, second_pid);
    until(|| {
        fixture.children.lock().unwrap()[1]
            .try_wait()
            .unwrap()
            .is_some_and(|status| status.success())
    });
    let terminal: TerminalRetirement = read_json_typed(&outbox.join(RETIREMENT_FILE)).ok().unwrap();
    assert!(terminal.confirms(&ticket, active_ms().unwrap()));
    assert!(retry::old_processes_absent([second_pid; 2]));
    assert!(reservation.retire());
    assert!(!BackendOwner::blocks_direct_rgb(&fixture.directory));
}

#[test]
fn pause_waits_behind_a_staged_heartbeat_and_preserves_owned_listener_until_exit() {
    let fixture = Fixtures::new();
    let reservation =
        crate::app::backend_helper::reservation::Reservation::acquire(&fixture.directory).unwrap();
    let endpoint = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let request = Request {
        version: clock::PROTOCOL,
        clock_domain: clock::DOMAIN.into(),
        nonce: reservation.token().unwrap().into(),
        parent: identity(std::process::id()).unwrap(),
        timestamp_ms: active_ms().unwrap(),
        previous_timestamp_ms: None,
        restarting: true,
    };
    write_live_record(&fixture.directory.join("owner-request.json"), &request).unwrap();
    let helper = fixture.spawn_helper(endpoint).unwrap();
    let helper_pid = helper.id();
    fixture.children.lock().unwrap().push(helper);
    let path = fixture.directory.join("outbox").join(OFFER_FILE);
    let mut offer = None;
    until(|| {
        offer = read_json_typed::<Offer>(&path).ok();
        offer.is_some()
    });
    let output = Mutex::new(Snapshot::default());
    let mut resident = Resident::new();
    resident.open(offer.unwrap(), &request, &output).unwrap();
    let mut sdk_pid = None;
    until(|| {
        sdk_pid = resident
            .tick(&request, true, &ZoneInbox::default(), &Mutex::default())
            .unwrap()
            .filter(|status| status.ready)
            .and_then(|status| status.backend_pid);
        sdk_pid.is_some()
    });
    assert_ne!(sdk_pid, Some(helper_pid));

    // Pipe::offer has accepted Heartbeat into its single command slot.
    // Leave it staged and request Pause before the overlapped poll can write it.
    let session = resident.session.as_mut().unwrap();
    let now = active_ms().unwrap();
    session.send(Command::Heartbeat, now).unwrap();
    let sequence = session.sequence;
    let expected = session.expected;
    assert!(matches!(
        session.send(Command::Pause, now),
        Err(PipeError::Busy)
    ));
    assert_eq!(session.sequence, sequence);
    assert_eq!(session.expected, expected);
    assert!(!session.paused);
    resident
        .tick(&request, false, &ZoneInbox::default(), &Mutex::default())
        .unwrap();
    // Busy did not consume a sequence.
    assert_eq!(resident.session.as_ref().unwrap().sequence, sequence);
    until(|| {
        resident
            .tick(&request, false, &ZoneInbox::default(), &Mutex::default())
            .unwrap();
        resident.session.as_ref().unwrap().paused
    });
    assert_eq!(resident.session.as_ref().unwrap().sequence, sequence + 1);
    assert!(fixture.directory.join("fixture-paused").is_file());
    assert_eq!(
        crate::app::managed_backend::listener_owner(endpoint).unwrap(),
        sdk_pid
    );
    assert!(
        fixture.children.lock().unwrap()[0]
            .try_wait()
            .unwrap()
            .is_none()
    );
    let Retirement::Acknowledged(ticket) =
        resident.exit(&request, |ticket| reservation.record_exit(ticket).unwrap())
    else {
        panic!("Expected the helper to acknowledge Exit");
    };
    drop(reservation);
    until(|| {
        fixture.children.lock().unwrap()[0]
            .try_wait()
            .unwrap()
            .is_some_and(|status| status.success())
    });
    assert_eq!(
        crate::app::managed_backend::listener_owner(endpoint).unwrap(),
        None
    );
    let terminal: TerminalRetirement =
        read_json_typed(&fixture.directory.join("outbox").join(RETIREMENT_FILE))
            .ok()
            .unwrap();
    assert!(terminal.confirms(&ticket, active_ms().unwrap()));
    assert!(crate::app::backend_helper::Backend::blocks_direct_rgb(
        &fixture.directory
    ));
    assert!(!fixture.directory.join("owner-pause.json").exists());
    assert!(!fixture.directory.join("owner-cancel.json").exists());
}

#[test]
fn installed_proxy_recovers_live_pipe_and_pauses_exits_without_files() {
    use crate::app::backend_helper::{ProxyMode, reservation};

    let fixture = Arc::new(Fixtures::new());
    let directory = fixture.directory.clone();
    let outbox = directory.join("outbox");
    let (polls, receive) = mpsc::sync_channel::<StatusPoll>(0);
    let reader = thread::spawn(move || {
        while let Ok(poll) = receive.recv() {
            assert_eq!(poll.path.file_name().unwrap(), OFFER_FILE);
            // Fixture files are in the test's temporary directory. The live
            // reader uses the protected ProgramData path and handle ACL check.
            let result = match read_json_typed(&poll.path) {
                Ok(offer) => Ok(Polled::Offer(Some(offer))),
                Err(ControlRead::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                    Ok(Polled::Offer(None))
                }
                Err(error) => Err(crate::app::backend_helper::control_error(error)),
            };
            let _ = poll.reply.send(result);
        }
    });
    let port_probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = port_probe.local_addr().unwrap();
    let listener_conflict = crate::app::managed_backend::reserve_listener_conflict;
    assert_eq!(
        listener_conflict(endpoint).unwrap(),
        Some(std::process::id())
    );
    drop(port_probe);
    let launch = {
        let fixture = fixture.clone();
        move |_: &str, permission: crate::app::backend_helper::LaunchPermission<'_>| {
            let mut children = fixture.children.lock().unwrap();
            assert!(children.len() < 2, "duplicate helper launch");
            let child = permission
                .submit(|| fixture.spawn_helper(endpoint))
                .ok_or_else(|| "fixture launch cancelled".to_string())?
                .map_err(|error| error.to_string())?;
            permission.mark_submitted();
            children.push(child);
            Ok(())
        }
    };
    let reservation = reservation::PendingIpcReservation::new(
        reservation::Reservation::acquire(&directory).unwrap(),
    );
    let proxy = Proxy::start_with(
        &directory,
        &outbox,
        "inert IPC fixture".into(),
        Some(endpoint),
        polls,
        launch,
        ProxyMode {
            live_ipc: true,
            reservation: Some(reservation),
        },
    )
    .unwrap();
    let backend = BackendOwner {
        detector_scope: Default::default(),
        endpoint,
        retirement: proxy.retirement.clone(),
        inner: Inner::Task(proxy),
        ownership: Arc::new(()),
        reservation: None,
    };
    let guard = backend.guard();
    until(|| guard(None).is_ok());
    let first = backend.snapshot();
    let first_sdk = first.backend_pid.unwrap();
    let helper_pid = fixture.children.lock().unwrap()[0].id();
    assert_ne!(first_sdk, helper_pid);
    let owner_path = directory.join("owner-request.json");
    let initial_owner: Request = read_json_typed(&owner_path).ok().unwrap();

    // Drop the actual listener process without closing the helper's pipe.
    fs::write(directory.join("fixture-drop-sdk"), []).unwrap();
    until(|| {
        let current = backend.snapshot();
        !current.ready
            && current.backend_pid.is_none()
            && current.timestamp_ms > first.timestamp_ms
            && current.detail == "Authenticated backend IPC"
    });
    assert!(guard(None).is_err());
    assert!(retry::old_processes_absent([first_sdk; 2]));
    assert!(
        fixture.children.lock().unwrap()[0]
            .try_wait()
            .unwrap()
            .is_none()
    );
    fs::write(directory.join("fixture-replace-sdk"), []).unwrap();
    until(|| guard(None).is_ok() && backend.snapshot().ready_generation > first.ready_generation);
    let replacement = backend.snapshot();
    assert_ne!(replacement.backend_pid, Some(first_sdk));
    {
        let mut children = fixture.children.lock().unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].id(), helper_pid);
        assert!(children[0].try_wait().unwrap().is_none());
    }
    fs::remove_file(directory.join("fixture-drop-sdk")).unwrap();
    fs::remove_file(directory.join("fixture-replace-sdk")).unwrap();

    let owner_lock = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&owner_path)
        .unwrap();
    let hold_started = active_ms().unwrap();
    thread::sleep(Duration::from_millis(clock::LEASE_MS + 300));
    assert!(active_ms().unwrap() - hold_started >= clock::LEASE_MS);
    assert!(
        guard(None).is_ok(),
        "an old file must be irrelevant once pipe is ready"
    );
    assert_eq!(
        backend.snapshot().ready_generation,
        replacement.ready_generation
    );
    {
        let mut children = fixture.children.lock().unwrap();
        children[0].kill().unwrap();
        children[0].wait().unwrap();
    }
    until(|| !backend.snapshot().ready);
    assert!(guard(None).is_err());
    let retired_sdk = replacement.backend_pid.unwrap();
    until(|| retry::old_processes_absent([helper_pid, retired_sdk]));
    // Occupy the exact endpoint while the file lock still prevents bootstrap.
    // The test process owns the obstruction, independently of both prior PIDs.
    let foreign = TcpListener::bind(endpoint).unwrap();
    assert_eq!(
        listener_conflict(endpoint).unwrap(),
        Some(std::process::id())
    );
    drop(owner_lock);
    until(|| {
        backend.snapshot().detail == "Waiting for the previous helper and SDK listener to exit"
    });
    assert!(!backend.snapshot().ready);
    assert!(guard(None).is_err());
    assert_eq!(fixture.children.lock().unwrap().len(), 1);
    drop(foreign);
    until(|| {
        guard(None).is_ok() && backend.snapshot().ready_generation > replacement.ready_generation
    });
    assert_ne!(backend.snapshot().backend_pid, replacement.backend_pid);
    assert_eq!(fixture.children.lock().unwrap().len(), 2);
    let recovered_owner: Request = read_json_typed(&owner_path).ok().unwrap();
    assert!(super::super::same_owner_request(
        &initial_owner,
        &recovered_owner
    ));

    let owner_lock = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&owner_path)
        .unwrap();
    backend.stop_restarting();
    until(|| directory.join("fixture-paused").is_file());
    assert!(!directory.join("owner-pause.json").exists());
    drop(backend);
    assert!(!directory.join("owner-cancel.json").exists());
    assert!(BackendOwner::blocks_direct_rgb(&directory));
    assert!(guard(None).is_err());
    drop(owner_lock);
    until(|| {
        fixture.children.lock().unwrap()[1]
            .try_wait()
            .unwrap()
            .is_some_and(|status| status.success())
    });
    reader.join().unwrap();
}
