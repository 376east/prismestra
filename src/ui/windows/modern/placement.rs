use crate::{
    devices::{Canvas, MAX_AXIS, MAX_POINTS, Role, Setup},
    runtime::scene::{Renderer, Scene},
};
use serde::Serialize;

const PAGE_SIZE: usize = 256;

#[derive(Debug, Serialize)]
pub(super) struct Preview {
    width: u32,
    height: u32,
    total: usize,
    offset: usize,
    next_offset: Option<usize>,
    geometry: &'static str,
    entries: Vec<Entry>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Entry {
    led: usize,
    x: u32,
    y: u32,
    color: u32,
}

pub(super) fn draft_snapshot(
    setup: &Setup,
    scene: &Scene,
    device: &str,
    offset: usize,
) -> Result<Preview, (&'static str, String)> {
    let total = setup
        .devices
        .iter()
        .find(|entry| entry.id == device && entry.role == Role::Canvas && entry.leds > 0)
        .map(|entry| entry.leds)
        .ok_or_else(|| {
            (
                "no_map",
                "У выбранного устройства нет LED-карты в черновике".into(),
            )
        })?;
    let source = &setup.canvas;
    if offset >= total {
        return Err((
            "invalid_offset",
            "Страница выходит за пределы LED-карты".into(),
        ));
    }
    let invalid = |error| ("invalid_draft", error);
    if total > MAX_POINTS
        || source.points.len() > MAX_POINTS
        || !(1..=MAX_AXIS).contains(&source.width)
        || !(1..=MAX_AXIS).contains(&source.height)
    {
        return Err(invalid("Некорректный размер LED-карты".into()));
    }
    let end = (offset + PAGE_SIZE).min(total);
    let mut points = vec![None; end - offset];
    let mut device_points = 0;
    for point in source.points.iter().filter(|point| point.device == device) {
        device_points += 1;
        if point.x >= source.width || point.y >= source.height || point.led >= total {
            return Err(invalid("Некорректная точка LED-карты".into()));
        }
        if let Some(slot) = point
            .led
            .checked_sub(offset)
            .and_then(|i| points.get_mut(i))
            && slot.replace(point.clone()).is_some()
        {
            return Err(invalid("В LED-карте повторяется номер LED".into()));
        }
    }
    if device_points == 0 {
        return Err((
            "no_map",
            "У выбранного устройства нет LED-карты в черновике".into(),
        ));
    }
    let points = points
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .filter(|_| device_points == total)
        .ok_or_else(|| invalid("LED-карта неполная".into()))?;
    let canvas = Canvas {
        width: source.width,
        height: source.height,
        points,
    };
    // Keep the full canvas dimensions. Render only this page at the first draft frame.
    let colors = Renderer::new(scene.clone())
        .and_then(|mut renderer| renderer.step(&canvas))
        .map_err(invalid)?;
    Ok(Preview {
        width: source.width,
        height: source.height,
        total,
        offset,
        next_offset: (end < total).then_some(end),
        geometry: "logical",
        entries: canvas
            .points
            .into_iter()
            .zip(colors)
            .map(|(point, color)| Entry {
                led: point.led,
                x: point.x,
                y: point.y,
                color: color.rrggbb(),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        devices::{Device, Driver, Point},
        lighting::scene::Effect,
        runtime::{Host, scene::example},
    };

    fn setup(total: usize) -> Setup {
        let device = |id: &str, leds| Device {
            id: id.into(),
            label: id.into(),
            role: Role::Canvas,
            driver: Driver::OpenRgb,
            leds,
            rate_hz: 25,
            enabled: false,
        };
        Setup {
            version: 1,
            devices: vec![device("test", total), device("other", 1)],
            canvas: Canvas {
                width: 13,
                height: 4,
                points: (0..total)
                    .rev()
                    .map(|led| Point {
                        device: "test".into(),
                        led,
                        x: (led % 4) as u32 * 4,
                        y: (led % 4) as u32,
                    })
                    .chain(std::iter::once(Point {
                        device: "other".into(),
                        led: 0,
                        x: 8,
                        y: 1,
                    }))
                    .collect(),
            },
        }
    }

    #[test]
    fn device_appearance_changes_only_its_logical_points_in_preview_and_host() {
        use crate::runtime::scene::DeviceLook;

        let setup = setup(2);
        let mut original = example();
        original.effect = Effect::ColorCycle;
        original.colors = vec![0x00ff00];
        original.brightness = 100;
        let mut updated = original.clone();
        updated.device_looks.insert(
            "test".into(),
            DeviceLook {
                effect: Some(Effect::ColorCycle),
                colors: Some(vec![0xff0000]),
            },
        );
        let mut host = Host::new(setup.clone(), updated.clone()).unwrap();
        host.tick(0).unwrap();
        for (id, expected) in [("test", 0xff0000), ("other", 0x00ff00)] {
            let frame = draft_snapshot(&setup, &updated, id, 0).unwrap();
            assert!(frame.entries.iter().all(|entry| entry.color == expected));
            assert!(
                host.frame(id)
                    .unwrap()
                    .iter()
                    .all(|color| color.rrggbb() == expected)
            );
        }
        let baseline = draft_snapshot(&setup, &original, "test", 0).unwrap();
        assert!(baseline.entries.iter().all(|entry| entry.color == 0x00ff00));
    }

    #[test]
    fn placement_pages_sparse_logical_points_and_matches_the_draft_engine() {
        let setup = setup(PAGE_SIZE + 3);
        let scene = Scene {
            effect: Effect::RainbowWave,
            brightness: 100,
            speed: 50,
            ..example()
        };
        let mut host = Host::new(setup.clone(), scene.clone()).unwrap();
        host.tick(0).unwrap();
        let engine = host.frame("test").unwrap();
        let first = draft_snapshot(&setup, &scene, "test", 0).unwrap();
        let second = draft_snapshot(&setup, &scene, "test", first.next_offset.unwrap()).unwrap();
        assert_eq!(
            (first.width, first.height, first.total),
            (13, 4, PAGE_SIZE + 3)
        );
        assert_eq!(
            (first.offset, first.entries.len(), first.geometry),
            (0, PAGE_SIZE, "logical")
        );
        assert_eq!(
            (second.offset, second.entries.len(), second.next_offset),
            (PAGE_SIZE, 3, None)
        );
        for (led, entry) in first.entries.iter().chain(&second.entries).enumerate() {
            assert_eq!(
                *entry,
                Entry {
                    led,
                    x: (led % 4) as u32 * 4,
                    y: (led % 4) as u32,
                    color: engine[led].rrggbb(),
                }
            );
        }
        assert_eq!(first.entries[0].color, 0xff0000);
        let dimmed = Scene {
            brightness: 10,
            ..scene
        };
        assert_ne!(
            draft_snapshot(&setup, &dimmed, "test", 0).unwrap().entries,
            first.entries
        );
    }

    #[test]
    fn placement_does_not_invent_coordinates_for_missing_or_empty_maps() {
        let mut setup = setup(4);
        let scene = example();
        assert_eq!(
            draft_snapshot(&setup, &scene, "unknown", 0).unwrap_err().0,
            "no_map"
        );
        assert_eq!(
            draft_snapshot(&setup, &scene, "test", usize::MAX)
                .unwrap_err()
                .0,
            "invalid_offset"
        );
        setup.canvas.points.remove(0);
        assert_eq!(
            draft_snapshot(&setup, &scene, "test", 0).unwrap_err().0,
            "invalid_draft"
        );
        setup.canvas.points.retain(|point| point.device != "test");
        assert_eq!(
            draft_snapshot(&setup, &scene, "test", 0).unwrap_err().0,
            "no_map"
        );
    }
}
