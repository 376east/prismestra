// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

/// Opt-in compatibility check against an actual isolated headless server.
/// The harness must start it with --nodetect and verify listener ownership.
/// Empty inventory is intentional: this test never activates a hardware output.
#[test]
#[ignore = "requires an explicitly supplied isolated --nodetect component server"]
fn candidate_headless_sdk6_client_smoke() {
    let endpoint: std::net::SocketAddr = std::env::var("PRISMESTRA_SDK_TEST_ENDPOINT")
        .expect("supply the owned --nodetect server endpoint")
        .parse()
        .expect("invalid component test endpoint");
    assert!(endpoint.ip().is_loopback());
    assert_ne!(endpoint.port(), 0);
    for _ in 0..3 {
        let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false)
            .expect("actual component must negotiate SDK protocol 6 with our client");
        assert!(
            session.scan(deadline(), &|| false).unwrap().is_empty(),
            "component fixture must use --nodetect; no physical device test is authorized here"
        );
        // Repeat on the same session, then reconnect in the next iteration.
        assert!(session.scan(deadline(), &|| false).unwrap().is_empty());
    }
}

fn u16v(b: &mut Vec<u8>, v: u16) {
    b.extend(v.to_le_bytes());
}
fn u32v(b: &mut Vec<u8>, v: u32) {
    b.extend(v.to_le_bytes());
}
fn string(b: &mut Vec<u8>, v: &str) {
    u16v(b, v.len() as u16 + 1);
    b.extend(v.as_bytes());
    b.push(0);
}
fn packet(s: &mut TcpStream, device: u32, id: u32, body: &[u8]) {
    let mut b = b"ORGB".to_vec();
    u32v(&mut b, device);
    u32v(&mut b, id);
    u32v(&mut b, body.len() as u32);
    b.extend(body);
    s.write_all(&b).unwrap();
}
fn read(s: &mut TcpStream) -> Option<(u32, u32, Vec<u8>)> {
    let mut h = [0; 16];
    s.read_exact(&mut h).ok()?;
    assert_eq!(&h[..4], b"ORGB");
    let n = u32::from_le_bytes(h[12..16].try_into().unwrap()) as usize;
    assert!(n <= 1024 * 1024);
    let mut b = vec![0; n];
    s.read_exact(&mut b).unwrap();
    Some((
        u32::from_le_bytes(h[4..8].try_into().unwrap()),
        u32::from_le_bytes(h[8..12].try_into().unwrap()),
        b,
    ))
}
fn ack(s: &mut TcpStream, device: u32, id: u32) {
    ack_with_status(s, device, id, 0);
}
fn ack_with_status(s: &mut TcpStream, device: u32, id: u32, status: u32) {
    let mut b = vec![];
    u32v(&mut b, id);
    u32v(&mut b, status);
    packet(s, device, 10, &b);
}
fn controller_update(reason: u32, description: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    u32v(&mut body, (8 + description.len()) as u32);
    u32v(&mut body, reason);
    body.extend_from_slice(description);
    body
}
fn controller(serial: &str, future: bool) -> Vec<u8> {
    controller_matrices(serial, future, &[None], false)
}

fn controller_with_incomplete_colors(serial: &str) -> Vec<u8> {
    omit_controller_color(controller(serial, false))
}

fn omit_controller_color(mut payload: Vec<u8>) -> Vec<u8> {
    // The fixture enumerated two LEDs but has only one color. Keep the
    // descriptor size, vector length and trailing SDK6 fields consistent.
    let trailer_len = 2 + 4 + 2 + 3; // Alternate names, flags, and the length-prefixed "{}".
    let colors_end = payload.len() - trailer_len;
    let colors_count = colors_end - 2 * 4 - 2;
    assert_eq!(
        &payload[colors_count..colors_count + 2],
        &2u16.to_le_bytes()
    );
    payload[colors_count..colors_count + 2].copy_from_slice(&1u16.to_le_bytes());
    drop(payload.drain(colors_end - 4..colors_end));
    let size = payload.len() as u32;
    payload[..4].copy_from_slice(&size.to_le_bytes());
    payload
}

fn controller_matrices(
    serial: &str,
    future: bool,
    matrices: &[Option<&[u32]>],
    effects_only: bool,
) -> Vec<u8> {
    controller_layout(serial, future, matrices, effects_only, None, "Direct")
}

fn controller_layout(
    serial: &str,
    future: bool,
    matrices: &[Option<&[u32]>],
    effects_only: bool,
    zone_layout: Option<&[(&str, u32)]>,
    mode: &str,
) -> Vec<u8> {
    controller_layout_with_manual_zone(
        serial,
        future,
        matrices,
        effects_only,
        zone_layout,
        mode,
        &[],
    )
}

fn controller_layout_with_manual_zone(
    serial: &str,
    future: bool,
    matrices: &[Option<&[u32]>],
    effects_only: bool,
    zone_layout: Option<&[(&str, u32)]>,
    mode: &str,
    manual_zones: &[(usize, u32)],
) -> Vec<u8> {
    controller_layout_at(
        (serial, "USB:fixture"),
        future,
        (matrices, None),
        effects_only,
        zone_layout,
        mode,
        manual_zones,
    )
}

fn controller_layout_at(
    (serial, location): (&str, &str),
    future: bool,
    (matrices, segmented_zone): (&[Option<&[u32]>], Option<usize>),
    effects_only: bool,
    zone_layout: Option<&[(&str, u32)]>,
    mode: &str,
    manual_zones: &[(usize, u32)],
) -> Vec<u8> {
    let mut b = vec![0; 4];
    u32v(&mut b, if future { 99 } else { 14 });
    for value in ["Fixture", "Vendor", "Description", "v1", serial, location] {
        string(&mut b, value);
    }
    u16v(&mut b, 1);
    u32v(&mut b, u32::MAX); // no valid active mode must not panic
    string(&mut b, mode);
    for value in [
        0x30 | if future { 1 << 30 } else { 0 },
        0,
        0,
        0,
        100,
        7,
        0,
        0,
        0,
        if future { 99 } else { 0 },
        1,
    ] {
        u32v(&mut b, value);
    }
    u16v(&mut b, 0); // mode colors
    u16v(&mut b, matrices.len() as u16);
    let mut outputs = 0;
    for (zone, matrix) in matrices.iter().enumerate() {
        let (name, count) = zone_layout.map_or(("Zone", 2), |layout| layout[zone]);
        let manual_max = manual_zones
            .iter()
            .find_map(|&(index, max)| (index == zone).then_some(max));
        outputs += count;
        string(&mut b, name);
        for value in [
            if future {
                99
            } else if matrix.is_some() {
                2
            } else {
                1
            },
            if manual_max.is_some() { 0 } else { count },
            manual_max.unwrap_or(count),
            count,
        ] {
            u32v(&mut b, value);
        }
        if let Some(indices) = matrix {
            u16v(&mut b, (8 + 4 * indices.len()) as u16);
            let height = if indices.len() == 4 { 2 } else { 1 };
            u32v(&mut b, height);
            u32v(&mut b, indices.len() as u32 / height);
            for &index in *indices {
                u32v(&mut b, index);
            }
        } else {
            u16v(&mut b, 0);
        }
        let segmented = segmented_zone == Some(zone);
        u16v(&mut b, u16::from(segmented));
        if segmented {
            string(&mut b, "Fixture segment");
            for value in [1, 0, count] {
                // Linear, offset, count
                u32v(&mut b, value);
            }
            u16v(&mut b, 0); // no segment matrix
            u32v(&mut b, 0); // segment flags
        }
        u32v(
            &mut b,
            (1 << 30)
                | if effects_only && zone == 0 { 1 } else { 0 }
                | if manual_max.is_some() { 1 << 1 } else { 0 },
        );
        u32v(&mut b, u32::MAX);
        u16v(&mut b, 0);
        string(&mut b, name);
    }
    let outputs = outputs as usize - usize::from(effects_only);
    u16v(&mut b, outputs as u16);
    for index in 0..outputs {
        string(&mut b, &format!("LED{index}"));
    }
    u16v(&mut b, outputs as u16);
    b.resize(b.len() + outputs * 4, 0);
    u16v(&mut b, 0);
    u32v(&mut b, 1 << 30);
    string(&mut b, "{}");
    let n = b.len() as u32;
    b[..4].copy_from_slice(&n.to_le_bytes());
    b
}

#[test]
fn b650_restored_zones_enable_whole_frame_and_missing_zones_fail_closed() {
    use crate::{
        devices::openrgb::{identity, topology},
        lighting::color::Rgb,
        runtime::{
            network::OpenRgb,
            output::{Cancellation, RgbDriver},
        },
    };
    let payload = |zones: [u32; 2], mode| {
        controller_layout(
            "B650-FIXTURE",
            false,
            &[None, None, None],
            false,
            Some(&[
                ("ARGB_V2_1/ARGB_V2_3", zones[0]),
                ("ARGB_V2_2", zones[1]),
                ("LED_C", 1),
            ]),
            mode,
        )
    };
    let saved = payload([27, 27], "Direct");
    let (endpoint, _, server) = matrix_server(vec![saved.clone()]);
    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let expected = session.scan(deadline(), &|| false).unwrap().remove(0);
    assert_eq!(expected.leds, 55);
    assert!(expected.supports_direct);
    assert_eq!(
        expected
            .zones
            .iter()
            .map(|zone| zone.led_offset)
            .collect::<Vec<_>>(),
        [0, 27, 54]
    );
    drop(session);
    server.join().unwrap();

    for (descriptor, reason) in [
        (
            payload([0, 0], "Direct"),
            "expects 55 LEDs; the controller reports 1. Zones: ARGB_V2_1/ARGB_V2_3: 0, ARGB_V2_2: 0, LED_C: 1.",
        ),
        (
            payload([26, 28], "Direct"),
            "controller reports 55. Zones: ARGB_V2_1/ARGB_V2_3: 26, ARGB_V2_2: 28, LED_C: 1.",
        ),
        (
            payload([27, 27], "Static"),
            "no longer advertises a compatible Direct mode",
        ),
        (saved, ""),
    ] {
        let (endpoint, calls, server) = matrix_server(vec![descriptor.clone(), descriptor]);
        let cancel = Cancellation::default();
        let result = OpenRgb::connect(
            endpoint,
            &identity(&expected),
            &topology(&expected),
            55,
            &cancel,
        );
        match result {
            Ok(mut driver) => {
                assert!(reason.is_empty());
                let colors = (0..55).map(|r| Rgb { r, g: 0, b: 0 }).collect::<Vec<_>>();
                driver.write(&colors, &cancel).unwrap();
                let denied =
                    cancel.with_guard(Arc::new(|| Err("listener ownership changed".into())));
                assert!(driver.write(&colors, &denied).is_err());
            }
            Err(error) => {
                assert!(!reason.is_empty() && error.contains(reason), "{error}");
            }
        }
        server.join().unwrap();
        let calls = calls.lock().unwrap();
        let writes = calls
            .iter()
            .filter(|(_, id, _)| matches!(id, 1101 | 1050))
            .collect::<Vec<_>>();
        if reason.is_empty() {
            assert_eq!(
                writes.iter().map(|(_, id, _)| *id).collect::<Vec<_>>(),
                [1101, 1050]
            );
            let frame = &writes[1].2;
            assert_eq!(u16::from_le_bytes(frame[4..6].try_into().unwrap()), 55);
            assert_eq!(
                [frame[6], frame[6 + 27 * 4], frame[6 + 54 * 4]],
                [0, 27, 54]
            );
        } else {
            assert!(writes.is_empty());
        }
    }
}

type Captured = Arc<Mutex<Vec<(u32, u32, Vec<u8>)>>>;
fn server(reorder_after: usize, future: bool) -> (SocketAddr, Captured, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let handle = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        let mut scans = 0;
        while let Some((device, id, b)) = read(&mut s) {
            saved.lock().unwrap().push((device, id, b.clone()));
            match id {
                40 => {
                    assert_eq!(b, 6u32.to_le_bytes());
                    packet(&mut s, device, id, &6u32.to_le_bytes());
                }
                52 => {
                    assert_eq!(b, 1u32.to_le_bytes());
                    packet(&mut s, device, 53, &(1u32 | 1 << 30).to_le_bytes());
                }
                0 => {
                    scans += 1;
                    let mut ids = vec![];
                    u32v(&mut ids, 1);
                    u32v(&mut ids, if scans > reorder_after { 8 } else { 7 });
                    packet(&mut s, device, id, &ids);
                }
                1 => {
                    assert!(device == 7 || device == 8);
                    packet(&mut s, device, id, &controller("SERIAL", future));
                }
                1101 | 1050 => (),
                _ => panic!("Unexpected write {id}"),
            }
            ack(&mut s, device, id);
            if reorder_after == 2 && id == 1101 {
                packet(&mut s, 0, 100, &[]);
            }
        }
    });
    (endpoint, calls, handle)
}
fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(3)
}

#[test]
fn virtual_controller_flag_is_recognized_even_with_a_physical_device_type() {
    let mut payload = controller("SERIAL", false);
    // SDK controller flags precede the final length-prefixed "{}" configuration.
    let offset = payload.len() - (4 + 2 + 3);
    payload[offset..offset + 4].copy_from_slice(&(1u32 << 2).to_le_bytes());
    let (addr, calls, server) = matrix_server(vec![payload]);
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let inventory = session.scan(deadline(), &|| false).unwrap();
    assert_eq!(inventory[0].kind, "Virtual");
    assert!(
        !calls
            .lock()
            .unwrap()
            .iter()
            .any(|(_, id, _)| matches!(id, 1101 | 1050))
    );
    drop(session);
    server.join().unwrap();
}

#[test]
fn inventory_is_read_only_and_tolerates_future_values() {
    let (addr, calls, h) = server(usize::MAX, true);
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let inventory = session.scan(deadline(), &|| false).unwrap();
    assert_eq!(inventory[0].kind, "Unrecognized(99)");
    assert_eq!(inventory[0].zones[0].kind, "Unrecognized(99)");
    assert_eq!(inventory[0].led_names, ["LED0", "LED1"]);
    drop(session);
    h.join().unwrap();
    assert_eq!(
        calls
            .lock()
            .unwrap()
            .iter()
            .map(|c| c.1)
            .collect::<Vec<_>>(),
        [40, 52, 0, 1]
    );
}

#[test]
fn explicit_open_sends_one_max_brightness_mode_then_exact_rgb_frame() {
    let (addr, calls, h) = server(usize::MAX, false);
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let info = session.scan(deadline(), &|| false).unwrap().remove(0);
    assert_eq!(info.kind, "Storage");
    session.open_output(&info, deadline(), &|| false).unwrap();
    session
        .submit(&[[1, 2, 3], [240, 128, 64]], deadline(), &|| false)
        .unwrap();
    assert!(session.submit(&[[1, 2, 3]], deadline(), &|| false).is_err());
    drop(session);
    h.join().unwrap();
    let calls = calls.lock().unwrap();
    let modes = calls.iter().filter(|c| c.1 == 1101).collect::<Vec<_>>();
    assert_eq!(modes.len(), 1);
    // size, mode index, name length + Direct NUL, flags/speed limits/brightness limits/current.
    assert_eq!(
        u32::from_le_bytes(modes[0].2[37..41].try_into().unwrap()),
        100
    );
    let frame = calls.iter().find(|c| c.1 == 1050).unwrap();
    assert_eq!(frame.0, 7);
    assert_eq!(frame.2, [14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 240, 128, 64, 0]);
}

#[test]
fn identity_change_blocks_mode_and_discards_connection() {
    let (addr, calls, h) = server(1, false);
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let info = session.scan(deadline(), &|| false).unwrap().remove(0);
    assert!(
        session
            .open_output(&info, deadline(), &|| false)
            .unwrap_err()
            .contains("identity")
    );
    assert!(
        session
            .scan(deadline(), &|| false)
            .unwrap_err()
            .contains("discarded")
    );
    drop(session);
    h.join().unwrap();
    assert!(
        !calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.1 == 1101 || c.1 == 1050)
    );
}

#[test]
fn inventory_notification_before_frame_blocks_rgb_without_rescan() {
    let (addr, calls, h) = server(2, false);
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let info = session.scan(deadline(), &|| false).unwrap().remove(0);
    session.open_output(&info, deadline(), &|| false).unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(
        session
            .submit(&[[1, 2, 3]; 2], deadline(), &|| false)
            .is_err()
    );
    assert!(
        session
            .scan(deadline(), &|| false)
            .unwrap_err()
            .contains("discarded")
    );
    drop(session);
    h.join().unwrap();
    assert!(!calls.lock().unwrap().iter().any(|c| c.1 == 1050));
}

#[test]
fn malicious_counts_strings_and_geometry_are_bounded() {
    for payload in [
        {
            let mut b = vec![];
            u32v(&mut b, u32::MAX);
            b
        },
        {
            let mut b = vec![0; 4];
            u32v(&mut b, 14);
            u16v(&mut b, 4097);
            b.resize(b.len() + 4097, 0);
            b
        },
        {
            let mut b = controller("SERIAL", false);
            b.truncate(20);
            b
        },
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let h = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            while let Some((device, id, _)) = read(&mut s) {
                match id {
                    40 => packet(&mut s, device, id, &6u32.to_le_bytes()),
                    52 => packet(&mut s, device, 53, &1u32.to_le_bytes()),
                    0 if payload.len() == 4 => {
                        packet(&mut s, device, id, &payload);
                        ack(&mut s, device, id);
                        break;
                    }
                    0 => {
                        let mut b = vec![];
                        u32v(&mut b, 1);
                        u32v(&mut b, 7);
                        packet(&mut s, device, id, &b);
                    }
                    1 => {
                        packet(&mut s, device, id, &payload);
                        ack(&mut s, device, id);
                        break;
                    }
                    _ => panic!("unexpected write"),
                }
                ack(&mut s, device, id);
            }
        });
        let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
        assert!(session.scan(deadline(), &|| false).is_err());
        drop(session);
        h.join().unwrap();
    }
}

#[test]
fn malicious_packet_size_and_truncation_fail_without_panic() {
    for size in [u32::MAX, 4] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let h = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            read(&mut s).unwrap();
            let mut b = b"ORGB".to_vec();
            u32v(&mut b, 0);
            u32v(&mut b, 40);
            u32v(&mut b, size);
            s.write_all(&b).unwrap(); // close without payload
        });
        assert!(OpenRgbSession::connect(addr, deadline(), &|| false).is_err());
        h.join().unwrap();
    }
}

#[test]
fn timeout_and_cancellation_discard_connection() {
    for cancel in [false, true] {
        let (addr, _calls, h) = server(usize::MAX, false);
        let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
        let stop = Instant::now();
        let result = session.scan(if cancel { deadline() } else { stop }, &|| cancel);
        assert!(result.is_err());
        assert!(
            session
                .scan(deadline(), &|| false)
                .unwrap_err()
                .contains("discarded")
        );
        assert!(stop.elapsed() < Duration::from_secs(1));
        drop(session);
        h.join().unwrap();
    }
}

#[test]
fn cancellation_while_waiting_for_reply_closes_socket() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let h = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        for expected in [40, 52] {
            let (device, id, _) = read(&mut s).unwrap();
            assert_eq!(id, expected);
            packet(
                &mut s,
                device,
                if id == 52 { 53 } else { id },
                &if id == 52 { 1u32 } else { 6u32 }.to_le_bytes(),
            );
            ack(&mut s, device, id);
        }
        assert_eq!(read(&mut s).unwrap().1, 0);
        let mut byte = [0; 1];
        assert_eq!(s.read(&mut byte).unwrap(), 0);
    });
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let start = Instant::now();
    let error = session
        .scan(deadline(), &|| start.elapsed() > Duration::from_millis(40))
        .unwrap_err();
    assert!(error.contains("cancelled"));
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(session.scan(deadline(), &|| false).is_err());
    drop(session);
    h.join().unwrap();
}

#[test]
fn initial_openrgb_worker_classifies_tcp_outages_and_rejects_protocol_errors() {
    use crate::{
        devices::Driver,
        runtime::{
            network::OpenRgb,
            output::{Output, Phase},
        },
    };

    let (endpoint, _, discovery) = matrix_server(vec![controller("saved", false)]);
    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let saved = session.scan(deadline(), &|| false).unwrap().remove(0);
    drop(session);
    discovery.join().unwrap();
    let outcome = |endpoint, guard: Option<crate::runtime::output::SocketGuard>| {
        let identity = crate::devices::openrgb::identity(&saved);
        let topology = crate::devices::openrgb::topology(&saved);
        let leds = saved.leds;
        let worker = Output::start(Driver::OpenRgb, leds, 1, move |cancel| {
            let cancel = match guard {
                Some(guard) => cancel.with_socket_guard(guard),
                None => cancel,
            };
            Ok(Box::new(OpenRgb::connect_bound(
                endpoint, &identity, &topology, leds, &cancel,
            )?))
        })
        .unwrap();
        let until = Instant::now() + Duration::from_secs(4);
        let status = loop {
            let status = worker.snapshot();
            if status.phase == Phase::Failed {
                break status;
            }
            assert!(Instant::now() < until, "{status:?}");
            thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(status.submitted, 0);
        status
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    drop(listener);
    let status = outcome(endpoint, None);
    assert!(status.temporarily_unavailable, "{status:?}");

    for (reply, temporarily_unavailable, diagnostic) in [
        (Some(&b""[..]), true, "Failed exchanging data"),
        (None, true, "timed out"),
        (Some(&b"BAD!xxxxxxxxxxxx"[..]), false, "OpenRGB magic value"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            read(&mut stream).unwrap();
            if let Some(reply) = reply {
                stream.write_all(reply).unwrap();
            } else {
                assert_eq!(stream.read(&mut [0]).unwrap(), 0);
            }
        });
        let status = outcome(endpoint, None);
        server.join().unwrap();
        assert_eq!(
            status.temporarily_unavailable, temporarily_unavailable,
            "{status:?}"
        );
        assert!(
            status.error.as_deref().unwrap().contains(diagnostic),
            "{status:?}"
        );
    }

    let (endpoint, requests, server) = matrix_server(vec![]);
    let guard: crate::runtime::output::SocketGuard = Arc::new(|socket| {
        if socket.is_some() {
            return Err("Injected foreign OpenRGB peer".into());
        }
        Ok(())
    });
    let status = outcome(endpoint, Some(guard));
    server.join().unwrap();
    assert!(!status.temporarily_unavailable, "{status:?}");
    assert!(
        status
            .error
            .as_deref()
            .unwrap()
            .contains("Injected foreign OpenRGB peer")
    );
    assert!(requests.lock().unwrap().is_empty());

    let (endpoint, requests, server) = matrix_server(vec![controller("other", false)]);
    let status = outcome(endpoint, None);
    server.join().unwrap();
    assert!(!status.temporarily_unavailable, "{status:?}");
    assert!(
        status
            .error
            .as_deref()
            .unwrap()
            .contains("identity is no longer available")
    );
    assert!(
        !requests
            .lock()
            .unwrap()
            .iter()
            .any(|(_, id, _)| matches!(id, 1101 | 1050))
    );
}

#[test]
fn managed_output_rejects_a_foreign_connected_peer_before_sdk_negotiation() {
    use crate::runtime::{network::OpenRgb, output::Cancellation};

    let (endpoint, requests, server) = matrix_server(vec![]);
    let cancel = Cancellation::default().with_socket_guard(Arc::new(move |socket| {
        if let Some((local, peer)) = socket {
            assert_ne!(local.port(), 0);
            assert_ne!(local, peer);
            assert_eq!(peer, endpoint);
            return Err("Injected foreign OpenRGB peer".into());
        }
        Ok(())
    }));
    let result = OpenRgb::connect(endpoint, "unused", "unused", 1, &cancel);
    assert!(matches!(result, Err(message) if message.contains("Injected foreign OpenRGB peer")));
    server.join().unwrap();
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn openrgb_drops_the_socket_if_cancelled_during_the_ownership_check() {
    use crate::runtime::output::Cancellation;

    let (endpoint, requests, server) = matrix_server(vec![]);
    let cancel = Cancellation::default();
    let result =
        OpenRgbSession::connect_checked(endpoint, deadline(), &|| cancel.cancelled(), |_, _| {
            cancel.cancel_for_test();
            Ok(())
        });
    assert!(
        matches!(result, Err(Error::Sdk(OpenRgbError::ProtocolError(message))) if message.contains("cancelled before SDK negotiation"))
    );
    server.join().unwrap();
    assert!(requests.lock().unwrap().is_empty());
}

fn matrix_server(payloads: Vec<Vec<u8>>) -> (SocketAddr, Captured, thread::JoinHandle<()>) {
    matrix_server_sessions(vec![payloads])
}

fn matrix_server_sessions(
    sessions: Vec<Vec<Vec<u8>>>,
) -> (SocketAddr, Captured, thread::JoinHandle<()>) {
    matrix_server_with_controllers(&[7], sessions)
}

#[cfg(windows)]
pub(crate) fn motherboard_receipt_fixture() -> (SocketAddr, Captured, thread::JoinHandle<()>) {
    let board = |first| {
        let mut payload = controller_layout_at(
            ("PRIVATE-SERIAL", "USB:PRIVATE-LOCATION"),
            false,
            (&[None, None, None], None),
            false,
            Some(&[("Header A", first), ("Header B", 8), ("LED_C", 1)]),
            "Direct",
            &[(0, 256), (1, 256)],
        );
        payload[4..8].copy_from_slice(&0u32.to_le_bytes());
        payload
    };
    let other = |serial| {
        controller_layout_at(
            (serial, "USB:OTHER-LOCATION"),
            false,
            (&[None], None),
            false,
            None,
            "Direct",
            &[],
        )
    };
    let mut broken = board(0);
    // Keep the advertised controller and identity prefix, but truncate the SDK6 tail.
    broken.truncate(broken.len() - 10);
    let size = broken.len() as u32;
    broken[..4].copy_from_slice(&size.to_le_bytes());
    matrix_server_with_controllers(
        &[7, 19],
        vec![
            vec![board(0), other("OTHER-A")],
            vec![broken, other("OTHER-A")],
            vec![board(8), other("OTHER-A")],
            vec![other("OTHER-B"), other("OTHER-A")],
        ],
    )
}

fn matrix_server_with_controllers(
    controller_ids: &'static [u32],
    sessions: Vec<Vec<Vec<u8>>>,
) -> (SocketAddr, Captured, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let h = thread::spawn(move || {
        thread::scope(|scope| {
            for payloads in sessions {
                let (s, _) = listener.accept().unwrap();
                let saved = saved.clone();
                scope.spawn(move || serve_matrix_session(s, controller_ids, payloads, &saved, ack));
            }
        });
    });
    (addr, calls, h)
}

fn serve_matrix_session(
    mut s: TcpStream,
    controller_ids: &[u32],
    payloads: Vec<Vec<u8>>,
    saved: &Captured,
    mut send_ack: impl FnMut(&mut TcpStream, u32, u32),
) {
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    s.set_nodelay(true).unwrap();
    let mut descriptors = payloads.into_iter();
    while let Some((device, id, body)) = read(&mut s) {
        saved.lock().unwrap().push((device, id, body));
        match id {
            40 => packet(&mut s, device, id, &6u32.to_le_bytes()),
            52 => packet(&mut s, device, 53, &1u32.to_le_bytes()),
            0 => {
                let mut ids = vec![];
                u32v(&mut ids, controller_ids.len() as u32);
                for &id in controller_ids {
                    u32v(&mut ids, id);
                }
                packet(&mut s, device, id, &ids);
            }
            1 => packet(
                &mut s,
                device,
                id,
                &descriptors.next().expect("unexpected descriptor read"),
            ),
            1101 | 1050 | 1051 | 1052 => (),
            _ => panic!("unexpected write"),
        }
        send_ack(&mut s, device, id);
    }
}

#[cfg(windows)]
#[test]
fn discovery_direct_warning_does_not_cancel_an_open_output() {
    use crate::{
        app::{device_setup, lighting_bindings::discovery},
        devices::openrgb::{identity, topology},
        lighting::color::Rgb,
        runtime::{
            network::OpenRgb,
            output::{Cancellation, RgbDriver, WriteResult},
        },
    };

    let descriptor =
        |mode| controller_layout("KEYBOARD-FIXTURE", false, &[None], false, None, mode);
    let direct = descriptor("Direct");
    let (endpoint, calls, server) = matrix_server_sessions(vec![
        vec![direct.clone()],
        vec![direct.clone(), direct],
        vec![descriptor("Static")],
    ]);

    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let saved = session.scan(deadline(), &|| false).unwrap().remove(0);
    drop(session);

    let cancel = Cancellation::default();
    let mut output = OpenRgb::connect(
        endpoint,
        &identity(&saved),
        &topology(&saved),
        saved.leds,
        &cancel,
    )
    .unwrap();
    let before = vec![Rgb { r: 1, g: 2, b: 3 }; saved.leds];
    assert!(matches!(
        output.write(&before, &cancel).unwrap(),
        WriteResult::Submitted
    ));

    let device = device_setup::preset("openrgb-controller")
        .unwrap()
        .device_with_leds("keyboard", saved.leds)
        .unwrap();
    let inventory =
        discovery::openrgb_factory(endpoint)(discovery::Target::Device(device), cancel.clone())
            .unwrap();
    assert!(inventory.candidates.is_empty());
    assert!(
        inventory
            .issues
            .iter()
            .any(|issue| issue.contains("нет полного Direct-вывода"))
    );

    let after = vec![Rgb { r: 4, g: 5, b: 6 }; saved.leds];
    if let WriteResult::Deferred(delay) = output.write(&after, &cancel).unwrap() {
        thread::sleep(delay);
        assert!(matches!(
            output.write(&after, &cancel).unwrap(),
            WriteResult::Submitted
        ));
    }
    drop(output);
    server.join().unwrap();

    let calls = calls.lock().unwrap();
    let writes = calls
        .iter()
        .filter(|(_, kind, _)| matches!(kind, 1101 | 1050))
        .collect::<Vec<_>>();
    assert_eq!(
        writes
            .iter()
            .map(|(id, kind, _)| (*id, *kind))
            .collect::<Vec<_>>(),
        [(7, 1101), (7, 1050), (7, 1050)]
    );
    assert_eq!(&writes[1].2[6..10], &[1, 2, 3, 0]);
    assert_eq!(&writes[2].2[6..10], &[4, 5, 6, 0]);
}

#[test]
fn argb_inventory_reads_empty_manual_and_fixed_zones_without_writes() {
    use crate::devices::openrgb::{identity, topology};
    let payload = controller_layout_with_manual_zone(
        "SERIAL",
        false,
        &[None, None],
        false,
        Some(&[("ARGB 1/3", 0), ("Fixed", 2)]),
        "Direct",
        &[(0, 64)],
    );
    let (endpoint, calls, server) = matrix_server(vec![payload.clone(), payload]);
    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let entry = session
        .scan_inventory(deadline(), &|| false)
        .unwrap()
        .remove(0);
    let controller = entry.description.unwrap();
    assert_eq!(controller.leds, 2);
    let preview = entry
        .unconfigured_argb
        .expect("empty manual zone alongside fixed output");
    let inventory = session
        .read_channels(&identity(&controller), deadline(), &|| false)
        .unwrap();
    assert_eq!(inventory.topology, topology(&controller));
    assert_eq!(preview.channels, inventory.channels);
    let [manual, fixed] = &inventory.channels[..] else {
        panic!("expected both channels")
    };
    assert_eq!(
        (
            &manual.id[..],
            &manual.label[..],
            manual.leds,
            manual.mode,
            manual.min,
            manual.max
        ),
        ("0", "ARGB 1/3", 0, "manual", 1, 64)
    );
    assert_eq!((fixed.leds, fixed.mode), (2, "autoUnsupported"));
    drop(session);
    server.join().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(_, id, _)| matches!(id, 0 | 1 | 40 | 52))
    );
}

#[cfg(windows)]
#[test]
fn argb_matrix_neighbor_allows_preview_but_blocks_save() {
    assert_argb_neighbor_is_read_only(Some(&[0, 1]), None);
}

#[cfg(windows)]
#[test]
fn argb_segmented_neighbor_allows_preview_but_blocks_save() {
    assert_argb_neighbor_is_read_only(None, Some(1));
}

#[cfg(windows)]
fn assert_argb_neighbor_is_read_only(matrix: Option<&[u32]>, segmented_zone: Option<usize>) {
    let mut payload = controller_layout_at(
        ("SERIAL", "HID: fixture"),
        false,
        (&[None, matrix], segmented_zone),
        false,
        Some(&[("ARGB", 0), ("Neighbor", 2)]),
        "Direct",
        &[(0, 64)],
    );
    payload[4..8].copy_from_slice(&0u32.to_le_bytes()); // Physical motherboard device type.
    let (endpoint, calls, server) = matrix_server(vec![payload.clone(), payload.clone(), payload]);
    let mut sdk = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let entry = sdk.scan_inventory(deadline(), &|| false).unwrap().remove(0);
    let identity = crate::devices::openrgb::identity(&entry.description.unwrap());
    let preview = entry.unconfigured_argb.expect("still shows ARGB preview");
    let inventory = sdk.read_channels(&identity, deadline(), &|| false).unwrap();
    assert_eq!(preview.channels, inventory.channels);
    let [manual, neighbor] = &inventory.channels[..] else {
        panic!("expected both channels")
    };
    assert_eq!((manual.mode, manual.min, manual.max), ("manual", 1, 64));
    assert_eq!(neighbor.leds, 2);
    assert!(!manual.can_save());
    assert!(
        sdk.read_zone_target(&identity, deadline(), &|| false)
            .is_err()
    );
    drop(sdk);
    server.join().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(_, id, _)| matches!(id, 0 | 1 | 40 | 52))
    );
}

#[cfg(windows)]
#[test]
fn argb_preflight_and_readback_use_separate_sdk6_inventory_connections() {
    let payload = |count| {
        let mut bytes = controller_layout_at(
            ("SERIAL", "HID: fixture"),
            false,
            (&[None, None], None),
            false,
            Some(&[("ARGB 1/3", count), ("Fixed", 2)]),
            "Direct",
            &[(0, 64)],
        );
        bytes[4..8].copy_from_slice(&0u32.to_le_bytes()); // Physical motherboard device type.
        bytes
    };
    let (endpoint, calls, server) =
        matrix_server_sessions(vec![vec![payload(0), payload(0)], vec![payload(8)]]);
    let mut before = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let controller = before.scan(deadline(), &|| false).unwrap().remove(0);
    let identity = crate::devices::openrgb::identity(&controller);
    let target = before
        .read_zone_target(&identity, deadline(), &|| false)
        .unwrap();
    let request = ZoneSizeRequest {
        controller: identity.clone(),
        expected_topology: target.inventory.topology.clone(),
        zone: 0,
        leds: 8,
        min: 1,
        max: 64,
    };
    assert!(request.matches(&target.info, &target.inventory));
    drop(before);
    let mut after = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let observed = after
        .read_zone_target(&identity, deadline(), &|| false)
        .unwrap();
    assert_eq!(observed.info.zones[0].leds, 8);
    assert_ne!(observed.inventory.topology, request.expected_topology);
    assert!(!request.matches(&observed.info, &observed.inventory));
    drop(after);
    server.join().unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls.iter().filter(|(_, id, _)| *id == 40).count(), 2);
    assert!(calls.iter().all(|(_, id, _)| matches!(id, 0 | 1 | 40 | 52)));
}

#[test]
fn argb_topology_notification_stops_active_led_c_until_fresh_rebind() {
    use crate::{
        devices::openrgb::{identity, topology},
        lighting::color::Rgb,
        runtime::{
            network::OpenRgb,
            output::{Cancellation, RgbDriver, WriteResult},
        },
    };

    let descriptor = |argb_leds| {
        controller_layout_with_manual_zone(
            "B650-FIXTURE",
            false,
            &[None, None],
            false,
            Some(&[("ARGB_V2_1/ARGB_V2_3", argb_leds), ("LED_C", 1)]),
            "Direct",
            &[(0, 64)],
        )
    };
    let old = descriptor(0);
    let new = descriptor(2);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let (notify, notified) = std::sync::mpsc::sync_channel(1);
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut notify = Some(notify);
        serve_matrix_session(
            stream,
            &[7],
            vec![old.clone(), old],
            &saved,
            |stream, device, id| {
                ack(stream, device, id);
                if id == 1050
                    && let Some(notify) = notify.take()
                {
                    packet(stream, 0, 100, &[]);
                    notify.send(()).unwrap();
                }
            },
        );
        for descriptors in [vec![new.clone()], vec![new.clone()], vec![new.clone(), new]] {
            let (stream, _) = listener.accept().unwrap();
            serve_matrix_session(stream, &[7], descriptors, &saved, ack);
        }
    });

    let mut active = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let entry = active
        .scan_inventory(deadline(), &|| false)
        .unwrap()
        .remove(0);
    let old = entry.description.unwrap();
    assert_eq!(old.leds, 1);
    assert_eq!(
        (old.zones[0].leds, old.zones[1].name.as_str()),
        (0, "LED_C")
    );
    assert_eq!(entry.unconfigured_argb.unwrap().channels[0].mode, "manual");
    active.open_output(&old, deadline(), &|| false).unwrap();
    active.submit(&[[1, 2, 3]], deadline(), &|| false).unwrap();
    notified.recv_timeout(Duration::from_secs(2)).unwrap();
    let error = active
        .submit(&[[4, 5, 6]], deadline(), &|| false)
        .unwrap_err();
    assert!(error.contains("inventory changed"), "{error}");
    assert!(
        active
            .scan(deadline(), &|| false)
            .unwrap_err()
            .contains("discarded")
    );
    drop(active);

    let cancel = Cancellation::default();
    let stale = OpenRgb::connect(
        endpoint,
        &identity(&old),
        &topology(&old),
        old.leds,
        &cancel,
    );
    assert!(matches!(stale, Err(error) if error.contains("topology changed")));

    let mut discovery = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let fresh = discovery.scan(deadline(), &|| false).unwrap().remove(0);
    drop(discovery);
    assert_eq!(identity(&fresh), identity(&old));
    assert_ne!(topology(&fresh), topology(&old));
    assert_eq!((fresh.leds, fresh.zones[1].led_offset), (3, 2));
    let mut rebound = OpenRgb::connect(
        endpoint,
        &identity(&fresh),
        &topology(&fresh),
        fresh.leds,
        &cancel,
    )
    .unwrap();
    let colors = (7..10).map(|r| Rgb { r, g: 0, b: 0 }).collect::<Vec<_>>();
    assert!(matches!(
        rebound.write(&colors, &cancel).unwrap(),
        WriteResult::Submitted
    ));
    drop(rebound);
    server.join().unwrap();

    let calls = calls.lock().unwrap();
    let writes: Vec<_> = calls
        .iter()
        .filter(|(_, id, _)| !matches!(id, 0 | 1 | 40 | 52))
        .collect();
    assert_eq!(
        writes
            .iter()
            .map(|(device, id, _)| (*device, *id))
            .collect::<Vec<_>>(),
        [(7, 1101), (7, 1050), (7, 1101), (7, 1050)]
    );
    assert_eq!(writes[1].2, [10, 0, 0, 0, 1, 0, 1, 2, 3, 0]);
    assert_eq!(
        writes[3].2,
        [18, 0, 0, 0, 3, 0, 7, 0, 0, 0, 8, 0, 0, 0, 9, 0, 0, 0]
    );
}

#[test]
fn resize_applied_before_lost_ack_requires_fresh_binding() {
    use crate::{
        devices::openrgb::{identity, topology},
        lighting::color::Rgb,
        runtime::{
            network::OpenRgb,
            output::{Cancellation, RgbDriver, WriteResult},
        },
    };

    let descriptor = |device, argb_leds| {
        controller_layout_at(
            device,
            false,
            (&[None, None], None),
            false,
            Some(&[("ARGB_V2_1/ARGB_V2_3", argb_leds), ("LED_C", 1)]),
            "Direct",
            &[(0, 64)],
        )
    };
    let target = ("B650-RESIZE-FIXTURE", "USB:resize-target");
    let old = descriptor(target, 0);
    let neighbor = descriptor(("B650-NEIGHBOR-FIXTURE", "USB:resize-neighbor"), 0);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_matrix_session(stream, &[7], vec![old.clone()], &saved, ack);

        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        for (device, id, response_id, response) in [
            (0, 40, 40, 6u32.to_le_bytes().to_vec()),
            (0, 52, 53, 1u32.to_le_bytes().to_vec()),
            (0, 0, 0, vec![1, 0, 0, 0, 7, 0, 0, 0]),
            (7, 1, 1, old),
        ] {
            let request = read(&mut stream).unwrap();
            assert_eq!((request.0, request.1), (device, id));
            saved.lock().unwrap().push(request);
            packet(&mut stream, device, response_id, &response);
            ack(&mut stream, device, id);
        }
        let resize = read(&mut stream).unwrap();
        assert_eq!(
            (resize.0, resize.1, resize.2.as_slice()),
            (7, 1000, &[0, 0, 0, 0, 2, 0, 0, 0][..])
        );
        let new = descriptor(
            target,
            u32::from_le_bytes(resize.2[4..].try_into().unwrap()),
        );
        saved.lock().unwrap().push(resize);
        // Apply the change, then close this connection before emitting its ACK.
        drop(stream);

        // The neighbor takes the old SDK ID and still has the old zone layout.
        let inventory = vec![neighbor, new];
        let two_reads = [inventory.clone(), inventory.clone()].concat();
        for descriptors in [two_reads.clone(), inventory, two_reads] {
            let (stream, _) = listener.accept().unwrap();
            serve_matrix_session(stream, &[7, 19], descriptors, &saved, ack);
        }
    });

    let mut discovery = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let old = discovery.scan(deadline(), &|| false).unwrap().remove(0);
    assert_eq!(
        (old.id, old.leds, old.zones[0].leds, old.zones[1].led_offset),
        (7, 1, 0, 0)
    );
    drop(discovery);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let resize_error = rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            let client = OpenRgbClient::connect_to(endpoint, 6).await.unwrap();
            let controllers = client.get_all_controllers().await.unwrap();
            let controller = controllers.iter().next().unwrap();
            assert_eq!(controller.id(), 7);
            let zone = controller.get_zone(0).unwrap();
            assert_eq!(zone.num_leds(), 0);
            zone.resize(2).await.unwrap_err()
        })
        .await
        .unwrap()
    });
    assert!(
        matches!(resize_error, openrgb2::OpenRgbError::CommunicationError { source: error }
        if error.kind() == std::io::ErrorKind::UnexpectedEof)
    );

    let mut readback = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let inventory = readback.scan(deadline(), &|| false).unwrap();
    let [neighbor, fresh] = inventory.as_slice() else {
        panic!("expected the neighbor and the resized controller");
    };
    assert_eq!((neighbor.id, fresh.id), (7, 19));
    assert_ne!(identity(neighbor), identity(&old));
    assert_eq!(topology(neighbor), topology(&old));
    let channels = readback
        .read_channels(&identity(&old), deadline(), &|| false)
        .unwrap();
    assert_eq!(identity(fresh), identity(&old));
    assert_ne!(topology(fresh), topology(&old));
    assert_eq!(channels.topology, topology(fresh));
    assert_eq!(
        (
            channels.channels[0].leds,
            channels.channels[1].label.as_str()
        ),
        (2, "LED_C")
    );
    assert_eq!((fresh.leds, fresh.zones[1].led_offset), (3, 2));
    drop(readback);

    let cancel = Cancellation::default();
    let stale = OpenRgb::connect(
        endpoint,
        &identity(&old),
        &topology(&old),
        old.leds,
        &cancel,
    );
    assert!(matches!(stale, Err(error) if error.contains("topology changed")));

    let mut rebound = OpenRgb::connect(
        endpoint,
        &identity(fresh),
        &topology(fresh),
        fresh.leds,
        &cancel,
    )
    .unwrap();
    let colors = [
        Rgb { r: 1, g: 0, b: 0 },
        Rgb { r: 2, g: 0, b: 0 },
        Rgb { r: 3, g: 0, b: 0 },
    ];
    assert!(matches!(
        rebound.write(&colors, &cancel).unwrap(),
        WriteResult::Submitted
    ));
    drop(rebound);
    server.join().unwrap();

    let calls = calls.lock().unwrap();
    let writes = calls
        .iter()
        .filter(|(_, id, _)| !matches!(id, 0 | 1 | 40 | 52))
        .collect::<Vec<_>>();
    assert_eq!(
        writes
            .iter()
            .map(|(device, id, _)| (*device, *id))
            .collect::<Vec<_>>(),
        [(7, 1000), (19, 1101), (19, 1050)]
    );
    assert_eq!(
        writes[2].2,
        [18, 0, 0, 0, 3, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0]
    );
}

#[test]
fn zone_led_update_targets_one_zone_and_returns_rejected_ack() {
    let descriptors = vec![
        controller("PEER-FIXTURE", false),
        controller_layout(
            "ZONE-FIXTURE",
            false,
            &[None, None],
            false,
            Some(&[("ARGB", 1), ("LED_C", 2)]),
            "Direct",
        ),
    ];
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_matrix_session(
            stream,
            &[7, 19],
            descriptors,
            &saved,
            |stream, device, id| {
                if id == 1051 {
                    ack_with_status(stream, device, id, 3);
                } else {
                    ack(stream, device, id);
                }
            },
        );
    });

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let error = rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            let client = OpenRgbClient::connect_to(endpoint, 6).await.unwrap();
            let controllers = client.get_all_controllers().await.unwrap();
            let controller = controllers
                .iter()
                .find(|controller| controller.id() == 19)
                .unwrap();
            assert_eq!(controller.get_zone(1).unwrap().num_leds(), 2);
            controller
                .set_zone_leds(1, [Color::new(1, 20, 30), Color::new(40, 5, 60)])
                .await
                .unwrap_err()
        })
        .await
        .unwrap()
    });
    assert!(
        matches!(error, openrgb2::OpenRgbError::ProtocolError(message)
        if message.contains("RGBControllerUpdateZoneLeds") && message.contains("NotAllowed"))
    );
    server.join().unwrap();

    let calls = calls.lock().unwrap();
    let writes = calls
        .iter()
        .filter(|(_, id, _)| !matches!(id, 0 | 1 | 40 | 52))
        .collect::<Vec<_>>();
    let [(device, id, body)] = writes.as_slice() else {
        panic!("expected exactly one SDK output request, got {writes:?}");
    };
    assert_eq!((*device, *id), (19, 1051));
    assert_eq!(
        body.as_slice(),
        [18, 0, 0, 0, 1, 0, 0, 0, 2, 0, 1, 20, 30, 0, 40, 5, 60, 0]
    );
}

#[test]
fn zone_led_update_drains_queued_topology_notice_before_writing() {
    exercise_zone_led_topology_notice(false);
}

#[test]
fn zone_led_update_rejects_topology_notice_during_ack_and_keeps_peer_usable() {
    exercise_zone_led_topology_notice(true);
}

fn exercise_zone_led_topology_notice(before_ack: bool) {
    let descriptors = vec![
        controller("CHANGED-ZONE", false),
        controller("UNCHANGED-PEER", false),
    ];
    let notice = controller_update(3, &descriptors[0][4..]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut notify = Some(sent);
        serve_matrix_session(
            stream,
            &[7, 19],
            descriptors,
            &saved,
            |stream, device, id| {
                let send_notice = if (device, id) == (7, 1051) {
                    notify.take()
                } else {
                    None
                };
                if before_ack && send_notice.is_some() {
                    packet(stream, 7, 1150, &notice);
                }
                ack(stream, device, id);
                if !before_ack && let Some(sent) = send_notice {
                    packet(stream, 7, 1150, &notice);
                    sent.send(()).unwrap();
                }
            },
        );
    });

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            let client = OpenRgbClient::connect_to(endpoint, 6).await.unwrap();
            let controllers = client.get_all_controllers().await.unwrap();
            let mut controllers = controllers.iter();
            let changed = controllers.next().unwrap();
            let peer = controllers.next().unwrap();
            let colors = [Color::new(1, 20, 30), Color::new(40, 5, 60)];
            let first = changed.set_zone_leds(0, colors).await;
            let rejected = if before_ack {
                first
            } else {
                first.unwrap();
                received.recv_timeout(Duration::from_secs(2)).unwrap();
                changed.set_zone_leds(0, colors).await
            };
            for result in [rejected, changed.set_zone_leds(0, colors).await] {
                let error = result.expect_err("stale zone output accepted");
                assert!(
                    error
                        .to_string()
                        .contains("controller topology changed for ID 7"),
                    "{error}"
                );
            }
            peer.set_zone_leds(0, colors).await.unwrap();
        })
        .await
        .unwrap();
    });
    server.join().unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(
        calls
            .iter()
            .filter_map(|&(device, id, _)| (id == 1051).then_some(device))
            .collect::<Vec<_>>(),
        [7, 19]
    );
}

#[test]
fn scoped_controller_update_guards_frame_preflight_and_ack() {
    let descriptor = |zones: [u32; 2]| {
        controller_layout_with_manual_zone(
            "ARGB-FIXTURE",
            false,
            &[None, None],
            false,
            Some(&[("ARGB", zones[0]), ("LED_C", zones[1])]),
            "Direct",
            &[(0, 64)],
        )
    };
    let old = descriptor([0, 2]);
    let changed = descriptor([1, 1]);
    let peer = controller("SECOND-FIXTURE", false);
    let mut incorrect_size = controller_update(3, &changed[4..]);
    incorrect_size[0] ^= 1;
    for (notice, before_ack, expected_error) in [
        (
            controller_update(3, &changed[4..]),
            false,
            "controller topology changed",
        ),
        (
            controller_update(8, &changed[4..]),
            false,
            "controller topology changed",
        ),
        (
            controller_update(9, &changed[4..]),
            true,
            "controller topology changed",
        ),
        (
            controller_update(10, &changed[4..]),
            false,
            "controller topology changed",
        ),
        (
            controller_update(11, &changed[4..]),
            true,
            "controller topology changed",
        ),
        (incorrect_size, false, "malformed controller update"),
        (vec![4, 0, 0, 0], false, "malformed controller update"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap();
        let calls: Captured = Arc::new(Mutex::new(vec![]));
        let saved = calls.clone();
        let (sent, received) = std::sync::mpsc::sync_channel(1);
        let old = old.clone();
        let peer = peer.clone();
        let server = thread::spawn(move || {
            thread::scope(|scope| {
                for target in [7, 19] {
                    let (stream, _) = listener.accept().unwrap();
                    let saved = saved.clone();
                    let descriptors = vec![old.clone(), peer.clone(), old.clone(), peer.clone()];
                    let mode = if target == 7 { &old } else { &peer };
                    let notice = &notice;
                    let mut notify = Some(sent.clone());
                    scope.spawn(move || {
                        serve_matrix_session(
                            stream,
                            &[7, 19],
                            descriptors,
                            &saved,
                            |stream, device, id| {
                                if id == 1101 {
                                    packet(stream, device, 1150, &controller_update(1, &mode[4..]));
                                }
                                if id == 1050 {
                                    packet(
                                        stream,
                                        device,
                                        1150,
                                        &controller_update(0, &[2, 0, 1, 2, 3, 0, 1, 2, 3, 0]),
                                    );
                                    if before_ack || target == 19 {
                                        packet(stream, 7, 1150, notice);
                                    }
                                }
                                ack(stream, device, id);
                                if id == 1050
                                    && target == 7
                                    && !before_ack
                                    && let Some(notify) = notify.take()
                                {
                                    packet(stream, 7, 1150, notice);
                                    notify.send(()).unwrap();
                                }
                            },
                        );
                    });
                }
            });
        });
        let mut active = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
        let info = active.scan(deadline(), &|| false).unwrap().remove(0);
        active.open_output(&info, deadline(), &|| false).unwrap();
        let mut unaffected = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
        let other = unaffected.scan(deadline(), &|| false).unwrap().remove(1);
        unaffected
            .open_output(&other, deadline(), &|| false)
            .unwrap();
        let frame = [[1, 2, 3]; 2];
        let submitted = active.submit(&frame, deadline(), &|| false);
        let rejected = if before_ack {
            submitted
        } else {
            submitted.unwrap();
            received.recv_timeout(Duration::from_secs(2)).unwrap();
            active.submit(&frame, deadline(), &|| false)
        };
        let error = rejected.unwrap_err();
        assert!(
            error.contains(expected_error) && error.contains("ID 7"),
            "{error}"
        );
        assert!(
            active
                .scan(deadline(), &|| false)
                .unwrap_err()
                .contains("discarded")
        );
        drop(active);
        unaffected.submit(&frame, deadline(), &|| false).unwrap();
        drop(unaffected);
        server.join().unwrap();
        assert_eq!(
            calls
                .lock()
                .unwrap()
                .iter()
                .filter_map(|&(device, id, _)| (id == 1050).then_some(device))
                .collect::<Vec<_>>(),
            [7, 19]
        );
    }
}

#[test]
fn scoped_controller_update_during_other_descriptor_guards_activation() {
    let controller_a = controller("FIRST", false);
    let controller_b = controller("SECOND", false);
    let changed = controller_layout(
        "FIRST",
        false,
        &[None, None],
        false,
        Some(&[("ARGB", 1), ("LED_C", 1)]),
        "Direct",
    );
    let notice = controller_update(3, &changed[4..]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let server = thread::spawn(move || {
        for (target, newest) in [(19, controller_a.clone()), (7, changed)] {
            let (stream, _) = listener.accept().unwrap();
            let mut descriptor_reads = 0;
            serve_matrix_session(
                stream,
                &[7, 19],
                vec![
                    newest.clone(),
                    controller_b.clone(),
                    newest,
                    controller_b.clone(),
                ],
                &saved,
                |stream, device, id| {
                    if id == 1 {
                        descriptor_reads += 1;
                        if target == 19 && descriptor_reads == 4 {
                            packet(stream, 7, 1150, &notice);
                        }
                    }
                    ack(stream, device, id);
                },
            );
        }
    });
    let mut active = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let old = active.scan(deadline(), &|| false).unwrap().remove(0);
    let error = active.open_output(&old, deadline(), &|| false).unwrap_err();
    assert!(
        error.contains("controller topology changed for ID 7"),
        "{error}"
    );
    drop(active);
    let mut refreshed = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let fresh = refreshed.scan(deadline(), &|| false).unwrap().remove(0);
    assert_eq!(old.physical_identity(), fresh.physical_identity());
    assert_eq!(old.leds, fresh.leds);
    assert_ne!(old.zones, fresh.zones);
    refreshed
        .open_output(&fresh, deadline(), &|| false)
        .unwrap();
    refreshed
        .submit(&[[1, 2, 3]; 2], deadline(), &|| false)
        .unwrap();
    drop(refreshed);
    server.join().unwrap();
    let writes = calls
        .lock()
        .unwrap()
        .iter()
        .filter_map(|&(device, id, _)| matches!(id, 1101 | 1050).then_some((device, id)))
        .collect::<Vec<_>>();
    assert_eq!(writes, [(7, 1101), (7, 1050)]);
}

#[cfg(windows)]
#[test]
fn manual_discovery_lists_named_argb_channels_with_the_available_output_first() {
    use crate::app::{
        device_setup,
        lighting_bindings::discovery::{Target, openrgb_autodiscovery_factory, openrgb_factory},
    };

    let payload = controller_layout_with_manual_zone(
        "PARTIAL-ARGB",
        false,
        &[None, None, None],
        false,
        Some(&[("ARGB_V2_1", 0), ("ARGB_V2_3", 0), ("LED_C", 1)]),
        "Direct",
        &[(0, 64), (1, 120)],
    );
    let (endpoint, calls, server) =
        matrix_server_sessions(vec![vec![payload.clone()], vec![payload]]);
    let target = Target::Device(
        device_setup::preset("openrgb-controller")
            .unwrap()
            .device("fixture")
            .unwrap(),
    );

    let manual = openrgb_factory(endpoint)(target.clone(), Default::default()).unwrap();
    let [candidate] = manual.candidates.as_slice() else {
        panic!(
            "expected one manually selectable controller: {:?}",
            manual.issues
        );
    };
    assert_eq!(
        candidate.label,
        format!("Fixture · LED_C: 1 LED · ARGB_V2_1: 0 LED · ARGB_V2_3: 0 LED · {endpoint}")
    );
    assert_eq!(candidate.controller.as_ref().unwrap().leds, 1);

    let automatic = openrgb_autodiscovery_factory(endpoint)(target, Default::default()).unwrap();
    assert!(automatic.candidates.is_empty());
    assert_eq!(automatic.unconfigured_argb.len(), 1);
    assert_eq!(manual.unconfigured_argb, automatic.unconfigured_argb);
    server.join().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(_, id, _)| matches!(id, 0 | 1 | 40 | 52))
    );
}

#[cfg(windows)]
#[test]
fn discovery_previews_zero_led_argb_without_applying_a_binding() {
    use crate::app::{
        device_setup,
        lighting_bindings::discovery::{Target, openrgb_factory},
    };

    let mut payload = controller_layout_at(
        ("EMPTY-ARGB", "HID: fixture"),
        false,
        (&[None, None], None),
        false,
        Some(&[("Header A", 0), ("Header B", 0)]),
        "Direct",
        &[(0, 64), (1, 120)],
    );
    payload[4..8].copy_from_slice(&0u32.to_le_bytes()); // Physical motherboard device type.
    let target = Target::Device(
        device_setup::preset("openrgb-controller")
            .unwrap()
            .device("fixture")
            .unwrap(),
    );
    let mut discovered_identity = None;
    for duplicate in [false, true] {
        let rows = if duplicate {
            vec![payload.clone(); 2]
        } else {
            vec![payload.clone()]
        };
        let ids = if duplicate { &[7, 8][..] } else { &[7][..] };
        let (endpoint, calls, server) = matrix_server_with_controllers(ids, vec![rows]);
        let inventory = openrgb_factory(endpoint)(target.clone(), Default::default()).unwrap();
        assert!(inventory.candidates.is_empty());
        if duplicate {
            assert!(inventory.unconfigured_argb.is_empty());
            assert!(
                inventory
                    .issues
                    .iter()
                    .any(|issue| issue.contains("неоднозначная"))
            );
        } else {
            let [preview] = &inventory.unconfigured_argb[..] else {
                panic!("expected one read-only controller")
            };
            assert_eq!(preview.label, "Fixture");
            assert!(preview.setup_ref.is_none());
            assert!(preview.channels.iter().all(|zone| zone.can_save()));
            discovered_identity = Some(preview.identity.clone());
            let channels: Vec<_> = preview
                .channels
                .iter()
                .map(|zone| {
                    (
                        zone.label.as_str(),
                        zone.leds,
                        zone.mode,
                        zone.min,
                        zone.max,
                    )
                })
                .collect();
            assert_eq!(
                channels,
                [
                    ("Header A", 0, "manual", 1, 64),
                    ("Header B", 0, "manual", 1, 120)
                ]
            );
        }
        server.join().unwrap();
        assert!(
            calls
                .lock()
                .unwrap()
                .iter()
                .all(|(_, id, _)| matches!(id, 0 | 1 | 40 | 52))
        );
    }

    // The setup reference was issued before a second copy of the controller
    // appeared. The protected preflight uses a new SDK6 inventory.
    let (endpoint, calls, server) =
        matrix_server_with_controllers(&[7, 8], vec![vec![payload.clone(), payload]]);
    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let error = session
        .read_zone_target(&discovered_identity.unwrap(), deadline(), &|| false)
        .err()
        .expect("a late duplicate must block the protected preflight");
    assert!(error.contains("ambiguous"));
    drop(session);
    server.join().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(_, id, _)| matches!(id, 0 | 1 | 40 | 52))
    );
}

#[test]
fn duplicate_sdk6_controller_ids_reject_inventory_before_descriptor_reads() {
    let (endpoint, calls, server) = matrix_server_with_controllers(
        &[7, 7],
        vec![vec![
            controller("FIRST", false),
            controller("SECOND", false),
        ]],
    );

    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let result = session.scan(deadline(), &|| false);
    drop(session);
    server.join().unwrap();

    assert!(
        result
            .unwrap_err()
            .contains("OpenRGB duplicate controller ID 7")
    );
    let requests = calls
        .lock()
        .unwrap()
        .iter()
        .map(|(_, id, _)| *id)
        .collect::<Vec<_>>();
    assert_eq!(requests, [40, 52, 0]);
}

#[test]
fn incomplete_sdk6_descriptor_keeps_a_distinct_controller_usable() {
    use crate::devices::openrgb::{identity, topology};

    let rows = [
        controller_with_incomplete_colors("INCOMPLETE"),
        controller("HEALTHY", false),
    ];
    let payloads = (0..3).flat_map(|_| rows.clone()).collect();
    let (endpoint, calls, server) =
        matrix_server_with_controllers(&[7, 19], vec![payloads, rows.to_vec()]);
    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let inventory = session.scan_inventory(deadline(), &|| false).unwrap();
    assert_eq!(inventory.len(), 2);
    assert!(inventory[0].description.is_err());
    let healthy = inventory[1].description.as_ref().unwrap();
    assert_eq!(
        (healthy.id, healthy.serial.as_str(), healthy.leds),
        (19, "HEALTHY", 2)
    );
    let channels = session
        .read_channels(&identity(healthy), deadline(), &|| false)
        .unwrap();
    assert_eq!(channels.topology, topology(healthy));
    assert_eq!(channels.channels.len(), 1);
    assert_eq!(channels.channels[0].leds, 2);
    session.open_output(healthy, deadline(), &|| false).unwrap();
    session
        .submit(&[[1, 2, 3], [4, 5, 6]], deadline(), &|| false)
        .unwrap();
    drop(session);
    let mut strict = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let error = strict.scan(deadline(), &|| false).unwrap_err();
    assert!(error.contains("LED/color count mismatch"), "{error}");
    assert!(
        strict
            .scan(deadline(), &|| false)
            .unwrap_err()
            .contains("discarded")
    );
    drop(strict);
    server.join().unwrap();

    let calls = calls.lock().unwrap();
    let writes = calls
        .iter()
        .filter(|(_, id, _)| matches!(id, 1101 | 1050 | 1051 | 1052))
        .collect::<Vec<_>>();
    assert_eq!(
        writes
            .iter()
            .map(|(target, id, _)| (*target, *id))
            .collect::<Vec<_>>(),
        [(19, 1101), (19, 1050)]
    );
    assert_eq!(writes[1].2, [14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 4, 5, 6, 0]);
}

#[cfg(windows)]
#[test]
fn incomplete_sdk6_native_alias_blocks_autostart_but_allows_manual_discovery() {
    use crate::{
        app::{
            device_setup,
            lighting_bindings::discovery::{
                Target, openrgb_autodiscovery_factory, openrgb_factory,
            },
        },
        devices::openrgb::native_route,
    };
    let target = Target::Device(
        device_setup::preset("openrgb-controller")
            .unwrap()
            .device("fixture")
            .unwrap(),
    );
    for (healthy_location, failed_location) in [
        ("Serial: COM4", r"serial: \\.\com4"),
        (
            r"HID: \\?\HID#VID_1234&PID_5678#fixture",
            r"hid: \\?\hid#vid_1234&pid_5678#fixture",
        ),
    ] {
        let route = native_route(healthy_location).expect("expected a native endpoint");
        assert_eq!(native_route(failed_location).as_ref(), Some(&route));
        let descriptor = |serial, location| {
            controller_layout_at(
                (serial, location),
                false,
                (&[None], None),
                false,
                None,
                "Direct",
                &[],
            )
        };
        let rows = vec![
            omit_controller_color(descriptor("INCOMPLETE", failed_location)),
            descriptor("HEALTHY", healthy_location),
        ];
        let (endpoint, calls, server) =
            matrix_server_with_controllers(&[7, 19], vec![rows.clone(), rows]);

        let manual = openrgb_factory(endpoint)(target.clone(), Default::default());
        let automatic = openrgb_autodiscovery_factory(endpoint)(target.clone(), Default::default());
        server.join().unwrap();
        let manual = manual.unwrap();
        let automatic = automatic.unwrap();
        let [candidate] = manual.candidates.as_slice() else {
            panic!("expected one healthy manual candidate: {:?}", manual.issues);
        };
        let controller = candidate.controller.as_ref().unwrap();
        assert_eq!((controller.id, controller.serial.as_str()), (19, "HEALTHY"));
        assert_eq!(controller.location, healthy_location);
        assert!(automatic.candidates.is_empty(), "{healthy_location}");
        assert!(
            automatic
                .issues
                .iter()
                .any(|issue| issue.contains("того же HID/COM-подключения")),
            "{:?}",
            automatic.issues
        );
        assert!(
            calls
                .lock()
                .unwrap()
                .iter()
                .all(|(_, id, _)| matches!(id, 40 | 52 | 0 | 1))
        );
    }
}

#[test]
fn incomplete_sdk6_descriptor_blocks_output_when_ownership_is_uncertain() {
    use crate::devices::openrgb::identity;

    // Omit the identity after the device type while keeping the SDK6 reply
    // fully framed and matched to the request with the usual ACK.
    let mut missing_identity = Vec::new();
    u32v(&mut missing_identity, 8);
    u32v(&mut missing_identity, 14);
    let mut incorrect_length = controller_with_incomplete_colors("INCOMPLETE");
    incorrect_length[0] ^= 1;
    for failed in [
        controller_with_incomplete_colors("HEALTHY"),
        missing_identity,
        incorrect_length,
    ] {
        let healthy = controller("HEALTHY", false);
        let refreshed = vec![failed, healthy.clone()];
        let mut activation = vec![controller_with_incomplete_colors("INCOMPLETE"), healthy];
        activation.extend(refreshed.clone());
        let (endpoint, calls, server) =
            matrix_server_with_controllers(&[7, 19], vec![activation, refreshed]);
        let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
        let mut channels = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
        let mut inventory = session.scan_inventory(deadline(), &|| false).unwrap();
        assert_eq!(inventory.len(), 2);
        assert!(inventory[0].description.is_err());
        let selected = inventory.remove(1).description.unwrap();
        assert_eq!(selected.id, 19);
        assert!(
            session
                .open_output(&selected, deadline(), &|| false)
                .is_err()
        );
        drop(session);

        assert!(
            channels
                .read_channels(&identity(&selected), deadline(), &|| false)
                .is_err()
        );
        drop(channels);
        server.join().unwrap();
        assert!(
            calls
                .lock()
                .unwrap()
                .iter()
                .all(|(_, id, _)| matches!(id, 40 | 52 | 0 | 1))
        );
    }
}

#[test]
fn incomplete_sdk6_descriptor_with_invalid_ack_discards_session() {
    for (status, extra, expected) in [
        (3, false, "NotAllowed"),
        (0, true, "acknowledge length mismatch"),
    ] {
        check_incomplete_descriptor_ack(status, extra, expected);
    }
}

fn check_incomplete_descriptor_ack(status: u32, extra: bool, expected: &str) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_matrix_session(
            stream,
            &[7, 19],
            vec![controller_with_incomplete_colors("INCOMPLETE")],
            &saved,
            |stream, device, id| {
                if (device, id) == (7, 1) {
                    if extra {
                        let mut ack_body = id.to_le_bytes().to_vec();
                        ack_body.extend_from_slice(&status.to_le_bytes());
                        ack_body.push(0);
                        packet(stream, device, 10, &ack_body);
                    } else {
                        ack_with_status(stream, device, id, status);
                    }
                } else {
                    ack(stream, device, id);
                }
            },
        );
    });

    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let error = session
        .scan_inventory(deadline(), &|| false)
        .map_err(String::from)
        .err()
        .expect("descriptor ACK must abort the entire inventory");
    assert!(error.contains(expected), "{error}");
    assert!(
        session
            .scan(deadline(), &|| false)
            .unwrap_err()
            .contains("discarded")
    );
    drop(session);
    server.join().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|&(device, _, _)| device != 19)
    );
}

#[test]
fn controller_notice_invalidates_an_incomplete_peers_identity_before_activation() {
    let failed = controller_with_incomplete_colors("INCOMPLETE");
    let healthy = controller("HEALTHY", false);
    let notice = controller_update(10, &controller("HEALTHY", false)[4..]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut healthy_reads = 0;
        serve_matrix_session(
            stream,
            &[7, 19],
            vec![failed.clone(), healthy.clone(), failed, healthy],
            &saved,
            |stream, device, id| {
                if (device, id) == (19, 1) {
                    healthy_reads += 1;
                    if healthy_reads == 2 {
                        packet(stream, 7, 1150, &notice);
                    }
                }
                ack(stream, device, id);
            },
        );
    });

    let mut session = OpenRgbSession::connect(endpoint, deadline(), &|| false).unwrap();
    let healthy = session
        .scan_inventory(deadline(), &|| false)
        .unwrap()
        .remove(1)
        .description
        .unwrap();
    let error = session
        .open_output(&healthy, deadline(), &|| false)
        .unwrap_err();
    assert!(error.contains("identity is ambiguous"), "{error}");
    drop(session);
    server.join().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(_, id, _)| matches!(id, 40 | 52 | 0 | 1))
    );
}

#[test]
fn queued_peer_notice_blocks_mode_after_inventory_was_read() {
    let failed = controller_with_incomplete_colors("INCOMPLETE");
    let healthy = controller("HEALTHY", false);
    let notice = controller_update(10, &healthy[4..]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    let calls: Captured = Arc::new(Mutex::new(vec![]));
    let saved = calls.clone();
    let (sent, queued) = std::sync::mpsc::sync_channel(1);
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_matrix_session(
            stream,
            &[7, 19],
            vec![failed, healthy],
            &saved,
            |stream, device, id| {
                ack(stream, device, id);
                if (device, id) == (19, 1) {
                    packet(stream, 7, 1150, &notice);
                    sent.send(()).unwrap();
                }
            },
        );
    });

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            let client = OpenRgbClient::connect_to(endpoint, 6).await.unwrap();
            let entries = client.get_controller_inventory().await.unwrap();
            let [
                ControllerInventoryEntry::Unavailable {
                    identity: Some(_), ..
                },
                ControllerInventoryEntry::Ready(healthy),
            ] = entries.as_slice()
            else {
                panic!("expected a distinct incomplete peer and a healthy controller");
            };
            queued.recv_timeout(Duration::from_secs(2)).unwrap();
            let error = healthy
                .set_controllable_mode()
                .await
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("controller topology changed for ID 7"),
                "{error}"
            );
        })
        .await
        .unwrap();
    });
    server.join().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .all(|(_, id, _)| matches!(id, 40 | 52 | 0 | 1))
    );
}

#[test]
fn matrix_holes_and_zone_offsets_preserve_controller_indices() {
    let cells = [0, u32::MAX, 1, u32::MAX];
    let decorative = [0, u32::MAX, u32::MAX, u32::MAX];
    let payload = controller_matrices("SERIAL", false, &[Some(&cells), Some(&decorative)], false);
    let (addr, _, h) = matrix_server(vec![payload]);
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let info = session.scan(deadline(), &|| false).unwrap().remove(0);
    let first = info.zones[0].matrix.as_ref().unwrap();
    assert_eq!((first.width, first.height), (2, 2));
    assert_eq!(first.led_indices, [Some(0), None, Some(1), None]);
    assert_eq!(info.zones[1].led_offset, 2);
    assert_eq!(
        info.zones[1].matrix.as_ref().unwrap().led_indices,
        [Some(2), None, None, None]
    );
    assert_eq!(info.leds, 4); // Decorative LED3 remains available outside the matrix.
    drop(session);
    h.join().unwrap();
}

#[test]
fn invalid_matrix_indices_and_duplicates_reject_inventory() {
    for cells in [[0, u32::MAX, 2, u32::MAX], [0, u32::MAX, 0, u32::MAX]] {
        let payload = controller_matrices("SERIAL", false, &[Some(&cells)], false);
        let (addr, calls, h) = matrix_server(vec![payload]);
        let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
        assert!(
            session
                .scan(deadline(), &|| false)
                .unwrap_err()
                .contains("geometry")
        );
        drop(session);
        h.join().unwrap();
        assert!(
            !calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.1 == 1101 || c.1 == 1050)
        );
    }
}

#[test]
fn same_counts_with_changed_matrix_reject_output_open() {
    let before = [0, u32::MAX, 1, u32::MAX];
    let after = [1, u32::MAX, 0, u32::MAX];
    let (addr, calls, h) = matrix_server(vec![
        controller_matrices("SERIAL", false, &[Some(&before)], false),
        controller_matrices("SERIAL", false, &[Some(&after)], false),
    ]);
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let info = session.scan(deadline(), &|| false).unwrap().remove(0);
    assert!(
        session
            .open_output(&info, deadline(), &|| false)
            .unwrap_err()
            .contains("identity")
    );
    drop(session);
    h.join().unwrap();
    assert!(
        !calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.1 == 1101 || c.1 == 1050)
    );
}

#[test]
fn effects_only_virtual_matrix_uses_truthful_fallback_and_physical_offsets() {
    let cells = [0, u32::MAX, 1, u32::MAX];
    let payload = controller_matrices("SERIAL", false, &[Some(&cells), Some(&cells)], true);
    let (addr, _, h) = matrix_server(vec![payload]);
    let mut session = OpenRgbSession::connect(addr, deadline(), &|| false).unwrap();
    let info = session.scan(deadline(), &|| false).unwrap().remove(0);
    assert_eq!((info.zones[0].leds, info.zones[0].reported_leds), (1, 2));
    assert!(info.zones[0].matrix.is_none());
    assert!(info.zones[0].matrix_warning.is_some());
    assert_eq!(
        info.zones[0]
            .reported_matrix
            .as_ref()
            .unwrap()
            .zone_local_indices,
        cells
    );
    assert_eq!(info.zones[1].led_offset, 1);
    assert_eq!(
        info.zones[1].matrix.as_ref().unwrap().led_indices,
        [Some(1), None, Some(2), None]
    );
    drop(session);
    h.join().unwrap();
}

#[test]
fn sdk_zone_addresses_only_effective_leds() {
    let cells = [0, u32::MAX, 1, u32::MAX];
    let payload = controller_matrices("SERIAL", false, &[Some(&cells), Some(&cells)], true);
    let (addr, calls, server) = matrix_server(vec![payload]);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            let client = OpenRgbClient::connect_to(addr, 6).await.unwrap();
            let controllers = client.get_all_controllers().await.unwrap();
            let controller = controllers.iter().next().unwrap();
            let effects_only = controller.get_zone(0).unwrap();
            let next = controller.get_zone(1).unwrap();
            assert_eq!(effects_only.num_leds(), 2);
            assert_eq!(effects_only.num_output_leds(), 1);
            assert_eq!(
                effects_only
                    .led_iter()
                    .map(|led| led.id())
                    .collect::<Vec<_>>(),
                [0]
            );
            assert_eq!(
                next.led_iter().map(|led| led.id()).collect::<Vec<_>>(),
                [1, 2]
            );

            let color = Color::new(1, 20, 30);
            assert!(effects_only.set_led(1, color).await.is_err());
            assert!(controller.set_zone_leds(0, [color; 2]).await.is_err());
            assert!(controller.cmd().set_zone_led(0, 1, color).is_err());
            assert!(controller.cmd().set_zone_leds(0, [color; 2]).is_err());
            next.set_led(0, color).await.unwrap();
        })
        .await
        .unwrap();
    });
    server.join().unwrap();
    let calls = calls.lock().unwrap();
    let writes = calls
        .iter()
        .filter(|(_, id, _)| !matches!(id, 0 | 1 | 40 | 52))
        .collect::<Vec<_>>();
    let [(device, id, body)] = writes.as_slice() else {
        panic!("expected one SDK output request, got {writes:?}");
    };
    assert_eq!((*device, *id), (7, 1052));
    assert_eq!(body.as_slice(), [1, 0, 0, 0, 1, 20, 30, 0]);
}
