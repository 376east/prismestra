use super::*;
fn body_plan(factory: RgbFactory, key: &str) -> OutputPlan {
    OutputPlan {
        rgb: vec![("body".into(), vec![key.into()], factory)],
        ..Default::default()
    }
}
#[test]
fn output_replacement_validates_before_drain_cancels_and_explicitly_reverts_failed_open() {
    let stand = Stand::new();
    let mut runtime = stand.runtime(true);
    runtime.set_group(Target::Door, false).unwrap();
    let original = runtime.document().clone();
    let gate = ConfigurationGate::new();
    let held = gate.0.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let base = rgb_factory(
        &original,
        "body",
        Arc::new(Record::default()),
        calls.clone(),
    );
    let (entered, waiting) = std::sync::mpsc::channel();
    runtime
        .attach_rgb(
            "body",
            vec![],
            Arc::new(move |cancel| {
                entered.send(()).unwrap();
                let (lock, wake) = &*held;
                let mut open = lock.lock().unwrap();
                while !*open {
                    open = wake.wait(open).unwrap();
                }
                base(cancel)
            }),
        )
        .unwrap();
    waiting.recv_timeout(Duration::from_secs(1)).unwrap();
    let next_calls = Arc::new(AtomicUsize::new(0));
    let next = rgb_factory(
        &original,
        "body",
        Arc::new(Record::default()),
        next_calls.clone(),
    );
    let mut invalid = body_plan(next.clone(), "stand:output-plan:duplicate");
    invalid.rgb.push((
        "door".into(),
        vec!["stand:output-plan:duplicate".into()],
        next.clone(),
    ));
    assert!(runtime.request_outputs(invalid).is_err());
    assert!(!runtime.pending_configuration());
    assert_eq!(
        runtime.host().status("body").unwrap().phase,
        crate::runtime::output::Phase::Connecting
    );
    runtime
        .request_outputs(body_plan(next.clone(), "stand:output-plan:new"))
        .unwrap();
    runtime.tick(now(), wall()).unwrap();
    assert!(runtime.pending_configuration());
    assert_eq!(runtime.output_revision(), 0);
    assert_eq!(next_calls.load(Ordering::SeqCst), 0);
    runtime.cancel_configuration().unwrap();
    gate.open();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration() && runtime.outputs_ready() == Ok(true)
    });
    assert_eq!(runtime.output_revision(), 0);
    assert_eq!(next_calls.load(Ordering::SeqCst), 0);
    let previous = runtime.output_plan();
    let revision = runtime
        .request_outputs(body_plan(next, "stand:output-plan:new"))
        .unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        runtime.output_revision() == revision && runtime.outputs_ready() == Ok(true)
    });
    assert_eq!(next_calls.load(Ordering::SeqCst), 1);
    assert!(!runtime.group_on(Target::Door));
    let revision = runtime
        .request_outputs(body_plan(
            Arc::new(|_| Err("Injected replacement open failure".into())),
            "stand:output-plan:failed",
        ))
        .unwrap();
    wait(|| {
        let _ = runtime.tick(now(), wall());
        runtime.output_revision() == revision && runtime.outputs_ready().is_err()
    });
    let revision = runtime.request_outputs(previous).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        runtime.output_revision() == revision && runtime.outputs_ready() == Ok(true)
    });
    assert_eq!(runtime.document(), &original);
    assert!(!runtime.group_on(Target::Door));
    assert_eq!(next_calls.load(Ordering::SeqCst), 1);
    assert!(calls.load(Ordering::SeqCst) >= 2);
}
#[cfg(windows)]
#[test]
fn output_replacement_persistence_failure_retains_old_factories_until_retry_or_cancel() {
    use std::os::windows::fs::OpenOptionsExt;
    let stand = Stand::new();
    let mut runtime = stand.runtime(true);
    let old_calls = Arc::new(AtomicUsize::new(0));
    runtime
        .attach_rgb(
            "body",
            vec![],
            rgb_factory(
                &stand.document,
                "body",
                Arc::new(Record::default()),
                old_calls.clone(),
            ),
        )
        .unwrap();
    wait(|| runtime.outputs_ready() == Ok(true));
    let before = fs::read(stand.root.join("journal.json")).unwrap();
    let blocker = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(stand.root.join("journal.json"))
        .unwrap();
    let new_calls = Arc::new(AtomicUsize::new(0));
    let factory = rgb_factory(
        &stand.document,
        "body",
        Arc::new(Record::default()),
        new_calls.clone(),
    );
    runtime
        .request_outputs(body_plan(factory, "stand:output-plan:persistence"))
        .unwrap();
    wait(|| {
        let _ = runtime.tick(now(), wall());
        runtime.configuration_error().is_some()
    });
    assert_eq!(runtime.output_revision(), 0);
    assert_eq!(new_calls.load(Ordering::SeqCst), 0);
    assert_eq!(fs::read(stand.root.join("journal.json")).unwrap(), before);
    runtime.cancel_configuration().unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration() && runtime.outputs_ready() == Ok(true)
    });
    assert_eq!(runtime.output_revision(), 0);
    assert_eq!(new_calls.load(Ordering::SeqCst), 0);
    assert_eq!(old_calls.load(Ordering::SeqCst), 2);
    drop(blocker);
}

#[test]
fn output_replacement_round_trips_lcd_and_capture_and_stop_never_opens_queued_factories() {
    let stand = Stand::new();
    let mut runtime = stand.runtime(false);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut plan = body_plan(
        rgb_factory(
            &stand.document,
            "body",
            Arc::new(Record::default()),
            calls.clone(),
        ),
        "stand:output-plan:all",
    );
    plan.lcd.push(("lcd".into(), vec![], stand.lcd_factory()));
    plan.capture = Some(Arc::new(|_| Ok(Box::new(Pixels))));
    let revision = runtime.request_outputs(plan).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        runtime.output_revision() == revision && runtime.outputs_ready() == Ok(true)
    });
    assert!(runtime.capture_status().is_some());
    assert!(runtime.lcd_status("lcd").is_some());
    let original = runtime.output_plan();
    runtime.request_outputs(OutputPlan::default()).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration()
    });
    assert!(runtime.capture_status().is_none());
    assert!(runtime.lcd_status("lcd").is_none());
    let revision = runtime.request_outputs(original).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        runtime.output_revision() == revision && runtime.outputs_ready() == Ok(true)
    });
    assert!(runtime.capture_status().is_some());
    assert!(runtime.lcd_status("lcd").is_some());
    let queued = Arc::new(AtomicUsize::new(0));
    runtime
        .request_outputs(body_plan(
            rgb_factory(
                &stand.document,
                "body",
                Arc::new(Record::default()),
                queued.clone(),
            ),
            "stand:output-plan:stop",
        ))
        .unwrap();
    runtime.stop();
    wait(|| runtime.drained());
    assert_eq!(queued.load(Ordering::SeqCst), 0);
    assert!(runtime.tick(now(), wall()).is_err());
}

#[test]
fn autonomous_runtime_survives_configuration_and_simulated_resume_without_os_power_calls() {
    let stand = Stand::new();
    let mut runtime = stand.runtime(false);
    runtime.enable_autonomous_rgb().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    runtime
        .attach_rgb(
            "body",
            vec![],
            rgb_factory(
                &stand.document,
                "body",
                Arc::new(Record::default()),
                calls.clone(),
            ),
        )
        .unwrap();
    wait(|| {
        runtime
            .host()
            .status("body")
            .is_some_and(|s| s.submitted > 1)
    });
    let before = runtime.host().status("body").unwrap().submitted;
    std::thread::sleep(Duration::from_millis(100));
    assert!(runtime.host().status("body").unwrap().submitted > before);
    let mut next = runtime.document().clone();
    next.lighting.scene.brightness = 31;
    runtime.request_document(next).unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration() && runtime.outputs_ready() == Ok(true)
    });
    assert!(runtime.autonomous_rgb());
    assert!(runtime.host().clock_status().unwrap().running);
    assert_eq!(runtime.host().scene().brightness, 31);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let base = now();
    runtime.notify_power(true, base).unwrap();
    runtime.notify_power(false, base + 1).unwrap();
    wait(|| runtime.drained());
    runtime.tick(base + 7_002_000, wall()).unwrap();
    wait(|| {
        runtime.tick(base + 7_003_000, wall()).unwrap();
        !runtime.power.pending()
    });
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert!(runtime.host().clock_status().unwrap().running);
    assert!(runtime.power.error().is_none());
}

#[test]
fn applying_canvas_placement_keeps_rgb_ambient_and_lcd_workers_live() {
    let stand = Stand::new();
    let mut runtime = stand.runtime(true);
    runtime.enable_autonomous_rgb().unwrap();
    for id in ["body", "ambient"] {
        runtime
            .attach_rgb(
                id,
                vec![],
                rgb_factory(
                    &stand.document,
                    id,
                    Arc::new(Record::default()),
                    Arc::new(AtomicUsize::new(0)),
                ),
            )
            .unwrap();
    }
    runtime
        .attach_lcd("lcd", vec![], stand.lcd_factory())
        .unwrap();
    runtime
        .attach_capture(Arc::new(|_| Ok(Box::new(Pixels))))
        .unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        ["body", "ambient"].iter().all(|id| {
            runtime
                .host
                .status(id)
                .is_some_and(|snapshot| snapshot.submitted > 0)
        }) && runtime
            .lcd_status("lcd")
            .is_some_and(|snapshot| snapshot.frames_sent > 0)
    });
    let rgb = ["body", "ambient"].map(|id| runtime.host.status(id).unwrap());
    let lcd = runtime.lcd_status("lcd").unwrap();
    let capture = runtime.capture_status().unwrap().generation;
    let candidate =
        crate::app::device_setup::translate_canvas_device(runtime.document(), "body", 1, 0)
            .unwrap();
    runtime
        .request_document_at(candidate.clone(), stand.root.join("placed.json"))
        .unwrap();
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        !runtime.pending_configuration()
    });
    assert_eq!(runtime.document(), &candidate);
    for (id, before) in ["body", "ambient"].into_iter().zip(&rgb) {
        assert_eq!(
            runtime.host.status(id).unwrap().generation,
            before.generation,
            "{id} reopened on a placement-only edit"
        );
    }
    assert_eq!(
        runtime.lcd_status("lcd").unwrap().generation,
        lcd.generation
    );
    assert_eq!(runtime.capture_status().unwrap().generation, capture);
    wait(|| {
        runtime.tick(now(), wall()).unwrap();
        ["body", "ambient"]
            .into_iter()
            .zip(&rgb)
            .all(|(id, before)| runtime.host.status(id).unwrap().submitted > before.submitted)
            && runtime.lcd_status("lcd").unwrap().frames_sent > lcd.frames_sent
    });
}

#[test]
fn lcd_apply_waits_for_the_changed_owner_and_preserves_other_workers() {
    struct HeldAck {
        gate: Option<Arc<(Mutex<bool>, std::sync::Condvar)>>,
        entered: Arc<std::sync::atomic::AtomicBool>,
    }
    impl ReportTransport for HeldAck {
        fn now_ms(&self) -> u64 {
            Reports.now_ms()
        }
        fn write_report(
            &mut self,
            report: &[u8; REPORT_BYTES],
            deadline: u64,
        ) -> Result<usize, String> {
            Reports.write_report(report, deadline)
        }
        fn read_ack(&mut self, ack: &mut [u8; ACK_BYTES], deadline: u64) -> Result<usize, String> {
            if let Some(gate) = self.gate.take() {
                let (lock, wake) = &*gate;
                self.entered.store(true, Ordering::SeqCst);
                let (_open, timed) = wake
                    .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(2), |open| !*open)
                    .unwrap();
                if timed.timed_out() {
                    return Err("LCD ACK drain gate timed out".into());
                }
            }
            Reports.read_ack(ack, deadline)
        }
    }

    #[derive(PartialEq, Eq)]
    enum Edit {
        Binding,
        CancelBinding,
        Settings,
        Temperature,
        DisablePlayback,
        DisableDevice,
        Remove,
    }

    for edit in [
        Edit::Binding,
        Edit::CancelBinding,
        Edit::Settings,
        Edit::Temperature,
        Edit::DisablePlayback,
        Edit::DisableDevice,
        Edit::Remove,
    ] {
        let mut stand = Stand::new();
        stand.document.lighting.setup.devices[1].driver = Driver::WledDdp;
        let mut peer_device = stand.document.lighting.setup.devices[3].clone();
        peer_device.id = "lcd-peer".into();
        stand.document.lighting.setup.devices.push(peer_device);
        stand.document.lighting.groups.pc.push("lcd-peer".into());
        let mut peer = stand.document.lcd[0].clone();
        peer.device = "lcd-peer".into();
        stand.document.lcd.push(peer);
        stand.document.temperatures.sources.push(sensors::Source {
            key: "gpu".into(),
            value: sensors::Value::Sensor {
                input: "gpu-slot".into(),
            },
        });
        let mut runtime = stand.runtime(true);
        let gate = ConfigurationGate::new();
        let ack_gate = Mutex::new(Some(gate.0.clone()));
        let ack_entered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let entered = ack_entered.clone();
        let configurations = Arc::new(Mutex::new(Vec::new()));
        let opened = configurations.clone();
        let assets = stand.root.join("assets");
        let old_key = format!(
            "lcd-old-{}",
            stand.root.file_name().unwrap().to_string_lossy()
        );
        runtime
            .attach_lcd(
                "lcd",
                vec![format!("hid:{old_key}")],
                Arc::new(move |config, _| {
                    opened.lock().unwrap().push(config.clone());
                    let controller = lcd::Controller::new(config, &Assets::new(assets.clone())?)?;
                    Ok((
                        controller,
                        Box::new(HeldAck {
                            gate: ack_gate.lock().unwrap().take(),
                            entered: entered.clone(),
                        }),
                    ))
                }),
            )
            .unwrap();
        runtime.enable_output_recovery("lcd").unwrap();
        runtime
            .attach_lcd("lcd-peer", vec![], stand.lcd_factory())
            .unwrap();

        let rgb_ids = ["body", "door"];
        let rgb_opens = rgb_ids.map(|_| Arc::new(AtomicUsize::new(0)));
        for (id, opens) in rgb_ids.into_iter().zip(&rgb_opens) {
            runtime
                .attach_rgb(
                    id,
                    vec![],
                    rgb_factory(
                        &stand.document,
                        id,
                        Arc::new(Record::default()),
                        opens.clone(),
                    ),
                )
                .unwrap();
        }
        runtime
            .attach_capture(Arc::new(|_| Ok(Box::new(Pixels))))
            .unwrap();
        runtime
            .attach_sensor(
                "gpu-slot",
                vec![],
                gpu_factory(
                    Arc::new(std::sync::atomic::AtomicI32::new(42)),
                    Arc::new(AtomicUsize::new(0)),
                ),
            )
            .unwrap();
        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            ack_entered.load(Ordering::SeqCst)
                && rgb_ids
                    .iter()
                    .all(|id| runtime.host.status(id).unwrap().submitted > 0)
                && runtime.lcd_status("lcd-peer").unwrap().frames_sent > 0
                && runtime.capture_status().unwrap().frame_revision > 0
                && runtime.sensor_status("gpu-slot").unwrap().reading.is_some()
        });
        let rgb = rgb_ids.map(|id| runtime.host.status(id).unwrap());
        let capture = runtime.capture_status().unwrap();
        let sensor = runtime.sensor_status("gpu-slot").unwrap().generation;
        let peer = runtime.lcd_status("lcd-peer").unwrap().generation;
        let old_generation = runtime.lcd_status("lcd").unwrap().generation;
        let restore_plan = (edit == Edit::DisablePlayback).then(|| runtime.output_plan());
        let original = runtime.document().clone();
        let mut candidate = original.clone();
        let candidate_opens = Arc::new(AtomicUsize::new(0));
        let revision = match edit {
            Edit::Binding | Edit::CancelBinding => {
                let mut plan = runtime.output_plan();
                let (_, keys, factory) =
                    plan.lcd.iter_mut().find(|(id, _, _)| id == "lcd").unwrap();
                *keys = vec![format!("hid:{old_key}-replacement")];
                let opens = candidate_opens.clone();
                let open = stand.lcd_factory();
                *factory = Arc::new(move |config, cancel| {
                    opens.fetch_add(1, Ordering::SeqCst);
                    open(config, cancel)
                });
                runtime.request_outputs(plan).unwrap()
            }
            Edit::Settings
            | Edit::Temperature
            | Edit::DisablePlayback
            | Edit::DisableDevice
            | Edit::Remove => {
                match edit {
                    Edit::Settings => candidate.lcd[0].config.rotation = 90,
                    Edit::Temperature => {
                        candidate.temperatures.sources.push(sensors::Source {
                            key: "cpu".into(),
                            value: sensors::Value::Sensor {
                                input: "cpu-slot".into(),
                            },
                        });
                        let lcd = &mut candidate.lcd[0].config;
                        lcd.overlay_enabled = true;
                        lcd.sources.push(lcd::OverlaySource {
                            key: "cpu".into(),
                            label: "CPU".into(),
                        });
                    }
                    Edit::DisablePlayback => {
                        candidate.lcd[0].config.enabled = false;
                        candidate.lighting.setup.devices[3].enabled = false;
                    }
                    Edit::DisableDevice => candidate.lighting.setup.devices[3].enabled = false,
                    Edit::Remove => {
                        candidate = crate::app::device_setup::remove(&candidate, "lcd").unwrap()
                    }
                    _ => unreachable!(),
                }
                runtime.request_document(candidate.clone()).unwrap();
                0
            }
        };
        if edit == Edit::Binding || edit == Edit::CancelBinding {
            runtime.lcd_interface_removed(&old_key);
        }
        if edit == Edit::CancelBinding {
            runtime.lcd_interface_arrived(&old_key, true);
        }
        assert!(runtime.pending_configuration());
        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            rgb_ids
                .into_iter()
                .zip(&rgb)
                .all(|(id, before)| runtime.host.status(id).unwrap().submitted > before.submitted)
                && runtime.capture_status().unwrap().source_status["screen"].observed_ms
                    > capture.source_status["screen"].observed_ms
        });
        assert!(runtime.pending_configuration());
        assert_eq!(runtime.output_revision(), 0);
        assert_eq!(candidate_opens.load(Ordering::SeqCst), 0);
        assert_eq!(configurations.lock().unwrap().len(), 1);
        if edit == Edit::CancelBinding {
            runtime.cancel_configuration().unwrap();
        }
        gate.open();
        let removing = matches!(
            edit,
            Edit::DisablePlayback | Edit::DisableDevice | Edit::Remove
        );
        wait(|| {
            runtime.tick(now(), wall()).unwrap();
            !runtime.pending_configuration()
                && if removing {
                    runtime.lcd_status("lcd").is_none()
                } else {
                    runtime.lcd_status("lcd").unwrap().frames_sent > 0
                }
        });
        assert_eq!(runtime.document(), &candidate);
        assert_eq!(
            runtime.output_revision(),
            if edit == Edit::CancelBinding {
                0
            } else {
                revision
            }
        );
        assert_eq!(
            candidate_opens.load(Ordering::SeqCst),
            usize::from(edit == Edit::Binding)
        );
        assert_eq!(
            configurations.lock().unwrap().len(),
            1 + usize::from(matches!(
                edit,
                Edit::CancelBinding | Edit::Settings | Edit::Temperature
            ))
        );
        if edit == Edit::Settings {
            assert_eq!(configurations.lock().unwrap().last().unwrap().rotation, 90);
        }
        if edit == Edit::Temperature {
            assert_eq!(
                configurations.lock().unwrap().last(),
                Some(&candidate.lcd[0].config)
            );
            assert!(
                runtime
                    .temperature_samples()
                    .iter()
                    .any(|sample| sample.key == "gpu")
            );
            assert!(
                !runtime
                    .temperature_samples()
                    .iter()
                    .any(|sample| sample.key == "cpu")
            );
        }
        if removing {
            assert!(!runtime.lcd_specs.contains_key("lcd"));
        } else {
            assert_ne!(
                runtime.lcd_status("lcd").unwrap().generation,
                old_generation
            );
        }
        if let Some(plan) = restore_plan {
            let revision = runtime.request_outputs_for(original.clone(), plan).unwrap();
            wait(|| {
                runtime.tick(now(), wall()).unwrap();
                !runtime.pending_configuration()
                    && runtime
                        .lcd_status("lcd")
                        .is_some_and(|status| status.frames_sent > 0)
            });
            assert_eq!(runtime.document(), &original);
            assert_eq!(runtime.output_revision(), revision);
            assert_eq!(configurations.lock().unwrap().len(), 2);
        }
        for ((id, before), opens) in rgb_ids.into_iter().zip(&rgb).zip(rgb_opens) {
            assert_eq!(
                runtime.host.status(id).unwrap().generation,
                before.generation
            );
            assert_eq!(opens.load(Ordering::SeqCst), 1);
        }
        assert_eq!(
            runtime.host.external_feed_generation(),
            Some(capture.generation)
        );
        assert_eq!(
            runtime.sensor_status("gpu-slot").unwrap().generation,
            sensor
        );
        assert_eq!(runtime.lcd_status("lcd-peer").unwrap().generation, peer);
    }
}
