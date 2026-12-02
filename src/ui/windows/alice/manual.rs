//! Explicit foreground commands for a bounded set of selected lamps.
use super::*;

pub(super) const COLOR: &str = "devices.capabilities.color_setting";
const MAX_LAMPS: usize = 16;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub(super) struct Capabilities {
    pub(super) power: bool,
    pub(super) brightness: bool,
    pub(super) color: bool,
}

impl Capabilities {
    pub(super) fn from_catalog(caps: &[Value]) -> Self {
        Self {
            power: caps.iter().any(|cap| cap["type"] == ON),
            brightness: caps.iter().any(brightness),
            color: color_model(caps).is_some(),
        }
    }

    pub(super) fn any(self) -> bool {
        self.power || self.brightness || self.color
    }

    fn accepts(self, change: Change) -> bool {
        match change {
            Change::Power(_) => self.power,
            Change::Brightness(_) => self.brightness,
            Change::Color(_) => self.color,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::ui::windows) enum BatchChange {
    Power { on: bool },
    Brightness { brightness: u8 },
    Color { rgb: u32 },
}

impl BatchChange {
    pub(super) fn checked(self) -> Result<Change, String> {
        match self {
            Self::Power { on } => Ok(Change::Power(on)),
            Self::Brightness { brightness } if (1..=100).contains(&brightness) => {
                Ok(Change::Brightness(brightness))
            }
            Self::Color { rgb } if rgb <= 0xff_ffff => Ok(Change::Color(rgb)),
            Self::Brightness { .. } => Err("Укажите яркость от 1 до 100%.".into()),
            Self::Color { .. } => Err("Укажите цвет RGB в диапазоне от 0 до 16777215.".into()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Model {
    Rgb,
    Hsv,
}

fn color_model(caps: &[Value]) -> Option<Model> {
    let mut color = caps.iter().filter(|cap| cap["type"] == COLOR);
    let capability = color.next()?;
    if color.next().is_some() {
        return None;
    }
    match capability["parameters"]["color_model"].as_str()? {
        "rgb" => Some(Model::Rgb),
        "hsv" => Some(Model::Hsv),
        _ => None,
    }
}

pub(super) fn color_action(live: &[Value], catalog: &[Value], rgb: u32) -> Result<Value, String> {
    let model = color_model(catalog).ok_or("Выбранная лампа не поддерживает произвольный цвет.")?;
    let mut live_colors = live.iter().filter(|cap| cap["type"] == COLOR).peekable();
    if live_colors.peek().is_none()
        || live_colors.any(|cap| {
            cap["parameters"].get("color_model").is_some()
                && color_model(std::slice::from_ref(cap)) != Some(model)
        })
    {
        return Err("Яндекс не подтвердил возможность изменения цвета лампы.".into());
    }
    let (instance, value) = match model {
        Model::Rgb => ("rgb", json!(rgb)),
        Model::Hsv => {
            use crate::lighting::{color::Rgb, hsv};
            let hsv = hsv::from_rgb(Rgb::from_rrggbb(rgb));
            let percent = |value| (u16::from(value) * 100 + 127) / 255;
            let hue = if hsv.saturation == 0 { 0 } else { hsv.hue };
            (
                "hsv",
                json!({"h":hue,"s":percent(hsv.saturation),"v":percent(hsv.value)}),
            )
        }
    };
    Ok(json!({"type":COLOR,"state":{"instance":instance,"value":value}}))
}

impl Session {
    pub(super) fn apply_batch(
        &mut self,
        ticket: &str,
        lamps: &[usize],
        change: Change,
    ) -> Result<(), String> {
        if self.job.is_some() {
            return Err("Дождитесь завершения операции Алисы.".into());
        }
        let grant = self
            .grant
            .as_ref()
            .filter(|grant| grant.ticket == ticket && Instant::now() < grant.expires)
            .ok_or("Сначала войдите и выберите лампы заново.")?;
        let selected = select(&grant.lamps, lamps, change)?;
        let token = grant.token.clone();
        let next_ticket = nonce()?;
        self.start(
            "Проверяем выбранные лампы и отправляем разовую команду.",
            "Яндекс подтвердил команды всем выбранным лампам.",
            move |cancel| {
                apply_with(&selected, change, |path, data| {
                    if cancel.load(Ordering::Acquire) {
                        return Err("Команда лампам отменена.".into());
                    }
                    api(path, &token, data, cancel)
                })?;
                Ok(None)
            },
        )?;
        self.grant.as_mut().expect("checked grant").ticket = next_ticket;
        Ok(())
    }
}

fn select(available: &[Lamp], indices: &[usize], change: Change) -> Result<Vec<Lamp>, String> {
    if indices.is_empty() || indices.len() > MAX_LAMPS {
        return Err("Выберите от одной до 16 ламп.".into());
    }
    let mut unique = std::collections::BTreeSet::new();
    indices
        .iter()
        .map(|&index| {
            if !unique.insert(index) {
                return Err("Каждую лампу можно выбрать только один раз.".into());
            }
            let lamp = available
                .get(index)
                .ok_or("Выбранная лампа изменилась. Откройте настройки заново.")?;
            if !lamp.capabilities.accepts(change) {
                return Err("Выбранное действие поддерживают не все лампы.".into());
            }
            Ok(lamp.clone())
        })
        .collect()
}

fn apply_with(
    selected: &[Lamp],
    change: Change,
    mut request: impl FnMut(&str, Option<&[u8]>) -> Result<Value, String>,
) -> Result<(), String> {
    let catalog = request("/v1.0/user/info", None)?;
    let refreshed = lamps(&catalog)?;
    if catalog["status"] != "ok" {
        return Err("Не удалось подтвердить выбранные лампы.".into());
    }
    let mut commands = Vec::new();
    for lamp in selected {
        if !refreshed
            .iter()
            .any(|fresh| fresh.same_target(lamp) && fresh.capabilities.accepts(change))
        {
            return Err(
                "Выбранная лампа или её возможности изменились. Откройте настройки заново.".into(),
            );
        }
        let catalog_caps = catalog["devices"]
            .as_array()
            .and_then(|devices| devices.iter().find(|row| row["id"] == lamp.id))
            .and_then(|device| device["capabilities"].as_array())
            .ok_or("Яндекс не вернул умения выбранной лампы.")?;
        let data = request(&format!("/v1.0/devices/{}", encode(&lamp.id)), None)?;
        commands.push(command_for(lamp, &data, catalog_caps, change, false, true)?);
    }
    let devices = commands
        .iter()
        .map(|command| command["devices"][0].clone())
        .collect::<Vec<_>>();
    let body = serde_json::to_vec(&json!({"devices":devices}))
        .map_err(|_| "Некорректная команда Алисы.")?;
    const UNCONFIRMED: &str = "Яндекс не подтвердил все команды. Часть ламп могла измениться. Автоматического повтора не будет.";
    let result = request("/v1.0/devices/actions", Some(&body)).map_err(|error| {
        if error == SIGN_IN_AGAIN || error == ACCESS_DENIED {
            error
        } else {
            UNCONFIRMED.into()
        }
    })?;
    if confirms_batch(&result, &devices) {
        Ok(())
    } else {
        Err(UNCONFIRMED.into())
    }
}

fn confirms_batch(result: &Value, requested: &[Value]) -> bool {
    result["status"] == "ok"
        && result["devices"].as_array().is_some_and(|returned| {
            returned.len() == requested.len()
                && requested.iter().all(|target| {
                    let Some(actions) = target["actions"].as_array() else {
                        return false;
                    };
                    returned
                        .iter()
                        .filter(|device| device["id"] == target["id"])
                        .count()
                        == 1
                        && returned.iter().any(|device| {
                            device["id"] == target["id"] && confirmed_actions(device, actions)
                        })
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog_fixture() -> Value {
        let mut catalog = super::super::tests::fixture();
        catalog["devices"][0]["type"] = json!("devices.types.light.lamp");
        catalog["devices"][1]["type"] = json!("devices.types.light.strip");
        catalog["devices"][0]["capabilities"] = json!([
            {"type":ON},
            {"type":RANGE,"parameters":{"instance":"brightness"}},
            {"type":COLOR,"parameters":{"color_model":"rgb"}}
        ]);
        catalog["devices"][1]["capabilities"] = json!([
            {"type":ON}, {"type":COLOR,"parameters":{"color_model":"hsv"}}
        ]);
        catalog["devices"][2]["capabilities"] = json!([
            {"type":ON}, {"type":COLOR,"parameters":{"temperature_k":{"min":2700}}}
        ]);
        catalog
    }

    #[test]
    fn catalog_and_ipc_offer_only_explicit_capabilities_with_distinct_lamp_indices() {
        let mut catalog = catalog_fixture();
        let mut invalid = catalog["devices"][2].clone();
        invalid["id"] = json!("wrong-house");
        invalid["household_id"] = json!("other");
        catalog["devices"].as_array_mut().unwrap().push(invalid);
        for kind in ["devices.types.socket", "devices.types.light.unknown"] {
            let mut unrelated = catalog["devices"][0].clone();
            unrelated["type"] = json!(kind);
            unrelated["id"] = json!(kind);
            catalog["devices"].as_array_mut().unwrap().push(unrelated);
        }
        let lamps = lamps(&catalog).unwrap();
        assert_eq!(
            lamps
                .iter()
                .map(|lamp| lamp.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert_ne!(lamps[0].label, lamps[1].label);
        assert_eq!(
            json!(lamps[0].capabilities),
            json!({"power":true,"brightness":true,"color":true})
        );
        assert_eq!(
            json!(lamps[1].capabilities),
            json!({"power":true,"brightness":false,"color":true})
        );
        assert_eq!(
            json!(lamps[2].capabilities),
            json!({"power":true,"brightness":false,"color":false})
        );
        assert!(select(&lamps, &[0, 1], Change::Color(0x00ff00)).is_ok());
        assert!(select(&lamps, &[0, 2], Change::Color(0x00ff00)).is_err());
        assert!(select(&lamps, &[0, 1], Change::Brightness(60)).is_err());
        assert!(select(&lamps, &[1, 1], Change::Power(false)).is_err());
        assert!(select(&lamps, &[9], Change::Power(false)).is_err());
        assert!(select(&lamps, &[], Change::Power(false)).is_err());
        assert!(select(&lamps, &[0; MAX_LAMPS + 1], Change::Power(false)).is_err());
        let command = serde_json::from_value::<Action>(json!({"action":"batch","ticket":"fixture","lamps":[0,1],"change":{"kind":"color","rgb":0x00ff00}})).unwrap();
        let Action::Batch { change, .. } = command else {
            panic!("expected batch")
        };
        assert!(matches!(change.checked(), Ok(Change::Color(0x00ff00))));
        assert!(BatchChange::Color { rgb: 0x100_0000 }.checked().is_err());
    }

    #[test]
    fn color_batch_revalidates_all_lamps_then_posts_once_and_requires_every_confirmation() {
        let original = catalog_fixture();
        let selected =
            select(&lamps(&original).unwrap(), &[0, 1], Change::Color(0x00ff00)).unwrap();
        for (moved, unknown_color, off, partial) in [
            (true, false, false, false),
            (false, true, false, false),
            (false, false, true, false),
            (false, false, false, true),
            (false, false, false, false),
        ] {
            let mut catalog = original.clone();
            if moved {
                catalog["devices"][1]["room"] = json!("neighbor");
            }
            if unknown_color {
                catalog["devices"][1]["capabilities"][1]["parameters"]["color_model"] =
                    json!("unknown");
            }
            let mut posts = 0;
            let result = apply_with(
                &selected,
                Change::Color(0x00ff00),
                |path, data| match path {
                    "/v1.0/user/info" => Ok(catalog.clone()),
                    "/v1.0/devices/a" | "/v1.0/devices/b" => {
                        let id = path.rsplit('/').next().unwrap();
                        assert!(data.is_none());
                        Ok(
                            json!({"status":"ok","id":id,"room":"r","state":"online","capabilities":[
                                {"type":ON,"state":{"instance":"on","value": !(id == "b" && off)}},
                                {"type":COLOR,"state":{"instance":"temperature_k","value":3000}}
                            ]}),
                        )
                    }
                    "/v1.0/devices/actions" => {
                        posts += 1;
                        assert_eq!(
                            serde_json::from_slice::<Value>(data.unwrap()).unwrap(),
                            json!({"devices":[
                                {"id":"a","actions":[{"type":COLOR,"state":{"instance":"rgb","value":0x00ff00}}]},
                                {"id":"b","actions":[{"type":COLOR,"state":{"instance":"hsv","value":{"h":120,"s":100,"v":100}}}]}
                            ]})
                        );
                        Ok(json!({"status":"ok","devices":[
                            {"id":"b","capabilities":[{"type":COLOR,"state":{"instance":"hsv","action_result":{"status":if partial {"ERROR"} else {"DONE"}}}}]},
                            {"id":"a","capabilities":[{"type":COLOR,"state":{"instance":"rgb","action_result":{"status":"DONE"}}}]}
                        ]}))
                    }
                    _ => panic!("unexpected device or request: {path}"),
                },
            );
            assert_eq!(posts, u32::from(!moved && !unknown_color && !off));
            if partial {
                assert!(result.unwrap_err().contains("Часть ламп могла измениться"));
            } else {
                assert_eq!(result.is_ok(), !moved && !unknown_color && !off);
            }
        }
    }

    #[test]
    fn color_only_lamp_can_confirm_color_without_a_power_capability() {
        let mut catalog = catalog_fixture();
        catalog["devices"][1]["capabilities"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        let listed = lamps(&catalog).unwrap();
        assert_eq!(
            json!(listed[1].capabilities),
            json!({"power":false,"brightness":false,"color":true})
        );
        let caps = catalog["devices"][1]["capabilities"].as_array().unwrap();
        let data = json!({"status":"ok","id":"b","room":"r","state":"online","capabilities":[{"type":COLOR}]});
        let payload = command_for(
            &listed[1],
            &data,
            caps,
            Change::Color(0x00ff00),
            false,
            true,
        )
        .unwrap();
        assert_eq!(
            payload["devices"][0]["actions"][0]["state"]["instance"],
            "hsv"
        );
    }

    #[test]
    fn brightness_only_lamp_receives_no_power_action() {
        let mut catalog = catalog_fixture();
        catalog["devices"][0]["capabilities"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        let listed = lamps(&catalog).unwrap();
        let caps = catalog["devices"][0]["capabilities"].as_array().unwrap();
        let data = json!({"status":"ok","id":"a","room":"r","state":"online","capabilities":[
            {"type":RANGE,"parameters":{"instance":"brightness"}}
        ]});
        let payload =
            command_for(&listed[0], &data, caps, Change::Brightness(60), false, true).unwrap();
        assert_eq!(
            payload["devices"][0]["actions"],
            json!([{"type":RANGE,
            "state":{"instance":"brightness","value":60,"relative":false}}])
        );
    }

    #[test]
    fn power_and_brightness_commands_respect_live_state_and_bounds() {
        let catalog = catalog_fixture();
        let listed = lamps(&catalog).unwrap();
        let caps = catalog["devices"][0]["capabilities"].as_array().unwrap();
        let mut live = json!({"status":"ok","id":"a","room":"r","state":"online","capabilities":[
            {"type":ON,"state":{"instance":"on","value":false}},
            {"type":RANGE,"parameters":{"instance":"brightness","range":{"min":20,"max":80,"precision":5}}}
        ]});
        let command =
            command_for(&listed[0], &live, caps, Change::Power(false), false, true).unwrap();
        assert_eq!(
            command["devices"][0]["actions"],
            json!([{"type":ON,"state":{"instance":"on","value":false}}])
        );
        assert!(command_for(&listed[0], &live, caps, Change::Brightness(60), false, true).is_err());
        live["capabilities"][0]["state"]["value"] = json!(true);
        assert!(command_for(&listed[0], &live, caps, Change::Brightness(61), false, true).is_err());
        let command =
            command_for(&listed[0], &live, caps, Change::Brightness(60), false, true).unwrap();
        assert_eq!(
            command["devices"][0]["actions"],
            json!([{"type":RANGE,"state":{"instance":"brightness","value":60,"relative":false}}])
        );
        let power = live["capabilities"][0].clone();
        live["capabilities"].as_array_mut().unwrap().push(power);
        assert!(command_for(&listed[0], &live, caps, Change::Power(false), false, true).is_err());
        live["capabilities"].as_array_mut().unwrap().pop();
        live["household_id"] = json!("foreign");
        assert!(command_for(&listed[0], &live, caps, Change::Power(false), false, true).is_err());
    }
}
