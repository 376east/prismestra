use super::*;
use crate::{
    app::{assets::Store as Assets, config::Groups, document::Lcd},
    devices::{Canvas, Device, Driver, Point, Setup},
    runtime::output::{Phase, WriteResult},
};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Link {
    calls: AtomicUsize,
    fail: AtomicBool,
    fail_open: AtomicBool,
    retry: AtomicBool,
    frames: Mutex<Vec<Vec<Rgb>>>,
}
struct RgbLink(Arc<Link>, Driver);
impl RgbDriver for RgbLink {
    fn protocol(&self) -> Driver {
        self.1.clone()
    }
    fn leds(&self) -> usize {
        match self.1 {
            Driver::Fusion2 { headers } => headers.iter().sum(),
            Driver::SkydimoSerial { ref model } => {
                crate::transport::skydimo::model(model).unwrap().leds
            }
            _ => 1,
        }
    }
    fn write(&mut self, colors: &[Rgb], _: &Cancellation) -> Result<WriteResult, String> {
        if self.0.retry.load(Ordering::SeqCst) {
            return Ok(WriteResult::Retrying(
                Duration::from_millis(20),
                "Temporary stand transport error".into(),
            ));
        }
        if self.0.fail.load(Ordering::SeqCst) {
            return Err("Disconnected stand output".into());
        }
        self.0.frames.lock().unwrap().push(colors.to_vec());
        Ok(WriteResult::Submitted)
    }
}
fn factory(link: &Arc<Link>) -> RgbFactory {
    factory_for(link, Driver::WledDdp)
}
fn factory_for(link: &Arc<Link>, driver: Driver) -> RgbFactory {
    let link = link.clone();
    Arc::new(move |_| {
        link.calls.fetch_add(1, Ordering::SeqCst);
        if link.fail_open.load(Ordering::SeqCst) {
            return Err("Stand open failure".into());
        }
        Ok(Box::new(RgbLink(link.clone(), driver.clone())))
    })
}
fn runtime() -> Runtime {
    let devices = ["a", "b"]
        .map(|id| Device {
            id: id.into(),
            label: id.into(),
            driver: Driver::WledDdp,
            role: Role::Canvas,
            leds: 1,
            enabled: true,
            rate_hz: 25,
        })
        .to_vec();
    Runtime::new(
        Document::from_lighting(Project {
            version: 1,
            setup: Setup {
                version: 1,
                devices,
                canvas: Canvas {
                    width: 2,
                    height: 1,
                    points: ["a", "b"]
                        .into_iter()
                        .enumerate()
                        .map(|(x, id)| Point {
                            device: id.into(),
                            led: 0,
                            x: x as u32,
                            y: 0,
                        })
                        .collect(),
                },
            },
            scene: crate::runtime::scene::example(),
            schedule: schedule::Config::default(),
            groups: Groups {
                pc: vec!["a".into(), "b".into()],
                door: vec![],
            },
        })
        .unwrap(),
        None,
    )
    .unwrap()
}
#[track_caller]
fn wait(mut check: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(4);
    while !check() {
        assert!(Instant::now() < until, "Recovery stand timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn tick(runtime: &mut Runtime, now: &mut u64) {
    *now += 50_000;
    runtime.tick(*now, 1_800_000_000).unwrap();
}
fn working(runtime: &mut Runtime, id: &str, now: &mut u64) {
    wait(|| {
        tick(runtime, now);
        runtime.host.status(id).unwrap().phase == Phase::Ready
            && runtime.host.status(id).unwrap().submitted > 0
    });
    tick(runtime, now);
}
fn disconnected(runtime: &mut Runtime, link: &Link, id: &str, now: &mut u64) {
    link.fail.store(true, Ordering::SeqCst);
    wait(|| {
        tick(runtime, now);
        runtime.host.status(id).unwrap().phase == Phase::Failed
    });
    tick(runtime, now);
}
fn drain(runtime: &mut Runtime) {
    runtime.stop();
    wait(|| runtime.drained());
}

#[cfg(windows)]
#[test]
fn output_activity_keeps_retry_reason_until_the_next_submission() {
    let mut runtime = runtime();
    let link = Arc::new(Link::default());
    runtime.attach_rgb("a", vec![], factory(&link)).unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    let generation = runtime.host.status("a").unwrap().generation;
    link.retry.store(true, Ordering::SeqCst);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.host.status("a").unwrap().phase == Phase::Connecting
    });
    let device = runtime.document().lighting.setup.devices[0].clone();
    assert!(matches!(
        runtime.output_activity(&device),
        OutputActivity::Retrying(error) if error == "Temporary stand transport error"
    ));
    link.retry.store(false, Ordering::SeqCst);
    working(&mut runtime, "a", &mut now);
    assert!(matches!(
        runtime.output_activity(&device),
        OutputActivity::Sent(_)
    ));
    assert_eq!(runtime.host.status("a").unwrap().generation, generation);
    drain(&mut runtime);
}

use crate::{
    lighting::{
        door::{PIXEL_LEDS, pixel_payload_for_points},
        scene::Effect,
    },
    runtime::adapters::Ble,
    transport::ble::{self, Control},
};

#[derive(Default)]
struct Attempt {
    probes: usize,
    packets: Vec<Vec<u8>>,
    first_frame: Vec<Rgb>,
    dropped: bool,
}

struct E1Link {
    attempt: usize,
    pdu: u32,
    inject_reconnect_faults: bool,
    traces: Arc<Mutex<Vec<Attempt>>>,
    first_frame_release: Option<std::sync::mpsc::Receiver<()>>,
}

impl Drop for E1Link {
    fn drop(&mut self) {
        self.traces.lock().unwrap()[self.attempt].dropped = true;
    }
}

impl ble::Link for E1Link {
    fn address(&self) -> Result<u64, String> {
        Ok(if self.inject_reconnect_faults && self.attempt == 1 {
            2
        } else {
            1
        })
    }

    fn max_pdu(&self) -> Result<u32, String> {
        Ok(self.pdu)
    }

    fn connected(&self) -> Result<bool, String> {
        Ok(true)
    }

    fn write(&mut self, _: &[u8], _: &mut dyn Control) -> Result<(), String> {
        panic!("E1 must not fall back to legacy output");
    }

    fn pixel_capacity(&mut self, _: &mut dyn Control) -> Result<usize, String> {
        self.traces.lock().unwrap()[self.attempt].probes += 1;
        let response = if self.inject_reconnect_faults && self.attempt == 2 {
            br#"{"payload":"ea810100aa0b23240150f00064030000010098ffffffff01000001"}"#
        } else {
            br#"{"payload":"ea810100aa0b23240150f00064030000010099ffffffff01000001"}"#
        };
        ble::parse_pixel_capacity(response)?.ok_or_else(|| "Missing EA81".into())
    }

    fn write_e1_pixels(
        &mut self,
        colors: &[Rgb],
        brightness: i32,
        sequence: u8,
        control: &mut dyn Control,
    ) -> Result<(), String> {
        {
            let mut traces = self.traces.lock().unwrap();
            let attempt = &mut traces[self.attempt];
            if attempt.packets.is_empty() {
                attempt.first_frame.extend_from_slice(colors);
            }
        }
        ble::write_e1_pixel_frame(
            colors,
            brightness,
            sequence,
            self.max_pdu()?,
            control,
            &mut |packet, _| {
                let count = {
                    let mut traces = self.traces.lock().unwrap();
                    let packets = &mut traces[self.attempt].packets;
                    packets.push(packet.to_vec());
                    packets.len()
                };
                if count == 2 {
                    if let Some(release) = self.first_frame_release.take() {
                        release
                            .recv_timeout(Duration::from_secs(5))
                            .map_err(|error| error.to_string())?;
                    }
                    if self.inject_reconnect_faults && self.attempt == 0 {
                        return Err("Fixture disconnected during fragment 2".into());
                    }
                }
                Ok(())
            },
        )
    }
}

fn surplife_project() -> Project {
    let mut project = runtime().document().lighting.clone();
    project.setup.devices[0].driver = Driver::SurplifeE1Pixels;
    project.setup.devices[0].leds = PIXEL_LEDS;
    project.setup.canvas.width = PIXEL_LEDS as u32;
    project.setup.canvas.points = (0..PIXEL_LEDS)
        .map(|led| Point {
            device: "a".into(),
            led,
            x: led as u32,
            y: 0,
        })
        .collect();
    project.setup.canvas.width += 1;
    project.setup.canvas.points.push(Point {
        device: "b".into(),
        led: 0,
        x: PIXEL_LEDS as u32,
        y: 0,
    });
    project.groups.pc.retain(|id| id != "a");
    project.groups.door.push("a".into());
    project.scene.colors.fill(0xff0000);
    project.scene.brightness = 100;
    project
}

#[test]
fn surplife_reconnect_sends_all_153_distinct_colors_from_a_fresh_frame() {
    let project = surplife_project();
    let mut runtime = Runtime::new(Document::from_lighting(project).unwrap(), None).unwrap();
    let traces = Arc::new(Mutex::new(Vec::<Attempt>::new()));
    let factory_traces = traces.clone();
    runtime
        .attach_rgb(
            "a",
            vec!["ble:1".into()],
            Arc::new(move |cancel| {
                let attempt = {
                    let mut traces = factory_traces.lock().unwrap();
                    assert!(traces.iter().all(|attempt| attempt.dropped));
                    let attempt = traces.len();
                    traces.push(Attempt::default());
                    attempt
                };
                let link = E1Link {
                    attempt,
                    pdu: 200,
                    inject_reconnect_faults: true,
                    traces: factory_traces.clone(),
                    first_frame_release: None,
                };
                Ok(Box::new(Ble::with_e1(link, 1, 83, PIXEL_LEDS, &cancel)?))
            }),
        )
        .unwrap();
    runtime.enable_registered_output_recovery();

    let mut now = 0;
    for (attempt, delay) in [(0, 1_000_000), (1, 5_000_000), (2, 15_000_000)] {
        wait(|| {
            tick(&mut runtime, &mut now);
            runtime.host.status("a").unwrap().phase == Phase::Failed
                && runtime.host.output_reaped("a")
                && traces.lock().unwrap().len() == attempt + 1
        });
        let status = runtime.host.status("a").unwrap();
        assert_eq!(status.submitted, 0, "failed attempt {attempt}");
        if attempt == 0 {
            assert_eq!(
                status.error.as_deref(),
                Some("BLE write 2/5 failed: Fixture disconnected during fragment 2"),
            );
            let mut scene = runtime.document().lighting.scene.clone();
            scene.effect = Effect::RainbowWave;
            scene.rainbow_width = 2;
            scene.speed = 1;
            runtime.set_scene(scene).unwrap();
        }
        now += delay;
        tick(&mut runtime, &mut now);
    }
    working(&mut runtime, "a", &mut now);
    drain(&mut runtime);

    let traces = traces.lock().unwrap();
    assert_eq!(traces.len(), 4);
    assert!(traces.iter().all(|attempt| attempt.dropped));
    let first = &traces[0];
    assert_eq!(first.probes, 1);
    assert_eq!(first.packets.len(), 2, "must stop at the failed fragment");
    assert_eq!(&first.packets[0][..4], &[0x40, 0, 0, 0]);
    assert_eq!(&first.packets[1][..4], &[0x40, 0, 0, 1]);
    assert_eq!(first.first_frame, [Rgb::new(255, 0, 0); PIXEL_LEDS]);
    assert_eq!(traces[1].probes, 0, "wrong address must stop before EA81");
    assert!(traces[1].packets.is_empty());
    assert_eq!(traces[2].probes, 1);
    assert!(
        traces[2].packets.is_empty(),
        "wrong count must stop before E104"
    );
    let restored = &traces[3];
    assert_eq!(restored.probes, 1);
    assert!(restored.packets.len() >= 5);
    let mut payload = restored.packets[0][8..].to_vec();
    for (index, (packet, length)) in restored
        .packets
        .iter()
        .zip([196, 196, 196, 196, 18])
        .enumerate()
    {
        let fragment = index as u16 | if index == 4 { 0x8000 } else { 0 };
        assert_eq!(packet.len(), length);
        assert_eq!(&packet[..2], &[0x40, 0]);
        assert_eq!(&packet[2..4], &fragment.to_be_bytes());
        if index > 0 {
            payload.extend_from_slice(&packet[5..]);
        }
    }
    assert_eq!(payload.len(), 774);
    assert_eq!(&payload[..9], &[0xe1, 4, 1, 0, 1, 80, 83, 0, 153]);
    let stale_prefix = &first.packets[0][8..];
    assert_ne!(&payload[..stale_prefix.len()], stale_prefix);
    let (records, remainder) = payload[9..].as_chunks::<5>();
    assert!(remainder.is_empty());
    assert_eq!(records.len(), PIXEL_LEDS);
    assert_eq!(restored.first_frame.len(), PIXEL_LEDS);
    assert_eq!(
        records
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        PIXEL_LEDS
    );
    for (index, (record, color)) in records.iter().zip(&restored.first_frame).enumerate() {
        let single = pixel_payload_for_points(std::slice::from_ref(color), 83, 1).unwrap();
        assert_eq!(record, &single[9..], "restored point {index}");
    }
}

#[test]
fn surplife_first_light_recovers_after_bluetooth_appears() {
    surplife_first_light_after_adapter_arrival(false);
}

#[test]
fn surplife_adapter_arrival_recovers_after_the_automatic_budget() {
    surplife_first_light_after_adapter_arrival(true);
}

#[test]
fn surplife_adapter_arrival_during_the_final_attempt_survives_its_failure() {
    check_surplife_arrival_during_last_attempt(false);
}

#[test]
fn surplife_adapter_arrival_during_the_final_attempt_is_spent_if_it_succeeds() {
    check_surplife_arrival_during_last_attempt(true);
}

fn check_surplife_arrival_during_last_attempt(final_attempt_succeeds: bool) {
    let mut document = runtime().document().clone();
    document.lighting.setup.devices[0].driver = Driver::SurplifeE1Pixels;
    let mut runtime = Runtime::new(document, None).unwrap();
    let ble = Arc::new(Link::default());
    let adapter = Arc::new(AtomicBool::new(false));
    let (release, final_attempt) = std::sync::mpsc::channel();
    let final_attempt = Mutex::new(final_attempt);
    runtime
        .attach_rgb(
            "a",
            vec!["ble:1".into()],
            Arc::new({
                let ble = ble.clone();
                let adapter = adapter.clone();
                move |_| {
                    let present = adapter.load(Ordering::SeqCst);
                    let final_normal_attempt = ble.calls.fetch_add(1, Ordering::SeqCst) == 3;
                    if final_normal_attempt {
                        final_attempt
                            .lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(8))
                            .map_err(|error| error.to_string())?;
                    }
                    if !(present || (final_normal_attempt && final_attempt_succeeds)) {
                        return Err("Stand adapter was absent when the probe started".into());
                    }
                    Ok(Box::new(RgbLink(ble.clone(), Driver::SurplifeE1Pixels)))
                }
            }),
        )
        .unwrap();
    let wled = Arc::new(Link::default());
    runtime.attach_rgb("b", vec![], factory(&wled)).unwrap();
    runtime.enable_registered_output_recovery();
    let mut now = 0;
    tick(&mut runtime, &mut now);
    wait(|| runtime.host.status("b").unwrap().submitted > 0);
    let neighbor = runtime.host.status("b").unwrap().generation;

    for (calls, delay) in [(1, 1_000_000), (2, 5_000_000), (3, 15_000_000)] {
        wait(|| {
            tick(&mut runtime, &mut now);
            ble.calls.load(Ordering::SeqCst) == calls
                && runtime.host.status("a").unwrap().phase == Phase::Failed
                && runtime.host.output_reaped("a")
        });
        now += delay;
        tick(&mut runtime, &mut now);
    }
    wait(|| ble.calls.load(Ordering::SeqCst) == 4);
    let pending = runtime.host.status("a").unwrap();
    assert_eq!(pending.phase, Phase::Connecting);
    adapter.store(true, Ordering::SeqCst);
    runtime.bluetooth_adapter_arrived();
    tick(&mut runtime, &mut now);
    assert_eq!(
        runtime.host.status("a").unwrap().generation,
        pending.generation
    );
    assert_eq!(ble.calls.load(Ordering::SeqCst), 4);
    release.send(()).unwrap();

    working(&mut runtime, "a", &mut now);
    if final_attempt_succeeds {
        assert_eq!(
            runtime.host.status("a").unwrap().generation,
            pending.generation
        );
        disconnected(&mut runtime, &ble, "a", &mut now);
        now += 60_000_000;
        tick(&mut runtime, &mut now);
        assert_eq!(
            runtime.host.status("a").unwrap().generation,
            pending.generation
        );
        assert_eq!(ble.calls.load(Ordering::SeqCst), 4);
    } else {
        assert_eq!(ble.calls.load(Ordering::SeqCst), 5);
    }
    assert_eq!(runtime.host.status("b").unwrap().generation, neighbor);
    assert_eq!(wled.calls.load(Ordering::SeqCst), 1);
    drain(&mut runtime);
}

fn surplife_first_light_after_adapter_arrival(exhaust_budget: bool) {
    const NO_ADAPTER: &str = "Windows не обнаружила Bluetooth-адаптер.";
    let mut runtime =
        Runtime::new(Document::from_lighting(surplife_project()).unwrap(), None).unwrap();
    let adapter_present = Arc::new(AtomicBool::new(false));
    let opens = Arc::new(AtomicUsize::new(0));
    let traces = Arc::new(Mutex::new(Vec::<Attempt>::new()));
    runtime
        .attach_rgb(
            "a",
            vec!["ble:1".into()],
            Arc::new({
                let adapter_present = adapter_present.clone();
                let opens = opens.clone();
                let traces = traces.clone();
                move |cancel| {
                    opens.fetch_add(1, Ordering::SeqCst);
                    if !adapter_present.load(Ordering::SeqCst) {
                        return Err(NO_ADAPTER.into());
                    }
                    let attempt = {
                        let mut traces = traces.lock().unwrap();
                        let index = traces.len();
                        traces.push(Attempt::default());
                        index
                    };
                    let link = E1Link {
                        attempt,
                        pdu: 200,
                        inject_reconnect_faults: false,
                        traces: traces.clone(),
                        first_frame_release: None,
                    };
                    Ok(Box::new(Ble::with_e1(link, 1, 83, PIXEL_LEDS, &cancel)?))
                }
            }),
        )
        .unwrap();
    let independent = Arc::new(Link::default());
    runtime
        .attach_rgb("b", vec![], factory(&independent))
        .unwrap();
    runtime.enable_registered_output_recovery();

    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    let initial = runtime.host.status("a").unwrap();
    assert_eq!(initial.error.as_deref(), Some(NO_ADAPTER));
    assert_eq!(initial.submitted, 0);
    let mut now = 0;
    tick(&mut runtime, &mut now);
    wait(|| runtime.host.status("b").unwrap().submitted > 0);
    let neighbor = runtime.host.status("b").unwrap();
    assert_eq!(independent.frames.lock().unwrap()[0], [Rgb::new(255, 0, 0)]);

    let mut scene = runtime.document().lighting.scene.clone();
    scene.colors.fill(0x0000ff);
    runtime.set_scene(scene).unwrap();
    tick(&mut runtime, &mut now);
    wait(|| independent.frames.lock().unwrap().last().unwrap() == &[Rgb::new(0, 0, 255)]);
    assert!(traces.lock().unwrap().is_empty());
    assert_eq!(opens.load(Ordering::SeqCst), 1);

    let expected_opens = if exhaust_budget {
        for (opens_so_far, delay) in [(2, 1_000_000), (3, 5_000_000), (4, 15_000_000)] {
            now += delay;
            wait(|| {
                tick(&mut runtime, &mut now);
                opens.load(Ordering::SeqCst) == opens_so_far
                    && runtime.host.status("a").unwrap().phase == Phase::Failed
                    && runtime.host.output_reaped("a")
            });
        }
        now += 180_000_000;
        tick(&mut runtime, &mut now);
        assert_eq!(opens.load(Ordering::SeqCst), 4);
        // A real arrival can still fail if the saved peripheral is unavailable.
        runtime.bluetooth_adapter_arrived();
        wait(|| {
            tick(&mut runtime, &mut now);
            opens.load(Ordering::SeqCst) == 5
                && runtime.host.status("a").unwrap().phase == Phase::Failed
                && runtime.host.output_reaped("a")
        });
        adapter_present.store(true, Ordering::SeqCst);
        now += 180_000_000;
        tick(&mut runtime, &mut now);
        assert_eq!(opens.load(Ordering::SeqCst), 5);
        runtime.bluetooth_adapter_arrived();
        6
    } else {
        adapter_present.store(true, Ordering::SeqCst);
        now += 1_000_000;
        2
    };
    working(&mut runtime, "a", &mut now);
    assert_ne!(
        runtime.host.status("a").unwrap().generation,
        initial.generation
    );
    let current_neighbor = runtime.host.status("b").unwrap();
    assert_eq!(current_neighbor.generation, neighbor.generation);
    assert!(current_neighbor.submitted > neighbor.submitted);
    assert_eq!(independent.calls.load(Ordering::SeqCst), 1);
    assert_eq!(opens.load(Ordering::SeqCst), expected_opens);
    drain(&mut runtime);

    let traces = traces.lock().unwrap();
    assert_eq!(traces.len(), 1);
    let restored = &traces[0];
    assert_eq!(restored.probes, 1);
    assert_eq!(restored.first_frame, [Rgb::new(0, 0, 255); PIXEL_LEDS]);
    assert!(restored.packets.len() >= 5);
    assert_eq!(&restored.packets[0][..4], &[0x40, 0, 0, 0]);
    assert_eq!(&restored.packets[4][..4], &[0x40, 0, 0x80, 4]);
}

#[test]
fn surplife_backpressure_after_adapter_arrival_keeps_rgb_and_lcd_live() {
    let (document, dir) = arrival_lcd_document(
        Document::from_lighting(surplife_project()).unwrap(),
        "ble-backpressure",
        ARRIVAL_LCD_MEDIA,
    );
    let mut runtime = Runtime::new(document, None).unwrap();
    let (release, gate) = std::sync::mpsc::channel();
    let gate = Mutex::new(Some(gate));
    let present = Arc::new(AtomicBool::new(false));
    let traces = Arc::new(Mutex::new(vec![Attempt::default()]));
    runtime
        .attach_rgb(
            "a",
            vec!["ble:1".into()],
            Arc::new({
                let present = present.clone();
                let traces = traces.clone();
                move |cancel| {
                    if !present.load(Ordering::SeqCst) {
                        return Err("Stand adapter unavailable".into());
                    }
                    let link = E1Link {
                        attempt: 0,
                        pdu: 200,
                        inject_reconnect_faults: false,
                        traces: traces.clone(),
                        first_frame_release: gate.lock().unwrap().take(),
                    };
                    Ok(Box::new(Ble::with_e1(link, 1, 83, PIXEL_LEDS, &cancel)?))
                }
            }),
        )
        .unwrap();
    let rgb = Arc::new(Link::default());
    runtime.attach_rgb("b", vec![], factory(&rgb)).unwrap();
    runtime
        .attach_lcd(
            "lcd",
            vec![],
            Arc::new({
                let dir = dir.clone();
                let link = Arc::new(Link::default());
                move |config, _| {
                    Ok((
                        lcd::Controller::new(config, &Assets::new(dir.clone())?)?,
                        Box::new(Reports(link.clone())),
                    ))
                }
            }),
        )
        .unwrap();
    runtime.enable_registered_output_recovery();
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);

    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().frames_sent > 0
    });
    let rgb_generation = runtime.host.status("b").unwrap().generation;
    let lcd_generation = runtime.lcd_status("lcd").unwrap().generation;
    let set_color = |runtime: &mut Runtime, color| {
        let mut scene = runtime.document().lighting.scene.clone();
        scene.colors.fill(color);
        runtime.set_scene(scene).unwrap();
    };
    set_color(&mut runtime, 0x0000ff);
    tick(&mut runtime, &mut now);
    assert!(traces.lock().unwrap()[0].packets.is_empty());

    present.store(true, Ordering::SeqCst);
    runtime.bluetooth_adapter_arrived();
    now += 1_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        traces.lock().unwrap()[0].packets.len() == 2
    });
    let lcd_before = runtime.lcd_status("lcd").unwrap().frames_sent;
    for (scene_color, expected) in [
        (0x00ff00, Rgb::new(0, 255, 0)),
        (0xffff00, Rgb::new(255, 255, 0)),
    ] {
        set_color(&mut runtime, scene_color);
        tick(&mut runtime, &mut now);
        wait(|| {
            rgb.frames
                .lock()
                .unwrap()
                .last()
                .is_some_and(|frame| frame == &[expected])
        });
    }
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().frames_sent >= lcd_before + 2
    });
    assert_eq!(runtime.host.status("b").unwrap().generation, rgb_generation);
    assert_eq!(
        runtime.lcd_status("lcd").unwrap().generation,
        lcd_generation
    );
    let blocked = runtime.host.status("a").unwrap();
    assert_eq!(blocked.submitted, 0);
    assert!(blocked.replaced > 0);
    assert_eq!(traces.lock().unwrap()[0].packets.len(), 2);
    let newest = runtime.host.requested("a").unwrap();

    release.send(()).unwrap();
    wait(|| runtime.host.status("a").unwrap().last_submitted == Some(newest));
    drain(&mut runtime);
    let expected_packets: Vec<_> = [Rgb::new(0, 0, 255), Rgb::new(255, 255, 0)]
        .into_iter()
        .enumerate()
        .flat_map(|(sequence, color)| {
            crate::lighting::door::pixel_fragments_for_points(
                &[color; PIXEL_LEDS],
                83,
                sequence as u8,
                200,
                PIXEL_LEDS,
            )
            .unwrap()
        })
        .collect();
    assert_eq!(traces.lock().unwrap()[0].packets, expected_packets);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn surplife_default_att_mtu_sends_lights_off_but_exit_only_releases() {
    let mut runtime =
        Runtime::new(Document::from_lighting(surplife_project()).unwrap(), None).unwrap();
    let traces = Arc::new(Mutex::new(vec![Attempt::default()]));
    runtime
        .attach_rgb(
            "a",
            vec!["ble:1".into()],
            Arc::new({
                let traces = traces.clone();
                move |cancel| {
                    let link = E1Link {
                        attempt: 0,
                        pdu: 23,
                        inject_reconnect_faults: false,
                        traces: traces.clone(),
                        first_frame_release: None,
                    };
                    Ok(Box::new(Ble::with_e1(link, 1, 83, PIXEL_LEDS, &cancel)?))
                }
            }),
        )
        .unwrap();
    let submit = |runtime: &mut Runtime, now: &mut u64, count| {
        tick(runtime, now);
        wait(|| {
            let status = runtime.host.status("a").unwrap();
            status.submitted >= count || status.phase == Phase::Failed
        });
        let status = runtime.host.status("a").unwrap();
        assert_eq!(status.submitted, count, "{:?}", status.error);
    };

    let mut now = 0;
    submit(&mut runtime, &mut now, 1);
    let lit_packets = traces.lock().unwrap()[0].packets.len();
    assert_eq!(lit_packets, 56);

    runtime.set_group(Target::Door, false).unwrap();
    submit(&mut runtime, &mut now, 2);
    {
        let traces = traces.lock().unwrap();
        let off = &traces[0].packets[lit_packets..];
        assert_eq!(off.len(), 2);
        assert_eq!(
            [&off[0][8..], &off[1][5..]].concat(),
            crate::lighting::door::off_packet(1)[8..]
        );
    }

    runtime.set_group(Target::Door, true).unwrap();
    submit(&mut runtime, &mut now, 3);
    let mut shutdown = crate::app::shutdown::Shutdown::default();
    shutdown.request(&mut runtime);
    wait(|| {
        shutdown.poll(&mut runtime);
        shutdown.phase() == crate::app::shutdown::Phase::Ready
    });
    let traces = traces.lock().unwrap();
    assert!(traces[0].dropped);
    assert_eq!(traces[0].packets.len(), lit_packets * 2 + 2);
}

#[cfg(windows)]
#[test]
fn managed_candidate_without_matching_bindings_keeps_live_owner_until_commit() {
    let root = std::env::temp_dir().join(format!(
        "prismestra-managed-plan-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("managed-openrgb.json");
    std::fs::write(&path, serde_json::to_vec(&serde_json::json!({
        "version":1,"enabled":true,"executable":std::env::current_exe().unwrap(),
        "config_dir":root,"endpoint":"127.0.0.1:6742","expected_executable_sha256":"0".repeat(64)
    })).unwrap()).unwrap();
    let mut runtime = runtime();
    runtime.managed_backend = Some(crate::app::backend_helper::Backend::software_ready(
        "127.0.0.1:6742".parse().unwrap(),
        7,
    ));
    runtime.managed_backend_generation = 7;
    runtime.managed_backend_ids.insert("a".into());
    let local = crate::app::lighting_outputs::Local {
        version: 1,
        devices: Default::default(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    let document = runtime.document().clone();
    assert!(
        !runtime
            .prepare_managed_outputs(&root, None, &local, &document, &mut OutputPlan::default())
            .unwrap()
    );
    assert!(runtime.managed_backend.is_some());
    assert_eq!(runtime.managed_backend_generation, 7);
    assert!(runtime.managed_backend_ids.contains("a"));
    // Only the committed new active bindings can release the old owner.
    runtime.configure_managed_backend(&root, &local).unwrap();
    assert!(runtime.managed_backend.is_none());
    assert_eq!(runtime.managed_backend_generation, 0);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
    drain(&mut runtime);
}

#[cfg(windows)]
struct OwnershipStand {
    state: PathBuf,
    endpoint: std::net::SocketAddr,
    network_port: u16,
    direct: Arc<Link>,
    managed: Arc<Link>,
    network: Arc<Link>,
}

#[cfg(windows)]
impl OwnershipStand {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        let state = std::env::temp_dir().join(format!(
            "prismestra-ownership-admission-{}-{}-{index}",
            std::process::id(),
            crate::clock::monotonic_us()
        ));
        std::fs::create_dir(&state).unwrap();
        let endpoint = "127.0.0.1:6742".parse().unwrap();
        std::fs::write(
            state.join("managed-openrgb.json"),
            serde_json::to_vec(&serde_json::json!({
                "version": 1, "enabled": true, "executable": std::env::current_exe().unwrap(),
                "config_dir": state, "endpoint": endpoint, "expected_executable_sha256": "0".repeat(64)
            }))
            .unwrap(),
        )
        .unwrap();
        // A missed admission check must stop at task config parsing, without launching anything.
        std::fs::write(state.join("backend-task.json"), b"not JSON").unwrap();
        Self {
            state,
            endpoint,
            network_port: 60142 + u16::try_from(index).unwrap(),
            direct: Arc::default(),
            managed: Arc::default(),
            network: Arc::default(),
        }
    }

    fn candidate(
        &self,
        direct: bool,
        managed: bool,
    ) -> (Document, crate::app::lighting_outputs::Local, OutputPlan) {
        use crate::devices::Binding;

        let mut document = runtime().document().clone();
        let setup = &mut document.lighting.setup;
        let mut sdk = setup.devices[0].clone();
        sdk.id = "sdk".into();
        sdk.driver = Driver::OpenRgb;
        sdk.enabled = managed;
        let direct_driver = Driver::Fusion2 { headers: [1, 1] };
        setup.devices[0].driver = direct_driver.clone();
        setup.devices[0].leds = 2;
        setup.devices[0].enabled = direct;
        setup.devices.push(sdk);
        setup.canvas.width = 4;
        setup.canvas.points.extend([
            Point {
                device: "a".into(),
                led: 1,
                x: 2,
                y: 0,
            },
            Point {
                device: "sdk".into(),
                led: 0,
                x: 3,
                y: 0,
            },
        ]);
        document.lighting.groups.pc.push("sdk".into());
        let local = crate::app::lighting_outputs::Local {
            version: 1,
            devices: [
                (
                    "a",
                    direct.then_some(Binding::Hid {
                        path: format!(
                            r"\\?\hid#vid_048d&pid_5702#fixture-{}#display-guid",
                            self.state.file_name().unwrap().to_string_lossy()
                        ),
                    }),
                ),
                (
                    "b",
                    Some(Binding::WledDdp {
                        endpoint: ([127, 0, 0, 1], self.network_port).into(),
                        controller: None,
                    }),
                ),
                (
                    "sdk",
                    managed.then_some(Binding::OpenRgb {
                        endpoint: self.endpoint,
                        identity: format!("{:064x}", self.network_port),
                        topology: "2".repeat(64),
                    }),
                ),
            ]
            .into_iter()
            .filter_map(|(id, binding)| binding.map(|binding| (id.into(), binding)))
            .collect(),
            monitors: Default::default(),
            door_brightness: 60,
        };
        let mut outputs = local.prepare(&document, &self.state).unwrap();
        for (id, _, open) in &mut outputs.rgb {
            *open = match id.as_str() {
                "a" => factory_for(&self.direct, direct_driver.clone()),
                "b" => factory(&self.network),
                "sdk" => factory_for(&self.managed, Driver::OpenRgb),
                _ => unreachable!(),
            };
        }
        (document, local, outputs)
    }
}

#[cfg(windows)]
impl Drop for OwnershipStand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.state);
    }
}

#[cfg(windows)]
#[test]
fn foreign_sdk_blocks_only_its_route_and_leaving_the_output_disabled_persists() {
    use crate::app::managed_backend::listener_owner;
    use crate::app::{first_run::openrgb_peer, lighting_outputs::Local};
    use sha2::{Digest, Sha256};
    use std::{fs, net::TcpListener};

    for speaks_sdk6 in [true, false] {
        let sdk = speaks_sdk6.then(|| openrgb_peer::Peer::new(false));
        let unknown = (!speaks_sdk6).then(|| TcpListener::bind("127.0.0.1:0").unwrap());
        let mut stand = OwnershipStand::new();
        stand.endpoint = sdk.as_ref().map_or_else(
            || unknown.as_ref().unwrap().local_addr().unwrap(),
            |fixture| fixture.endpoint,
        );
        let config_path = stand.state.join("managed-openrgb.json");
        let fixture_exe = stand.state.join("inert.exe");
        let image = b"not executable; foreign listener must prevent spawn";
        fs::write(&fixture_exe, image).unwrap();
        let pin: String = Sha256::digest(image)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        fs::write(
            config_path,
            serde_json::to_vec(&serde_json::json!({
                "version": 1, "enabled": true, "executable": fixture_exe,
                "config_dir": stand.state, "endpoint": stand.endpoint,
                "expected_executable_sha256": pin,
            }))
            .unwrap(),
        )
        .unwrap();
        fs::remove_file(stand.state.join("backend-task.json")).unwrap();
        let (document, local, plan) = stand.candidate(false, true);
        let mut owner = Runtime::new(document.clone(), None).unwrap();
        owner
            .request_startup_outputs_for(&stand.state, None, &local, document.clone(), plan)
            .unwrap();
        let mut now = 0;
        working(&mut owner, "b", &mut now);
        wait(|| {
            tick(&mut owner, &mut now);
            owner
                .managed_backend_detail()
                .is_some_and(|detail| detail.contains("foreign listener"))
                && owner
                    .host
                    .status("sdk")
                    .is_some_and(|status| status.phase == Phase::Failed)
        });
        let generation = owner.host.status("b").unwrap().generation;
        let before = owner.host.status("b").unwrap().submitted;
        assert_eq!(stand.managed.calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            listener_owner(stand.endpoint).unwrap(),
            Some(std::process::id())
        );
        if let Some(sdk) = &sdk {
            assert!(
                sdk.calls.lock().unwrap().is_empty(),
                "managed route must never probe the foreign SDK"
            );
        }

        // The supported action today is to disable only the affected output.
        // Its binding remains available for a deliberate future change.
        let mut proposed = document.clone();
        proposed
            .lighting
            .setup
            .devices
            .iter_mut()
            .find(|device| device.id == "sdk")
            .unwrap()
            .enabled = false;
        let (_, _, mut proposed_plan) = stand.candidate(false, true);
        proposed_plan.rgb.retain(|(id, _, _)| id != "sdk");
        owner
            .request_startup_outputs_for(
                &stand.state,
                Some(&local),
                &local,
                proposed.clone(),
                proposed_plan.clone(),
            )
            .unwrap();
        working(&mut owner, "b", &mut now);
        wait(|| {
            tick(&mut owner, &mut now);
            owner.document() == &proposed && owner.host.status("b").unwrap().submitted > before
        });
        assert_eq!(owner.host.status("b").unwrap().generation, generation);
        assert_eq!(owner.document().lighting.scene, document.lighting.scene);
        let profile = stand.state.join("profile.json");
        let bindings = stand.state.join("local.json");
        owner.document().save(&profile).unwrap();
        fs::write(&bindings, serde_json::to_vec(&local).unwrap()).unwrap();
        drain(&mut owner);
        owner.release_managed_backend();

        let saved = Document::load(&profile).unwrap();
        let saved_bindings = Local::read(&bindings, &saved).unwrap();
        assert_eq!(saved_bindings, local);
        let mut fresh = Runtime::new(saved.clone(), None).unwrap();
        fresh
            .request_startup_outputs_for(&stand.state, None, &saved_bindings, saved, proposed_plan)
            .unwrap();
        let mut fresh_now = 0;
        working(&mut fresh, "b", &mut fresh_now);
        assert!(fresh.host.status("sdk").is_none());
        assert_eq!(stand.managed.calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            listener_owner(stand.endpoint).unwrap(),
            Some(std::process::id())
        );
        if let Some(sdk) = &sdk {
            assert!(sdk.calls.lock().unwrap().is_empty());
        }
        drain(&mut fresh);
    }
}

#[cfg(windows)]
#[test]
fn managed_cold_admission_preserves_reserved_direct_and_independent_outputs() {
    let stand = OwnershipStand::new();
    let (document, _, outputs) = stand.candidate(true, false);
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    runtime.request_outputs_for(document, outputs).unwrap();
    let find = |runtime: &mut Runtime| {
        runtime
            .managed_discovery_guard(&stand.state, stand.endpoint)
            .err()
            .expect("Local Find must not launch the backend")
    };
    assert!(find(&mut runtime).contains("reserved for direct local RGB"));
    let mapped = format!("[::ffff:127.0.0.1]:{}", stand.endpoint.port())
        .parse()
        .unwrap();
    assert!(
        runtime
            .managed_discovery_guard(&stand.state, mapped)
            .err()
            .is_some_and(|error| error.contains("reserved for direct local RGB"))
    );
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);
    let direct_generation = runtime.host.status("a").unwrap().generation;
    let network_generation = runtime.host.status("b").unwrap().generation;
    assert!(find(&mut runtime).contains("reserved for direct local RGB"));
    assert!(
        runtime
            .managed_discovery_guard(&stand.state, "192.0.2.1:6742".parse().unwrap())
            .unwrap()
            .is_none()
    );

    let (managed, local, plan) = stand.candidate(false, true);
    assert!(
        runtime
            .request_native_outputs_at(&stand.state, None, &local, managed, plan, None)
            .unwrap_err()
            .contains("reserved for direct local RGB")
    );
    let (mixed, local, mut plan) = stand.candidate(true, true);
    assert!(
        runtime
            .prepare_managed_outputs(&stand.state, None, &local, &mixed, &mut plan)
            .unwrap_err()
            .contains("same output plan")
    );
    assert!(runtime.managed_backend.is_none());
    assert!(!runtime.pending_configuration());
    assert_eq!(
        runtime.host.status("a").unwrap().generation,
        direct_generation
    );
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        network_generation
    );
    assert_eq!(stand.managed.calls.load(Ordering::SeqCst), 0);

    let direct = BTreeSet::from(["a".to_owned()]);
    runtime.host.stop_rgb_outputs(&direct);
    assert!(find(&mut runtime).contains("reserved for direct local RGB"));
    wait(|| runtime.host.rgb_outputs_drained(&direct));
    assert!(find(&mut runtime).contains("reserved for direct local RGB"));
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn scoped_managed_startup_opens_disjoint_direct_serial_and_sdk_outputs() {
    use crate::{app::backend_helper::Backend, devices::Binding};

    let stand = OwnershipStand::new();
    let (mut document, mut local, _) = stand.candidate(true, true);
    let driver = Driver::SkydimoSerial {
        model: "SK0801".into(),
    };
    document.lighting.setup.devices[0].driver = driver.clone();
    local.devices.insert(
        "a".into(),
        Binding::Serial {
            port: "COM66".into(),
            instance_id: r"USB\VID_1A86&PID_7523\SOFTWARE_STAND".into(),
            serial: "ABCDEF".into(),
        },
    );
    let mut outputs = local.prepare(&document, &stand.state).unwrap();
    for (id, _, open) in &mut outputs.rgb {
        *open = match id.as_str() {
            "a" => factory_for(&stand.direct, driver.clone()),
            "b" => factory(&stand.network),
            "sdk" => factory_for(&stand.managed, Driver::OpenRgb),
            _ => unreachable!(),
        };
    }
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    let keys = local.devices["a"].endpoint_keys();
    let settings = std::fs::File::open(stand.state.join("managed-openrgb.json")).unwrap();
    let backend = Backend::software_ready(stand.endpoint, 1);
    runtime.managed_backend = Some(backend);
    assert!(runtime.check_rgb_attachment(&keys).is_err());
    runtime.managed_backend = Some(
        runtime
            .managed_backend
            .take()
            .unwrap()
            .fixture_excludes_ch340(settings),
    );
    assert!(runtime.check_rgb_attachment(&keys).is_ok());
    assert!(runtime.check_rgb_attachment(&keys[..1]).is_err());
    assert!(
        runtime
            .check_rgb_attachment(&["ene-piix4:0:112".into()])
            .is_err()
    );
    let (hid_document, hid_local, mut hid_outputs) = stand.candidate(true, true);
    assert!(
        runtime
            .prepare_managed_outputs(
                &stand.state,
                None,
                &hid_local,
                &hid_document,
                &mut hid_outputs,
            )
            .is_err()
    );
    assert!(
        !runtime
            .prepare_managed_outputs(&stand.state, None, &local, &document, &mut outputs.clone(),)
            .unwrap()
    );
    runtime
        .request_startup_outputs_for(&stand.state, None, &local, document, outputs)
        .unwrap();
    let mut now = 0;
    for id in ["a", "b", "sdk"] {
        working(&mut runtime, id, &mut now);
    }
    let neighbor_generation = runtime.host.status("a").unwrap().generation;
    runtime.accept_managed_backend_ready(2);
    assert_eq!(
        runtime.host.status("a").unwrap().generation,
        neighbor_generation
    );
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn legacy_mixed_cold_start_opens_only_direct_and_independent_outputs() {
    let stand = OwnershipStand::new();
    for queued_startup in [true, false] {
        let (document, local, outputs) = stand.candidate(true, true);
        let mut runtime = Runtime::new(document.clone(), None).unwrap();
        if queued_startup {
            runtime
                .request_startup_outputs_for(&stand.state, None, &local, document, outputs)
                .unwrap();
        } else {
            runtime
                .configure_managed_backend(&stand.state, &local)
                .unwrap();
            for (id, keys, factory) in outputs.rgb {
                runtime.attach_rgb(&id, keys, factory).unwrap();
            }
        }
        let mut now = 0;
        working(&mut runtime, "a", &mut now);
        working(&mut runtime, "b", &mut now);
        wait(|| {
            runtime.host.status("sdk").is_some_and(|status| {
                status.phase == Phase::Failed
                    && status
                        .error
                        .is_some_and(|error| error.contains("same output plan"))
            })
        });
        assert!(runtime.managed_backend.is_none());
        assert_eq!(stand.managed.calls.load(Ordering::SeqCst), 0);
        drain(&mut runtime);
    }
}

#[cfg(windows)]
#[test]
fn direct_admission_rejects_starting_managed_and_unconfirmed_release() {
    let stand = OwnershipStand::new();
    let (document, _, outputs) = stand.candidate(false, false);
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    runtime.request_outputs_for(document, outputs).unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    let neighbor = runtime.host.status("b").unwrap().generation;
    let (release, wait_for_release) = std::sync::mpsc::channel();
    let backend = crate::app::backend_helper::Backend::fixture_with_status_reader(
        stand.endpoint,
        &stand.state,
        move || {
            wait_for_release
                .recv_timeout(Duration::from_secs(3))
                .map_err(|err| err.to_string())
        },
    );
    assert!(!backend.snapshot().ready);
    runtime.managed_backend = Some(backend);
    let (document, local, mut plan) = stand.candidate(true, false);
    let rejected = |runtime: &mut Runtime, outputs: &mut OutputPlan| {
        assert!(
            runtime
                .prepare_managed_outputs(&stand.state, None, &local, &document, outputs)
                .unwrap_err()
                .contains("may still be releasing")
        );
    };
    rejected(&mut runtime, &mut plan);
    let (id, keys, factory) = plan.rgb.iter().find(|(id, _, _)| id == "a").unwrap();
    assert!(
        runtime
            .attach_rgb(id, keys.clone(), factory.clone())
            .unwrap_err()
            .contains("may still be releasing")
    );
    assert_eq!(runtime.host.status("b").unwrap().generation, neighbor);
    assert!(!runtime.pending_configuration());
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 0);

    release.send(()).unwrap();
    runtime.release_managed_backend();
    rejected(&mut runtime, &mut plan);
    let mut replacement = Runtime::new(document.clone(), None).unwrap();
    replacement.inherit_managed_ownership(&runtime);
    rejected(&mut replacement, &mut plan);
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn same_resident_receives_delayed_retirement_even_after_replacing_its_runtime() {
    use crate::app::backend_helper::Backend;

    let stand = OwnershipStand::new();
    let (document, _, plan) = stand.candidate(true, false);
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    let (release, completion) = std::sync::mpsc::channel();
    runtime.managed_backend = Some(Backend::fixture_delayed_task_retirement(
        stand.endpoint,
        &stand.state,
        completion,
    ));
    let mut replacement = Runtime::new(document, None).unwrap();
    replacement.inherit_managed_ownership(&runtime);
    let (_, keys, _) = plan.rgb.iter().find(|(id, _, _)| id == "a").unwrap();
    runtime.release_managed_backend();
    replacement.inherit_managed_ownership(&runtime);
    assert!(Backend::blocks_direct_rgb(&stand.state));
    assert!(runtime.check_rgb_attachment(keys).is_err());
    assert!(replacement.check_rgb_attachment(keys).is_err());
    assert_eq!(replacement.managed_retirements.len(), 1);

    release.send(()).unwrap();
    wait(|| {
        !Backend::blocks_direct_rgb(&stand.state)
            && runtime.check_rgb_attachment(keys).is_ok()
            && replacement.check_rgb_attachment(keys).is_ok()
    });
}

#[cfg(windows)]
#[test]
fn resumed_startup_runs_its_neighbor_while_waiting_for_inherited_backend_retirement() {
    use crate::app::backend_helper::Backend;

    let stand = OwnershipStand::new();
    let (document, local, outputs) = stand.candidate(true, false);
    let journal = stand.state.join("resume-journal.json");
    let parked_journal = stand.state.join("stand-held-resume-journal");
    let mut previous = Runtime::new(document.clone(), Some(journal.clone())).unwrap();
    previous.set_group(Target::Pc, false).unwrap();
    let (release, completion) = std::sync::mpsc::channel();
    let backend =
        Backend::fixture_delayed_task_retirement(stand.endpoint, &stand.state, completion);
    let retirement = backend.retirement_completion();
    previous.managed_backend = Some(backend);
    previous.release_managed_backend();
    assert!(previous.managed_backend.is_none());
    assert!(!retirement.confirmed());

    assert!(Backend::blocks_direct_rgb(&stand.state));
    let marker = stand.state.join("managed-rgb-reservation");
    let held = stand.state.join("stand-held-retirement-marker");
    // Observe startup with only the inherited in-memory fence. The fixture
    // still needs its own exact marker back to confirm authenticated retirement.
    std::fs::rename(&marker, &held).unwrap();
    assert!(!Backend::blocks_direct_rgb(&stand.state));

    let mut failed = Runtime::new(document.clone(), Some(journal.clone())).unwrap();
    failed.inherit_managed_ownership(&previous);
    assert!(!failed.group_on(Target::Pc));
    std::fs::rename(&journal, &parked_journal).unwrap();
    std::fs::create_dir(&journal).unwrap();
    assert!(
        failed
            .resume_startup_outputs(&stand.state, &local, outputs.clone(), Target::Pc, true)
            .unwrap_err()
            .contains("Runtime journal atomic replace")
    );
    assert!(!failed.group_on(Target::Pc));
    assert!(!previous.group_on(Target::Pc));
    assert_eq!(failed.output_revision(), 0);
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 0);
    assert_eq!(stand.network.calls.load(Ordering::SeqCst), 0);
    drop(failed);
    std::fs::remove_dir(&journal).unwrap();
    std::fs::rename(&parked_journal, &journal).unwrap();

    let mut next = Runtime::new(document, Some(journal)).unwrap();
    next.inherit_managed_ownership(&previous);
    drop(previous);
    assert_eq!(next.managed_retirements.len(), 1);
    assert!(!next.group_on(Target::Pc));
    next.resume_startup_outputs(&stand.state, &local, outputs, Target::Pc, true)
        .unwrap();
    assert!(next.group_on(Target::Pc));
    assert!(next.autonomous_rgb());
    assert_eq!(next.output_revision(), 1);
    assert!(!next.pending_configuration());
    let mut now = 0;
    working(&mut next, "b", &mut now);
    let neighbor = next.host.status("b").unwrap();
    wait(|| {
        tick(&mut next, &mut now);
        next.host.status("a").is_some_and(|status| {
            status.phase == Phase::Failed
                && status
                    .error
                    .is_some_and(|error| error.contains("may still be releasing"))
        }) && next.host.status("b").unwrap().submitted > neighbor.submitted
    });
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 0);
    assert!(!retirement.confirmed());

    std::fs::rename(&held, &marker).unwrap();
    release.send(()).unwrap();
    wait(|| retirement.confirmed() && !Backend::blocks_direct_rgb(&stand.state));
    working(&mut next, "a", &mut now);
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 1);
    assert_eq!(stand.network.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        next.host.status("b").unwrap().generation,
        neighbor.generation
    );
    drain(&mut next);
}

#[cfg(windows)]
#[test]
fn fresh_runtime_keeps_independent_outputs_working_with_a_retained_managed_reservation() {
    use crate::app::backend_helper::Backend;

    let stand = OwnershipStand::new();
    let (document, mut local, mut plan) = stand.candidate(true, false);
    let (document, assets) =
        arrival_lcd_document(document, "retained-reservation", ARRIVAL_LCD_MEDIA);
    let reports = Arc::new(Link::default());
    local.devices.insert(
        "lcd".into(),
        crate::devices::Binding::Hid {
            path: "retained-lcd-interface".into(),
        },
    );
    plan.lcd.push((
        "lcd".into(),
        vec!["hid:retained-lcd-interface".into()],
        Arc::new({
            let assets = assets.clone();
            move |config, _| {
                Ok((
                    lcd::Controller::new(config, &Assets::new(assets.clone())?)?,
                    Box::new(Reports(reports.clone())),
                ))
            }
        }),
    ));
    Backend::fixture_unconfirmed_reservation(&stand.state);
    assert!(Backend::blocks_direct_rgb(&stand.state));

    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    let mut manual = plan.clone();
    assert!(
        runtime
            .prepare_managed_outputs(&stand.state, None, &local, &document, &mut manual)
            .unwrap_err()
            .contains("may still be releasing")
    );
    runtime
        .request_startup_outputs_for(&stand.state, None, &local, document, plan)
        .unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    wait(|| {
        runtime.host.status("a").is_some_and(|status| {
            status.phase == Phase::Failed
                && status
                    .error
                    .is_some_and(|error| error.contains("may still be releasing"))
        })
    });
    let wled_frames = stand.network.frames.lock().unwrap().len();
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime
            .lcd_status("lcd")
            .is_some_and(|status| status.frames_sent > 0)
            && stand.network.frames.lock().unwrap().len() > wled_frames
    });
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 0);
    drain(&mut runtime);
    remove_lcd_assets(runtime, assets);
}

#[cfg(windows)]
#[test]
fn startup_reopens_direct_output_after_previous_owner_retires_without_restarting_neighbor() {
    use crate::app::backend_helper::Backend;

    let stand = OwnershipStand::new();
    std::fs::remove_file(stand.state.join("backend-task.json")).unwrap();
    let (document, local, plan) = stand.candidate(true, false);
    let mut previous = Runtime::new(document.clone(), None).unwrap();
    // The deliberately invalid executable pin prevents a hardware process launch.
    assert!(
        previous
            .managed_discovery_guard(&stand.state, stand.endpoint)
            .unwrap()
            .is_some()
    );
    assert!(Backend::blocks_direct_rgb(&stand.state));
    let mut next = Runtime::new(document.clone(), None).unwrap();
    next.request_startup_outputs_for(&stand.state, None, &local, document, plan)
        .unwrap();
    let mut now = 0;
    let mut neighbor = None;
    let mut failed_generations = BTreeSet::new();
    wait(|| {
        tick(&mut next, &mut now);
        if neighbor.is_none() {
            neighbor = next.host.status("b").filter(|status| status.submitted > 0);
        }
        if let Some(status) = next
            .host
            .status("a")
            .filter(|status| status.phase == Phase::Failed)
        {
            failed_generations.insert(status.generation);
        }
        neighbor.is_some()
            && failed_generations.len() == 4
            && next.output_recovery["a"].retry_scheduled()
    });
    let neighbor = neighbor.unwrap();
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 0);

    drop(previous);
    assert!(!Backend::blocks_direct_rgb(&stand.state));
    working(&mut next, "a", &mut now);
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 1);
    wait(|| {
        tick(&mut next, &mut now);
        let current = next.host.status("b").unwrap();
        assert_eq!(current.generation, neighbor.generation);
        current.submitted > neighbor.submitted
    });
    drain(&mut next);
}

#[cfg(windows)]
#[test]
fn safe_manager_retirement_releases_only_the_reservation_it_created() {
    use crate::app::backend_helper::Backend;

    let stand = OwnershipStand::new();
    std::fs::remove_file(stand.state.join("backend-task.json")).unwrap();
    let (document, _, _) = stand.candidate(false, false);
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    // The configured invalid pin prevents the manager from starting a real process.
    assert!(
        runtime
            .managed_discovery_guard(&stand.state, stand.endpoint)
            .unwrap()
            .is_some()
    );
    assert!(Backend::blocks_direct_rgb(&stand.state));
    drop(runtime);
    assert!(!Backend::blocks_direct_rgb(&stand.state));

    Backend::fixture_unconfirmed_reservation(&stand.state);
    let mut runtime = Runtime::new(document, None).unwrap();
    assert!(
        runtime
            .managed_discovery_guard(&stand.state, stand.endpoint)
            .err()
            .unwrap()
            .contains("previous managed OpenRGB owner")
    );
    assert!(runtime.managed_backend.is_none());
    assert!(Backend::blocks_direct_rgb(&stand.state));
}

#[cfg(windows)]
#[test]
fn managed_find_retires_after_last_reader_drops_and_keeps_neighbor_writing() {
    use crate::app::backend_helper::Backend;

    let stand = OwnershipStand::new();
    std::fs::remove_file(stand.state.join("backend-task.json")).unwrap();
    let (document, old_local, plan) = stand.candidate(false, false);
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    runtime.request_outputs_for(document, plan).unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    let neighbor = runtime.host.status("b").unwrap();

    let find = runtime
        .managed_connection_discovery_guard(&stand.state, stand.endpoint)
        .unwrap()
        .unwrap();
    let reader = find.clone();
    // Dismissing the Find result does not close a worker's existing socket guard.
    drop(find);
    tick(&mut runtime, &mut now);
    assert!(runtime.managed_backend.is_some());
    let (document, local, plan) = stand.candidate(true, false);
    assert!(
        runtime
            .request_native_outputs_at(
                &stand.state,
                Some(&old_local),
                &local,
                document.clone(),
                plan.clone(),
                None
            )
            .unwrap_err()
            .contains("may still be releasing")
    );
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 0);

    drop(reader);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.managed_backend.is_none() && !Backend::blocks_direct_rgb(&stand.state)
    });
    runtime
        .request_native_outputs_at(&stand.state, Some(&old_local), &local, document, plan, None)
        .unwrap();
    working(&mut runtime, "a", &mut now);
    wait(|| {
        tick(&mut runtime, &mut now);
        let current = runtime.host.status("b").unwrap();
        assert_eq!(current.generation, neighbor.generation);
        current.submitted > neighbor.submitted
    });
    assert_eq!(stand.direct.calls.load(Ordering::SeqCst), 1);
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn cancelled_native_rgb_proposal_retires_its_backend_without_restart_of_neighbor() {
    use crate::app::backend_helper::Backend;

    let stand = OwnershipStand::new();
    std::fs::remove_file(stand.state.join("backend-task.json")).unwrap();
    let (document, old_local, plan) = stand.candidate(false, false);
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    runtime.request_outputs_for(document.clone(), plan).unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    let neighbor = runtime.host.status("b").unwrap();
    let previous_revision = runtime.output_revision();
    let (proposed, local, plan) = stand.candidate(false, true);
    runtime
        .request_native_outputs_at(&stand.state, Some(&old_local), &local, proposed, plan, None)
        .unwrap();
    assert!(runtime.managed_backend.is_some());
    assert!(Backend::blocks_direct_rgb(&stand.state));
    runtime.cancel_configuration().unwrap();
    wait(|| {
        tick(&mut runtime, &mut now);
        !runtime.pending_configuration()
            && runtime.managed_backend.is_none()
            && !Backend::blocks_direct_rgb(&stand.state)
    });
    assert_eq!(runtime.output_revision(), previous_revision);
    assert_eq!(runtime.document(), &document);
    assert_eq!(stand.managed.calls.load(Ordering::SeqCst), 0);
    wait(|| {
        tick(&mut runtime, &mut now);
        let current = runtime.host.status("b").unwrap();
        assert_eq!(current.generation, neighbor.generation);
        current.submitted > neighbor.submitted
    });
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn shutdown_waits_for_scoped_managed_retirement_to_finish() {
    use crate::app::backend_helper::Backend;

    for confirms_retirement in [true, false] {
        let stand = OwnershipStand::new();
        let (release, command) = std::sync::mpsc::channel();
        let mut runtime = runtime();
        let backend =
            Backend::fixture_delayed_task_retirement(stand.endpoint, &stand.state, command);
        let completion = backend.retirement_completion();
        runtime.managed_backend = Some(backend);
        runtime.scope_managed_backend();

        let mut now = 0;
        tick(&mut runtime, &mut now);
        assert!(runtime.managed_backend.is_none());
        assert!(!completion.confirmed());
        assert!(Backend::blocks_direct_rgb(&stand.state));
        runtime.stop();
        assert!(!runtime.drained());

        if confirms_retirement {
            release.send(()).unwrap();
        }
        drop(release);
        wait(|| runtime.drained());
        assert_eq!(completion.confirmed(), confirms_retirement);
        assert_eq!(
            Backend::blocks_direct_rgb(&stand.state),
            !confirms_retirement
        );
    }
}

#[cfg(windows)]
#[test]
fn managed_find_release_keeps_backend_of_a_committed_sdk_output() {
    let stand = OwnershipStand::new();
    std::fs::remove_file(stand.state.join("backend-task.json")).unwrap();
    let (document, old_local, plan) = stand.candidate(false, false);
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    runtime.request_outputs_for(document, plan).unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);

    let find = runtime
        .managed_connection_discovery_guard(&stand.state, stand.endpoint)
        .unwrap()
        .unwrap();
    let owner = runtime.managed_backend.as_ref().unwrap().ownership();
    let (document, local, plan) = stand.candidate(false, true);
    let revision = runtime
        .request_native_outputs_at(&stand.state, Some(&old_local), &local, document, plan, None)
        .unwrap();
    drop(find);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.output_revision() == revision
    });
    tick(&mut runtime, &mut now);
    assert!(Arc::ptr_eq(
        &owner,
        &runtime.managed_backend.as_ref().unwrap().ownership()
    ));
    assert!(runtime.rgb_specs.contains_key("sdk"));
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn startup_isolates_endpoint_contention_and_retries_the_returned_output() {
    let mut runtime = runtime();
    let document = runtime.document().clone();
    let local = crate::app::lighting_outputs::Local {
        version: 1,
        devices: [("a", 40481), ("b", 40482)]
            .into_iter()
            .map(|(id, port)| {
                (
                    id.to_owned(),
                    crate::devices::Binding::WledDdp {
                        endpoint: ([127, 0, 0, 1], port).into(),
                        controller: None,
                    },
                )
            })
            .collect(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    let state =
        std::env::temp_dir().join(format!("prismestra-unprovisioned-{}", std::process::id()));
    let mut outputs = local.prepare(&document, &state.join("assets")).unwrap();
    let a = Arc::new(Link::default());
    let b = Arc::new(Link::default());
    outputs.rgb[0].2 = factory(&a);
    outputs.rgb[1].2 = factory(&b);
    let lease = crate::runtime::output::Lease::acquire(outputs.rgb[0].1.clone()).unwrap();
    let revision = runtime
        .request_startup_outputs_for(&state, None, &local, document.clone(), outputs)
        .unwrap();
    let device = &document.lighting.setup.devices[0];
    assert!(matches!(
        runtime.output_activity(device),
        OutputActivity::Connecting
    ));
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    let healthy = runtime.host.status("b").unwrap().generation;
    assert_eq!(runtime.output_revision(), revision);
    assert_eq!(a.calls.load(Ordering::SeqCst), 0);
    assert!(matches!(
        runtime.output_activity(device),
        OutputActivity::Retrying(error) if !error.is_empty()
    ));
    drop(lease);
    now += 1_000_000;
    working(&mut runtime, "a", &mut now);
    assert!(matches!(runtime.output_activity(device), OutputActivity::Sent(frames) if frames > 0));

    let active_generation = runtime.host.status("a").unwrap().generation;
    disconnected(&mut runtime, &a, "a", &mut now);
    assert!(matches!(
        runtime.output_activity(device),
        OutputActivity::Retrying(error) if error == "Disconnected stand output"
    ));
    let before_retry = a.frames.lock().unwrap().len();
    runtime.set_group(Target::Pc, false).unwrap();
    assert!(!runtime.group_on(Target::Pc));
    assert!(matches!(
        runtime.output_activity(device),
        OutputActivity::Retrying(error) if error == "Disconnected stand output"
    ));
    assert_eq!(a.frames.lock().unwrap().len(), before_retry);
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);

    a.fail.store(false, Ordering::SeqCst);
    now += 1_000_000;
    working(&mut runtime, "a", &mut now);
    let returned = runtime.host.status("a").unwrap();
    assert_ne!(returned.generation, active_generation);
    assert_eq!(
        returned.last_submitted.unwrap().generation,
        returned.generation
    );
    assert_eq!(a.calls.load(Ordering::SeqCst), 2);
    assert_eq!(b.calls.load(Ordering::SeqCst), 1);
    assert_eq!(runtime.host.status("b").unwrap().generation, healthy);
    assert_eq!(a.frames.lock().unwrap()[before_retry], [Rgb::default()]);
    assert!(matches!(
        runtime.output_activity(device),
        OutputActivity::OffSubmitted
    ));
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn first_start_lease_contention_exposes_one_manual_openrgb_retry() {
    let mut runtime = runtime();
    let mut document = runtime.document().clone();
    document.lighting.setup.devices[0].driver = Driver::OpenRgb;
    let local = crate::app::lighting_outputs::Local {
        version: 1,
        devices: [
            (
                "a".into(),
                crate::devices::Binding::OpenRgb {
                    endpoint: ([127, 0, 0, 207], 40491).into(),
                    identity: "1".repeat(64),
                    topology: "2".repeat(64),
                },
            ),
            (
                "b".into(),
                crate::devices::Binding::WledDdp {
                    endpoint: ([127, 0, 0, 207], 40492).into(),
                    controller: None,
                },
            ),
        ]
        .into(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    let state =
        std::env::temp_dir().join(format!("prismestra-initial-lease-{}", std::process::id()));
    let mut plan = local.prepare(&document, &state).unwrap();
    let openrgb = Arc::new(Link::default());
    let wled = Arc::new(Link::default());
    plan.rgb[0].2 = factory_for(&openrgb, Driver::OpenRgb);
    plan.rgb[1].2 = factory(&wled);
    let held = crate::runtime::output::Lease::acquire(plan.rgb[0].1.clone()).unwrap();
    runtime
        .request_startup_outputs_for(&state, None, &local, document.clone(), plan)
        .unwrap();

    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    let wled_generation = runtime.host.status("b").unwrap().generation;
    assert!(runtime.openrgb_retry_ticket("a").is_none());
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        assert!(matches!(
            runtime.output_activity(&document.lighting.setup.devices[0]),
            OutputActivity::Retrying(_)
        ));
        now += delay;
        tick(&mut runtime, &mut now);
        tick(&mut runtime, &mut now);
    }
    assert!(runtime.host.status("a").is_none());
    assert_eq!(openrgb.calls.load(Ordering::SeqCst), 0);
    assert!(matches!(
        runtime.output_activity(&document.lighting.setup.devices[0]),
        OutputActivity::Unavailable(Some(_))
    ));

    let wled_frames =
        |runtime: &Runtime| match runtime.output_activity(&document.lighting.setup.devices[1]) {
            OutputActivity::Sent(frames) => frames,
            _ => panic!("the independent WLED output should still send frames"),
        };
    // The WLED worker can submit a frame between these status reads.
    let before = wled_frames(&runtime);
    let activity = crate::ui::windows::device_activity_for(&runtime, true, false, 1);
    let after = wled_frames(&runtime);
    assert_eq!(
        activity["reasons"],
        serde_json::json!({"a": "endpointLeaseBusy"})
    );
    let sent = activity["framesSent"].as_object().unwrap();
    assert_eq!(sent.len(), 1);
    let frames = sent["b"].as_str().unwrap().parse().unwrap();
    assert!((before..=after).contains(&frames));
    assert_eq!(activity["retryTickets"].as_object().unwrap().len(), 1);
    assert!(activity["retryTickets"]["a"].is_string());

    let ticket = runtime
        .openrgb_retry_ticket("a")
        .expect("lease failure before the first worker still offers a retry");
    assert!(!runtime.request_openrgb_retry("b", ticket));
    assert!(runtime.request_openrgb_retry("a", ticket));
    assert!(runtime.cancel_openrgb_retry("a", ticket));
    assert!(!runtime.request_openrgb_retry("a", ticket));
    let ticket = runtime.openrgb_retry_ticket("a").unwrap();
    assert!(runtime.request_openrgb_retry("a", ticket));
    assert!(!runtime.request_openrgb_retry("a", ticket));
    tick(&mut runtime, &mut now);
    assert!(matches!(
        runtime.openrgb_retry_status("a", ticket),
        OpenRgbRetryStatus::Failed(_)
    ));
    assert_eq!(openrgb.calls.load(Ordering::SeqCst), 0);

    let next = runtime
        .openrgb_retry_ticket("a")
        .expect("a new one-shot request can retry after releasing the lease");
    assert_ne!(ticket, next);
    assert!(!runtime.request_openrgb_retry("a", ticket));
    drop(held);
    assert!(runtime.request_openrgb_retry("a", next));
    working(&mut runtime, "a", &mut now);
    assert_eq!(
        runtime.openrgb_retry_status("a", next),
        OpenRgbRetryStatus::Submitted
    );
    assert_eq!(openrgb.calls.load(Ordering::SeqCst), 1);
    assert_eq!(wled.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        wled_generation
    );
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn manual_retry_for_owned_openrgb_preserves_the_guard_and_neighbor() {
    let mut runtime = runtime();
    runtime.document.lighting.setup.devices[0].driver = Driver::OpenRgb;
    let endpoint = ([127, 0, 0, 207], 40495).into();
    runtime.managed_backend = Some(crate::app::backend_helper::Backend::software_ready(
        endpoint, 1,
    ));
    runtime.managed_backend_ids.insert("a".into());
    runtime.managed_backend_generation = 1;

    let output = Arc::new(Link::default());
    let neighbor = Arc::new(Link::default());
    runtime
        .attach_rgb("a", vec![], factory_for(&output, Driver::OpenRgb))
        .unwrap();
    runtime.enable_output_recovery("a").unwrap();
    runtime.attach_rgb("b", vec![], factory(&neighbor)).unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    let neighbor_generation = runtime.host.status("b").unwrap().generation;

    // Software readiness does not grant writes. Every attempt must use the
    // original guard, which rejects this synthetic backend as an actual writer.
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
        tick(&mut runtime, &mut now);
        let failed = runtime.host.status("a").unwrap().generation;
        now += delay;
        wait(|| {
            tick(&mut runtime, &mut now);
            runtime.host.status("a").unwrap().generation != failed
        });
    }
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    tick(&mut runtime, &mut now);
    let ticket = runtime
        .openrgb_retry_ticket("a")
        .expect("owned output can retry");
    let previous_backend =
        runtime
            .managed_backend
            .replace(crate::app::backend_helper::Backend::software_ready(
                endpoint, 1,
            ));
    assert!(!runtime.request_openrgb_retry("a", ticket));
    runtime.managed_backend = previous_backend;
    assert!(runtime.request_openrgb_retry("a", ticket));
    assert!(!runtime.request_openrgb_retry("a", ticket));
    let failed = runtime.host.status("a").unwrap().generation;
    wait(|| {
        tick(&mut runtime, &mut now);
        let status = runtime.host.status("a").unwrap();
        status.generation != failed && status.phase == Phase::Failed
    });
    assert_eq!(output.calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        neighbor_generation
    );
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn startup_registers_managed_outputs_on_commit_and_retries_on_new_inventory() {
    let mut runtime = runtime();
    let mut document = runtime.document().clone();
    document.lighting.setup.devices[0].driver = Driver::OpenRgb;
    let endpoint = ([127, 0, 0, 1], 17422).into();
    let local = crate::app::lighting_outputs::Local {
        version: 1,
        devices: [
            (
                "a".into(),
                crate::devices::Binding::OpenRgb {
                    endpoint,
                    identity: "1".repeat(64),
                    topology: "2".repeat(64),
                },
            ),
            (
                "b".into(),
                crate::devices::Binding::WledDdp {
                    endpoint: ([127, 0, 0, 1], 40483).into(),
                    controller: None,
                },
            ),
        ]
        .into(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    let state = std::env::temp_dir().join(format!(
        "prismestra-startup-managed-{}-{}",
        std::process::id(),
        crate::clock::monotonic_us()
    ));
    std::fs::create_dir(&state).unwrap();
    let config = state.join("managed-openrgb.json");
    std::fs::write(
        &config,
        serde_json::to_vec(&serde_json::json!({
            "version": 1, "enabled": true, "executable": std::env::current_exe().unwrap(),
            "config_dir": state, "endpoint": endpoint, "expected_executable_sha256": "0".repeat(64)
        }))
        .unwrap(),
    )
    .unwrap();
    let task = state.join("backend-task.json");
    // A bad task descriptor makes backend creation fail before any process can start.
    std::fs::write(&task, "{").unwrap();
    let mut outputs = local.prepare(&document, &state.join("assets")).unwrap();
    // Even a fixture that reports SDK readiness cannot grant native I/O.
    let a = Arc::new(Link::default());
    let b = Arc::new(Link::default());
    outputs.rgb[0].2 = factory(&a);
    outputs.rgb[1].2 = factory(&b);
    runtime
        .request_startup_outputs_for(&state, None, &local, document, outputs)
        .unwrap();
    assert!(runtime.managed_backend_ids.is_empty());
    let mut now = 0;
    // Queue the first frame without spending A's retry budget while B opens.
    tick(&mut runtime, &mut now);
    wait(|| {
        let status = runtime.host.status("b").unwrap();
        status.phase == Phase::Ready && status.submitted > 0
    });
    assert_eq!(runtime.managed_backend_ids, BTreeSet::from(["a".into()]));
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    let initial_error = runtime.host.status("a").unwrap().error.unwrap();
    assert!(initial_error.contains("EOF"), "{initial_error}");
    let healthy = runtime.host.status("b").unwrap().generation;
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
        tick(&mut runtime, &mut now);
        let old = runtime.host.status("a").unwrap().generation;
        now += delay;
        wait(|| {
            tick(&mut runtime, &mut now);
            runtime.host.status("a").unwrap().generation != old
        });
    }
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    tick(&mut runtime, &mut now);
    let exhausted = runtime.host.status("a").unwrap().generation;
    now += 60_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(runtime.host.status("a").unwrap().generation, exhausted);
    runtime.managed_backend = Some(crate::app::backend_helper::Backend::software_ready(
        ([127, 0, 0, 1], 17423).into(),
        2,
    ));
    tick(&mut runtime, &mut now);
    now += 1_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        let status = runtime.host.status("a").unwrap();
        status.generation != exhausted && status.phase == Phase::Failed
    });
    let wrong_endpoint = runtime.host.status("a").unwrap();
    assert_eq!(
        wrong_endpoint.error.as_deref(),
        Some(initial_error.as_str())
    );

    runtime.managed_backend = Some(crate::app::backend_helper::Backend::software_ready(
        endpoint, 3,
    ));
    tick(&mut runtime, &mut now);
    now += 1_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.host.status("a").unwrap().generation != wrong_endpoint.generation
    });
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    assert_eq!(
        runtime.host.status("a").unwrap().error.as_deref(),
        Some("Software fixture cannot own a backend")
    );
    assert_eq!(a.calls.load(Ordering::SeqCst), 0);
    assert_eq!(b.calls.load(Ordering::SeqCst), 1);
    assert_eq!(runtime.host.status("b").unwrap().generation, healthy);
    drain(&mut runtime);
    std::fs::remove_file(task).unwrap();
    std::fs::remove_file(config).unwrap();
    std::fs::remove_dir(state).unwrap();
}

#[test]
fn recovery_default_policy_keeps_initial_and_later_failures_terminal() {
    let mut runtime = runtime();
    let link = Arc::new(Link::default());
    link.fail_open.store(true, Ordering::SeqCst);
    runtime.attach_rgb("a", vec![], factory(&link)).unwrap();
    assert!(runtime.enable_output_recovery("missing").is_err());
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    for now in [1, 2_000_000, 40_000_000] {
        runtime.tick(now, 1_800_000_000).unwrap();
    }
    assert_eq!(link.calls.load(Ordering::SeqCst), 1);
    drain(&mut runtime);

    let mut runtime = self::runtime();
    let link = Arc::new(Link::default());
    runtime.attach_rgb("a", vec![], factory(&link)).unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    disconnected(&mut runtime, &link, "a", &mut now);
    runtime.tick(now + 40_000_000, 1_800_000_000).unwrap();
    assert_eq!(link.calls.load(Ordering::SeqCst), 1);
    drain(&mut runtime);
}

#[test]
fn recovery_initial_factory_failure_then_success_reopens_without_prior_submission() {
    let mut runtime = runtime();
    let link = Arc::new(Link::default());
    link.fail_open.store(true, Ordering::SeqCst);
    runtime.attach_rgb("a", vec![], factory(&link)).unwrap();
    runtime.enable_output_recovery("a").unwrap();
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    let initial = runtime.host.status("a").unwrap();
    assert_eq!(initial.submitted, 0);
    let mut now = 0;
    tick(&mut runtime, &mut now);
    let due = now + 1_000_000;
    link.fail_open.store(false, Ordering::SeqCst);
    runtime.tick(due - 1, 1_800_000_000).unwrap();
    assert_eq!(link.calls.load(Ordering::SeqCst), 1);
    now = due;
    working(&mut runtime, "a", &mut now);
    assert_eq!(link.calls.load(Ordering::SeqCst), 2);
    assert_ne!(
        runtime.host.status("a").unwrap().generation,
        initial.generation
    );
    drain(&mut runtime);
}

#[test]
fn recovery_repeated_initial_factory_failures_exhaust_three_attempts() {
    let mut runtime = runtime();
    #[cfg(windows)]
    let device = runtime.document().lighting.setup.devices[0].clone();
    let link = Arc::new(Link::default());
    link.fail_open.store(true, Ordering::SeqCst);
    runtime.attach_rgb("a", vec![], factory(&link)).unwrap();
    runtime.enable_output_recovery("a").unwrap();
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    let mut now = 0;
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        tick(&mut runtime, &mut now);
        #[cfg(windows)]
        assert!(matches!(
            runtime.output_activity(&device),
            OutputActivity::Retrying(error) if error == "Stand open failure"
        ));
        let previous = runtime.host.status("a").unwrap().generation;
        let due = now + delay;
        runtime.tick(due - 1, 1_800_000_000).unwrap();
        assert_eq!(runtime.host.status("a").unwrap().generation, previous);
        now = due;
        runtime.tick(now, 1_800_000_000).unwrap();
        wait(|| {
            let snapshot = runtime.host.status("a").unwrap();
            snapshot.generation != previous && snapshot.phase == Phase::Failed
        });
    }
    now += 100_000_000;
    tick(&mut runtime, &mut now);
    runtime.enable_registered_output_recovery(); // Enabling again cannot renew the budget.
    now += 100_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(link.calls.load(Ordering::SeqCst), 4);
    assert_eq!(runtime.host.status("a").unwrap().submitted, 0);
    assert_eq!(runtime.host.status("a").unwrap().phase, Phase::Failed);
    #[cfg(windows)]
    assert!(matches!(
        runtime.output_activity(&device),
        OutputActivity::Unavailable(Some(error)) if error == "Stand open failure"
    ));
    #[cfg(windows)]
    {
        let other = Arc::new(Link::default());
        runtime.attach_rgb("b", vec![], factory(&other)).unwrap();
        working(&mut runtime, "b", &mut now);
        let other_generation = runtime.host.status("b").unwrap().generation;
        runtime.managed_backend_ids.insert("a".into());
        runtime.managed_backend_generation = 1;
        // Repeated readiness for the same server lifetime cannot refill retry budgets.
        runtime.managed_backend = Some(crate::app::backend_helper::Backend::software_ready(
            "127.0.0.1:6742".parse().unwrap(),
            1,
        ));
        now += 100_000_000;
        tick(&mut runtime, &mut now);
        assert_eq!(link.calls.load(Ordering::SeqCst), 4);
        // A genuinely recovered backend can restore its output after budget exhaustion.
        link.fail_open.store(false, Ordering::SeqCst);
        runtime.managed_backend = Some(crate::app::backend_helper::Backend::software_ready(
            "127.0.0.1:6742".parse().unwrap(),
            2,
        ));
        working(&mut runtime, "a", &mut now);
        assert_eq!(link.calls.load(Ordering::SeqCst), 5);
        assert_eq!(other.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            runtime.host.status("b").unwrap().generation,
            other_generation
        );
        runtime.release_managed_backend();
        assert_eq!(runtime.managed_backend_generation, 0);
        runtime.managed_backend_ids.insert("a".into());
        runtime.managed_backend = Some(crate::app::backend_helper::Backend::software_ready(
            "127.0.0.1:6742".parse().unwrap(),
            2,
        ));
        tick(&mut runtime, &mut now);
        assert_eq!(runtime.managed_backend_generation, 2);
    }
    drain(&mut runtime);
}

#[test]
fn recovery_stop_cancels_pending_initial_connection_retry() {
    let mut runtime = runtime();
    let link = Arc::new(Link::default());
    link.fail_open.store(true, Ordering::SeqCst);
    runtime.attach_rgb("a", vec![], factory(&link)).unwrap();
    runtime.enable_output_recovery("a").unwrap();
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    let mut now = 0;
    tick(&mut runtime, &mut now);
    runtime.stop();
    now += 100_000_000;
    runtime.recover_failed_outputs(now).unwrap();
    assert!(runtime.tick(now, 1_800_000_000).is_err());
    assert_eq!(link.calls.load(Ordering::SeqCst), 1);
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn fresh_status_from_same_helper_restores_frames_after_exhausted_retries() {
    use crate::{lcd::protocol, lighting::scene::Effect, runtime::network::Wled};
    use std::{io::ErrorKind, net::UdpSocket};

    struct GuardedLink(RgbLink, Cancellation);
    impl RgbDriver for GuardedLink {
        fn protocol(&self) -> Driver {
            Driver::OpenRgb
        }
        fn leds(&self) -> usize {
            self.0.leds()
        }
        fn write(&mut self, colors: &[Rgb], cancel: &Cancellation) -> Result<WriteResult, String> {
            if self.1.cancelled() {
                return Err("Managed backend status expired".into());
            }
            self.0.write(colors, cancel)
        }
    }

    struct LcdReceiver {
        reports: Vec<[u8; protocol::REPORT_BYTES]>,
        accepted: Arc<AtomicUsize>,
    }

    impl protocol::ReportTransport for LcdReceiver {
        fn now_ms(&self) -> u64 {
            crate::clock::monotonic_ms()
        }

        fn write_report(
            &mut self,
            report: &[u8; protocol::REPORT_BYTES],
            _: u64,
        ) -> Result<usize, String> {
            self.reports.push(*report);
            Ok(report.len())
        }

        fn read_ack(
            &mut self,
            ack: &mut [u8; protocol::ACK_BYTES],
            _: u64,
        ) -> Result<usize, String> {
            let mut jpeg: Vec<u8> = self
                .reports
                .iter()
                .flat_map(|report| report[protocol::REPORT_BYTES - protocol::PAYLOAD..].iter())
                .copied()
                .collect();
            while jpeg.last() == Some(&0) {
                jpeg.pop();
            }
            protocol::validate_jpeg(&jpeg)?;
            if protocol::packet_count(&jpeg)? != self.reports.len()
                || self
                    .reports
                    .iter()
                    .enumerate()
                    .any(|(index, report)| protocol::packet(&jpeg, index).as_ref() != Ok(report))
            {
                return Err("LCD receiver got an incomplete or invalid report sequence".into());
            }
            self.reports.clear();
            ack.fill(0);
            self.accepted.fetch_add(1, Ordering::SeqCst);
            Ok(ack.len())
        }
    }

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let state = std::env::temp_dir().join(format!(
        "prismestra-same-helper-{}-{}",
        std::process::id(),
        crate::clock::monotonic_us()
    ));
    std::fs::create_dir(&state).unwrap();
    let block_read = Arc::new(AtomicBool::new(false));
    let read_gate = block_read.clone();
    let deny_acl = Arc::new(AtomicBool::new(false));
    let acl_gate = deny_acl.clone();
    let (entered, blocked) = std::sync::mpsc::channel();
    let (release, resume) = std::sync::mpsc::channel();
    let backend = crate::app::backend_helper::Backend::fixture_with_status_reader(
        listener.local_addr().unwrap(),
        &state,
        move || {
            if read_gate.swap(false, Ordering::SeqCst) {
                entered.send(()).unwrap();
                resume
                    .recv_timeout(Duration::from_secs(12))
                    .map_err(|error| error.to_string())?;
            }
            if acl_gate.load(Ordering::SeqCst) {
                return Err("Fixture status ACL denied".into());
            }
            Ok(())
        },
    );
    wait(|| backend.snapshot().ready);
    let original = backend.snapshot();
    assert_eq!(original.ready_generation, 1);
    let mut document = runtime().document().clone();
    document.lighting.setup.devices[0].driver = Driver::OpenRgb;
    document.lighting.scene.effect = Effect::ColorCycle;
    document.lighting.scene.colors = vec![0xff0000];
    document.lighting.scene.brightness = 100;
    let (document, assets) = arrival_lcd_document(document, "pc-ready-loss", ARRIVAL_LCD_MEDIA);
    let profile = state.join("profile.json");
    document.save(&profile).unwrap();
    let mut runtime = Runtime::new(Document::load(&profile).unwrap(), None).unwrap();
    runtime.managed_backend_ids.insert("a".into());
    runtime.managed_backend = Some(backend);
    let lcd_frames = Arc::new(AtomicUsize::new(0));
    let accepted = lcd_frames.clone();
    let lcd_assets = assets.clone();
    runtime
        .attach_lcd(
            "lcd",
            vec![],
            Arc::new(move |config, _| {
                Ok((
                    lcd::Controller::new(config, &Assets::new(lcd_assets.clone())?)?,
                    Box::new(LcdReceiver {
                        reports: vec![],
                        accepted: accepted.clone(),
                    }),
                ))
            }),
        )
        .unwrap();
    let lan = UdpSocket::bind("127.0.0.1:0").unwrap();
    lan.set_nonblocking(true).unwrap();
    let endpoint = lan.local_addr().unwrap();
    runtime
        .attach_rgb(
            "b",
            vec![],
            Arc::new(move |_| Ok(Box::new(Wled::connect(endpoint, 1)?))),
        )
        .unwrap();

    let sample_neighbors = |runtime: &mut Runtime, now: &mut u64, pixel: [u8; 3], stage: &str| {
        let before = lcd_frames.load(Ordering::SeqCst);
        let mut scene = runtime.project().scene.clone();
        scene.effect = Effect::ColorCycle;
        scene.colors = vec![u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]])];
        scene.brightness = 100;
        runtime.set_scene(scene).unwrap();
        let mut source = None;
        wait(|| {
            tick(runtime, now);
            let mut packet = [0; 64];
            // Read until this phase's color arrives. Queued packets from the
            // previous phase cannot satisfy the receiver.
            while source.is_none() {
                match lan.recv_from(&mut packet) {
                    Ok((size, from)) => {
                        assert_eq!(size, 13);
                        assert_eq!(packet[0], 0x41);
                        assert!((1..=15).contains(&packet[1]));
                        assert_eq!(packet[2..10], [0x0b, 1, 0, 0, 0, 0, 0, 3]);
                        if packet[10..13] == pixel {
                            source = Some(from);
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                    Err(error) => panic!("Receiving WLED for {stage}: {error}"),
                }
            }
            source.is_some() && lcd_frames.load(Ordering::SeqCst) > before
        });
        eprintln!("{stage}: received WLED {pixel:?} and accepted a complete LCD frame");
        source.unwrap()
    };
    let link = Arc::new(Link::default());
    let driver_link = link.clone();
    runtime
        .attach_rgb(
            "a",
            Vec::new(),
            Arc::new(move |guarded_cancel| {
                driver_link.calls.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(GuardedLink(
                    RgbLink(driver_link.clone(), Driver::OpenRgb),
                    guarded_cancel.clone(),
                )))
            }),
        )
        .unwrap();
    runtime.enable_output_recovery("a").unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    let lan_source = sample_neighbors(&mut runtime, &mut now, [255, 0, 0], "before loss");
    assert_eq!(
        link.frames.lock().unwrap().first().map(Vec::as_slice),
        Some([Rgb::new(255, 0, 0)].as_slice()),
        "the first frame must come from the saved red scene"
    );
    assert!(runtime.managed_backend.as_ref().unwrap().snapshot().ready);
    let lan_generation = runtime.host.status("b").unwrap().generation;
    let lcd_generation = runtime.lcd_status("lcd").unwrap().generation;

    block_read.store(true, Ordering::SeqCst);
    blocked.recv_timeout(Duration::from_secs(2)).unwrap();
    // The proxy expires readiness on its own thread. Keep simulated time
    // fixed until then so a slow proxy cannot spend our three retry attempts.
    wait(|| !runtime.managed_backend.as_ref().unwrap().snapshot().ready);
    tick(&mut runtime, &mut now);
    wait(|| {
        runtime.tick(now, 1_800_000_000).unwrap();
        runtime.host.status("a").unwrap().phase == Phase::Failed
    });
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        tick(&mut runtime, &mut now);
        let previous = runtime.host.status("a").unwrap().generation;
        now += delay;
        tick(&mut runtime, &mut now);
        wait(|| {
            runtime.tick(now, 1_800_000_000).unwrap();
            let status = runtime.host.status("a").unwrap();
            status.generation != previous && status.phase == Phase::Failed
        });
    }
    tick(&mut runtime, &mut now);
    let exhausted = runtime.host.status("a").unwrap().generation;
    now += 60_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(runtime.host.status("a").unwrap().generation, exhausted);
    let before = link.frames.lock().unwrap().len();
    assert!(before > 0);

    deny_acl.store(true, Ordering::SeqCst);
    release.send(()).unwrap();
    wait(|| {
        let snapshot = runtime.managed_backend.as_ref().unwrap().snapshot();
        !snapshot.ready && snapshot.detail.contains("Fixture status ACL denied")
    });
    assert_eq!(
        sample_neighbors(&mut runtime, &mut now, [0, 255, 0], "during loss"),
        lan_source
    );
    assert!(!runtime.managed_backend.as_ref().unwrap().snapshot().ready);
    assert_eq!(runtime.host.status("b").unwrap().generation, lan_generation);
    assert_eq!(
        runtime.lcd_status("lcd").unwrap().generation,
        lcd_generation
    );
    assert_eq!(runtime.host.status("a").unwrap().generation, exhausted);
    assert_eq!(link.frames.lock().unwrap().len(), before);
    runtime.document().save(&profile).unwrap();
    let saved_during_loss = Document::load(&profile).unwrap();
    assert_eq!(saved_during_loss.lighting.scene.colors, [0x00ff00]);
    deny_acl.store(false, Ordering::SeqCst);
    wait(|| runtime.managed_backend.as_ref().unwrap().snapshot().ready);
    let restored = runtime.managed_backend.as_ref().unwrap().snapshot();
    assert_eq!(restored.backend_pid, original.backend_pid);
    eprintln!(
        "exhausted output generation {exhausted}, {} frames before recovery, same backend PID, client ready generation {} -> {}",
        before, original.ready_generation, restored.ready_generation
    );
    tick(&mut runtime, &mut now);
    // Let the recovery delay elapse on the runtime clock without a manual retry.
    now += 1_000_000;
    working(&mut runtime, "a", &mut now);
    assert_eq!(restored.ready_generation, original.ready_generation + 1);
    assert_eq!(
        link.frames.lock().unwrap().get(before).map(Vec::as_slice),
        Some([Rgb::new(0, 255, 0)].as_slice()),
        "the first recovered frame must use the green scene saved during the outage"
    );
    assert_eq!(runtime.project().scene, saved_during_loss.lighting.scene);
    eprintln!(
        "Restored scene: first reopened RGB frame was [0, 255, 0], matching the re-read profile"
    );
    assert_eq!(link.calls.load(Ordering::SeqCst), 2);
    let stable = runtime.host.status("a").unwrap().generation;
    assert_eq!(
        sample_neighbors(&mut runtime, &mut now, [0, 0, 255], "after recovery"),
        lan_source
    );
    assert!(runtime.managed_backend.as_ref().unwrap().snapshot().ready);
    assert_eq!(runtime.host.status("b").unwrap().generation, lan_generation);
    assert_eq!(
        runtime.lcd_status("lcd").unwrap().generation,
        lcd_generation
    );
    std::thread::sleep(Duration::from_millis(450));
    tick(&mut runtime, &mut now);
    assert_eq!(
        runtime.managed_backend_generation,
        restored.ready_generation
    );
    assert_eq!(runtime.host.status("a").unwrap().generation, stable);

    drain(&mut runtime);
    runtime.release_managed_backend();
    for file in [
        "owner-pause.json",
        "owner-cancel.json",
        "owner-request.json",
        "backend-client.lock",
        "profile.json",
    ] {
        std::fs::remove_file(state.join(file)).unwrap();
    }
    std::fs::remove_dir(state).unwrap();
    remove_lcd_assets(runtime, assets);
}

#[test]
fn recovery_reopens_only_failed_output_after_submission_and_restores_current_off() {
    let mut runtime = runtime();
    let a = Arc::new(Link::default());
    let b = Arc::new(Link::default());
    runtime.attach_rgb("a", vec![], factory(&a)).unwrap();
    runtime.attach_rgb("b", vec![], factory(&b)).unwrap();
    #[cfg(windows)]
    let output_token = {
        let binding = crate::devices::Binding::WledDdp {
            endpoint: "127.0.0.1:4048".parse().unwrap(),
            controller: None,
        };
        let token = crate::app::recovery_journal::output_token("a", &binding).unwrap();
        runtime.register_journal_output_token("a".into(), token.clone());
        token
    };
    runtime.enable_registered_output_recovery();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);
    let healthy_generation = runtime.host.status("b").unwrap().generation;
    let failed_generation = runtime.host.status("a").unwrap().generation;
    assert!(runtime.rgb_frame_receipts.is_empty());
    disconnected(&mut runtime, &a, "a", &mut now);
    assert_eq!(runtime.rgb_frame_receipts.len(), 1);
    runtime.set_group(Target::Pc, false).unwrap();
    a.fail.store(false, Ordering::SeqCst);
    tick(&mut runtime, &mut now);
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);
    assert_eq!(runtime.rgb_frame_receipts.len(), 1);
    now += 1_000_000;
    working(&mut runtime, "a", &mut now);
    assert_ne!(
        runtime.host.status("a").unwrap().generation,
        failed_generation
    );
    assert_eq!(a.calls.load(Ordering::SeqCst), 2);
    assert_eq!(b.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        healthy_generation
    );
    assert_eq!(
        a.frames.lock().unwrap().last().unwrap(),
        &vec![Rgb::default()]
    );

    let [lost, resumed] = runtime.rgb_frame_receipts.as_slice() else {
        panic!("expected one lost frame receipt and one resume receipt");
    };
    eprintln!("{lost}\n{resumed}");
    assert!(
        [lost, resumed]
            .iter()
            .all(|line| line.len() + " queue_dropped=18446744073709551615".len() <= 256)
    );
    let fields = |line: &str| {
        line.split_ascii_whitespace()
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap();
                (key.to_owned(), value.to_owned())
            })
            .collect::<BTreeMap<_, _>>()
    };
    let lost = fields(lost);
    let resumed = fields(resumed);
    assert_eq!(lost["event"], "rgb_frame_lost");
    assert_eq!(resumed["event"], "rgb_frame_resumed");
    #[cfg(windows)]
    {
        assert_eq!(lost["output"], output_token);
        assert_eq!(lost["v"], "2");
        assert_eq!(resumed["v"], "2");
    }
    #[cfg(not(windows))]
    assert_eq!(
        lost["output"],
        crate::app::assets::digest(b"a").as_str()[..16]
    );
    for key in ["output", "pid", "incident", "from", "ver", "revision"] {
        assert_eq!(lost[key], resumed[key]);
    }
    assert_eq!(lost["from"], format!("{failed_generation:x}"));
    assert_eq!(lost["gen"], lost["from"]);
    assert_eq!(
        resumed["gen"],
        format!("{:x}", runtime.host.status("a").unwrap().generation)
    );
    assert!(
        u64::from_str_radix(&lost["at_us"], 16).unwrap()
            < u64::from_str_radix(&resumed["at_us"], 16).unwrap()
    );
    assert_eq!(resumed["ver"], env!("CARGO_PKG_VERSION"));
    assert!(resumed["revision"] == "unavailable" || resumed["revision"].len() == 40);
    if let Some(revision) = option_env!("PRISMESTRA_BUILD_SHA") {
        assert_eq!(resumed["revision"], revision);
    }
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn managed_openrgb_relaunch_preserves_the_outage_pair_and_independent_frames() {
    let mut document = runtime().document().clone();
    document.lighting.setup.devices[0].driver = Driver::OpenRgb;
    let mut runtime = Runtime::new(document, None).unwrap();
    let sdk = Arc::new(Link::default());
    let independent = Arc::new(Link::default());
    runtime
        .attach_rgb("a", vec![], factory_for(&sdk, Driver::OpenRgb))
        .unwrap();
    runtime
        .attach_rgb("b", vec![], factory(&independent))
        .unwrap();
    runtime.managed_backend_ids.insert("a".into());
    runtime.accept_managed_backend_ready(1);
    runtime.enable_registered_output_recovery();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);
    let sdk_generation = runtime.host.status("a").unwrap().generation;
    let neighbor_generation = runtime.host.status("b").unwrap().generation;
    disconnected(&mut runtime, &sdk, "a", &mut now);
    assert_eq!(runtime.rgb_frame_receipts.len(), 1);
    assert_eq!(runtime.host.status("a").unwrap().phase, Phase::Failed);
    let neighbor_frames = independent.frames.lock().unwrap().len();
    tick(&mut runtime, &mut now);
    wait(|| independent.frames.lock().unwrap().len() > neighbor_frames);
    assert_eq!(runtime.host.status("a").unwrap().phase, Phase::Failed);
    let during_outage = independent.frames.lock().unwrap().len() - neighbor_frames;
    eprintln!("Independent frames while SDK stayed failed: {during_outage}");
    runtime.accept_managed_backend_ready(2);
    sdk.fail.store(false, Ordering::SeqCst);
    tick(&mut runtime, &mut now);
    now += 1_000_000;
    working(&mut runtime, "a", &mut now);
    assert_ne!(runtime.host.status("a").unwrap().generation, sdk_generation);
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        neighbor_generation
    );
    assert_eq!(independent.calls.load(Ordering::SeqCst), 1);
    let [lost, resumed] = runtime.rgb_frame_receipts.as_slice() else {
        panic!(
            "expected one matched outage and recovery, got {:?}",
            runtime.rgb_frame_receipts
        );
    };
    assert!(lost.contains("event=rgb_frame_lost"));
    assert!(resumed.contains("event=rgb_frame_resumed"));
    let incident = lost
        .split_whitespace()
        .find(|field| field.starts_with("incident="))
        .unwrap();
    assert!(resumed.split_whitespace().any(|field| field == incident));
    drain(&mut runtime);
}

#[test]
fn recovery_flap_exhausts_three_attempts_without_restarting_healthy_output() {
    let mut runtime = runtime();
    let a = Arc::new(Link::default());
    let b = Arc::new(Link::default());
    runtime.attach_rgb("a", vec![], factory(&a)).unwrap();
    runtime.attach_rgb("b", vec![], factory(&b)).unwrap();
    runtime.enable_registered_output_recovery();
    let mut scene = runtime.project().scene.clone();
    scene.effect = crate::lighting::scene::Effect::Breathing;
    scene.speed = 35;
    runtime.set_scene(scene).unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);
    let healthy_generation = runtime.host.status("b").unwrap().generation;
    let neighbor_advances = |runtime: &Runtime, before| {
        wait(|| {
            let healthy = runtime.host.status("b").unwrap();
            assert_eq!(healthy.generation, healthy_generation);
            assert_eq!(healthy.phase, Phase::Ready);
            assert_eq!(b.calls.load(Ordering::SeqCst), 1);
            healthy.submitted > before
        });
    };

    for (failure, retry_delay) in [Some(1_000_000), Some(5_000_000), Some(15_000_000), None]
        .into_iter()
        .enumerate()
    {
        let opened = failure + 1;
        let previous = runtime.host.status("a").unwrap();
        let neighbor_before = runtime.host.status("b").unwrap().submitted;
        assert!(previous.submitted > 0);
        a.fail.store(true, Ordering::SeqCst);
        tick(&mut runtime, &mut now);
        // Observe and reap the old worker without advancing the retry clock.
        wait(|| {
            runtime.tick(now, 1_800_000_000).unwrap();
            runtime.host.status("a").unwrap().phase == Phase::Failed
                && runtime.host.output_reaped("a")
        });
        runtime.tick(now, 1_800_000_000).unwrap();
        neighbor_advances(&runtime, neighbor_before);
        a.fail.store(false, Ordering::SeqCst);

        assert_eq!(
            runtime.output_recovery["a"].retry_scheduled(),
            retry_delay.is_some()
        );
        let neighbor_before = runtime.host.status("b").unwrap().submitted;
        now += retry_delay.map_or(100_000_000, |delay| delay - 1);
        runtime.tick(now, 1_800_000_000).unwrap();
        let waiting = runtime.host.status("a").unwrap();
        assert_eq!(waiting.generation, previous.generation);
        assert_eq!(waiting.phase, Phase::Failed);
        assert_eq!(a.calls.load(Ordering::SeqCst), opened);
        neighbor_advances(&runtime, neighbor_before);

        if retry_delay.is_some() {
            let neighbor_before = runtime.host.status("b").unwrap().submitted;
            now += 1;
            runtime.tick(now, 1_800_000_000).unwrap();
            assert_ne!(
                runtime.host.status("a").unwrap().generation,
                previous.generation
            );
            working(&mut runtime, "a", &mut now);
            assert_eq!(a.calls.load(Ordering::SeqCst), opened + 1);
            neighbor_advances(&runtime, neighbor_before);
            runtime.enable_output_recovery("a").unwrap(); // Idempotent, not a budget reset.
        }
    }
    assert_eq!(a.calls.load(Ordering::SeqCst), 4);
    assert_eq!(runtime.host.status("a").unwrap().phase, Phase::Failed);
    drain(&mut runtime);
}

#[derive(Default)]
struct Held {
    block: AtomicBool,
    entered: AtomicBool,
    release: AtomicBool,
    ignore_cancel: bool,
    dropped: AtomicUsize,
    calls: AtomicUsize,
}
struct HeldDriver(Arc<Held>);
impl Drop for HeldDriver {
    fn drop(&mut self) {
        self.0.dropped.fetch_add(1, Ordering::SeqCst);
    }
}
impl RgbDriver for HeldDriver {
    fn protocol(&self) -> Driver {
        Driver::WledDdp
    }
    fn leds(&self) -> usize {
        1
    }
    fn write(&mut self, _: &[Rgb], cancel: &Cancellation) -> Result<WriteResult, String> {
        if self.0.block.load(Ordering::SeqCst) {
            self.0.entered.store(true, Ordering::SeqCst);
            while !self.0.release.load(Ordering::SeqCst)
                && (self.0.ignore_cancel || !cancel.cancelled())
            {
                std::thread::sleep(Duration::from_millis(1));
            }
            return Err("Held stand I/O released".into());
        }
        Ok(WriteResult::Submitted)
    }
}

#[test]
fn live_plan_adds_an_independent_rgb_output_while_an_existing_write_is_held() {
    assert_plan_preserves_neighbor(PlanChange::Add);
}

#[test]
fn live_plan_preserves_the_scheduled_scene_step_and_last_frame() {
    let mut document = runtime().document().clone();
    document.lighting.scene.effect = crate::lighting::scene::Effect::Breathing;
    document.lighting.scene.colors = vec![0xff0000];
    document.lighting.scene.speed = 200;
    document.lighting.scene.fps = 10;
    document.lighting.setup.devices[0].rate_hz = 50;
    let mut reference =
        crate::runtime::scene::Renderer::new(document.lighting.scene.clone()).unwrap();
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    runtime
        .attach_rgb("a", vec![], factory(&Arc::new(Link::default())))
        .unwrap();
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Ready);

    for time in [0, 100_000, 200_000, 300_000] {
        let expected = reference.step(&document.lighting.setup.canvas).unwrap();
        runtime.tick(time, 1_800_000_000).unwrap();
        assert_eq!(runtime.colors(), &expected);
    }
    let last = runtime.colors()[0];
    let last_ticket = runtime.host.requested("a").unwrap();

    let mut added = document.lighting.setup.devices[0].clone();
    added.id = "added".into();
    added.rate_hz = 1;
    document.lighting.setup.devices.push(added);
    document.lighting.setup.canvas.width = 3;
    document.lighting.setup.canvas.points.push(Point {
        device: "added".into(),
        led: 0,
        x: 2,
        y: 0,
    });
    document.lighting.groups.pc.push("added".into());
    let mut proposal = runtime.output_plan();
    proposal
        .rgb
        .push(("added".into(), vec![], factory(&Arc::new(Link::default()))));
    let revision = runtime
        .request_outputs_for(document.clone(), proposal)
        .unwrap();
    runtime.tick(320_000, 1_800_000_000).unwrap();

    assert_eq!(runtime.output_revision(), revision);
    assert_eq!(
        runtime.colors()[0],
        last,
        "applying the plan advanced the animation"
    );
    assert_eq!(runtime.colors()[1], last);
    assert_eq!(runtime.host.frame("a"), Some([last].as_slice()));
    assert!(runtime.host.requested("a").unwrap().sequence > last_ticket.sequence);
    assert!(runtime.host.requested("added").is_none());

    let expected = reference.step(&document.lighting.setup.canvas).unwrap();
    assert_ne!(expected[0], last);
    runtime.tick(400_000, 1_800_000_000).unwrap();
    assert_eq!(runtime.colors(), &expected);
    assert_eq!(runtime.host.frame("added"), Some(&expected[2..]));
    assert!(runtime.host.requested("added").is_some());
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn live_plan_native_discovery_keeps_ready_bindings_when_preparing_fresh_factories() {
    assert_plan_preserves_neighbor(PlanChange::NativeAdd);
}

#[cfg(windows)]
#[test]
fn startup_addition_preserves_exhausted_recovery_for_an_unchanged_rgb_binding() {
    use crate::{app::lighting_outputs::Local, devices::Binding};

    let mut runtime = runtime();
    let mut applied = runtime.document().clone();
    let state = std::env::temp_dir().join(format!(
        "prismestra-startup-retained-recovery-{}",
        std::process::id()
    ));
    let binding = |port| Binding::WledDdp {
        endpoint: ([127, 0, 0, 207], port).into(),
        controller: None,
    };
    let previous = Local {
        version: 1,
        devices: [("a".into(), binding(40511)), ("b".into(), binding(40512))].into(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    let failed = Arc::new(Link::default());
    let healthy = Arc::new(Link::default());
    let discovered = Arc::new(Link::default());
    failed.fail_open.store(true, Ordering::SeqCst);
    let mut initial = previous.prepare(&applied, &state).unwrap();
    initial.rgb[0].2 = factory(&failed);
    initial.rgb[1].2 = factory(&healthy);
    runtime
        .request_startup_outputs_for(&state, None, &previous, applied.clone(), initial)
        .unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.host.status("a").unwrap().phase == Phase::Failed
    });
    tick(&mut runtime, &mut now);
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        let generation = runtime.host.status("a").unwrap().generation;
        now += delay;
        wait(|| {
            tick(&mut runtime, &mut now);
            let status = runtime.host.status("a").unwrap();
            status.generation != generation && status.phase == Phase::Failed
        });
        tick(&mut runtime, &mut now);
    }
    let failed_generation = runtime.host.status("a").unwrap().generation;
    let healthy_generation = runtime.host.status("b").unwrap().generation;
    assert_eq!(failed.calls.load(Ordering::SeqCst), 4);
    assert!(!runtime.output_recovery["a"].retry_scheduled());
    // If discovery renews the exhausted budget, it will now wrongly start A.
    failed.fail_open.store(false, Ordering::SeqCst);

    let mut added = applied.lighting.setup.devices[1].clone();
    added.id = "c".into();
    applied.lighting.setup.devices.push(added);
    applied.lighting.setup.canvas.width = 3;
    applied.lighting.setup.canvas.points.push(Point {
        device: "c".into(),
        led: 0,
        x: 2,
        y: 0,
    });
    applied.lighting.groups.pc.push("c".into());
    let mut local = previous.clone();
    local.devices.insert("c".into(), binding(40513));
    let mut candidate = local.prepare(&applied, &state).unwrap();
    candidate.rgb[0].2 = factory(&failed);
    candidate.rgb[1].2 = factory(&healthy);
    candidate.rgb[2].2 = factory(&discovered);
    runtime
        .request_startup_outputs_for(&state, Some(&previous), &local, applied, candidate)
        .unwrap();
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime
            .host
            .status("c")
            .is_some_and(|snapshot| snapshot.submitted > 0)
    });
    assert_eq!(
        runtime.host.status("a").unwrap().generation,
        failed_generation
    );
    assert_eq!(runtime.host.status("a").unwrap().phase, Phase::Failed);
    assert_eq!(failed.calls.load(Ordering::SeqCst), 4);
    assert!(!runtime.output_recovery["a"].retry_scheduled());
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        healthy_generation
    );
    assert_eq!(healthy.calls.load(Ordering::SeqCst), 1);

    // Explicit Apply may still renew recovery for the same binding.
    runtime.request_outputs(runtime.output_plan()).unwrap();
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime
            .host
            .status("a")
            .is_some_and(|snapshot| snapshot.submitted > 0)
    });
    assert_eq!(failed.calls.load(Ordering::SeqCst), 5);
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        healthy_generation
    );
    drain(&mut runtime);
}

#[cfg(windows)]
#[test]
fn live_plan_native_discovery_keeps_ready_external_openrgb() {
    use crate::{app::lighting_outputs::Local, devices::Binding};

    let mut document = runtime().document().clone();
    document.lighting.setup.devices[1].driver = Driver::OpenRgb;
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    let wled = |port| Binding::WledDdp {
        endpoint: ([127, 0, 0, 207], port).into(),
        controller: None,
    };
    let previous = Local {
        version: 1,
        devices: [
            ("a".into(), wled(60335)),
            (
                "b".into(),
                Binding::OpenRgb {
                    endpoint: ([127, 0, 0, 207], 60336).into(),
                    identity: "1".repeat(64),
                    topology: "2".repeat(64),
                },
            ),
        ]
        .into(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    let state = std::env::temp_dir().join(format!(
        "prismestra-plan-external-openrgb-{}-{}",
        std::process::id(),
        crate::clock::monotonic_us()
    ));
    let rgb = Arc::new(Link::default());
    let sdk = Arc::new(Link::default());
    let added = Arc::new(Link::default());
    let prepare = |local: &Local, document: &Document| {
        let mut plan = local.prepare(document, &state).unwrap();
        for (id, _, next) in &mut plan.rgb {
            *next = match id.as_str() {
                "a" => factory(&rgb),
                "b" => factory_for(&sdk, Driver::OpenRgb),
                _ => factory(&added),
            };
        }
        plan
    };
    let plan = prepare(&previous, &document);
    runtime
        .request_startup_outputs_for(&state, None, &previous, document.clone(), plan)
        .unwrap();
    let mut now = 0;
    tick(&mut runtime, &mut now);
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);
    let generation = runtime.host.status("b").unwrap().generation;

    let mut local = previous.clone();
    local.devices.insert("new".into(), wled(60337));
    let mut device = document.lighting.setup.devices[0].clone();
    device.id = "new".into();
    document.lighting.setup.devices.push(device);
    document.lighting.setup.canvas.width = 3;
    document.lighting.setup.canvas.points.push(Point {
        device: "new".into(),
        led: 0,
        x: 2,
        y: 0,
    });
    document.lighting.groups.pc.push("new".into());
    let plan = prepare(&local, &document);
    let applied = runtime.output_plan();
    let mut manual = plan.clone();
    runtime
        .prepare_managed_outputs(&state, Some(&previous), &local, &document, &mut manual)
        .unwrap();
    let (_, _, old_openrgb) = applied.rgb.iter().find(|(id, _, _)| id == "b").unwrap();
    let (_, _, manual_openrgb) = manual.rgb.iter().find(|(id, _, _)| id == "b").unwrap();
    assert!(Arc::ptr_eq(old_openrgb, manual_openrgb));
    let revision = runtime
        .request_startup_outputs_for(&state, Some(&previous), &local, document, plan)
        .unwrap();
    assert!(matches!(
        runtime.output_activity(&runtime.document().lighting.setup.devices[1]),
        OutputActivity::Sent(_)
    ));
    working(&mut runtime, "new", &mut now);
    working(&mut runtime, "b", &mut now);
    assert_eq!(runtime.output_revision(), revision);
    assert_eq!(runtime.host.status("b").unwrap().generation, generation);
    assert_eq!(sdk.calls.load(Ordering::SeqCst), 1);

    // A live external owner must not survive a change to managed policy.
    // The software backend reports readiness but cannot grant any I/O.
    let Binding::OpenRgb { endpoint, .. } = local.devices["b"] else {
        unreachable!();
    };
    std::fs::create_dir(&state).unwrap();
    let config = state.join("managed-openrgb.json");
    std::fs::write(
        &config,
        serde_json::to_vec(&serde_json::json!({
            "version": 1, "enabled": true, "executable": std::env::current_exe().unwrap(),
            "config_dir": state, "endpoint": endpoint, "expected_executable_sha256": "0".repeat(64)
        }))
        .unwrap(),
    )
    .unwrap();
    runtime.managed_backend = Some(crate::app::backend_helper::Backend::software_ready(
        endpoint, 1,
    ));
    let document = runtime.document().clone();
    let plan = prepare(&local, &document);
    runtime
        .request_startup_outputs_for(&state, Some(&local), &local, document, plan)
        .unwrap();
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime
            .host
            .status("b")
            .is_some_and(|status| status.phase == Phase::Failed)
    });
    assert_ne!(runtime.host.status("b").unwrap().generation, generation);
    assert_eq!(sdk.calls.load(Ordering::SeqCst), 1);
    drain(&mut runtime);
    std::fs::remove_file(config).unwrap();
    std::fs::remove_dir(state).unwrap();
}

#[test]
fn live_plan_waits_for_rgb_owner_release_without_stopping_its_neighbor() {
    assert_plan_preserves_neighbor(PlanChange::Replace);
}

#[test]
fn live_plan_recovers_a_retained_neighbor_before_the_changed_owner_releases() {
    assert_plan_preserves_neighbor(PlanChange::RecoverNeighbor);
    assert_plan_preserves_neighbor(PlanChange::RecoverLcd);
}

#[test]
fn live_plan_cancel_restores_the_original_owner_without_stopping_its_neighbor() {
    assert_plan_preserves_neighbor(PlanChange::Cancel);
}

#[test]
fn live_plan_keeps_unchanged_lcd_while_rgb_ownership_changes() {
    assert_plan_preserves_neighbor(PlanChange::MixedAdd);
    assert_plan_preserves_neighbor(PlanChange::MixedReplace);
}

#[test]
fn live_plan_accepts_bound_lcd_rearrival_after_retry_budget_is_exhausted() {
    assert_plan_preserves_neighbor(PlanChange::RecoverReturnedLcd);
}

#[derive(Debug)]
enum PlanChange {
    Add,
    #[cfg(windows)]
    NativeAdd,
    MixedAdd,
    MixedReplace,
    Replace,
    RecoverNeighbor,
    RecoverLcd,
    RecoverReturnedLcd,
    Cancel,
}

impl PlanChange {
    fn adds_output(&self) -> bool {
        match self {
            Self::Add | Self::MixedAdd => true,
            #[cfg(windows)]
            Self::NativeAdd => true,
            Self::Replace
            | Self::MixedReplace
            | Self::RecoverNeighbor
            | Self::RecoverLcd
            | Self::RecoverReturnedLcd
            | Self::Cancel => false,
        }
    }
}

fn assert_plan_preserves_neighbor(change: PlanChange) {
    struct Release(Arc<Held>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.block.store(false, Ordering::SeqCst);
            self.0.release.store(true, Ordering::SeqCst);
        }
    }

    let lcd_link = Arc::new(Link::default());
    let (mut runtime, lcd_assets) = if matches!(
        change,
        PlanChange::MixedAdd
            | PlanChange::MixedReplace
            | PlanChange::RecoverLcd
            | PlanChange::RecoverReturnedLcd
    ) {
        let (runtime, assets) =
            arrival_lcd_runtime(&format!("live-plan-{change:?}"), lcd_link.clone());
        (runtime, Some(assets))
    } else {
        (runtime(), None)
    };
    let held = Arc::new(Held {
        block: AtomicBool::new(true),
        ignore_cancel: true,
        ..Held::default()
    });
    let release = Release(held.clone());
    let healthy = Arc::new(Link::default());
    let new = Arc::new(Link::default());
    let key = format!("live-plan-held-{}-{change:?}", std::process::id());
    #[cfg(windows)]
    let local = matches!(change, PlanChange::NativeAdd).then(|| {
        let devices = [("a", 60331), ("b", 60332), ("added", 60333)]
            .map(|(id, port)| {
                (
                    id.to_owned(),
                    crate::devices::Binding::WledDdp {
                        endpoint: ([127, 0, 0, 207], port).into(),
                        controller: None,
                    },
                )
            })
            .into();
        crate::app::lighting_outputs::Local {
            version: 1,
            devices,
            monitors: Default::default(),
            door_brightness: 60,
        }
    });
    let (held_keys, healthy_keys) = (vec![key], Vec::new());
    #[cfg(windows)]
    let (held_keys, healthy_keys) = local.as_ref().map_or((held_keys, healthy_keys), |local| {
        (
            local.devices["a"].endpoint_keys(),
            local.devices["b"].endpoint_keys(),
        )
    });
    let held_factory = held.clone();
    runtime
        .attach_rgb(
            "a",
            held_keys,
            Arc::new(move |_| {
                held_factory.calls.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(HeldDriver(held_factory.clone())))
            }),
        )
        .unwrap();
    runtime
        .attach_rgb("b", healthy_keys, factory(&healthy))
        .unwrap();
    #[cfg(windows)]
    if let Some(local) = &local {
        // The manually attached outputs stand in for an already applied
        // native plan, including its binding-scoped journal attribution.
        for id in ["a", "b"] {
            let token = crate::app::recovery_journal::output_token(id, &local.devices[id]).unwrap();
            runtime.register_journal_output_token(id.into(), token);
        }
    }
    let recover_neighbor = matches!(change, PlanChange::RecoverNeighbor);
    if recover_neighbor {
        runtime.enable_output_recovery("b").unwrap();
    }
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    let mut lcd_generation = lcd_assets.as_ref().map(|_| {
        wait(|| {
            tick(&mut runtime, &mut now);
            runtime.lcd_status("lcd").unwrap().frames_sent > 0
        });
        runtime.lcd_status("lcd").unwrap().generation
    });
    wait(|| {
        tick(&mut runtime, &mut now);
        held.entered.load(Ordering::SeqCst)
    });
    let healthy_generation = runtime.host.status("b").unwrap().generation;
    let mut document = runtime.document().clone();
    let mut plan = runtime.output_plan();
    let new_id = if !change.adds_output() {
        let (_, _, replacement) = plan.rgb.iter_mut().find(|(id, _, _)| id == "a").unwrap();
        let old = held.clone();
        let next = factory(&new);
        *replacement = Arc::new(move |cancel| {
            assert_eq!(old.dropped.load(Ordering::SeqCst), 1);
            next(cancel)
        });
        "a"
    } else {
        let mut device = document.lighting.setup.devices[1].clone();
        device.id = "added".into();
        document.lighting.setup.devices.push(device);
        document.lighting.setup.canvas.width = 3;
        document.lighting.setup.canvas.points.push(Point {
            device: "added".into(),
            led: 0,
            x: 2,
            y: 0,
        });
        document.lighting.groups.pc.push("added".into());
        plan.rgb.push(("added".into(), vec![], factory(&new)));
        "added"
    };
    #[cfg(windows)]
    let revision = if let Some(local) = local {
        let mut previous = local.clone();
        previous.devices.remove("added");
        let state =
            std::env::temp_dir().join(format!("prismestra-plan-native-{}", std::process::id()));
        let mut candidate = local.prepare(&document, &state).unwrap();
        // Keep production keys and construction. Replace the deferred I/O
        // so an unexpected reopen can never reach a physical device.
        for (id, _, candidate_factory) in &mut candidate.rgb {
            *candidate_factory = match id.as_str() {
                "b" => factory(&healthy),
                "added" => factory(&new),
                _ => Arc::new(|_| Err("Existing held device was reopened".into())),
            };
        }
        let mut manual = candidate.clone();
        runtime
            .prepare_managed_outputs(&state, Some(&previous), &local, &document, &mut manual)
            .unwrap();
        for (id, _, prepared) in &manual.rgb {
            let source = if id == "added" { &candidate } else { &plan };
            let original = source
                .rgb
                .iter()
                .find(|(old_id, _, _)| old_id == id)
                .unwrap();
            assert!(Arc::ptr_eq(&original.2, prepared));
        }

        let mut changed = local.clone();
        let crate::devices::Binding::WledDdp { endpoint, .. } =
            changed.devices.get_mut("b").unwrap()
        else {
            unreachable!();
        };
        endpoint.set_port(60334);
        let mut rebound = changed.prepare(&document, &state).unwrap();
        let before = rebound.rgb[1].2.clone();
        runtime
            .prepare_managed_outputs(&state, Some(&previous), &changed, &document, &mut rebound)
            .unwrap();
        assert_eq!(rebound.rgb[1].0, "b");
        assert!(Arc::ptr_eq(&before, &rebound.rgb[1].2));

        runtime
            .request_startup_outputs_for(&state, Some(&previous), &local, document, candidate)
            .unwrap()
    } else {
        runtime.request_outputs_for(document, plan).unwrap()
    };
    #[cfg(not(windows))]
    let revision = runtime.request_outputs_for(document, plan).unwrap();
    let frames_before = healthy.frames.lock().unwrap().len();
    wait(|| {
        tick(&mut runtime, &mut now);
        healthy.frames.lock().unwrap().len() >= frames_before + 3
    });
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        healthy_generation
    );
    assert_eq!(held.dropped.load(Ordering::SeqCst), 0);
    if let Some(generation) = lcd_generation {
        let frames_before = runtime.lcd_status("lcd").unwrap().frames_sent;
        wait(|| {
            tick(&mut runtime, &mut now);
            let lcd = runtime.lcd_status("lcd").unwrap();
            assert_eq!(lcd.generation, generation);
            lcd.frames_sent > frames_before
        });
        assert_eq!(held.dropped.load(Ordering::SeqCst), 0);
        #[cfg(windows)]
        if matches!(change, PlanChange::MixedReplace) {
            assert!(runtime.pending_configuration());
            let lcd = runtime
                .document()
                .lighting
                .setup
                .devices
                .iter()
                .find(|device| device.id == "lcd")
                .unwrap();
            assert!(matches!(
                runtime.output_activity(lcd),
                OutputActivity::Sent(_)
            ));
        }
    }
    #[cfg(windows)]
    assert!(matches!(
        runtime.output_activity(&runtime.document().lighting.setup.devices[1]),
        OutputActivity::Sent(_)
    ));
    if recover_neighbor {
        disconnected(&mut runtime, &healthy, "b", &mut now);
        healthy.fail.store(false, Ordering::SeqCst);
        now += 1_000_000;
        working(&mut runtime, "b", &mut now);
        assert_ne!(
            runtime.host.status("b").unwrap().generation,
            healthy_generation
        );
        assert!(runtime.pending_configuration());
        assert_eq!(held.dropped.load(Ordering::SeqCst), 0);
    }
    let return_lcd = matches!(change, PlanChange::RecoverReturnedLcd);
    let recover_lcd = return_lcd || matches!(change, PlanChange::RecoverLcd);
    if recover_lcd {
        let old = lcd_generation.unwrap();
        lcd_link.fail.store(true, Ordering::SeqCst);
        wait(|| {
            tick(&mut runtime, &mut now);
            runtime.lcd_status("lcd").unwrap().phase == lcd_worker::Phase::Failed
        });
        tick(&mut runtime, &mut now);
        if return_lcd {
            exhaust_lcd_recovery_and_notify(&mut runtime, &lcd_link, &mut now);
        } else {
            lcd_link.fail.store(false, Ordering::SeqCst);
        }
        now += 1_000_000;
        wait(|| {
            tick(&mut runtime, &mut now);
            let status = runtime.lcd_status("lcd").unwrap();
            status.generation != old && status.frames_sent > 0
        });
        lcd_generation = Some(runtime.lcd_status("lcd").unwrap().generation);
        assert!(runtime.pending_configuration());
        assert_eq!(held.dropped.load(Ordering::SeqCst), 0);
    }
    if !change.adds_output() {
        assert_eq!(new.calls.load(Ordering::SeqCst), 0);
        if matches!(change, PlanChange::Cancel) {
            runtime.cancel_configuration().unwrap();
        }
        drop(release);
    }
    working(&mut runtime, new_id, &mut now);
    if matches!(change, PlanChange::Cancel) {
        assert_eq!(runtime.output_revision(), 0);
        assert_eq!(new.calls.load(Ordering::SeqCst), 0);
        assert_eq!(held.calls.load(Ordering::SeqCst), 2);
    } else {
        assert_eq!(runtime.output_revision(), revision);
        assert_eq!(new.calls.load(Ordering::SeqCst), 1);
        assert_eq!(held.calls.load(Ordering::SeqCst), 1);
    }
    assert_eq!(
        healthy.calls.load(Ordering::SeqCst),
        1 + usize::from(recover_neighbor)
    );
    if let Some(generation) = lcd_generation {
        assert_eq!(runtime.lcd_status("lcd").unwrap().generation, generation);
        assert_eq!(
            lcd_link.calls.load(Ordering::SeqCst),
            1 + usize::from(recover_lcd) + 3 * usize::from(return_lcd)
        );
    }
    held.release.store(true, Ordering::SeqCst);
    drain(&mut runtime);
    if let Some(assets) = lcd_assets {
        remove_lcd_assets(runtime, assets);
    }
}

fn exhaust_lcd_recovery_and_notify(runtime: &mut Runtime, link: &Link, now: &mut u64) {
    link.fail_open.store(true, Ordering::SeqCst);
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        let old = runtime.lcd_status("lcd").unwrap().generation;
        *now += delay;
        wait(|| {
            tick(runtime, now);
            let status = runtime.lcd_status("lcd").unwrap();
            status.generation != old && status.phase == lcd_worker::Phase::Failed
        });
        tick(runtime, now);
    }
    assert_eq!(link.calls.load(Ordering::SeqCst), 4);
    runtime.lcd_interface_arrived("other-interface", true);
    assert!(runtime.lcd_arrivals.is_empty());
    assert!(runtime.pending_configuration());
    link.fail_open.store(false, Ordering::SeqCst);
    link.fail.store(false, Ordering::SeqCst);
    runtime.lcd_interface_arrived("BOUND-INTERFACE", true);
    assert!(
        runtime.lcd_arrivals.contains("lcd"),
        "live RGB plan lost the bound LCD arrival"
    );
    tick(runtime, now);
}

#[test]
fn recovery_waits_for_blocked_io_and_lease_release_before_reopening() {
    let mut runtime = runtime();
    let held = Arc::new(Held::default());
    let owned = held.clone();
    let key = format!("recovery-held:{}", std::process::id());
    runtime
        .attach_rgb(
            "a",
            vec![key.clone()],
            Arc::new(move |_| {
                let call = owned.calls.fetch_add(1, Ordering::SeqCst);
                if call > 0 {
                    assert!(owned.dropped.load(Ordering::SeqCst) > 0);
                }
                Ok(Box::new(HeldDriver(owned.clone())))
            }),
        )
        .unwrap();
    runtime.enable_output_recovery("a").unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    held.block.store(true, Ordering::SeqCst);
    wait(|| {
        tick(&mut runtime, &mut now);
        held.entered.load(Ordering::SeqCst)
    });
    now += 40_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(held.calls.load(Ordering::SeqCst), 1);
    assert!(!runtime.host.output_reaped("a"));
    assert!(
        crate::runtime::output::Output::start_claimed(Driver::WledDdp, 1, 999, vec![key], |_| Err(
            "Should not open while held".into()
        ))
        .is_err()
    );
    held.block.store(false, Ordering::SeqCst);
    held.release.store(true, Ordering::SeqCst);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.host.status("a").unwrap().phase == Phase::Failed
    });
    tick(&mut runtime, &mut now);
    now += 1_000_000;
    working(&mut runtime, "a", &mut now);
    assert_eq!(held.calls.load(Ordering::SeqCst), 2);
    drain(&mut runtime);
}

#[test]
fn recovery_pending_work_is_cancelled_by_suspend_and_configuration() {
    let mut runtime = runtime();
    let link = Arc::new(Link::default());
    runtime.attach_rgb("a", vec![], factory(&link)).unwrap();
    runtime.enable_output_recovery("a").unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    disconnected(&mut runtime, &link, "a", &mut now);
    runtime.notify_power(true, now).unwrap();
    now += 40_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(link.calls.load(Ordering::SeqCst), 1);
    drain(&mut runtime);

    let mut runtime = self::runtime();
    let link = Arc::new(Link::default());
    runtime.attach_rgb("a", vec![], factory(&link)).unwrap();
    runtime.enable_output_recovery("a").unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    disconnected(&mut runtime, &link, "a", &mut now);
    let mut document = runtime.document().clone();
    document.lighting.setup.devices[0].enabled = false;
    runtime.request_document(document).unwrap();
    now += 40_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        !runtime.pending_configuration()
    });
    assert_eq!(link.calls.load(Ordering::SeqCst), 1);
    assert!(!runtime.output_recovery.contains_key("a"));
    drain(&mut runtime);
}

struct Reports(Arc<Link>);
impl crate::lcd::protocol::ReportTransport for Reports {
    fn now_ms(&self) -> u64 {
        crate::clock::monotonic_ms()
    }
    fn write_report(&mut self, _: &[u8; 1025], _: u64) -> Result<usize, String> {
        if self.0.fail.load(Ordering::SeqCst) {
            return Err("Disconnected stand LCD".into());
        }
        Ok(1025)
    }
    fn read_ack(&mut self, bytes: &mut [u8; 17], _: u64) -> Result<usize, String> {
        bytes.fill(0);
        Ok(17)
    }
}

const ARRIVAL_LCD_MEDIA: &[u8] = include_bytes!("../../lcd/fixtures/two-frame.apng");

fn arrival_lcd_document(
    mut document: Document,
    name: &str,
    source: &[u8],
) -> (Document, std::path::PathBuf) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("work")
        .join(format!("arrival-lcd-{}-{name}", std::process::id()));
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    let media = Assets::new(dir.clone())
        .unwrap()
        .put(source, crate::lcd::media::MAX_SOURCE)
        .unwrap();
    document.lighting.setup.devices.push(Device {
        id: "lcd".into(),
        label: "LCD".into(),
        role: Role::Lcd,
        driver: Driver::TtLcd,
        leds: 0,
        rate_hz: 25,
        enabled: true,
    });
    document.lighting.groups.pc.push("lcd".into());
    document.lcd.push(Lcd {
        device: "lcd".into(),
        config: lcd::Config {
            enabled: true,
            media: Some(media),
            ..lcd::Config::default()
        },
    });
    (document, dir)
}

fn arrival_lcd_runtime(name: &str, link: Arc<Link>) -> (Runtime, std::path::PathBuf) {
    let (document, dir) =
        arrival_lcd_document(runtime().document().clone(), name, ARRIVAL_LCD_MEDIA);
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    let root = dir.clone();
    let factory: LcdFactory = Arc::new(move |config, _| {
        link.calls.fetch_add(1, Ordering::SeqCst);
        if link.fail_open.load(Ordering::SeqCst) {
            return Err("LCD stand unavailable".into());
        }
        Ok((
            lcd::Controller::new(config, &Assets::new(root.clone())?)?,
            Box::new(Reports(link.clone())),
        ))
    });
    let keys = vec!["hid:bound-interface".into()];
    #[cfg(windows)]
    {
        let local = crate::app::lighting_outputs::Local {
            version: 1,
            devices: [(
                "lcd".into(),
                crate::devices::Binding::Hid {
                    path: "bound-interface".into(),
                },
            )]
            .into(),
            monitors: Default::default(),
            door_brightness: 60,
        };
        let revision = runtime
            .request_startup_outputs_for(
                &dir,
                None,
                &local,
                document,
                OutputPlan {
                    lcd: vec![("lcd".into(), keys, factory)],
                    ..Default::default()
                },
            )
            .unwrap();
        runtime.tick(0, 1_800_000_000).unwrap();
        assert_eq!(runtime.output_revision(), revision);
    }
    #[cfg(not(windows))]
    {
        runtime.attach_lcd("lcd", keys, factory).unwrap();
        runtime.enable_output_recovery("lcd").unwrap();
    }
    (runtime, dir)
}

fn remove_lcd_assets(runtime: Runtime, dir: std::path::PathBuf) {
    drop(runtime);
    let resolved = dir.canonicalize().unwrap();
    let boundary = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("work")
        .canonicalize()
        .unwrap();
    assert!(resolved.starts_with(&boundary) && resolved != boundary);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn appending_lcd_starts_its_first_frame_without_reopening_existing_rgb() {
    let mut runtime = runtime();
    let (proposal, assets) = arrival_lcd_document(
        runtime.document().clone(),
        "append-to-live",
        ARRIVAL_LCD_MEDIA,
    );
    // Prepare the media before timing the plan commit and the first report.
    let prepared = Arc::new(
        crate::lcd::media::prepare(
            Arc::from(ARRIVAL_LCD_MEDIA),
            proposal.lcd[0].config.rotation,
            || false,
        )
        .unwrap(),
    );
    let lcd = Arc::new(Link::default());
    let lcd_factory: LcdFactory = Arc::new(move |config, _| {
        Ok((
            lcd::Controller::with_prepared_test_media(config, prepared.clone())?,
            Box::new(Reports(lcd.clone())),
        ))
    });

    let rgb = Arc::new(Link::default());
    runtime
        .attach_rgb("a", vec!["existing-rgb".into()], factory(&rgb))
        .unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    let before = runtime.host.status("a").unwrap();
    let mut outputs = runtime.output_plan();
    outputs
        .lcd
        .push(("lcd".into(), vec!["hid:append-to-live".into()], lcd_factory));
    let revision = runtime.request_outputs_for(proposal, outputs).unwrap();
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.output_revision() == revision
            && runtime
                .lcd_status("lcd")
                .is_some_and(|snapshot| snapshot.frames_sent > 0)
            && runtime
                .host
                .status("a")
                .is_some_and(|snapshot| snapshot.submitted > before.submitted)
    });
    assert_eq!(
        runtime.host.status("a").unwrap().generation,
        before.generation
    );
    assert_eq!(rgb.calls.load(Ordering::SeqCst), 1);
    drain(&mut runtime);
    remove_lcd_assets(runtime, assets);
}

#[cfg(windows)]
#[test]
fn startup_addition_keeps_healthy_rgb_while_an_unchanged_lcd_is_busy() {
    use crate::{app::lighting_outputs::Local, devices::Binding};

    let lcd = Arc::new(Link {
        fail_open: AtomicBool::new(true),
        ..Link::default()
    });
    let (mut runtime, assets) = arrival_lcd_runtime("paced-add-busy-lcd", lcd.clone());
    let healthy = Arc::new(Link::default());
    let saved_rgb = Binding::WledDdp {
        endpoint: ([127, 0, 0, 207], 60334).into(),
        controller: None,
    };
    runtime
        .attach_rgb("b", saved_rgb.endpoint_keys(), factory(&healthy))
        .unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().phase == lcd_worker::Phase::Failed
    });
    let before = runtime.host.status("b").unwrap();
    let previous = Local {
        version: 1,
        devices: [
            ("b".into(), saved_rgb),
            (
                "lcd".into(),
                Binding::Hid {
                    path: "bound-interface".into(),
                },
            ),
        ]
        .into(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    let mut local = previous.clone();
    let added = Binding::Ble {
        address: 0x1234_5678_9abc,
    };
    let keys = added.endpoint_keys();
    local.devices.insert("late".into(), added);
    let mut document = runtime.document().clone();
    let mut device = document.lighting.setup.devices[1].clone();
    device.id = "late".into();
    device.driver = Driver::SurplifeE1Pixels;
    document.lighting.setup.devices.push(device);
    document.lighting.setup.canvas.width = 3;
    document.lighting.setup.canvas.points.push(Point {
        device: "late".into(),
        led: 0,
        x: 2,
        y: 0,
    });
    document.lighting.groups.door.push("late".into());
    let mut outputs = runtime.output_plan();
    outputs.rgb[0].2 = factory(&healthy);
    let existing_lcd = outputs.lcd[0].2.clone();
    outputs.lcd[0].2 = Arc::new(move |config, cancel| existing_lcd(config, cancel));
    let late = Arc::new(Link::default());
    outputs.rgb.push((
        "late".into(),
        keys,
        factory_for(&late, Driver::SurplifeE1Pixels),
    ));
    let revision = runtime
        .request_startup_outputs_for(&assets, Some(&previous), &local, document, outputs)
        .unwrap();
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.output_revision() == revision && !late.frames.lock().unwrap().is_empty()
    });
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        before.generation
    );
    assert_eq!(healthy.calls.load(Ordering::SeqCst), 1);
    assert_eq!(runtime.lcd_status("lcd").unwrap().frames_sent, 0);
    lcd.fail_open.store(false, Ordering::SeqCst);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().frames_sent > 0
    });
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        before.generation
    );
    drain(&mut runtime);
    remove_lcd_assets(runtime, assets);
}

#[test]
fn bound_lcd_arrival_renews_exhausted_recovery_without_restarting_other_outputs() {
    let link = Arc::new(Link::default());
    link.fail_open.store(true, Ordering::SeqCst);
    let (mut runtime, dir) = arrival_lcd_runtime("late", link.clone());
    let receipt_path = dir.join("qa-lcd-receipt.json");
    let run_id = "174e6ed26ab4475283c87a31fbd30a57";
    runtime.arm_lcd_receipt(
        lcd_worker::receipt::Request::new(&format!("{run_id}:lcd"), 71, 123, dir.clone()).unwrap(),
    );
    #[cfg(windows)]
    let device = runtime
        .document()
        .lighting
        .setup
        .devices
        .last()
        .unwrap()
        .clone();
    let other = Arc::new(Link::default());
    runtime.attach_rgb("b", vec![], factory(&other)).unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    let other_generation = runtime.host.status("b").unwrap().generation;
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        wait(|| runtime.lcd_status("lcd").unwrap().phase == lcd_worker::Phase::Failed);
        tick(&mut runtime, &mut now);
        #[cfg(windows)]
        assert!(matches!(
            runtime.output_activity(&device),
            OutputActivity::Retrying(error) if error == "LCD stand unavailable"
        ));
        let old = runtime.lcd_status("lcd").unwrap().generation;
        now += delay;
        tick(&mut runtime, &mut now);
        wait(|| {
            tick(&mut runtime, &mut now);
            let s = runtime.lcd_status("lcd").unwrap();
            s.generation != old && s.phase == lcd_worker::Phase::Failed
        });
    }
    assert_eq!(link.calls.load(Ordering::SeqCst), 4);
    assert!(!receipt_path.exists());
    runtime.lcd_interface_arrived("other-interface", true);
    now += 100_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(link.calls.load(Ordering::SeqCst), 4);
    #[cfg(windows)]
    assert!(matches!(
        runtime.output_activity(&device),
        OutputActivity::Unavailable(Some(error)) if error == "LCD stand unavailable"
    ));
    link.fail_open.store(false, Ordering::SeqCst);
    runtime.lcd_interface_arrived("BOUND-INTERFACE", true);
    tick(&mut runtime, &mut now);
    now += 1_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().frames_sent > 0
    });
    assert_eq!(link.calls.load(Ordering::SeqCst), 5);
    let lcd_generation = runtime.lcd_status("lcd").unwrap().generation;
    wait(|| std::fs::read(&receipt_path).is_ok_and(|bytes| bytes.ends_with(b"\n")));
    let receipt: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&receipt_path).unwrap()).unwrap();
    assert_eq!(receipt["run_id"], run_id);
    assert_eq!(receipt["generation"], lcd_generation);
    assert_eq!(receipt["frames_sent"], 1);
    let media = crate::lcd::media::prepare(Arc::from(ARRIVAL_LCD_MEDIA), 0, || false).unwrap();
    assert_eq!(
        receipt["jpeg_sha256"],
        crate::app::assets::digest(&media.frames[0].jpeg).as_str()
    );
    runtime.lcd_interface_arrived("bound-interface", true);
    tick(&mut runtime, &mut now);
    now += 100_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(
        runtime.lcd_status("lcd").unwrap().generation,
        lcd_generation
    );
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        other_generation
    );
    drain(&mut runtime);
    runtime.lcd_interface_arrived("bound-interface", true);
    assert!(runtime.lcd_arrivals.is_empty());
    assert_eq!(link.calls.load(Ordering::SeqCst), 5);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn retry_lcd_after_frame_timeout_restores_the_gif_and_card_without_reopening_rgb() {
    use crate::app::sensors;
    use crate::lcd::{media, protocol::REPORT_BYTES};
    use image::{Delay, Frame, Rgba, RgbaImage, codecs::gif::GifEncoder};
    use std::sync::atomic::AtomicU64;

    struct TimedReports {
        clock: Arc<AtomicU64>,
        stall: Arc<AtomicBool>,
        reports: usize,
    }
    impl crate::lcd::protocol::ReportTransport for TimedReports {
        fn now_ms(&self) -> u64 {
            self.clock.load(Ordering::SeqCst) + if self.reports == 3 { 3001 } else { 0 }
        }
        fn write_report(&mut self, _: &[u8; REPORT_BYTES], _: u64) -> Result<usize, String> {
            if self.stall.load(Ordering::SeqCst) {
                self.reports += 1;
            }
            Ok(REPORT_BYTES)
        }
        fn read_ack(&mut self, bytes: &mut [u8; 17], _: u64) -> Result<usize, String> {
            assert_eq!(self.reports, 0, "a partial LCD frame must not reach ACK");
            bytes.fill(0);
            Ok(bytes.len())
        }
    }

    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("work")
        .join(format!("lcd-manual-retry-{}", std::process::id()));
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    let assets = Assets::new(dir.clone()).unwrap();
    let mut gif = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut gif);
        for color in [[30, 70, 120, 255], [95, 40, 75, 255]] {
            encoder
                .encode_frame(Frame::from_parts(
                    RgbaImage::from_pixel(32, 32, Rgba(color)),
                    0,
                    0,
                    Delay::from_numer_denom_ms(200, 1),
                ))
                .unwrap();
        }
    }
    let config = lcd::Config {
        enabled: true,
        media: Some(assets.put(&gif, media::MAX_SOURCE).unwrap()),
        font: Some(
            assets
                .put(
                    include_bytes!("../../ui/windows/web/assets/SourceSans3.ttf"),
                    8 * 1024 * 1024,
                )
                .unwrap(),
        ),
        overlay_enabled: true,
        gauge_style: crate::lcd::overlay::GaugeStyle::default(),
        sources: vec![lcd::OverlaySource {
            key: "gpu".into(),
            label: "GPU".into(),
        }],
        ..Default::default()
    };
    let bare_frames = media::prepare(gif.into(), 0, || false).unwrap().frames;
    let mut document = runtime().document().clone();
    document.temperatures.sources.push(sensors::Source {
        key: "gpu".into(),
        value: sensors::Value::Sensor {
            input: "gpu-slot".into(),
        },
    });
    document.lighting.setup.devices.push(Device {
        id: "lcd".into(),
        label: "LCD".into(),
        role: Role::Lcd,
        driver: Driver::TtLcd,
        leds: 0,
        rate_hz: 25,
        enabled: true,
    });
    document.lighting.groups.pc.push("lcd".into());
    document.lcd.push(Lcd {
        device: "lcd".into(),
        config,
    });
    let mut runtime = Runtime::new(document.clone(), None).unwrap();
    let clock = Arc::new(AtomicU64::new(0));
    let stall = Arc::new(AtomicBool::new(false));
    let lcd_opens = Arc::new(Link::default());
    runtime
        .attach_lcd(
            "lcd",
            vec!["hid:lcd-manual-retry-fixture".into()],
            Arc::new({
                let (dir, clock, stall, opens) =
                    (dir.clone(), clock.clone(), stall.clone(), lcd_opens.clone());
                move |config, _| {
                    opens.calls.fetch_add(1, Ordering::SeqCst);
                    if opens.fail_open.load(Ordering::SeqCst) {
                        return Err("Stand LCD unavailable".into());
                    }
                    Ok((
                        lcd::Controller::new(config, &Assets::new(dir.clone())?)?,
                        Box::new(TimedReports {
                            clock: clock.clone(),
                            stall: stall.clone(),
                            reports: 0,
                        }),
                    ))
                }
            }),
        )
        .unwrap();
    runtime.enable_output_recovery("lcd").unwrap();
    let rgb = Arc::new(Link::default());
    runtime.attach_rgb("b", vec![], factory(&rgb)).unwrap();

    let step = |runtime: &mut Runtime, now| {
        clock.store(now / 1000, Ordering::SeqCst);
        runtime.tick(now, 1_800_000_000).unwrap();
    };
    let temperature = |runtime: &mut Runtime, now| {
        runtime
            .accept_temperatures(
                &[lcd::Sample {
                    key: "gpu-slot".into(),
                    celsius: 51.0,
                    observed_ms: now / 1000,
                }],
                now,
            )
            .unwrap();
    };
    let frame = |runtime: &mut Runtime, now, count| {
        wait(|| {
            step(runtime, now);
            runtime.lcd_status("lcd").unwrap().frames_sent >= count
        });
        runtime.lcd_status("lcd").unwrap().preview
    };
    let mut now = 1_000_000;
    temperature(&mut runtime, now);
    let first = frame(&mut runtime, now, 1);
    now += 200_000;
    let second = frame(&mut runtime, now, 2);
    assert_ne!(first, second);
    assert_ne!(first, bare_frames[0].jpeg);
    assert_ne!(second, bare_frames[1].jpeg);
    let rgb_before = runtime.host.status("b").unwrap();
    assert!(rgb_before.submitted > 0);

    stall.store(true, Ordering::SeqCst);
    lcd_opens.fail_open.store(true, Ordering::SeqCst);
    now += 200_000;
    wait(|| {
        step(&mut runtime, now);
        runtime.lcd_status("lcd").unwrap().phase == lcd_worker::Phase::Failed
    });
    let failed = runtime.lcd_status("lcd").unwrap();
    assert_eq!(
        failed.error.as_deref(),
        Some("LCD frame exceeded 3 seconds; stream stopped")
    );
    assert_eq!(failed.preview, second);
    assert!(!runtime.retry_lcd_output("lcd", failed.generation).unwrap());
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        let prior = runtime.lcd_status("lcd").unwrap().generation;
        wait(|| {
            step(&mut runtime, now);
            runtime.lcd["lcd"].is_reaped()
        });
        now += delay;
        wait(|| {
            step(&mut runtime, now);
            let snapshot = runtime.lcd_status("lcd").unwrap();
            snapshot.generation != prior && snapshot.phase == lcd_worker::Phase::Failed
        });
    }
    now += 60_000_000;
    wait(|| {
        step(&mut runtime, now);
        runtime.lcd["lcd"].is_reaped()
    });
    assert_eq!(lcd_opens.calls.load(Ordering::SeqCst), 4);
    wait(|| runtime.host.status("b").unwrap().submitted > rgb_before.submitted);
    let rgb_before_retry = runtime.host.status("b").unwrap().submitted;

    stall.store(false, Ordering::SeqCst);
    lcd_opens.fail_open.store(false, Ordering::SeqCst);
    temperature(&mut runtime, now);
    let exhausted = runtime.lcd_status("lcd").unwrap().generation;
    assert!(!runtime.retry_lcd_output("lcd", failed.generation).unwrap());
    assert!(
        !runtime
            .retry_lcd_output("b", rgb_before.generation)
            .unwrap()
    );
    assert!(runtime.retry_lcd_output("lcd", exhausted).unwrap());
    assert!(!runtime.retry_lcd_output("lcd", exhausted).unwrap());
    assert_eq!(frame(&mut runtime, now, 1), first);
    assert_eq!(frame(&mut runtime, now + 200_000, 2), second);
    assert_eq!(lcd_opens.calls.load(Ordering::SeqCst), 5);
    wait(|| runtime.host.status("b").unwrap().submitted > rgb_before_retry);
    let rgb_after = runtime.host.status("b").unwrap();
    assert_eq!(rgb_after.generation, rgb_before.generation);
    assert!(rgb_after.submitted > rgb_before.submitted);
    assert_eq!(rgb.calls.load(Ordering::SeqCst), 1);
    assert_eq!(runtime.document(), &document);
    drain(&mut runtime);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn genuine_lcd_rearrival_survives_ready_until_old_handle_reports_failure() {
    let link = Arc::new(Link::default());
    let (mut runtime, dir) = arrival_lcd_runtime("ready-race", link.clone());
    let mut now = 0;
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().frames_sent > 0
    });
    for delay in [1_000_000, 5_000_000, 15_000_000] {
        link.fail.store(true, Ordering::SeqCst);
        wait(|| {
            tick(&mut runtime, &mut now);
            runtime.lcd_status("lcd").unwrap().phase == lcd_worker::Phase::Failed
        });
        tick(&mut runtime, &mut now);
        let old = runtime.lcd_status("lcd").unwrap().generation;
        link.fail.store(false, Ordering::SeqCst);
        now += delay;
        wait(|| {
            tick(&mut runtime, &mut now);
            let s = runtime.lcd_status("lcd").unwrap();
            s.generation != old && s.frames_sent > 0
        });
    }
    assert_eq!(link.calls.load(Ordering::SeqCst), 4);
    runtime.lcd_interface_arrived("bound-interface", false); // Initial snapshot is not an unplug/replug credit.
    assert!(runtime.lcd_arrivals.is_empty());
    runtime.lcd_interface_arrived("bound-interface", true);
    tick(&mut runtime, &mut now);
    assert!(runtime.lcd_arrivals.contains("lcd"));
    assert_eq!(link.calls.load(Ordering::SeqCst), 4); // Ready owner stays untouched.
    let old = runtime.lcd_status("lcd").unwrap().generation;
    link.fail.store(true, Ordering::SeqCst);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().phase == lcd_worker::Phase::Failed
    });
    tick(&mut runtime, &mut now);
    link.fail.store(false, Ordering::SeqCst);
    now += 1_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        let s = runtime.lcd_status("lcd").unwrap();
        s.generation != old && s.frames_sent > 0
    });
    assert_eq!(link.calls.load(Ordering::SeqCst), 5);
    drain(&mut runtime);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn idle_static_lcd_reopens_only_its_returned_interface_after_draining() {
    use crate::lcd::protocol::{ACK_BYTES, REPORT_BYTES, ReportTransport};
    use std::{io::Cursor, sync::mpsc};

    struct StaticTransport {
        counts: Arc<AtomicUsize>,
        drain_gate: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
    }

    impl ReportTransport for StaticTransport {
        fn now_ms(&self) -> u64 {
            crate::clock::monotonic_ms()
        }

        fn write_report(&mut self, _: &[u8; REPORT_BYTES], _: u64) -> Result<usize, String> {
            Ok(REPORT_BYTES)
        }

        fn read_ack(&mut self, bytes: &mut [u8; ACK_BYTES], _: u64) -> Result<usize, String> {
            self.counts.fetch_add(1, Ordering::SeqCst);
            bytes.fill(0);
            Ok(ACK_BYTES)
        }
    }

    impl Drop for StaticTransport {
        fn drop(&mut self) {
            if let Some((entered, release)) = self.drain_gate.take() {
                let _ = entered.send(());
                let _ = release.recv_timeout(Duration::from_secs(5));
            }
        }
    }

    let mut png = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(32, 24, image::Rgb([24, 80, 144]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let (document, dir) =
        arrival_lcd_document(runtime().document().clone(), "idle-static", png.get_ref());
    let mut runtime = Runtime::new(document, None).unwrap();
    let (entered, draining) = mpsc::channel();
    let (release, drain_gate) = mpsc::channel();
    let gate = Mutex::new(Some((entered, drain_gate)));
    let counts = Arc::new(AtomicUsize::new(0));
    let observed_acks = counts.clone();
    let opens = Arc::new(AtomicUsize::new(0));
    let observed_opens = opens.clone();
    let root = dir.clone();
    let key = "static-lcd-interface";
    runtime
        .attach_lcd(
            "lcd",
            vec![format!("hid:{key}")],
            Arc::new(move |config, _| {
                observed_opens.fetch_add(1, Ordering::SeqCst);
                Ok((
                    lcd::Controller::new(config, &Assets::new(root.clone())?)?,
                    Box::new(StaticTransport {
                        counts: observed_acks.clone(),
                        drain_gate: gate.lock().unwrap().take(),
                    }),
                ))
            }),
        )
        .unwrap();
    runtime.enable_output_recovery("lcd").unwrap();

    let rgb = Arc::new(Link::default());
    runtime
        .attach_rgb("a", vec!["static-neighbor-rgb".into()], factory(&rgb))
        .unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    let rgb_generation = runtime.host.status("a").unwrap().generation;
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().frames_sent == 1
    });
    let original = runtime.lcd_status("lcd").unwrap();
    let quiet_since = Instant::now();
    runtime.lcd_interface_arrived(key, false);
    runtime.lcd_interface_removed("other-static-lcd-interface");
    runtime.lcd_interface_arrived("other-static-lcd-interface", true);
    wait(|| {
        tick(&mut runtime, &mut now);
        quiet_since.elapsed() >= Duration::from_millis(120)
    });
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    assert_eq!(counts.load(Ordering::SeqCst), 1);
    assert_eq!(
        runtime.lcd_status("lcd").unwrap().generation,
        original.generation
    );

    runtime.lcd_interface_removed(&key.to_ascii_uppercase());
    draining.recv_timeout(Duration::from_secs(2)).unwrap();
    let stopped = runtime.lcd_status("lcd").unwrap();
    assert_eq!(stopped.phase, lcd_worker::Phase::Stopping);
    assert!(runtime.output_recovery["lcd"].start_error.is_some());
    assert_eq!(counts.load(Ordering::SeqCst), 1);
    runtime.lcd_interface_arrived(key, true);
    for _ in 0..3 {
        tick(&mut runtime, &mut now);
    }
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    assert!(!runtime.lcd["lcd"].is_reaped());
    release.send(()).unwrap();

    wait(|| {
        tick(&mut runtime, &mut now);
        let current = runtime.lcd_status("lcd").unwrap();
        current.generation != original.generation && current.frames_sent == 1
    });
    let reopened = runtime.lcd_status("lcd").unwrap();
    assert_eq!(reopened.preview, original.preview);
    let quiet_since = Instant::now();
    wait(|| {
        tick(&mut runtime, &mut now);
        quiet_since.elapsed() >= Duration::from_millis(120)
    });
    assert_eq!(counts.load(Ordering::SeqCst), 2);
    assert_eq!(opens.load(Ordering::SeqCst), 2);
    assert_eq!(runtime.host.status("a").unwrap().generation, rgb_generation);
    assert_eq!(rgb.calls.load(Ordering::SeqCst), 1);

    runtime.lcd_interface_removed(key);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd["lcd"].is_reaped()
    });
    now += 60_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(opens.load(Ordering::SeqCst), 2);
    drain(&mut runtime);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn lcd_arrivals_cannot_survive_stop_or_suspend_epochs() {
    let link = Arc::new(Link::default());
    link.fail_open.store(true, Ordering::SeqCst);
    let (mut runtime, dir) = arrival_lcd_runtime("guards", link);
    runtime.lcd_interface_arrived("bound-interface", true);
    assert!(runtime.lcd_arrivals.contains("lcd"));
    runtime.notify_power(true, 1).unwrap();
    assert!(runtime.lcd_arrivals.is_empty());
    runtime.lcd_interface_arrived("bound-interface", true);
    assert!(runtime.lcd_arrivals.is_empty());
    drain(&mut runtime);
    runtime.lcd_interface_arrived("bound-interface", true);
    assert!(runtime.lcd_arrivals.is_empty());
    remove_lcd_assets(runtime, dir);
}

#[test]
fn lcd_configuration_epoch_discards_old_arrivals_and_binding() {
    let link = Arc::new(Link::default());
    link.fail_open.store(true, Ordering::SeqCst);
    let (mut runtime, dir) = arrival_lcd_runtime("configuration", link.clone());
    runtime.lcd_interface_arrived("bound-interface", true);
    assert!(runtime.lcd_arrivals.contains("lcd"));
    let mut document = runtime.document().clone();
    document
        .lighting
        .setup
        .devices
        .iter_mut()
        .find(|d| d.id == "lcd")
        .unwrap()
        .enabled = false;
    runtime.request_document(document).unwrap();
    assert!(runtime.lcd_arrivals.is_empty());
    runtime.lcd_interface_arrived("bound-interface", true);
    assert!(runtime.lcd_arrivals.is_empty());
    let mut now = 1;
    wait(|| {
        tick(&mut runtime, &mut now);
        !runtime.pending_configuration()
    });
    let calls = link.calls.load(Ordering::SeqCst);
    runtime.lcd_interface_arrived("bound-interface", true);
    now += 100_000_000;
    tick(&mut runtime, &mut now);
    assert!(runtime.lcd_arrivals.is_empty());
    assert_eq!(link.calls.load(Ordering::SeqCst), calls);
    drain(&mut runtime);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn reopened_lcd_scene_renders_a_still_image_or_temperature_without_media() {
    use crate::lcd::protocol::{ReportTransport, validate_jpeg};
    use image::{ImageFormat, Rgb as Pixel, RgbImage};
    use std::io::Cursor;

    let mut png = Cursor::new(Vec::new());
    let color = Pixel([24, 80, 144]);
    RgbImage::from_pixel(32, 32, color)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let runtime = runtime();
    let (mut document, dir) = arrival_lcd_document(
        runtime.document().clone(),
        "still-or-temperature",
        png.get_ref(),
    );
    let store = Assets::new(dir.clone()).unwrap();
    let path = dir.join("scene.json");
    let link = Arc::new(Link::default());
    let mut transport = Reports(link);

    document.save(&path).unwrap();
    let saved = Document::load(&path).unwrap();
    assert_eq!(saved, document);
    let mut still = lcd::Controller::new(saved.lcd[0].config.clone(), &store).unwrap();
    let sent = still.poll(&mut transport, true, &[]).unwrap().unwrap();
    assert!(!sent.overlay_applied);
    validate_jpeg(still.preview()).unwrap();
    let image = image::load_from_memory(still.preview())
        .unwrap()
        .into_rgb8();
    for (actual, expected) in image.get_pixel(240, 240).0.into_iter().zip(color.0) {
        assert!(actual.abs_diff(expected) <= 2);
    }

    document
        .temperatures
        .sources
        .push(crate::app::sensors::Source {
            key: "cpu".into(),
            value: crate::app::sensors::Value::Sensor {
                input: "cpu-slot".into(),
            },
        });
    let config = &mut document.lcd[0].config;
    config.media = None;
    config.overlay_enabled = true;
    config.sources = vec![lcd::OverlaySource {
        key: "cpu".into(),
        label: "CPU".into(),
    }];
    document.save(&path).unwrap();
    let saved = Document::load(&path).unwrap();
    assert_eq!(saved, document);
    assert!(saved.assets().is_empty());
    let mut temperature = lcd::Controller::new(saved.lcd[0].config.clone(), &store).unwrap();
    let sample = lcd::Sample {
        key: "cpu".into(),
        celsius: 58.0,
        observed_ms: transport.now_ms(),
    };
    let sent = temperature
        .poll(&mut transport, true, &[sample])
        .unwrap()
        .unwrap();
    assert!(sent.overlay_applied);
    validate_jpeg(temperature.preview()).unwrap();
    let image = image::load_from_memory(temperature.preview())
        .unwrap()
        .into_rgb8();
    assert_eq!(image.get_pixel(0, 0).0, [0; 3]);
    assert!(image.pixels().any(|pixel| pixel.0 != [0; 3]));
    remove_lcd_assets(runtime, dir);
}

#[test]
fn reopened_scene_restores_the_saved_gif_without_restarting_rgb() {
    use crate::lcd::{media, protocol::validate_jpeg};

    let (document, dir) = arrival_lcd_document(
        runtime().document().clone(),
        "reopen-builtin-gif",
        media::BUILTIN_KALEIDOSCOPE_GIF,
    );
    let path = dir.join("scene.json");
    document.save(&path).unwrap();
    let mut runtime = Runtime::new(Document::load(&path).unwrap(), None).unwrap();
    let rgb = Arc::new(Link::default());
    runtime.attach_rgb("a", vec![], factory(&rgb)).unwrap();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    let when_absent = runtime.host.status("a").unwrap();
    assert!(runtime.lcd_status("lcd").is_none());
    assert_eq!(runtime.document(), &document);

    let lcd = Arc::new(Link {
        fail_open: AtomicBool::new(true),
        ..Link::default()
    });
    let opened = lcd.clone();
    let root = dir.clone();
    runtime
        .attach_lcd(
            "lcd",
            vec!["hid:reopen-builtin-gif".into()],
            Arc::new(move |config, _| {
                opened.calls.fetch_add(1, Ordering::SeqCst);
                if opened.fail_open.load(Ordering::SeqCst) {
                    return Err("Stand LCD unavailable".into());
                }
                Ok((
                    lcd::Controller::new(config, &Assets::new(root.clone())?)?,
                    Box::new(Reports(opened.clone())),
                ))
            }),
        )
        .unwrap();
    runtime.enable_output_recovery("lcd").unwrap();
    wait(|| runtime.lcd_status("lcd").unwrap().phase == lcd_worker::Phase::Failed);
    let failed = runtime.lcd_status("lcd").unwrap();
    assert_eq!(failed.error.as_deref(), Some("Stand LCD unavailable"));
    tick(&mut runtime, &mut now);
    wait(|| runtime.host.status("a").unwrap().submitted > when_absent.submitted);
    assert_eq!(lcd.calls.load(Ordering::SeqCst), 1);
    let when_unavailable = runtime.host.status("a").unwrap();
    assert_eq!(when_unavailable.generation, when_absent.generation);

    lcd.fail_open.store(false, Ordering::SeqCst);
    now += 1_000_000;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut first_jpeg = None;
    let recovered = loop {
        tick(&mut runtime, &mut now);
        let snapshot = runtime.lcd_status("lcd").unwrap();
        if snapshot.frames_sent > 0 {
            if first_jpeg
                .as_ref()
                .is_some_and(|first| first != &snapshot.preview)
            {
                break snapshot;
            }
            if first_jpeg.is_none() {
                validate_jpeg(&snapshot.preview).unwrap();
                first_jpeg = Some(snapshot.preview);
            }
        }
        assert!(
            Instant::now() < deadline,
            "Saved GIF did not resume animation"
        );
        std::thread::sleep(Duration::from_millis(1));
    };
    validate_jpeg(&recovered.preview).unwrap();
    assert_ne!(recovered.generation, failed.generation);
    assert_eq!(lcd.calls.load(Ordering::SeqCst), 2);
    let after = runtime.host.status("a").unwrap();
    assert_eq!(after.generation, when_absent.generation);
    assert!(after.submitted > when_unavailable.submitted);
    assert_eq!(rgb.calls.load(Ordering::SeqCst), 1);
    assert_eq!(runtime.document(), &document);
    assert_eq!(Document::load(&path).unwrap(), document);
    drain(&mut runtime);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn recovery_lcd_reopens_after_real_frame_and_republishes_current_off() {
    let mut runtime = runtime();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("work")
        .join(format!("recovery-lcd-{}", std::process::id()));
    let assets = Assets::new(dir.clone()).unwrap();
    let media = assets
        .put(
            include_bytes!("../../lcd/fixtures/two-frame.apng"),
            32 * 1024 * 1024,
        )
        .unwrap();
    let mut document = runtime.document().clone();
    document.lighting.setup.devices.push(Device {
        id: "lcd".into(),
        label: "LCD".into(),
        role: Role::Lcd,
        driver: Driver::TtLcd,
        leds: 0,
        rate_hz: 25,
        enabled: true,
    });
    document.lighting.groups.pc.push("lcd".into());
    document.lcd.push(Lcd {
        device: "lcd".into(),
        config: lcd::Config {
            enabled: true,
            media: Some(media),
            ..lcd::Config::default()
        },
    });
    runtime = Runtime::new(document, None).unwrap();
    let link = Arc::new(Link::default());
    let opened = link.clone();
    let root = dir.clone();
    runtime
        .attach_lcd(
            "lcd",
            vec![],
            Arc::new(move |config, _| {
                opened.calls.fetch_add(1, Ordering::SeqCst);
                Ok((
                    lcd::Controller::new(config, &Assets::new(root.clone())?)?,
                    Box::new(Reports(opened.clone())),
                ))
            }),
        )
        .unwrap();
    runtime.enable_output_recovery("lcd").unwrap();
    let mut now = 0;
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().frames_sent > 0
    });
    tick(&mut runtime, &mut now);
    let generation = runtime.lcd_status("lcd").unwrap().generation;
    link.fail.store(true, Ordering::SeqCst);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().phase == lcd_worker::Phase::Failed
    });
    tick(&mut runtime, &mut now);
    runtime.set_group(Target::Pc, false).unwrap();
    link.fail.store(false, Ordering::SeqCst);
    now += 1_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        let snapshot = runtime.lcd_status("lcd").unwrap();
        snapshot.generation != generation
            && snapshot.frames_sent > 0
            && snapshot.lcd_state == Some(lcd::State::Blanked)
    });
    assert_eq!(link.calls.load(Ordering::SeqCst), 2);
    drain(&mut runtime);
    drop(runtime);
    for file in std::fs::read_dir(&dir).unwrap() {
        std::fs::remove_file(file.unwrap().path()).unwrap();
    }
    std::fs::remove_dir(&dir).unwrap();
}

#[test]
fn resume_keeps_ready_outputs_live_while_a_known_output_recovers() {
    let mut runtime = runtime();
    let a = Arc::new(Link::default());
    let b = Arc::new(Link::default());
    runtime.attach_rgb("a", vec![], factory(&a)).unwrap();
    runtime.attach_rgb("b", vec![], factory(&b)).unwrap();
    runtime.enable_registered_output_recovery();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);

    a.fail_open.store(true, Ordering::SeqCst);
    runtime.notify_power(true, now).unwrap();
    runtime.notify_power(false, now).unwrap();
    wait(|| runtime.lighting_drained());
    now += 7_000_000;
    tick(&mut runtime, &mut now);
    wait(|| runtime.host.status("a").unwrap().phase == Phase::Failed);
    tick(&mut runtime, &mut now);
    assert_eq!(runtime.power.error(), None);
    working(&mut runtime, "b", &mut now);
    let healthy_generation = runtime.host.status("b").unwrap().generation;

    a.fail_open.store(false, Ordering::SeqCst);
    now += 1_000_000;
    working(&mut runtime, "a", &mut now);
    assert_eq!(a.calls.load(Ordering::SeqCst), 3);
    assert_eq!(b.calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        healthy_generation
    );
    drain(&mut runtime);
}

#[test]
fn resume_keeps_ready_output_live_past_slow_neighbors_refresh_deadline() {
    let mut runtime = runtime();
    let slow = Arc::new(Link::default());
    let healthy = Arc::new(Link::default());
    let block_open = Arc::new(AtomicBool::new(false));
    let slow_factory = factory(&slow);
    let gate = block_open.clone();
    runtime
        .attach_rgb(
            "a",
            vec![],
            Arc::new(move |cancel| {
                while gate.load(Ordering::SeqCst) {
                    if cancel.cancelled() {
                        return Err("Slow stand output opening cancelled".into());
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                slow_factory(cancel)
            }),
        )
        .unwrap();
    runtime.attach_rgb("b", vec![], factory(&healthy)).unwrap();
    runtime.enable_registered_output_recovery();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);

    block_open.store(true, Ordering::SeqCst);
    runtime.notify_power(true, now).unwrap();
    runtime.notify_power(false, now).unwrap();
    wait(|| runtime.lighting_drained());
    now += 7_000_000;
    tick(&mut runtime, &mut now);
    wait(|| runtime.host.status("b").unwrap().phase == Phase::Ready);
    assert_eq!(runtime.host.status("a").unwrap().phase, Phase::Connecting);
    let generation = runtime.host.status("b").unwrap().generation;
    tick(&mut runtime, &mut now);
    assert_eq!(runtime.power.error(), None);

    // Only the simulated clock crosses the legacy global refresh deadline.
    let last_requested = runtime.host.requested("b");
    now += 30_000_000;
    tick(&mut runtime, &mut now);
    assert_eq!(runtime.power.error(), None);
    assert_eq!(runtime.host.status("a").unwrap().phase, Phase::Connecting);
    assert_eq!(runtime.outputs_ready(), Ok(false));
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime
            .host
            .status("b")
            .unwrap()
            .last_submitted
            .is_some_and(|ticket| {
                last_requested.is_none_or(|previous| ticket.sequence > previous.sequence)
            })
    });
    assert_eq!(runtime.host.status("b").unwrap().generation, generation);
    assert_eq!(healthy.calls.load(Ordering::SeqCst), 2);

    block_open.store(false, Ordering::SeqCst);
    working(&mut runtime, "a", &mut now);
    assert_eq!(slow.calls.load(Ordering::SeqCst), 2);
    assert_eq!(runtime.outputs_ready(), Ok(true));
    drain(&mut runtime);
}

#[test]
fn resume_recovers_a_known_output_whose_endpoint_is_still_claimed() {
    let mut runtime = runtime();
    let a = Arc::new(Link::default());
    let b = Arc::new(Link::default());
    let keys = vec!["resume-lease-fixture:a".into()];
    runtime.attach_rgb("a", keys.clone(), factory(&a)).unwrap();
    runtime.attach_rgb("b", vec![], factory(&b)).unwrap();
    runtime.enable_registered_output_recovery();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);

    runtime.notify_power(true, now).unwrap();
    runtime.notify_power(false, now).unwrap();
    wait(|| runtime.lighting_drained());
    let lease = crate::runtime::output::Lease::acquire(keys).unwrap();
    now += 7_000_000;
    tick(&mut runtime, &mut now);
    wait(|| b.calls.load(Ordering::SeqCst) == 2);
    tick(&mut runtime, &mut now);
    assert_eq!(runtime.power.error(), None);
    working(&mut runtime, "b", &mut now);
    let healthy_generation = runtime.host.status("b").unwrap().generation;

    drop(lease);
    now += 1_000_000;
    working(&mut runtime, "a", &mut now);
    assert_eq!(a.calls.load(Ordering::SeqCst), 2);
    assert_eq!(b.calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        healthy_generation
    );
    drain(&mut runtime);
}

#[test]
fn resume_recovers_a_known_lcd_whose_endpoint_is_still_claimed() {
    let link = Arc::new(Link::default());
    let (mut runtime, dir) = arrival_lcd_runtime("resume-lease", link.clone());
    let rgb = Arc::new(Link::default());
    runtime.attach_rgb("b", vec![], factory(&rgb)).unwrap();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.lcd_status("lcd").unwrap().frames_sent > 0
    });

    runtime.notify_power(true, now).unwrap();
    runtime.notify_power(false, now).unwrap();
    wait(|| runtime.lighting_drained());
    let lease = crate::runtime::output::Lease::acquire(vec!["hid:bound-interface".into()]).unwrap();
    now += 7_000_000;
    tick(&mut runtime, &mut now);
    wait(|| rgb.calls.load(Ordering::SeqCst) == 2);
    tick(&mut runtime, &mut now);
    assert_eq!(runtime.power.error(), None);
    assert!(runtime.outputs_ready().is_err());
    working(&mut runtime, "b", &mut now);
    let healthy_generation = runtime.host.status("b").unwrap().generation;

    drop(lease);
    now += 1_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        let status = runtime.lcd_status("lcd").unwrap();
        status.phase == lcd_worker::Phase::Ready && status.frames_sent > 0
    });
    assert_eq!(link.calls.load(Ordering::SeqCst), 2);
    assert_eq!(rgb.calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        runtime.host.status("b").unwrap().generation,
        healthy_generation
    );
    drain(&mut runtime);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn resume_restores_rgb_while_the_previous_lcd_write_is_still_draining() {
    use crate::lcd::protocol::ReportTransport;
    use std::sync::mpsc::{self, Receiver, SyncSender};

    struct HeldReports {
        reports: Reports,
        first: Option<(SyncSender<()>, Receiver<()>)>,
    }

    impl ReportTransport for HeldReports {
        fn now_ms(&self) -> u64 {
            self.reports.now_ms()
        }

        fn write_report(&mut self, data: &[u8; 1025], deadline: u64) -> Result<usize, String> {
            if let Some((entered, release)) = self.first.take() {
                entered.send(()).map_err(|error| error.to_string())?;
                release
                    .recv_timeout(Duration::from_secs(8))
                    .map_err(|error| error.to_string())?;
                return Err("old LCD write completed after suspend".into());
            }
            self.reports.write_report(data, deadline)
        }

        fn read_ack(&mut self, bytes: &mut [u8; 17], deadline: u64) -> Result<usize, String> {
            self.reports.read_ack(bytes, deadline)
        }
    }

    let (document, dir) = arrival_lcd_document(
        runtime().document().clone(),
        "resume-held-write",
        ARRIVAL_LCD_MEDIA,
    );
    let mut runtime = Runtime::new(document, None).unwrap();
    let lcd = Arc::new(Link::default());
    let rgb = Arc::new(Link::default());
    let (entered, blocked) = mpsc::sync_channel(1);
    let (release, finished) = mpsc::channel();
    let gate = Mutex::new(Some((entered, finished)));
    let root = dir.clone();
    let sink = lcd.clone();
    runtime
        .attach_lcd(
            "lcd",
            vec![],
            Arc::new(move |config, _| {
                sink.calls.fetch_add(1, Ordering::SeqCst);
                Ok((
                    lcd::Controller::new(config, &Assets::new(root.clone())?)?,
                    Box::new(HeldReports {
                        reports: Reports(sink.clone()),
                        first: gate.lock().unwrap().take(),
                    }),
                ))
            }),
        )
        .unwrap();
    runtime.attach_rgb("b", vec![], factory(&rgb)).unwrap();
    runtime.enable_registered_output_recovery();
    let mut now = 0;
    working(&mut runtime, "b", &mut now);
    wait(|| {
        tick(&mut runtime, &mut now);
        blocked.try_recv().is_ok()
    });
    let old_lcd = runtime.lcd_status("lcd").unwrap().generation;
    let old_rgb = runtime.host.status("b").unwrap().generation;
    runtime.notify_power(true, now).unwrap();
    runtime.notify_power(false, now).unwrap();
    now += 7_000_000;
    tick(&mut runtime, &mut now);
    assert!(
        runtime.refresh_started,
        "a draining LCD blocked independent resume"
    );
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime
            .host
            .status("b")
            .is_some_and(|snapshot| snapshot.generation != old_rgb && snapshot.submitted > 0)
    });
    assert!(!runtime.lcd["lcd"].is_reaped());
    assert_eq!(runtime.lcd_status("lcd").unwrap().generation, old_lcd);
    assert_eq!(lcd.calls.load(Ordering::SeqCst), 1);
    #[cfg(windows)]
    assert!(matches!(
        runtime.output_activity(runtime.document().lighting.setup.devices.last().unwrap()),
        OutputActivity::Retrying(error) if error == "Previous LCD owner is still stopping"
    ));
    let new_rgb = runtime.host.status("b").unwrap().generation;
    release.send(()).unwrap();
    now += 1_000_000;
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime
            .lcd_status("lcd")
            .is_some_and(|snapshot| snapshot.generation != old_lcd && snapshot.frames_sent > 0)
    });
    assert_eq!(lcd.calls.load(Ordering::SeqCst), 2);
    assert_eq!(rgb.calls.load(Ordering::SeqCst), 2);
    assert_eq!(runtime.host.status("b").unwrap().generation, new_rgb);
    assert_eq!(runtime.power.error(), None);
    drain(&mut runtime);
    remove_lcd_assets(runtime, dir);
}

#[test]
fn second_resume_restores_independent_rgb_before_the_old_write_releases() {
    for autonomous in [false, true] {
        assert_second_resume_preserves_independent_rgb(autonomous);
    }
}

fn assert_second_resume_preserves_independent_rgb(autonomous: bool) {
    use std::sync::mpsc::{self, Receiver, SyncSender};

    struct BlockOnce {
        sink: RgbLink,
        armed: Arc<AtomicBool>,
        gate: Option<(SyncSender<()>, Receiver<()>)>,
    }

    impl RgbDriver for BlockOnce {
        fn protocol(&self) -> Driver {
            self.sink.protocol()
        }

        fn leds(&self) -> usize {
            self.sink.leds()
        }

        fn write(&mut self, colors: &[Rgb], cancel: &Cancellation) -> Result<WriteResult, String> {
            if self.armed.swap(false, Ordering::SeqCst)
                && let Some((entered, release)) = self.gate.take()
            {
                entered.send(()).map_err(|e| e.to_string())?;
                release
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|e| e.to_string())?;
                assert!(cancel.cancelled());
                return Err("Injected old write returned after cancellation".into());
            }
            self.sink.write(colors, cancel)
        }
    }

    let mut runtime = runtime();
    if autonomous {
        runtime.enable_autonomous_rgb().unwrap();
    }
    let a = Arc::new(Link::default());
    let b = Arc::new(Link::default());
    let armed = Arc::new(AtomicBool::new(false));
    let (entered, blocked) = mpsc::sync_channel(1);
    let (release, finished) = mpsc::channel();
    let first_gate = Mutex::new(Some((entered, finished)));
    let (source, trigger) = (a.clone(), armed.clone());
    runtime
        .attach_rgb(
            "a",
            vec!["qa:power:held".into()],
            Arc::new(move |_| {
                source.calls.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(BlockOnce {
                    sink: RgbLink(source.clone(), Driver::WledDdp),
                    armed: trigger.clone(),
                    gate: first_gate.lock().unwrap().take(),
                }))
            }),
        )
        .unwrap();
    runtime
        .attach_rgb("b", vec!["qa:power:healthy".into()], factory(&b))
        .unwrap();
    runtime.enable_registered_output_recovery();
    let mut now = 0;
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);
    let first_a = runtime.host.status("a").unwrap().generation;
    let first_b = runtime.host.status("b").unwrap().generation;
    armed.store(true, Ordering::SeqCst);
    let mut has_blocked = false;
    wait(|| {
        tick(&mut runtime, &mut now);
        has_blocked |= blocked.try_recv().is_ok();
        has_blocked
    });
    let before = runtime.host.status("a").unwrap();
    wait(|| {
        tick(&mut runtime, &mut now);
        runtime.host.status("a").unwrap().received >= before.received + 3
    });
    let queued = runtime.host.status("a").unwrap();
    assert!(queued.received > before.received && queued.replaced > before.replaced);
    assert_eq!(queued.submitted, before.submitted);
    let old_a_frames = a.frames.lock().unwrap().len();

    runtime.notify_power(true, now).unwrap();
    runtime.notify_power(false, now).unwrap();
    now += 6_000_000;
    tick(&mut runtime, &mut now);
    assert!(runtime.power.pending() && runtime.refresh.is_none());
    runtime.notify_power(true, now).unwrap();
    runtime.notify_power(false, now).unwrap();
    let second_resume_at = now;
    runtime.set_group(Target::Pc, false).unwrap();
    let old_b_frames = b.frames.lock().unwrap().len();
    now += 7_000_000;
    working(&mut runtime, "b", &mut now);
    let resumed_b = runtime.host.status("b").unwrap().generation;
    assert_ne!(resumed_b, first_b);
    let initial_b = b.frames.lock().unwrap()[old_b_frames].clone();
    assert_eq!(initial_b, vec![Rgb::default()]);

    now = now.max(second_resume_at + 60_000_000);
    tick(&mut runtime, &mut now);

    assert_eq!(runtime.power.suspends, 2);
    assert_eq!(runtime.power.resumes, 2);
    assert!(!runtime.power.pending() && runtime.refresh.is_none());
    assert!(runtime.power.error().is_none());
    assert!(!runtime.host.output_reaped("a"));
    assert_eq!(a.calls.load(Ordering::SeqCst), 1);
    assert_eq!(b.calls.load(Ordering::SeqCst), 2);
    assert_eq!(runtime.host.status("a").unwrap().generation, first_a);
    assert_eq!(runtime.host.status("b").unwrap().generation, resumed_b);
    assert_eq!(a.frames.lock().unwrap().len(), old_a_frames);
    println!(
        "autonomous={autonomous} held_after_second_resume_us={} power_pending=false power_error=false opens_a=1 opens_b=2 queued_received_delta={} queued_replaced_delta={}",
        now - second_resume_at,
        queued.received - before.received,
        queued.replaced - before.replaced
    );

    release.send(()).unwrap();
    wait(|| {
        runtime.host.reap();
        runtime.host.output_reaped("a")
    });
    assert_eq!(
        a.frames.lock().unwrap().len(),
        old_a_frames,
        "old queued frame escaped cancellation"
    );
    working(&mut runtime, "a", &mut now);
    working(&mut runtime, "b", &mut now);
    assert!(!runtime.power.pending() && runtime.power.error().is_none());
    assert_eq!(a.calls.load(Ordering::SeqCst), 2);
    assert_eq!(b.calls.load(Ordering::SeqCst), 2);
    let resumed_a = runtime.host.status("a").unwrap().generation;
    assert_ne!(resumed_a, first_a);
    assert_eq!(runtime.host.status("b").unwrap().generation, resumed_b);
    assert!(!runtime.group_on(Target::Pc));
    for (link, old_frames) in [(&a, old_a_frames), (&b, old_b_frames)] {
        let frames = link.frames.lock().unwrap();
        assert!(!frames[old_frames..].is_empty());
        assert!(
            frames[old_frames..]
                .iter()
                .all(|frame| frame.as_slice() == [Rgb::default()])
        );
    }
    println!(
        "after_release old_queue_dropped=true resume_completed=true a_generation={first_a}->{resumed_a} b_generation={first_b}->{resumed_b} first_frames_match_current_off=true"
    );
    drain(&mut runtime);
}
