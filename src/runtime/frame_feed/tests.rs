use super::*;
use crate::{
    devices::{Canvas, Device, Driver},
    runtime::output::{Cancellation, RgbDriver, WriteResult},
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
fn routes() -> BTreeMap<String, Route> {
    BTreeMap::from([
        (
            "a".into(),
            Route {
                leds: 150,
                stale_after_ms: 100,
            },
        ),
        (
            "b".into(),
            Route {
                leds: 150,
                stale_after_ms: 1000,
            },
        ),
    ])
}
fn frame(color: Rgb, at: u64) -> Frame {
    Frame {
        colors: vec![color; 150].into(),
        observed_ms: Some(at),
    }
}
#[test]
fn latest_slot_rejects_bad_frames_and_replay_without_mutating_last_good_snapshot() {
    assert!(channel(0, routes()).is_err());
    let (writer, reader) = channel(1, routes()).unwrap();
    let first = frame(Rgb::new(100, 0, 0), 1000);
    let colors = first.colors.clone();
    writer
        .publish(BTreeMap::from([("a".into(), first)]), 1000)
        .unwrap();
    let old = reader.snapshot();
    assert!(Arc::ptr_eq(&old.frames["a"].colors, &colors));
    for bad in [
        BTreeMap::from([("unknown".into(), frame(Rgb::default(), 1000))]),
        BTreeMap::from([(
            "a".into(),
            Frame {
                colors: vec![Rgb::default(); 1].into(),
                observed_ms: Some(1000),
            },
        )]),
        BTreeMap::from([("a".into(), frame(Rgb::default(), 2000))]),
        BTreeMap::from([("a".into(), frame(Rgb::default(), 999))]),
    ] {
        assert!(writer.publish(bad, 1001).is_err());
        assert!(Arc::ptr_eq(&old, &reader.snapshot()));
    }
    for at in 1001..2001 {
        writer
            .publish(
                BTreeMap::from([("a".into(), frame(Rgb::new(0, 100, 0), at))]),
                at,
            )
            .unwrap();
    }
    assert_eq!(reader.snapshot().revision, 1001);
    assert_eq!(reader.snapshot().frames.len(), 1);
    assert_eq!(old.frames["a"].colors[0], Rgb::new(100, 0, 0));
    writer.clear();
    assert!(reader.snapshot().frames.is_empty());
    assert!(
        writer
            .publish(
                BTreeMap::from([("a".into(), frame(Rgb::default(), 1000))]),
                2001
            )
            .is_err()
    );
    drop(writer);
    assert!(reader.snapshot().closed);
}

#[test]
fn replacing_routes_updates_one_snapshot_and_only_retains_selected_observations() {
    let (writer, reader) = channel(7, routes()).unwrap();
    let red = Rgb::new(100, 0, 0);
    let green = Rgb::new(0, 100, 0);
    writer
        .publish(
            BTreeMap::from([
                ("a".into(), frame(red, 1000)),
                ("b".into(), frame(green, 1000)),
            ]),
            1000,
        )
        .unwrap();
    let old = reader.snapshot();
    let mut next_routes = routes();
    next_routes.get_mut("a").unwrap().stale_after_ms = 1000;
    assert!(writer.replace_routes(next_routes, &BTreeSet::from(["a".into()])));
    let replaced = reader.snapshot();
    assert_eq!(replaced.generation, old.generation);
    assert_eq!(replaced.revision, old.revision + 1);
    assert!(matches!(
        old.fresh_frame("a", 1101),
        Err(Unavailable::Expired)
    ));
    assert!(Arc::ptr_eq(
        &replaced.fresh_frame("a", 1101).unwrap().colors,
        &old.frames["a"].colors,
    ));
    assert!(matches!(
        replaced.fresh_frame("b", 1101),
        Err(Unavailable::NoFrame)
    ));
    assert!(
        writer
            .publish(BTreeMap::from([("a".into(), frame(red, 999))]), 1101)
            .is_err()
    );
    writer
        .publish(BTreeMap::from([("b".into(), frame(green, 999))]), 1101)
        .unwrap();

    let mut remaining = routes();
    remaining.remove("b");
    assert!(writer.replace_routes(remaining, &BTreeSet::from(["b".into()])));
    assert!(matches!(
        reader.snapshot().fresh_frame("b", 1101),
        Err(Unavailable::Disconnected)
    ));
    assert!(
        writer
            .publish(BTreeMap::from([("b".into(), frame(green, 1101))]), 1101)
            .is_err()
    );
    writer.close();
    let closed = reader.snapshot();
    assert!(!writer.replace_routes(routes(), &BTreeSet::new()));
    assert!(Arc::ptr_eq(&closed, &reader.snapshot()));
}

struct Sink(mpsc::Sender<Vec<Rgb>>);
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
        self.0.send(c.to_vec()).map_err(|e| e.to_string())?;
        Ok(WriteResult::Submitted)
    }
}
fn setup() -> Setup {
    Setup {
        version: 1,
        canvas: Canvas {
            width: 1,
            height: 1,
            points: vec![],
        },
        devices: ["a", "b"]
            .into_iter()
            .map(|id| Device {
                id: id.into(),
                label: id.into(),
                role: Role::Ambient,
                driver: Driver::SkydimoSerial {
                    model: "SK0410".into(),
                },
                leds: 150,
                rate_hz: 25,
                enabled: true,
            })
            .collect(),
    }
}

#[test]
fn deleting_a_route_clears_its_cached_external_frame() {
    let mut core = Core::new(setup(), scene::example()).unwrap();
    let mut current = routes();
    current.remove("b");
    let (writer, reader) = channel(1, current).unwrap();
    core.bind_feed(reader).unwrap();
    let green = Rgb::new(0, 100, 0);
    core.set_external("b", vec![green; 150]).unwrap();
    writer
        .publish(
            BTreeMap::from([("a".into(), frame(Rgb::new(100, 0, 0), 1000))]),
            1000,
        )
        .unwrap();
    core.tick(1_000_000).unwrap();
    assert!(core.external.contains_key("a"));
    assert!(writer.replace_routes(BTreeMap::new(), &BTreeSet::new()));
    core.tick(1_001_000).unwrap();
    assert!(!core.external.contains_key("a"));
    assert_eq!(core.external["b"][0], green);
}

#[test]
fn host_checks_per_route_age_and_old_publishers_cannot_cross_generation_replacement() {
    let mut host = Host::new(setup(), scene::example()).unwrap();
    let (a, rx_a) = mpsc::channel();
    let (b, rx_b) = mpsc::channel();
    host.attach("a", move |_| Ok(Box::new(Sink(a)))).unwrap();
    host.attach("b", move |_| Ok(Box::new(Sink(b)))).unwrap();
    let (old, reader) = channel(1, routes()).unwrap();
    old.publish(
        BTreeMap::from([
            ("a".into(), frame(Rgb::new(100, 0, 0), 1000)),
            ("b".into(), frame(Rgb::new(0, 100, 0), 1000)),
        ]),
        1000,
    )
    .unwrap();
    host.bind_external_feed(reader).unwrap();
    let (_, invalid) = channel(
        9,
        BTreeMap::from([(
            "a".into(),
            Route {
                leds: 1,
                stale_after_ms: 100,
            },
        )]),
    )
    .unwrap();
    assert!(host.bind_external_feed(invalid).is_err());
    assert_eq!(host.external_feed_generation(), Some(1));
    host.tick(1_000_000).unwrap();
    assert_eq!(
        rx_a.recv_timeout(Duration::from_secs(2)).unwrap()[0],
        Rgb::new(100, 0, 0)
    );
    assert_eq!(
        rx_b.recv_timeout(Duration::from_secs(2)).unwrap()[0],
        Rgb::new(0, 100, 0)
    );
    host.tick(1_101_000).unwrap();
    assert_eq!(
        rx_a.recv_timeout(Duration::from_secs(2)).unwrap()[0],
        Rgb::default()
    );
    assert_eq!(
        rx_b.recv_timeout(Duration::from_secs(2)).unwrap()[0],
        Rgb::new(0, 100, 0)
    );
    let (next, reader) = channel(2, routes()).unwrap();
    next.publish(
        BTreeMap::from([("a".into(), frame(Rgb::new(0, 0, 100), 1200))]),
        1200,
    )
    .unwrap();
    host.bind_external_feed(reader).unwrap();
    old.publish(
        BTreeMap::from([("a".into(), frame(Rgb::new(200, 0, 0), 1200))]),
        1200,
    )
    .unwrap();
    host.tick(1_200_000).unwrap();
    assert_eq!(host.external_feed_generation(), Some(2));
    assert_eq!(
        rx_a.recv_timeout(Duration::from_secs(2)).unwrap()[0],
        Rgb::new(0, 0, 100)
    );
    assert_eq!(
        rx_b.recv_timeout(Duration::from_secs(2)).unwrap()[0],
        Rgb::default()
    );
    drop(old);
    drop(next);
    host.tick(1_201_000).unwrap();
    assert_eq!(
        rx_a.recv_timeout(Duration::from_secs(2)).unwrap()[0],
        Rgb::default()
    );
    host.stop();
    let end = Instant::now() + Duration::from_secs(2);
    while !host.drained() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
}
