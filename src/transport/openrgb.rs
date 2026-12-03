// SPDX-License-Identifier: GPL-2.0-or-later
//! OpenRGB SDK adapter. Construct and use on the existing output worker.
//! Inventory never initializes devices; only explicit `open_output` changes mode.
use openrgb2::{
    Color, Controller, ControllerInventoryEntry, OpenRgbClient, OpenRgbError, OpenRgbResult,
};
use std::{
    future::Future,
    net::SocketAddr,
    time::{Duration, Instant},
};

pub const MAX_CONTROLLERS: usize = 128;
pub const MAX_LEDS: usize = 8192;
const OPERATION_LIMIT: Duration = Duration::from_secs(3);

mod channels;
pub(crate) use channels::UnconfiguredArgb;
#[cfg(windows)]
pub(crate) use channels::{
    ChannelInventory, ConfirmedZoneSize, ManualZoneTarget, ZoneChannel, ZoneSizeRequest,
    ZoneSizeWriter,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZoneInfo {
    pub id: usize,
    pub name: String,
    pub kind: String,
    pub leds: usize,
    pub reported_leds: usize,
    pub led_offset: usize,
    pub matrix: Option<MatrixInfo>,
    pub reported_matrix: Option<ReportedMatrixInfo>,
    pub matrix_warning: Option<String>,
}

/// Bounded original topology, retained even when an effects-only matrix cannot
/// faithfully represent the physical output. It participates in identity checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportedMatrixInfo {
    pub width: usize,
    pub height: usize,
    pub zone_local_indices: Vec<u32>,
}

/// SDK matrix cells, converted from zone-local to controller-global LED indices.
/// Holes remain empty; LEDs absent from the grid are not assigned invented positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixInfo {
    pub width: usize,
    pub height: usize,
    pub led_indices: Vec<Option<usize>>,
}

/// Identity deliberately includes more than the ephemeral SDK controller ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControllerInfo {
    pub id: usize,
    pub name: String,
    pub vendor: String,
    pub serial: String,
    pub location: String,
    pub kind: String,
    pub leds: usize,
    pub led_names: Vec<String>,
    pub zones: Vec<ZoneInfo>,
    pub supports_direct: bool,
}

impl ControllerInfo {
    pub(crate) fn physical_identity(&self) -> [&str; 5] {
        [
            &self.name,
            &self.vendor,
            &self.serial,
            &self.location,
            &self.kind,
        ]
    }
}

pub(crate) struct InventoryEntry {
    id: usize,
    identity: InventoryIdentity,
    pub(crate) description: OpenRgbResult<ControllerInfo>,
    pub(crate) unconfigured_argb: Option<UnconfiguredArgb>,
    #[cfg(windows)]
    pub(crate) motherboard_channels: Option<Vec<ZoneChannel>>,
}

impl InventoryEntry {
    pub(crate) fn identity_fields(&self) -> Option<[&str; 5]> {
        self.identity.complete()
    }

    pub(crate) fn location(&self) -> Option<&str> {
        match &self.identity {
            InventoryIdentity::Complete(fields) => Some(&fields[3]),
            InventoryIdentity::Prefix(fields) => Some(&fields[3]),
            InventoryIdentity::Unknown => None,
        }
    }

    pub(crate) fn diagnostic_name(&self) -> String {
        let name = match &self.identity {
            InventoryIdentity::Complete(fields) => fields[0].as_str(),
            InventoryIdentity::Prefix(fields) => fields[0].as_str(),
            InventoryIdentity::Unknown => "",
        };
        let label: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
        if label.trim().is_empty() {
            format!("OpenRGB #{}", self.id)
        } else {
            label
        }
    }
}

enum InventoryIdentity {
    Complete([String; 5]),
    Prefix([String; 4]),
    Unknown,
}

impl From<&ControllerInventoryEntry> for InventoryIdentity {
    fn from(entry: &ControllerInventoryEntry) -> Self {
        match entry {
            ControllerInventoryEntry::Ready(controller) => {
                Self::Complete(identity_fields(controller, &kind(controller)).map(str::to_owned))
            }
            ControllerInventoryEntry::Unavailable {
                identity: Some(fields),
                ..
            } => Self::Prefix(fields.clone()),
            ControllerInventoryEntry::Unavailable { identity: None, .. } => Self::Unknown,
        }
    }
}

impl InventoryIdentity {
    fn complete(&self) -> Option<[&str; 5]> {
        match self {
            Self::Complete(fields) => Some(fields.each_ref().map(String::as_str)),
            Self::Prefix(_) | Self::Unknown => None,
        }
    }

    fn could_match(&self, fields: [&str; 5]) -> bool {
        match self {
            Self::Complete(candidate) => candidate.each_ref().map(String::as_str) == fields,
            // The virtual flag that determines kind is in the unreadable body.
            Self::Prefix(candidate) => candidate.each_ref().map(String::as_str) == fields[..4],
            Self::Unknown => true,
        }
    }
}

fn ambiguous_identity<'a>(
    identities: impl Iterator<Item = &'a InventoryIdentity>,
    fields: [&str; 5],
) -> bool {
    identities
        .filter(|identity| identity.could_match(fields))
        .nth(1)
        .is_some()
}

pub(crate) fn inventory_identity_is_ambiguous(
    entries: &[InventoryEntry],
    fields: [&str; 5],
) -> bool {
    ambiguous_identity(entries.iter().map(|entry| &entry.identity), fields)
}

fn kind(controller: &Controller) -> String {
    if controller
        .flags()
        .is_some_and(|flags| flags.contains(openrgb2::ControllerFlags::IsVirtual))
    {
        "Virtual".into()
    } else {
        format!("{:?}", controller.device_type())
    }
}

fn identity_fields<'a>(controller: &'a Controller, kind: &'a str) -> [&'a str; 5] {
    [
        controller.name(),
        controller.vendor(),
        controller.serial(),
        controller.location(),
        kind,
    ]
}

fn describe(c: &Controller) -> OpenRgbResult<ControllerInfo> {
    let mut offset = 0usize;
    let mut mapped = vec![false; c.colors().len()];
    let mut zones = Vec::new();
    for z in c.get_all_zones() {
        let reported_matrix = z
            .matrix_data()
            .map(|m| {
                let cells = (m.width() as usize)
                    .checked_mul(m.height() as usize)
                    .filter(|&n| n > 0 && n <= MAX_LEDS && n == m.indices().len())
                    .ok_or_else(|| geometry_error("matrix dimensions exceed limits"))?;
                debug_assert!(cells <= MAX_LEDS);
                Ok::<_, openrgb2::OpenRgbError>(ReportedMatrixInfo {
                    width: m.width() as usize,
                    height: m.height() as usize,
                    zone_local_indices: m.indices().to_vec(),
                })
            })
            .transpose()?;
        let virtual_matrix = z.num_output_leds() != z.num_leds() && reported_matrix.is_some();
        let matrix = z
            .matrix_data()
            .filter(|_| !virtual_matrix)
            .map(|m| {
                let width = m.width() as usize;
                let height = m.height() as usize;
                let cells = width
                    .checked_mul(height)
                    .filter(|&n| n > 0 && n <= MAX_LEDS)
                    .ok_or_else(|| geometry_error("matrix dimensions exceed limits"))?;
                if width == 0 || height == 0 || cells != m.indices().len() {
                    return Err(geometry_error("matrix dimensions do not match cells"));
                }
                let mut indices = Vec::with_capacity(cells);
                for &local in m.indices() {
                    if local == u32::MAX {
                        indices.push(None);
                        continue;
                    }
                    let local = local as usize;
                    let global = offset
                        .checked_add(local)
                        .filter(|&n| local < z.num_output_leds() && n < mapped.len())
                        .ok_or_else(|| {
                            geometry_error("matrix LED index is outside its zone or controller")
                        })?;
                    if std::mem::replace(&mut mapped[global], true) {
                        return Err(geometry_error("duplicate matrix LED index"));
                    }
                    indices.push(Some(global));
                }
                Ok(MatrixInfo {
                    width,
                    height,
                    led_indices: indices,
                })
            })
            .transpose()?;
        zones.push(ZoneInfo { id: z.id(), name: z.name().into(),
            kind: format!("{:?}", z.zone_type()), leds: z.num_output_leds(), reported_leds: z.num_leds(),
            led_offset: offset, matrix, reported_matrix,
            matrix_warning: virtual_matrix.then(|| "Effects-only virtual matrix has no faithful physical map; use linear output layout".into()) });
        offset = offset
            .checked_add(z.num_output_leds())
            .filter(|&n| n <= MAX_LEDS && n <= c.colors().len())
            .ok_or_else(|| geometry_error("zone offsets exceed limits"))?;
    }
    Ok(ControllerInfo {
        id: c.id(),
        name: c.name().into(),
        vendor: c.vendor().into(),
        serial: c.serial().into(),
        location: c.location().into(),
        kind: kind(c),
        leds: c.colors().len(),
        led_names: c.led_iter().map(|l| l.name().to_owned()).collect(),
        zones,
        supports_direct: c.modes().iter().any(|m| {
            matches!(m.name(), "Direct" | "direct")
                && !m.flags().contains(openrgb2::ModeFlag::AutomaticSave)
        }),
    })
}

fn geometry_error(message: &str) -> openrgb2::OpenRgbError {
    openrgb2::OpenRgbError::ProtocolError(format!("OpenRGB invalid geometry: {message}"))
}

#[derive(Debug)]
pub(crate) enum Error {
    Cancelled,
    Deadline,
    Sdk(OpenRgbError),
    Failed(String),
}

impl Error {
    #[cfg(any(windows, test))]
    pub(crate) fn is_unavailable(&self) -> bool {
        use std::io::ErrorKind;
        match self {
            Self::Deadline | Self::Sdk(OpenRgbError::Timeout(_)) => true,
            Self::Sdk(OpenRgbError::ConnectionError { source, .. })
            | Self::Sdk(OpenRgbError::CommunicationError { source }) => matches!(
                source.kind(),
                ErrorKind::ConnectionRefused
                    | ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::NotConnected
                    | ErrorKind::NetworkUnreachable
                    | ErrorKind::HostUnreachable
                    | ErrorKind::TimedOut
                    | ErrorKind::BrokenPipe
                    | ErrorKind::UnexpectedEof
            ),
            _ => false,
        }
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Self {
        Self::Failed(message.into())
    }
}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        match error {
            Error::Cancelled => "OpenRGB operation cancelled; connection discarded".into(),
            Error::Deadline => "OpenRGB operation timed out; connection discarded".into(),
            Error::Sdk(error) => format!("OpenRGB: {error}"),
            Error::Failed(message) => message,
        }
    }
}

async fn bounded<T>(
    future: impl Future<Output = OpenRgbResult<T>>,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> Result<T, Error> {
    let deadline = deadline.min(Instant::now() + OPERATION_LIMIT);
    let mut future = std::pin::pin!(future);
    loop {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Error::Deadline);
        }
        match tokio::time::timeout(remaining.min(Duration::from_millis(10)), future.as_mut()).await
        {
            Ok(result) => return result.map_err(Error::Sdk),
            Err(_) => continue,
        }
    }
}

/// No thread or reconnect loop. Errors permanently discard this session's socket.
pub struct OpenRgbSession {
    runtime: tokio::runtime::Runtime,
    client: Option<OpenRgbClient>,
    output: Option<(ControllerInfo, Controller)>,
}

impl OpenRgbSession {
    /// An explicit endpoint avoids implicit access to a running hardware server.
    pub fn connect(
        endpoint: SocketAddr,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, String> {
        Self::connect_checked(endpoint, deadline, cancelled, |_, _| Ok(())).map_err(Into::into)
    }

    pub(crate) fn connect_checked(
        endpoint: SocketAddr,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
        check: impl FnOnce(SocketAddr, SocketAddr) -> Result<(), String>,
    ) -> Result<Self, Error> {
        let deadline = deadline.min(Instant::now() + OPERATION_LIMIT);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| Error::Failed(format!("OpenRGB runtime: {e}")))?;
        let mut client = runtime.block_on(bounded(
            OpenRgbClient::connect_to_checked(endpoint, 6, |local, peer| {
                check(local, peer).map_err(OpenRgbError::ProtocolError)?;
                // Ownership lookup can block while Stop or the deadline expires.
                if cancelled() {
                    return Err(OpenRgbError::ProtocolError(
                        "OpenRGB connect cancelled before SDK negotiation".into(),
                    ));
                }
                if Instant::now() >= deadline {
                    return Err(OpenRgbError::ProtocolError(
                        "OpenRGB connect deadline expired before SDK negotiation".into(),
                    ));
                }
                Ok(())
            }),
            deadline,
            cancelled,
        ))?;
        if client.get_protocol_version() != 6 {
            return Err("OpenRGB SDK protocol 6 required".into());
        }
        Ok(Self {
            runtime,
            client: Some(client),
            output: None,
        })
    }

    pub fn scan(
        &mut self,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<ControllerInfo>, String> {
        let result = {
            let client = self.client.as_ref().ok_or("OpenRGB connection discarded")?;
            self.runtime.block_on(bounded(
                async {
                    client
                        .get_all_controllers()
                        .await?
                        .iter()
                        .map(describe)
                        .collect()
                },
                deadline,
                cancelled,
            ))
        };
        self.finish(result).map_err(Into::into)
    }

    /// Retain all readable ownership fields when a description is unavailable.
    pub(crate) fn scan_inventory(
        &mut self,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<InventoryEntry>, Error> {
        self.scan_inventory_with_receipt(deadline, cancelled, false)
    }

    pub(crate) fn scan_inventory_with_receipt(
        &mut self,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
        _observe_motherboards: bool,
    ) -> Result<Vec<InventoryEntry>, Error> {
        let result = {
            let client = self.client.as_ref().ok_or("OpenRGB connection discarded")?;
            self.runtime.block_on(bounded(
                async {
                    let entries = client.get_controller_inventory().await?;
                    Ok(entries
                        .into_iter()
                        .map(|entry| {
                            let identity = InventoryIdentity::from(&entry);
                            match entry {
                                ControllerInventoryEntry::Ready(controller) => {
                                    let description = describe(&controller);
                                    let unconfigured_argb =
                                        description.as_ref().ok().and_then(|info| {
                                            channels::unconfigured_argb(&controller, info)
                                        });
                                    #[cfg(windows)]
                                    let motherboard_channels = description
                                        .as_ref()
                                        .ok()
                                        .filter(|info| {
                                            _observe_motherboards && info.kind == "Motherboard"
                                        })
                                        .and_then(|info| {
                                            channels::describe_channels(&controller, info).ok()
                                        })
                                        .map(|report| report.channels);
                                    InventoryEntry {
                                        id: controller.id(),
                                        identity,
                                        description,
                                        unconfigured_argb,
                                        #[cfg(windows)]
                                        motherboard_channels,
                                    }
                                }
                                ControllerInventoryEntry::Unavailable { id, error, .. } => {
                                    InventoryEntry {
                                        id,
                                        identity,
                                        description: Err(error),
                                        unconfigured_argb: None,
                                        #[cfg(windows)]
                                        motherboard_channels: None,
                                    }
                                }
                            }
                        })
                        .collect())
                },
                deadline,
                cancelled,
            ))
        };
        self.finish(result)
    }

    /// Revalidates the exact ID and complete inventory identity before mode activation.
    /// Identical ambiguous devices are rejected even if their SDK IDs differ.
    pub fn open_output(
        &mut self,
        expected: &ControllerInfo,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(), String> {
        self.open_output_checked(expected, deadline, cancelled)
            .map_err(Into::into)
    }

    pub(crate) fn open_output_checked(
        &mut self,
        expected: &ControllerInfo,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(), Error> {
        if expected.leds == 0 || expected.leds > MAX_LEDS || !expected.supports_direct {
            return Err(
                "OpenRGB controller has no supported whole-controller direct output".into(),
            );
        }
        let result = {
            let client = self.client.as_ref().ok_or("OpenRGB connection discarded")?;
            self.runtime.block_on(bounded(
                async {
                    let mut entries = client.get_controller_inventory().await?;
                    if let Some(index) = entries.iter().position(|entry| {
                        matches!(entry, ControllerInventoryEntry::Unavailable { id, .. } if *id == expected.id)
                    }) && let ControllerInventoryEntry::Unavailable { error, .. } = entries.swap_remove(index) {
                        return Err(error);
                    }
                    let controller = select_controller(entries, |fields| {
                        fields == expected.physical_identity()
                    })?;
                    let Some(controller) = controller else {
                        return Err(binding_changed());
                    };
                    if describe(&controller)? != *expected {
                        return Err(binding_changed());
                    }
                    if cancelled() {
                        return Err(openrgb2::OpenRgbError::ProtocolError(
                            "OpenRGB activation cancelled before changing device mode".into(),
                        ));
                    }
                    controller.set_controllable_mode().await?;
                    Ok(controller)
                },
                deadline,
                cancelled,
            ))
        };
        let controller = self.finish(result)?;
        self.output = Some((expected.clone(), controller));
        Ok(())
    }

    /// Success means SDK submission completed. It does not prove physical LED state.
    pub fn submit(
        &mut self,
        rgb: &[[u8; 3]],
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(), String> {
        let (expected, controller) = self.output.as_ref().ok_or("OpenRGB output is not open")?;
        if rgb.len() != expected.leds || rgb.len() > MAX_LEDS {
            return Err("OpenRGB frame must cover the complete controller".into());
        }
        let result = {
            self.runtime.block_on(bounded(
                controller.set_leds(rgb.iter().map(|c| Color::new(c[0], c[1], c[2]))),
                deadline,
                cancelled,
            ))
        };
        self.finish(result).map_err(Into::into)
    }

    fn finish<T>(&mut self, result: Result<T, Error>) -> Result<T, Error> {
        if result.is_err() {
            self.output = None;
            self.client = None;
        }
        result
    }
}

fn binding_changed() -> openrgb2::OpenRgbError {
    openrgb2::OpenRgbError::ProtocolError(
        "OpenRGB controller identity or topology changed; rescan and bind again".into(),
    )
}

fn select_controller(
    mut entries: Vec<ControllerInventoryEntry>,
    matches: impl Fn([&str; 5]) -> bool,
) -> OpenRgbResult<Option<Controller>> {
    let identities: Vec<_> = entries.iter().map(InventoryIdentity::from).collect();
    let Some((index, fields)) = identities
        .iter()
        .enumerate()
        .filter_map(|(index, identity)| identity.complete().map(|fields| (index, fields)))
        .find(|(_, fields)| matches(*fields))
    else {
        return Ok(None);
    };
    if ambiguous_identity(identities.iter(), fields) {
        return Err(openrgb2::OpenRgbError::ProtocolError(
            "OpenRGB controller identity is ambiguous; no output activated".into(),
        ));
    }
    let ControllerInventoryEntry::Ready(controller) = entries.swap_remove(index) else {
        unreachable!("only decoded controllers have a complete identity");
    };
    Ok(Some(controller))
}

#[cfg(test)]
#[path = "openrgb_tests.rs"]
pub(crate) mod tests;
