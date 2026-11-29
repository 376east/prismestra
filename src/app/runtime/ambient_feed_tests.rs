//! Actual capture→bounded slot→autonomous Host→memory RGB output; no UI ticks/native I/O.
use super::*;
use std::sync::atomic::{AtomicBool, AtomicU8};
#[derive(Default)]
struct Trace(Mutex<Vec<Rgb>>);
struct Sink(Arc<Trace>);
impl RgbDriver for Sink {
    fn protocol(&self) -> Driver {
        Driver::SkydimoSerial {
            model: "SK0410".into(),
        }
    }
    fn leds(&self) -> usize {
        150
    }
    fn write(&mut self, c: &[Rgb], _: &Cancellation) -> Result<WriteResult, String> {
        let mut v = self.0.0.lock().unwrap();
        if v.len() < 1024 {
            v.push(c[0]);
        }
        Ok(WriteResult::Submitted)
    }
}
fn red(c: &Rgb) -> bool {
    c.r > 0 && c.g == 0 && c.b == 0
}
fn green(c: &Rgb) -> bool {
    c.g > 0 && c.r == 0 && c.b == 0
}
fn blue(c: &Rgb) -> bool {
    c.b > 0 && c.r == 0 && c.g == 0
}
fn image(color: Rgb, crop: Option<Rect>, at: u64) -> Frame {
    Frame {
        image: Arc::new(Image::new(1, 1, vec![color]).unwrap()),
        observed_ms: at,
        new_pixels: true,
        backend: Backend::Dxgi,
        manual_crop: crop,
    }
}
fn runtime(stand: &mut Stand, ttl: u64) -> (Guard, Arc<Trace>) {
    stand.document.ambient.sources[0].rate_hz = 49;
    stand.document.ambient.sources[0].stale_after_ms = ttl;
    stand
        .document
        .lighting
        .setup
        .devices
        .iter_mut()
        .find(|d| d.id == "ambient")
        .unwrap()
        .rate_hz = 49;
    let mut runtime = stand.runtime(false);
    runtime.enable_autonomous_rgb().unwrap();
    let trace = Arc::new(Trace::default());
    let sink = trace.clone();
    runtime
        .attach_rgb(
            "ambient",
            vec![],
            Arc::new(move |_| Ok(Box::new(Sink(sink.clone())))),
        )
        .unwrap();
    (runtime, trace)
}
struct Variable(Arc<AtomicU8>, Arc<AtomicUsize>);
impl ambient::Provider for Variable {
    fn poll(&mut self, _: &str, crop: Option<Rect>, at: u64) -> Result<Option<Frame>, String> {
        self.1.fetch_add(1, Ordering::SeqCst);
        let color = if self.0.load(Ordering::SeqCst) == 0 {
            Rgb::new(255, 0, 0)
        } else {
            Rgb::new(0, 255, 0)
        };
        Ok(Some(image(color, crop, at)))
    }
}
#[test]
fn capture_and_color_changes_continue_without_any_runtime_or_window_ticks() {
    let mut stand = Stand::new();
    let (mut runtime, trace) = runtime(&mut stand, 500);
    let value = Arc::new(AtomicU8::new(0));
    let polls = Arc::new(AtomicUsize::new(0));
    let (v, p) = (value.clone(), polls.clone());
    runtime
        .attach_capture(Arc::new(move |_| {
            Ok(Box::new(Variable(v.clone(), p.clone())))
        }))
        .unwrap();
    let generation = runtime.capture_status().unwrap().generation;
    assert_eq!(runtime.host.external_feed_generation(), Some(generation));
    wait(|| trace.0.lock().unwrap().iter().any(red));
    value.store(1, Ordering::SeqCst);
    wait(|| trace.0.lock().unwrap().iter().any(green));
    runtime.set_group(Target::Pc, false).unwrap();
    wait(|| trace.0.lock().unwrap().last() == Some(&Rgb::default()));
    assert!(
        runtime
            .capture_status()
            .unwrap()
            .frames
            .values()
            .all(|frame| frame.iter().all(|c| *c == Rgb::default()))
    );
    std::thread::sleep(Duration::from_millis(30));
    let paused = polls.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(polls.load(Ordering::SeqCst), paused);
    runtime.set_group(Target::Pc, true).unwrap();
    wait(|| trace.0.lock().unwrap().last().is_some_and(green));
    runtime.stop();
    wait(|| runtime.drained());
    let end = trace.0.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(trace.0.lock().unwrap().len(), end);
}
#[test]
fn wled_rebind_keeps_other_rgb_capture_and_sensor_workers_live() {
    struct Held {
        driver: RgbDriverFake,
        gate: Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>,
    }
    impl RgbDriver for Held {
        fn protocol(&self) -> Driver {
            self.driver.protocol()
        }
        fn leds(&self) -> usize {
            self.driver.leds()
        }
        fn write(&mut self, colors: &[Rgb], cancel: &Cancellation) -> Result<WriteResult, String> {
            if let Some((entered, release)) = self.gate.take() {
                entered.send(()).map_err(|e| e.to_string())?;
                release
                    .recv_timeout(Duration::from_secs(3))
                    .map_err(|e| e.to_string())?;
            }
            self.driver.write(colors, cancel)
        }
    }

    for cancelling in [false, true] {
        let mut stand = Stand::new();
        for device in &mut stand.document.lighting.setup.devices[..2] {
            device.driver = Driver::WledDdp;
        }
        stand.document.temperatures.sources.push(sensors::Source {
            key: "gpu".into(),
            value: sensors::Value::Sensor {
                input: "gpu-slot".into(),
            },
        });
        let (mut runtime, ambient_frames) = runtime(&mut stand, 500);
        let (entered, waiting) = std::sync::mpsc::channel();
        let (release, gate) = std::sync::mpsc::channel();
        let gate = Mutex::new(Some((entered, gate)));
        runtime
            .attach_rgb(
                "body",
                vec!["stand:wled-old".into()],
                Arc::new(move |_| {
                    Ok(Box::new(Held {
                        driver: RgbDriverFake {
                            protocol: Driver::WledDdp,
                            leds: 8,
                            record: Arc::new(Record::default()),
                        },
                        gate: gate.lock().unwrap().take(),
                    }))
                }),
            )
            .unwrap();
        let neighbor_opens = Arc::new(AtomicUsize::new(0));
        runtime
            .attach_rgb(
                "door",
                vec![],
                rgb_factory(
                    &stand.document,
                    "door",
                    Arc::new(Record::default()),
                    neighbor_opens.clone(),
                ),
            )
            .unwrap();
        let value = Arc::new(AtomicU8::new(0));
        let input = value.clone();
        let capture_opens = Arc::new(AtomicUsize::new(0));
        let opens = capture_opens.clone();
        let polls = Arc::new(AtomicUsize::new(0));
        runtime
            .attach_capture(Arc::new(move |_| {
                opens.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(Variable(input.clone(), polls.clone())))
            }))
            .unwrap();
        let sensor_opens = Arc::new(AtomicUsize::new(0));
        runtime
            .attach_sensor(
                "gpu-slot",
                vec![],
                gpu_factory(
                    Arc::new(std::sync::atomic::AtomicI32::new(42)),
                    sensor_opens.clone(),
                ),
            )
            .unwrap();
        waiting.recv_timeout(Duration::from_secs(3)).unwrap();
        wait(|| {
            ambient_frames.0.lock().unwrap().iter().any(red)
                && runtime.host.status("door").unwrap().submitted > 0
                && runtime.sensor_status("gpu-slot").unwrap().reading.is_some()
        });
        let before = runtime.host.status("door").unwrap();
        let ambient_generation = runtime.host.status("ambient").unwrap().generation;
        let capture_generation = runtime.capture_status().unwrap().generation;
        let sensor_generation = runtime.sensor_status("gpu-slot").unwrap().generation;
        let rebound_opens = Arc::new(AtomicUsize::new(0));
        let mut plan = runtime.output_plan();
        let (_, keys, factory) = plan.rgb.iter_mut().find(|(id, _, _)| id == "body").unwrap();
        *keys = vec!["stand:wled-new".into()];
        *factory = rgb_factory(
            &stand.document,
            "body",
            Arc::new(Record::default()),
            rebound_opens.clone(),
        );
        let revision = runtime
            .request_outputs_for(stand.document.clone(), plan)
            .unwrap();
        if cancelling {
            runtime.cancel_configuration().unwrap();
        }
        value.store(1, Ordering::SeqCst);
        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            runtime.host.status("door").unwrap().submitted > before.submitted
                && ambient_frames.0.lock().unwrap().iter().any(green)
        });
        assert!(runtime.pending_configuration());
        assert_eq!(rebound_opens.load(Ordering::SeqCst), 0);

        release.send(()).unwrap();
        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            !runtime.pending_configuration() && runtime.host.status("body").unwrap().submitted > 0
        });
        assert_eq!(
            runtime.output_revision(),
            if cancelling { 0 } else { revision }
        );
        assert_eq!(
            rebound_opens.load(Ordering::SeqCst),
            usize::from(!cancelling)
        );
        assert_eq!(
            runtime.host.status("door").unwrap().generation,
            before.generation
        );
        assert_eq!(
            runtime.host.status("ambient").unwrap().generation,
            ambient_generation
        );
        assert_eq!(
            runtime.host.external_feed_generation(),
            Some(capture_generation)
        );
        assert_eq!(
            runtime.sensor_status("gpu-slot").unwrap().generation,
            sensor_generation
        );
        for count in [neighbor_opens, capture_opens, sensor_opens] {
            assert_eq!(count.load(Ordering::SeqCst), 1);
        }
    }
}

struct Blocked {
    calls: usize,
    gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
    entered: Arc<AtomicBool>,
    green: Arc<AtomicBool>,
    polls: Arc<AtomicUsize>,
}
impl ambient::Provider for Blocked {
    fn poll(&mut self, _: &str, crop: Option<Rect>, at: u64) -> Result<Option<Frame>, String> {
        self.calls += 1;
        self.polls.fetch_add(1, Ordering::SeqCst);
        if self.calls == 1 {
            return Ok(Some(image(Rgb::new(255, 0, 0), crop, at)));
        }
        if self.calls == 2 {
            self.entered.store(true, Ordering::SeqCst);
            let (lock, wake) = &*self.gate;
            let (open, timed) = wake
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(2), |open| !*open)
                .unwrap();
            if !*open && timed.timed_out() {
                return Err("Own capture gate timed out".into());
            }
            return Ok(Some(image(Rgb::new(0, 0, 255), crop, at)));
        }
        if self.green.load(Ordering::SeqCst) {
            Ok(Some(image(Rgb::new(0, 255, 0), crop, at)))
        } else {
            Ok(None)
        }
    }
}
fn attach_blocked(
    runtime: &mut Runtime,
    gate: &ConfigurationGate,
    entered: Arc<AtomicBool>,
    allow: Arc<AtomicBool>,
    polls: Arc<AtomicUsize>,
) {
    let gate = gate.0.clone();
    runtime
        .attach_capture(Arc::new(move |_| {
            Ok(Box::new(Blocked {
                calls: 0,
                gate: gate.clone(),
                entered: entered.clone(),
                green: allow.clone(),
                polls: polls.clone(),
            }))
        }))
        .unwrap();
}
#[test]
fn monitor_binding_and_route_edits_preserve_the_appropriate_owners() {
    struct HeldMonitor {
        trace: Arc<Trace>,
        gate: Option<Arc<(Mutex<bool>, std::sync::Condvar)>>,
        entered: Arc<AtomicBool>,
    }
    impl RgbDriver for HeldMonitor {
        fn protocol(&self) -> Driver {
            Sink(self.trace.clone()).protocol()
        }
        fn leds(&self) -> usize {
            150
        }
        fn write(&mut self, colors: &[Rgb], cancel: &Cancellation) -> Result<WriteResult, String> {
            if red(&colors[0])
                && let Some(gate) = self.gate.take()
            {
                let (lock, wake) = &*gate;
                self.entered.store(true, Ordering::SeqCst);
                let (_open, timed) = wake
                    .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(2), |open| !*open)
                    .unwrap();
                if timed.timed_out() {
                    return Err("Monitor RGB drain gate timed out".into());
                }
                return Ok(WriteResult::Deferred(Duration::from_millis(20)));
            }
            Sink(self.trace.clone()).write(colors, cancel)
        }
    }

    struct SourceColors {
        late_poll: Arc<AtomicBool>,
        entered: Arc<AtomicBool>,
        gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
        neighbor_green: Arc<AtomicBool>,
    }
    impl ambient::Provider for SourceColors {
        fn poll(
            &mut self,
            source: &str,
            crop: Option<Rect>,
            at: u64,
        ) -> Result<Option<Frame>, String> {
            let color = match source {
                "screen" if self.late_poll.swap(false, Ordering::SeqCst) => {
                    let (lock, wake) = &*self.gate;
                    self.entered.store(true, Ordering::SeqCst);
                    let (_open, timed) = wake
                        .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(2), |open| {
                            !*open
                        })
                        .unwrap();
                    if timed.timed_out() {
                        return Err("Old monitor poll gate timed out".into());
                    }
                    Rgb::new(0, 0, 255)
                }
                "other" => Rgb::new(0, 255, 0),
                "neighbor-screen" if self.neighbor_green.load(Ordering::SeqCst) => {
                    Rgb::new(0, 255, 0)
                }
                _ => Rgb::new(255, 0, 0),
            };
            Ok(Some(image(color, crop, at)))
        }
    }

    for (route_edit, fault, cancel) in [
        (false, false, false),
        (false, false, true),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        let mut stand = Stand::new();
        stand.document.lighting.scene.colors = vec![0xff00ff; 5];
        stand.document.lighting.setup.devices[0].driver = Driver::WledDdp;
        stand
            .document
            .lighting
            .groups
            .pc
            .retain(|id| id != "ambient");
        stand.document.lighting.groups.door.push("ambient".into());
        let mut other = stand.document.ambient.sources[0].clone();
        other.key = "other".into();
        stand.document.ambient.sources.push(other.clone());
        if route_edit {
            let mut neighbor = stand.document.lighting.setup.devices[2].clone();
            neighbor.id = "neighbor".into();
            let mut route = stand.document.ambient.routes[0].clone();
            route.device.clone_from(&neighbor.id);
            other.key = "neighbor-screen".into();
            route.source.clone_from(&other.key);
            stand.document.lighting.groups.pc.push(neighbor.id.clone());
            stand.document.lighting.setup.devices.push(neighbor);
            stand.document.ambient.routes.push(route);
            stand.document.ambient.sources.push(other);
        }
        stand.document.temperatures.sources.push(sensors::Source {
            key: "gpu".into(),
            value: sensors::Value::Sensor {
                input: "gpu-slot".into(),
            },
        });
        let mut runtime = stand.runtime(true);
        runtime.set_group(Target::Door, true).unwrap();
        runtime.enable_autonomous_rgb().unwrap();
        runtime
            .attach_lcd("lcd", vec![], stand.lcd_factory())
            .unwrap();
        let lcd_generation = runtime.lcd_status("lcd").unwrap().generation;
        let capture_gate = ConfigurationGate::new();
        let monitor_gate = ConfigurationGate::new();
        let capture_entered = Arc::new(AtomicBool::new(false));
        let monitor_entered = Arc::new(AtomicBool::new(false));
        let trace = Arc::new(Trace::default());
        let neighbor_frames = Arc::new(Trace::default());
        let neighbor_has = |is_color: fn(&Rgb) -> bool| {
            neighbor_frames
                .0
                .lock()
                .unwrap()
                .last()
                .is_some_and(is_color)
        };
        let neighbor_green = Arc::new(AtomicBool::new(false));
        let late_poll = Arc::new(AtomicBool::new(false));
        if route_edit {
            let neighbor_trace = neighbor_frames.clone();
            runtime
                .attach_rgb(
                    "neighbor",
                    vec![],
                    Arc::new(move |_| Ok(Box::new(Sink(neighbor_trace.clone())))),
                )
                .unwrap();
        }

        let source_gate = capture_gate.0.clone();
        let source_entered = capture_entered.clone();
        let old_opens = Arc::new(AtomicUsize::new(0));
        let opens = old_opens.clone();
        let trigger = late_poll.clone();
        let green_neighbor = neighbor_green.clone();
        runtime
            .attach_capture(Arc::new(move |_| {
                let polls = Arc::new(AtomicUsize::new(0));
                let attempt = opens.fetch_add(1, Ordering::SeqCst);
                if route_edit || attempt > 0 {
                    Ok(Box::new(SourceColors {
                        late_poll: trigger.clone(),
                        entered: source_entered.clone(),
                        gate: source_gate.clone(),
                        neighbor_green: green_neighbor.clone(),
                    }))
                } else {
                    Ok(Box::new(Blocked {
                        calls: 0,
                        gate: source_gate.clone(),
                        entered: source_entered.clone(),
                        green: Arc::new(AtomicBool::new(false)),
                        polls,
                    }))
                }
            }))
            .unwrap();

        let output_gate = Mutex::new(Some(monitor_gate.0.clone()));
        let output_entered = monitor_entered.clone();
        let output_trace = trace.clone();
        let monitor_opens = Arc::new(AtomicUsize::new(0));
        let opens = monitor_opens.clone();
        runtime
            .attach_rgb(
                "ambient",
                vec![],
                Arc::new(move |_| {
                    opens.fetch_add(1, Ordering::SeqCst);
                    Ok(Box::new(HeldMonitor {
                        trace: output_trace.clone(),
                        gate: output_gate.lock().unwrap().take(),
                        entered: output_entered.clone(),
                    }))
                }),
            )
            .unwrap();
        let wled_opens = Arc::new(AtomicUsize::new(0));
        runtime
            .attach_rgb(
                "body",
                vec![],
                rgb_factory(
                    &stand.document,
                    "body",
                    Arc::new(Record::default()),
                    wled_opens.clone(),
                ),
            )
            .unwrap();
        let sensor_opens = Arc::new(AtomicUsize::new(0));
        runtime
            .attach_sensor(
                "gpu-slot",
                vec![],
                gpu_factory(
                    Arc::new(std::sync::atomic::AtomicI32::new(42)),
                    sensor_opens.clone(),
                ),
            )
            .unwrap();

        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            (if route_edit {
                neighbor_has(red)
            } else {
                capture_entered.load(Ordering::SeqCst)
            }) && monitor_entered.load(Ordering::SeqCst)
                && runtime.host.status("body").unwrap().submitted > 0
                && runtime.sensor_status("gpu-slot").unwrap().reading.is_some()
                && runtime.lcd_status("lcd").unwrap().frames_sent > 0
        });
        neighbor_frames.0.lock().unwrap().clear();
        let wled = runtime.host.status("body").unwrap();
        let monitor_generation = runtime.host.status("ambient").unwrap().generation;
        let neighbor_generation = runtime
            .host
            .status("neighbor")
            .map(|status| status.generation);
        let sensor_generation = runtime.sensor_status("gpu-slot").unwrap().generation;
        let capture_generation = runtime.capture_status().unwrap().generation;
        let candidate_opens = Arc::new(AtomicUsize::new(0));
        let opens = candidate_opens.clone();
        let original = runtime.document().clone();
        let mut edited = original.clone();
        let applying_route = route_edit && !cancel;
        let blocked_journal = stand.root.join("blocked-journal");
        let revision = if route_edit {
            let route = &mut edited.ambient.routes[0];
            route.source = "other".into();
            route.processing.correction.gamma = 1.8;
            route.zone.width = 75;
            route.zone.height = 2;
            if fault {
                fs::create_dir(&blocked_journal).unwrap();
                runtime
                    .request_document_at(edited.clone(), blocked_journal.clone())
                    .unwrap();
            } else {
                runtime.request_document(edited.clone()).unwrap();
            }
            0
        } else {
            let mut plan = runtime.output_plan();
            plan.capture = Some(Arc::new(move |_| {
                opens.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(Variable(
                    Arc::new(AtomicU8::new(1)),
                    Arc::new(AtomicUsize::new(0)),
                )))
            }));
            runtime.request_outputs(plan).unwrap()
        };
        if route_edit {
            assert_eq!(
                runtime.host.external_feed_generation(),
                Some(capture_generation)
            );
            neighbor_green.store(true, Ordering::SeqCst);
        } else {
            assert_eq!(runtime.host.external_feed_generation(), None);
            assert!(runtime.capture_status().unwrap().frames.is_empty());
            if cancel {
                runtime.cancel_configuration().unwrap();
                monitor_gate.open();
            } else {
                capture_gate.open();
            }
        }
        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            let released = if route_edit {
                neighbor_has(green)
            } else if cancel {
                runtime.host.output_reaped("ambient")
            } else {
                runtime.capture.as_ref().unwrap().is_reaped()
            };
            released && runtime.host.status("body").unwrap().submitted > wled.submitted
        });
        assert!(runtime.pending_configuration());
        assert_eq!(monitor_opens.load(Ordering::SeqCst), 1);
        assert_eq!(old_opens.load(Ordering::SeqCst), 1);
        assert_eq!(candidate_opens.load(Ordering::SeqCst), 0);

        if applying_route && !fault {
            late_poll.store(true, Ordering::SeqCst);
            wait(|| capture_entered.load(Ordering::SeqCst));
        }
        if !route_edit {
            capture_gate.open();
        }
        monitor_gate.open();
        if fault {
            wait(|| runtime.tick(now(), wall()).is_err());
            assert!(runtime.configuration_error().is_some());
            assert_eq!(runtime.document(), &original);
            assert_eq!(runtime.output_revision(), 0);
            assert_eq!(
                runtime.host.external_feed_generation(),
                Some(capture_generation)
            );
            assert_eq!(old_opens.load(Ordering::SeqCst), 1);
            neighbor_green.store(false, Ordering::SeqCst);
            wait(|| {
                runtime.tick(now(), wall()).unwrap();
                neighbor_has(red)
            });
            if cancel {
                runtime.cancel_configuration().unwrap();
            } else {
                runtime.set_group(Target::Door, false).unwrap();
                fs::remove_dir(&blocked_journal).unwrap();
                runtime.retry_configuration().unwrap();
                wait(|| {
                    runtime.tick(now(), wall()).unwrap();
                    !runtime.pending_configuration()
                        && trace.0.lock().unwrap().last() == Some(&Rgb::default())
                });
                assert!(!runtime.group_on(Target::Door));
                runtime.set_group(Target::Door, true).unwrap();
            }
        }
        if applying_route && !fault {
            wait(|| {
                runtime.tick(now(), wall()).unwrap();
                !runtime.pending_configuration()
                    && runtime.host.status("ambient").is_some_and(|status| {
                        status.generation != monitor_generation && status.submitted > 0
                    })
            });
            assert_eq!(runtime.document(), &edited);
            assert!(!trace.0.lock().unwrap().iter().any(|c| red(c) || green(c)));
            assert!(neighbor_has(green));
            capture_gate.open();
        }
        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            let expected = if cancel { red } else { green };
            !runtime.pending_configuration() && trace.0.lock().unwrap().iter().any(expected)
        });
        assert!(!trace.0.lock().unwrap().iter().any(blue));
        if !cancel {
            assert!(!trace.0.lock().unwrap().iter().any(red));
        }
        assert_eq!(runtime.output_revision(), if cancel { 0 } else { revision });
        assert_eq!(
            runtime.document(),
            if applying_route { &edited } else { &original }
        );
        assert_eq!(
            candidate_opens.load(Ordering::SeqCst),
            usize::from(!cancel && !route_edit),
        );
        assert_eq!(
            old_opens.load(Ordering::SeqCst),
            1 + usize::from(cancel && !route_edit),
        );
        assert_eq!(monitor_opens.load(Ordering::SeqCst), 2);
        assert_eq!(wled_opens.load(Ordering::SeqCst), 1);
        assert_eq!(sensor_opens.load(Ordering::SeqCst), 1);
        assert_ne!(
            runtime.host.status("ambient").unwrap().generation,
            monitor_generation
        );
        assert_eq!(
            runtime.host.status("body").unwrap().generation,
            wled.generation
        );
        assert_eq!(
            runtime.sensor_status("gpu-slot").unwrap().generation,
            sensor_generation
        );
        assert_eq!(
            runtime.lcd_status("lcd").unwrap().generation,
            lcd_generation
        );
        let capture = runtime.capture_status().unwrap().generation;
        if route_edit {
            assert_eq!(capture, capture_generation);
            assert_eq!(
                runtime
                    .host
                    .status("neighbor")
                    .map(|status| status.generation),
                neighbor_generation
            );
            neighbor_green.store(fault, Ordering::SeqCst);
            wait(|| {
                runtime.tick(now(), wall()).unwrap();
                let expected = if fault { green } else { red };
                neighbor_has(expected)
            });
            assert!(
                neighbor_frames
                    .0
                    .lock()
                    .unwrap()
                    .iter()
                    .all(|color| red(color) || green(color))
            );
        } else {
            assert_ne!(capture, capture_generation);
        }
        assert_eq!(runtime.host.external_feed_generation(), Some(capture));

        if applying_route {
            let mut changed_perimeter = runtime.document().clone();
            changed_perimeter.ambient.routes[0].zone.reverse = true;
            let monitor_generation = runtime.host.status("ambient").unwrap().generation;
            runtime.request_document(changed_perimeter.clone()).unwrap();
            wait(|| {
                runtime.tick(now(), wall()).unwrap();
                !runtime.pending_configuration()
                    && runtime.host.status("ambient").unwrap().submitted > 0
            });
            assert_eq!(runtime.document(), &changed_perimeter);
            assert_ne!(
                runtime.host.status("ambient").unwrap().generation,
                monitor_generation
            );
            assert_eq!(
                runtime.host.status("body").unwrap().generation,
                wled.generation
            );
            assert_eq!(
                runtime.lcd_status("lcd").unwrap().generation,
                lcd_generation
            );
            assert_eq!(
                runtime.sensor_status("gpu-slot").unwrap().generation,
                sensor_generation
            );
        }
    }
}

#[test]
fn applying_ambient_output_rate_keeps_neighbor_live_and_uses_the_new_cadence() {
    use crate::ui::{Page, editor::Editor};

    for switch_source in [false, true] {
        let mut stand = Stand::new();
        stand.document.ambient.sources[0].stale_after_ms = 30_000;
        let mut alternate = stand.document.ambient.sources[0].clone();
        alternate.key = "alternate".into();
        stand.document.ambient.sources.push(alternate);
        let journal = stand.root.join("journal.json");
        let mut runtime = stand.runtime(true);
        let monitor_frames = Arc::new(Record::default());
        let monitor_opens = Arc::new(AtomicUsize::new(0));
        let body_opens = Arc::new(AtomicUsize::new(0));
        for (id, frames, opens) in [
            ("ambient", monitor_frames.clone(), monitor_opens.clone()),
            ("body", Arc::new(Record::default()), body_opens.clone()),
        ] {
            runtime
                .attach_rgb(
                    id,
                    vec![format!("stand:{id}")],
                    rgb_factory(&stand.document, id, frames, opens),
                )
                .unwrap();
        }
        let input = Arc::new(AtomicU8::new(0));
        let capture_input = input.clone();
        runtime
            .attach_capture(Arc::new(move |_| {
                Ok(Box::new(Variable(
                    capture_input.clone(),
                    Arc::new(AtomicUsize::new(0)),
                )))
            }))
            .unwrap();
        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            monitor_frames.last().is_some_and(|frame| red(&frame[0]))
                && runtime.host.status("body").unwrap().submitted > 0
        });
        let body = runtime.host.status("body").unwrap();
        let capture_generation = runtime.capture_status().unwrap().generation;
        let mut editor = Editor {
            document: stand.document.clone(),
            page: Page::Ambient,
            index: 0,
        };
        editor.set("output_rate", "1").unwrap();
        if switch_source {
            editor.set("source", "alternate").unwrap();
        }
        let edited = editor.merged(runtime.document()).unwrap();
        let mut moved_canvas = edited.clone();
        moved_canvas.lighting.setup.canvas.width += 1;
        moved_canvas.validate().unwrap();
        assert!(!runtime.can_live_edit_ambient_routes(&moved_canvas));
        let mut moved_transport = edited.clone();
        moved_transport.lighting.setup.devices[2].driver = Driver::WledDdp;
        moved_transport.validate().unwrap();
        assert!(!runtime.can_live_edit_ambient_routes(&moved_transport));

        input.store(1, Ordering::SeqCst);
        runtime
            .request_document_at(edited.clone(), journal)
            .unwrap();
        // Hold the manual RGB clock during the asynchronous commit. Capture
        // observations remain fresh at this fixed time and through the next second.
        let first_tick = now() + 5_000_000;
        wait(|| {
            runtime.tick(first_tick, wall()).unwrap();
            !runtime.pending_configuration()
                && runtime.host.status("ambient").unwrap().submitted > 0
                && monitor_frames.last().is_some_and(|frame| green(&frame[0]))
                && runtime.capture_status().unwrap().source_status
                    [if switch_source { "alternate" } else { "screen" }]
                .observed_ms
                .is_some()
        });
        assert_eq!(runtime.document(), &edited);
        assert_eq!(
            runtime.host.status("body").unwrap().generation,
            body.generation
        );
        assert_eq!(body_opens.load(Ordering::SeqCst), 1);
        assert_eq!(monitor_opens.load(Ordering::SeqCst), 2);
        assert_eq!(
            runtime.capture_status().unwrap().generation,
            capture_generation
        );

        let received = runtime.host.status("ambient").unwrap().received;
        runtime.tick(first_tick + 999_999, wall()).unwrap();
        assert_eq!(runtime.host.status("ambient").unwrap().received, received);
        runtime.tick(first_tick + 1_000_000, wall()).unwrap();
        assert_eq!(
            runtime.host.status("ambient").unwrap().received,
            received + 1
        );
        wait(|| runtime.host.status("body").unwrap().submitted > body.submitted);
    }
}

#[test]
fn adding_removing_and_reenabling_ambient_keeps_unrelated_outputs_live() {
    use crate::ui::{Page, editor::Editor};

    let mut stand = Stand::new();
    stand.document.lighting.scene.colors = vec![0xff00ff; 5];
    stand.document.lighting.setup.devices[0].driver = Driver::WledDdp;
    stand.document.temperatures.sources.push(sensors::Source {
        key: "gpu".into(),
        value: sensors::Value::Sensor {
            input: "gpu-slot".into(),
        },
    });
    let mut neighbor = stand.document.lighting.setup.devices[2].clone();
    neighbor.id = "neighbor".into();
    let mut route = stand.document.ambient.routes[0].clone();
    route.device.clone_from(&neighbor.id);
    stand.document.lighting.groups.pc.push(neighbor.id.clone());
    stand.document.lighting.setup.devices.push(neighbor.clone());
    stand.document.ambient.routes.push(route);
    neighbor.id = "inactive".into();
    neighbor.enabled = false;
    stand.document =
        crate::app::device_setup::add(&stand.document, neighbor.clone(), Target::Pc, None).unwrap();
    neighbor.id = "legacy".into();
    stand.document =
        crate::app::device_setup::add(&stand.document, neighbor, Target::Pc, None).unwrap();
    let mut legacy_route = stand.document.ambient.routes[0].clone();
    legacy_route.device = "legacy".into();
    stand.document.ambient.routes.push(legacy_route);

    let mut runtime = stand.runtime(true);
    runtime.enable_autonomous_rgb().unwrap();
    let [body, monitor, neighbor_frames] = [(); 3].map(|_| Arc::new(Record::default()));
    let [body_opens, monitor_opens, neighbor_opens] =
        [(); 3].map(|_| Arc::new(AtomicUsize::new(0)));
    for (id, frames, opens) in [
        ("body", body, body_opens.clone()),
        ("ambient", monitor.clone(), monitor_opens.clone()),
        ("neighbor", neighbor_frames.clone(), neighbor_opens.clone()),
    ] {
        runtime
            .attach_rgb(
                id,
                vec![format!("stand:{id}")],
                rgb_factory(&stand.document, id, frames, opens),
            )
            .unwrap();
    }
    runtime
        .attach_lcd("lcd", vec![], stand.lcd_factory())
        .unwrap();
    let sensor_opens = Arc::new(AtomicUsize::new(0));
    runtime
        .attach_sensor(
            "gpu-slot",
            vec![],
            gpu_factory(
                Arc::new(std::sync::atomic::AtomicI32::new(42)),
                sensor_opens.clone(),
            ),
        )
        .unwrap();

    let value = Arc::new(AtomicU8::new(0));
    let source = value.clone();
    let capture_opens = Arc::new(AtomicUsize::new(0));
    let opens = capture_opens.clone();
    runtime
        .attach_capture(Arc::new(move |_| {
            opens.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Variable(
                source.clone(),
                Arc::new(AtomicUsize::new(0)),
            )))
        }))
        .unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        monitor.last().is_some_and(|c| red(&c[0]))
            && neighbor_frames.last().is_some_and(|c| red(&c[0]))
            && runtime.host.status("body").unwrap().submitted > 0
            && runtime.lcd_status("lcd").unwrap().frames_sent > 0
            && runtime.sensor_status("gpu-slot").unwrap().reading.is_some()
    });
    let body_generation = runtime.host.status("body").unwrap().generation;
    let neighbor_generation = runtime.host.status("neighbor").unwrap().generation;
    let lcd_generation = runtime.lcd_status("lcd").unwrap().generation;
    let sensor_generation = runtime.sensor_status("gpu-slot").unwrap().generation;
    let monitor_generation = runtime.host.status("ambient").unwrap().generation;
    let capture_generation = runtime.capture_status().unwrap().generation;

    let mut editor = Editor {
        document: runtime.document().clone(),
        page: Page::Ambient,
        index: 0,
    };
    editor.add_ambient_route("inactive", None).unwrap();
    let added = editor.document.clone();
    runtime.request_document(added.clone()).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration()
    });
    assert_eq!(runtime.document(), &added);
    assert_eq!(
        runtime.host.external_feed_generation(),
        Some(capture_generation)
    );
    assert_eq!(
        runtime.host.status("ambient").unwrap().generation,
        monitor_generation
    );

    let attached = runtime.output_plan();
    editor.index = 0;
    editor.remove_ambient_route().unwrap();
    let removed = editor.document.clone();
    runtime.request_document(removed.clone()).unwrap();
    runtime.cancel_configuration().unwrap();
    value.store(1, Ordering::SeqCst);
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration()
            && monitor.last().is_some_and(|c| green(&c[0]))
            && neighbor_frames.last().is_some_and(|c| green(&c[0]))
    });
    assert_eq!(runtime.document(), &added);
    assert_eq!(runtime.output_revision(), 0);

    let cancelled_generation = runtime.host.status("ambient").unwrap().generation;
    assert_ne!(cancelled_generation, monitor_generation);
    let cancelled_capture = runtime.capture_status().unwrap().generation;
    assert_eq!(cancelled_capture, capture_generation);
    runtime.request_document(removed.clone()).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration()
    });
    assert_eq!(runtime.document(), &removed);
    assert_eq!(runtime.output_revision(), 0);
    assert!(runtime.host.status("ambient").is_none());
    assert_eq!(
        runtime.capture_status().unwrap().generation,
        cancelled_capture
    );
    assert_eq!(monitor_opens.load(Ordering::SeqCst), 2);
    assert_eq!(neighbor_opens.load(Ordering::SeqCst), 1);

    monitor.0.lock().unwrap().clear();
    editor.add_ambient_route("ambient", Some("screen")).unwrap();
    editor.set("enabled", "true").unwrap();
    let reenabled = editor.document;
    let revision = runtime
        .request_outputs_for(reenabled.clone(), attached)
        .unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration() && monitor.last().is_some_and(|c| green(&c[0]))
    });
    assert_eq!(runtime.document(), &reenabled);
    assert_eq!(runtime.output_revision(), revision);
    let reenabled_generation = runtime.host.status("ambient").unwrap().generation;
    assert_ne!(reenabled_generation, cancelled_generation);
    assert_eq!(monitor_opens.load(Ordering::SeqCst), 3);
    assert_eq!(capture_opens.load(Ordering::SeqCst), 1);
    assert_eq!(
        runtime.host.external_feed_generation(),
        Some(capture_generation)
    );
    assert_eq!(
        runtime.host.status("neighbor").unwrap().generation,
        neighbor_generation
    );
    assert_eq!(neighbor_opens.load(Ordering::SeqCst), 1);

    let mut rebound = runtime.output_plan();
    rebound.capture = Some(Arc::new(move |_| {
        Ok(Box::new(Variable(
            Arc::new(AtomicU8::new(0)),
            Arc::new(AtomicUsize::new(0)),
        )))
    }));
    runtime.request_outputs(rebound).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration()
            && monitor.last().is_some_and(|c| red(&c[0]))
            && neighbor_frames.last().is_some_and(|c| red(&c[0]))
    });
    assert_ne!(
        runtime.host.status("ambient").unwrap().generation,
        reenabled_generation
    );
    assert_ne!(
        runtime.host.status("neighbor").unwrap().generation,
        neighbor_generation
    );
    assert_eq!(monitor_opens.load(Ordering::SeqCst), 4);
    assert_eq!(neighbor_opens.load(Ordering::SeqCst), 2);
    let rebound_monitor = runtime.host.status("ambient").unwrap().generation;
    let rebound_neighbor = runtime.host.status("neighbor").unwrap().generation;
    let rebound_capture = runtime.capture_status().unwrap().generation;

    let mut editor = Editor {
        index: reenabled
            .ambient
            .routes
            .iter()
            .position(|route| route.device == "legacy")
            .unwrap(),
        document: reenabled.clone(),
        page: Page::Ambient,
    };
    editor.set("enabled", "true").unwrap();
    assert_eq!(editor.document.ambient, reenabled.ambient);
    let mut plan = runtime.output_plan();
    let legacy_frames = Arc::new(Record::default());
    plan.rgb.push((
        "legacy".into(),
        vec!["stand:legacy".into()],
        rgb_factory(
            &editor.document,
            "legacy",
            legacy_frames.clone(),
            Arc::new(AtomicUsize::new(0)),
        ),
    ));
    runtime.request_outputs_for(editor.document, plan).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration() && legacy_frames.last().is_some_and(|c| red(&c[0]))
    });
    assert_eq!(
        runtime.host.status("ambient").unwrap().generation,
        rebound_monitor
    );
    assert_eq!(
        runtime.host.status("neighbor").unwrap().generation,
        rebound_neighbor
    );
    assert_eq!(
        runtime.host.external_feed_generation(),
        Some(rebound_capture)
    );
    assert_eq!(
        runtime.host.status("body").unwrap().generation,
        body_generation
    );
    assert_eq!(
        runtime.lcd_status("lcd").unwrap().generation,
        lcd_generation
    );
    assert_eq!(
        runtime.sensor_status("gpu-slot").unwrap().generation,
        sensor_generation
    );
    assert_eq!(body_opens.load(Ordering::SeqCst), 1);
    assert_eq!(sensor_opens.load(Ordering::SeqCst), 1);
}

#[test]
fn blocked_capture_expires_to_scene_without_ui_and_late_expired_pixels_never_reach_rgb() {
    let mut stand = Stand::new();
    stand.document.lighting.scene.colors = vec![0xff00ff; 5];
    let (mut runtime, trace) = runtime(&mut stand, 150);
    let gate = ConfigurationGate::new();
    let entered = Arc::new(AtomicBool::new(false));
    let allow = Arc::new(AtomicBool::new(false));
    attach_blocked(
        &mut runtime,
        &gate,
        entered.clone(),
        allow.clone(),
        Arc::new(AtomicUsize::new(0)),
    );
    wait(|| trace.0.lock().unwrap().iter().any(red));
    wait(|| entered.load(Ordering::SeqCst));
    wait(|| {
        trace
            .0
            .lock()
            .unwrap()
            .last()
            .is_some_and(|c| c.r > 0 && c.b > 0 && c.g == 0)
    });
    assert_eq!(
        runtime.capture_status().unwrap().phase,
        capture_worker::Phase::Ready
    );
    std::thread::sleep(Duration::from_millis(60));
    allow.store(true, Ordering::SeqCst);
    gate.open();
    wait(|| trace.0.lock().unwrap().iter().any(green));
    assert!(!trace.0.lock().unwrap().iter().any(blue));
    runtime.stop();
    wait(|| runtime.drained());
}
#[test]
fn coalesced_disable_enable_discards_blocked_cache_even_while_that_cache_is_fresh() {
    let mut stand = Stand::new();
    stand.document.lighting.scene.colors = vec![0xffff00; 5];
    let (mut runtime, trace) = runtime(&mut stand, 1000);
    let gate = ConfigurationGate::new();
    let entered = Arc::new(AtomicBool::new(false));
    let allow = Arc::new(AtomicBool::new(false));
    let polls = Arc::new(AtomicUsize::new(0));
    attach_blocked(
        &mut runtime,
        &gate,
        entered.clone(),
        allow.clone(),
        polls.clone(),
    );
    wait(|| trace.0.lock().unwrap().iter().any(red));
    wait(|| entered.load(Ordering::SeqCst));
    runtime.set_group(Target::Pc, false).unwrap();
    runtime.set_group(Target::Pc, true).unwrap();
    gate.open();
    wait(|| polls.load(Ordering::SeqCst) >= 4);
    assert!(!trace.0.lock().unwrap().iter().any(blue));
    wait(|| {
        trace
            .0
            .lock()
            .unwrap()
            .last()
            .is_some_and(|c| c.r > 0 && c.g > 0)
    });
    allow.store(true, Ordering::SeqCst);
    wait(|| trace.0.lock().unwrap().iter().any(green));
    runtime.stop();
    wait(|| runtime.drained());
}

#[test]
fn lost_capture_uses_base_scene_until_fresh_pixels_return_with_current_geometry() {
    struct Switch(Arc<AtomicU8>);
    impl ambient::Provider for Switch {
        fn poll(&mut self, _: &str, crop: Option<Rect>, at: u64) -> Result<Option<Frame>, String> {
            let frame = match self.0.load(Ordering::SeqCst) {
                1 => image(Rgb::new(0, 255, 0), crop, at),
                2 => Frame {
                    image: Arc::new(
                        Image::new(2, 1, vec![Rgb::new(0, 0, 255), Rgb::new(0, 255, 0)]).unwrap(),
                    ),
                    ..image(Rgb::default(), crop, at)
                },
                _ => return Ok(None),
            };
            Ok(Some(frame))
        }
    }

    fn scene_edges(document: &Document, context: crate::runtime::scene::ContextInput) -> Vec<Rgb> {
        let mut edges = document.ambient.clone();
        edges.routes[0].scene_edges = true;
        let canvas = edges.render_canvas(&document.lighting.setup).unwrap();
        let mut renderer =
            crate::runtime::scene::Renderer::new(document.lighting.scene.clone()).unwrap();
        renderer.set_context(context);
        renderer
            .step(&canvas)
            .unwrap()
            .split_off(document.lighting.setup.canvas.points.len())
    }

    let mut stand = Stand::new();
    let effect = crate::lighting::scene::Effect::DayNight;
    stand.document.lighting.scene.effect = effect;
    stand.document.lighting.scene.colors = vec![0xffffff];
    stand.document.lighting.scene.brightness = 100;
    stand.document.ambient.sources[0].stale_after_ms = 150;
    let mut runtime = stand.runtime(false);
    runtime.enable_autonomous_rgb().unwrap();
    let record = Arc::new(Record::default());
    runtime
        .attach_rgb(
            "ambient",
            vec![],
            rgb_factory(
                &stand.document,
                "ambient",
                record.clone(),
                Arc::new(AtomicUsize::new(0)),
            ),
        )
        .unwrap();
    let mode = Arc::new(AtomicU8::new(1));
    let input = mode.clone();
    runtime
        .attach_capture(Arc::new(move |_| Ok(Box::new(Switch(input.clone())))))
        .unwrap();

    let context = runtime.scene_context(effect, now(), wall());
    runtime.tick(now(), wall()).unwrap();
    let original = scene_edges(runtime.document(), context);
    assert!(original.windows(2).any(|pair| pair[0] != pair[1]));
    wait(|| record.last().is_some_and(|frame| frame.iter().all(green)));
    #[cfg(windows)]
    assert!(!runtime.has_active_scene_rgb());
    mode.store(0, Ordering::SeqCst);
    wait(|| record.last().as_ref() == Some(&original));
    #[cfg(windows)]
    {
        assert!(runtime.has_active_scene_rgb());
        assert_eq!(
            runtime.ambient_source_detail("ambient"),
            Some("Базовая сцена · кадр монитора устарел")
        );
    }
    let mut wider = runtime.document().clone();
    wider.lighting.setup.canvas.width += 3;
    wider.lighting.setup.canvas.height += 3;
    let wider_edges = scene_edges(&wider, context);
    assert_ne!(wider_edges, original);
    let live_capture = runtime.capture_status().unwrap().generation;
    let live_output = runtime.host.status("ambient").unwrap().generation;
    let outputs = runtime.output_plan();
    runtime.request_outputs_for(wider, outputs).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        record.last().as_ref() == Some(&wider_edges)
    });
    assert_eq!(runtime.host.external_feed_generation(), Some(live_capture));
    assert_eq!(
        runtime.host.status("ambient").unwrap().generation,
        live_output
    );

    mode.store(2, Ordering::SeqCst);
    wait(|| {
        record
            .last()
            .is_some_and(|frame| frame.first().is_some_and(blue) && frame.last().is_some_and(green))
    });

    #[cfg(windows)]
    {
        assert!(!runtime.has_active_scene_rgb());
        assert_eq!(
            runtime.ambient_source_detail("ambient"),
            Some("Источник кадров — монитор")
        );
    }

    let mut changed = runtime.document().clone();
    changed.lighting.setup.canvas.width = 37;
    changed.lighting.setup.canvas.height = 9;
    let new_leds = 96;
    let mut zone = Zone::linear(new_leds, true, Mode::ScreenCopy).unwrap();
    zone.width = 48;
    zone.height = 2;
    changed.ambient.routes[0].zone = zone;
    changed
        .lighting
        .setup
        .devices
        .iter_mut()
        .find(|device| device.id == "ambient")
        .unwrap()
        .leds = new_leds;
    let reversed = scene_edges(&changed, context);
    assert_eq!(original.len(), 150);
    assert_eq!(reversed.len(), new_leds);
    let mut forward_document = changed.clone();
    forward_document.ambient.routes[0].zone.reverse = false;
    let forward = scene_edges(&forward_document, context);
    assert_ne!(reversed, original);
    assert_eq!(reversed, forward.into_iter().rev().collect::<Vec<_>>());

    let capture_generation = runtime.capture_status().unwrap().generation;
    let mut outputs = runtime.output_plan();
    outputs.rgb[0].2 = rgb_factory(
        &changed,
        "ambient",
        record.clone(),
        Arc::new(AtomicUsize::new(0)),
    );
    runtime.request_outputs_for(changed, outputs).unwrap();
    // Clear observations only after the old owner can no longer write.
    wait(|| runtime.drained());
    record.0.lock().unwrap().clear();
    let received = || {
        let frames = record.0.lock().unwrap();
        assert!(
            frames.iter().all(|frame| frame.len() == new_leds),
            "old route length reached the receiver after the replacement"
        );
        frames.last().cloned()
    };
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration()
            && runtime
                .capture_status()
                .is_some_and(|s| s.generation != capture_generation)
            && received().is_some_and(|frame| {
                frame.first().is_some_and(green) && frame.last().is_some_and(blue)
            })
    });
    mode.store(0, Ordering::SeqCst);
    wait(|| received().as_ref() == Some(&reversed));
    #[cfg(windows)]
    assert_eq!(
        runtime.ambient_source_detail("ambient"),
        Some("Базовая сцена · кадр монитора устарел")
    );
    mode.store(1, Ordering::SeqCst);
    wait(|| received().is_some_and(|frame| frame.iter().all(green)));
}
