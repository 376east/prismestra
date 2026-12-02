//! Read-only ARGB capabilities of one bound controller.
use super::*;
#[cfg(any(windows, test))]
use crate::devices::openrgb::identity_from_fields;
use crate::devices::openrgb::topology;
use serde::Serialize;

/// One managed owner rechecks this complete physical identity and topology
/// before writing. Success requires a fresh read of the resulting configuration.
#[cfg(windows)]
pub(crate) type ZoneSizeWriter =
    std::sync::Arc<dyn Fn(ZoneSizeRequest) -> Result<ConfirmedZoneSize, String> + Send + Sync>;

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ZoneSizeRequest {
    pub controller: String,
    pub expected_topology: String,
    pub zone: usize,
    pub leds: usize,
    pub min: usize,
    pub max: usize,
}

#[cfg(windows)]
impl ZoneSizeRequest {
    pub(crate) fn matches(&self, info: &ControllerInfo, inventory: &ChannelInventory) -> bool {
        use crate::devices::openrgb::{identity, valid_hash};

        if !valid_hash(&self.controller)
            || !valid_hash(&self.expected_topology)
            || identity(info) != self.controller
            || inventory.topology != self.expected_topology
        {
            return false;
        }
        let id = self.zone.to_string();
        let mut zones = inventory.channels.iter().filter(|channel| channel.id == id);
        zones.next().is_some_and(|zone| {
            zone.can_save()
                && (zone.min, zone.max) == (self.min, self.max)
                && (zone.min..=zone.max).contains(&self.leds)
        }) && zones.next().is_none()
    }
}

#[cfg(windows)]
pub(crate) struct ConfirmedZoneSize {
    pub controller: String,
    pub topology: String,
    pub zone: usize,
    pub leds: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct ChannelInventory {
    pub topology: String,
    pub channels: Vec<ZoneChannel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct UnconfiguredArgb {
    pub(crate) label: String,
    pub(crate) channels: Vec<ZoneChannel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ZoneChannel {
    pub id: String,
    pub label: String,
    pub leds: usize,
    pub mode: &'static str,
    pub min: usize,
    pub max: usize,
    #[cfg(windows)]
    #[serde(skip)]
    pub empty_manual: bool,
}

#[cfg(windows)]
pub(crate) struct ManualZoneTarget {
    pub info: ControllerInfo,
    pub inventory: ChannelInventory,
    pub description: String,
    pub version: String,
    pub limits: Vec<(usize, usize)>,
}

#[cfg(windows)]
impl ZoneChannel {
    pub(crate) fn can_save(&self) -> bool {
        self.empty_manual
            && self.mode == "manual"
            && self.leds == 0
            && self.min > 0
            && self.min <= self.max
    }
}

#[cfg(any(windows, test))]
impl OpenRgbSession {
    pub(crate) fn read_channels(
        &mut self,
        identity: &str,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<ChannelInventory, String> {
        self.read_channel_controller(identity, deadline, cancelled, |controller, info| {
            describe_channels(controller, &info)
        })
    }

    #[cfg(windows)]
    pub(crate) fn read_zone_target(
        &mut self,
        identity: &str,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<ManualZoneTarget, String> {
        self.read_channel_controller(identity, deadline, cancelled, |controller, info| {
            let inventory = describe_channels(controller, &info)?;
            let limits = controller
                .get_all_zones()
                .map(|zone| {
                    if zone.segment_iter().next().is_some() {
                        return Err(geometry_error("segmented controller cannot be configured"));
                    }
                    Ok((zone.leds_min(), zone.leds_max()))
                })
                .collect::<OpenRgbResult<_>>()?;
            Ok(ManualZoneTarget {
                info,
                inventory,
                description: controller.description().into(),
                version: controller.version().into(),
                limits,
            })
        })
    }

    fn read_channel_controller<T>(
        &mut self,
        identity: &str,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
        read: impl FnOnce(&Controller, ControllerInfo) -> OpenRgbResult<T>,
    ) -> Result<T, String> {
        let result = {
            let client = self.client.as_ref().ok_or("OpenRGB connection discarded")?;
            self.runtime.block_on(bounded(
                async {
                    let entries = client.get_controller_inventory().await?;
                    let controller = select_controller(entries, |fields| {
                        identity_from_fields(fields) == identity
                    })?
                    .ok_or_else(|| geometry_error("bound controller is missing"))?;
                    read(&controller, describe(&controller)?)
                },
                deadline,
                cancelled,
            ))
        };
        self.finish(result).map_err(Into::into)
    }
}

pub(super) fn unconfigured_argb(
    controller: &Controller,
    info: &ControllerInfo,
) -> Option<UnconfiguredArgb> {
    if !info.zones.iter().any(|zone| zone.leds == 0) {
        return None;
    }
    let channels = describe_channels(controller, info).ok()?.channels;
    if !channels
        .iter()
        .any(|zone| zone.mode == "manual" && zone.leds == 0)
    {
        return None;
    }
    let label: String = info
        .name
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    Some(UnconfiguredArgb {
        label: if label.trim().is_empty() {
            "OpenRGB".into()
        } else {
            label
        },
        channels,
    })
}

fn describe_channels(
    controller: &Controller,
    info: &ControllerInfo,
) -> OpenRgbResult<ChannelInventory> {
    use openrgb2::{ZoneFlags, ZoneType};

    if info.kind == "Virtual" || !info.supports_direct {
        return Err(geometry_error("no physical Direct controller"));
    }
    if info.zones.len() > MAX_CONTROLLERS || info.leds > MAX_LEDS {
        return Err(geometry_error("too many ARGB zones or LEDs"));
    }
    let channels = controller
        .get_all_zones()
        .map(|zone| {
            let min = zone.leds_min().max(1);
            let max = zone
                .leds_max()
                .min(MAX_LEDS - info.leds + zone.num_output_leds());
            let manual = zone.flags().is_some_and(|flags| {
                flags.contains(ZoneFlags::ManuallyConfigurableSize)
                    && !flags.contains(ZoneFlags::ResizableForEffectsOnly)
            }) && zone.zone_type() == ZoneType::Linear
                && zone.matrix_data().is_none()
                && zone.segment_iter().next().is_none()
                && min <= max;
            ZoneChannel {
                id: zone.id().to_string(),
                label: zone
                    .name()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(100)
                    .collect(),
                leds: zone.num_output_leds(),
                mode: if manual { "manual" } else { "autoUnsupported" },
                min: if manual { min } else { 0 },
                max: if manual { max } else { 0 },
                #[cfg(windows)]
                empty_manual: manual
                    && info.kind == "Motherboard"
                    && info.location.starts_with("HID: ")
                    && zone.num_leds() == 0
                    && zone.flags().is_some_and(|flags| {
                        !flags.contains(ZoneFlags::ManuallyConfiguredSize)
                            && !flags.contains(ZoneFlags::ZoneGeometryMayChange)
                    }),
            }
        })
        .collect();
    Ok(ChannelInventory {
        topology: topology(info),
        channels,
    })
}
