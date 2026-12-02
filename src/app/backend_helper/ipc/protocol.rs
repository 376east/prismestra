use super::super::{
    FRESH_MS,
    clock::{self, LEASE_MS},
};

pub const WIRE_BYTES: usize = 112;

use crate::transport::openrgb::{MAX_CONTROLLERS, MAX_LEDS, ZoneSizeRequest};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZoneCommand {
    pub pid: u32,
    pub generation: u64,
    controller: [u8; 32],
    topology: [u8; 32],
    zone: u16,
    leds: u16,
    min: u16,
    max: u16,
}

impl ZoneCommand {
    pub fn new(pid: u32, generation: u64, request: &ZoneSizeRequest) -> Option<Self> {
        let value = Self {
            pid,
            generation,
            controller: decode_hash(&request.controller)?,
            topology: decode_hash(&request.expected_topology)?,
            zone: request.zone.try_into().ok()?,
            leds: request.leds.try_into().ok()?,
            min: request.min.try_into().ok()?,
            max: request.max.try_into().ok()?,
        };
        value.valid().then_some(value)
    }

    fn valid(self) -> bool {
        self.pid != 0
            && self.generation != 0
            && usize::from(self.zone) < MAX_CONTROLLERS
            && usize::from(self.max) <= MAX_LEDS
            && self.min > 0
            && (self.min..=self.max).contains(&self.leds)
    }

    pub fn request(self) -> ZoneSizeRequest {
        ZoneSizeRequest {
            controller: encode_hash(self.controller),
            expected_topology: encode_hash(self.topology),
            zone: self.zone.into(),
            leds: self.leds.into(),
            min: self.min.into(),
            max: self.max.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZoneReport {
    pub sequence: u64,
    topology: Option<[u8; 32]>,
}

impl ZoneReport {
    pub fn new(sequence: u64, topology: Option<&str>) -> Self {
        Self {
            sequence,
            topology: topology.and_then(decode_hash),
        }
    }

    pub fn observed(self) -> Option<String> {
        self.topology.map(encode_hash)
    }
}

fn decode_hash(value: &str) -> Option<[u8; 32]> {
    if !crate::devices::openrgb::valid_hash(value) {
        return None;
    }
    let mut result = [0; 32];
    for (index, item) in result.iter_mut().enumerate() {
        *item = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(result)
}

fn encode_hash(value: [u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut result = String::with_capacity(64);
    for byte in value {
        let _ = write!(result, "{byte:02x}");
    }
    result
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Heartbeat,
    Pause,
    Exit,
    ConfigureZone(ZoneCommand),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Active,
    Paused,
    Closed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reply {
    pub phase: Phase,
    pub backend: Backend,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Backend {
    pub pid: u32,
    pub generation: u64,
    pub ready: bool,
    pub inventory_confirmed: bool,
    pub zone: Option<ZoneReport>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Frame {
    Command {
        epoch: u64,
        seq: u64,
        tick: u64,
        command: Command,
    },
    Ready {
        epoch: u64,
        seq: u64,
        tick: u64,
        reply: Reply,
    },
    Ack {
        epoch: u64,
        seq: u64,
        tick: u64,
        phase: Phase,
    },
}

impl Frame {
    pub fn encode(self) -> [u8; WIRE_BYTES] {
        let (epoch, seq, tick, kind, value, backend) = match self {
            Self::Command {
                epoch,
                seq,
                tick,
                command,
            } => (
                epoch,
                seq,
                tick,
                match command {
                    Command::Heartbeat => 1,
                    Command::Pause => 2,
                    Command::Exit => 3,
                    Command::ConfigureZone(_) => 6,
                },
                0,
                Backend::default(),
            ),
            Self::Ready {
                epoch,
                seq,
                tick,
                reply,
            } => (
                epoch,
                seq,
                tick,
                4,
                match reply.phase {
                    Phase::Active => 0,
                    Phase::Paused => 1,
                    Phase::Closed => 2,
                } | (u8::from(reply.backend.ready) << 2)
                    | (u8::from(reply.backend.inventory_confirmed) << 3),
                reply.backend,
            ),
            Self::Ack {
                epoch,
                seq,
                tick,
                phase,
            } => (
                epoch,
                seq,
                tick,
                5,
                match phase {
                    Phase::Active => 0,
                    Phase::Paused => 1,
                    Phase::Closed => 2,
                },
                Backend::default(),
            ),
        };
        let mut bytes = [0; WIRE_BYTES];
        bytes[..4].copy_from_slice(&[3, kind, value, 0]);
        bytes[4..12].copy_from_slice(&epoch.to_le_bytes());
        bytes[12..20].copy_from_slice(&seq.to_le_bytes());
        bytes[20..28].copy_from_slice(&tick.to_le_bytes());
        bytes[28..32].copy_from_slice(&backend.pid.to_le_bytes());
        bytes[32..40].copy_from_slice(&backend.generation.to_le_bytes());
        if let Self::Command {
            command: Command::ConfigureZone(zone),
            ..
        } = self
        {
            bytes[28..32].copy_from_slice(&zone.pid.to_le_bytes());
            bytes[32..40].copy_from_slice(&zone.generation.to_le_bytes());
            bytes[40..72].copy_from_slice(&zone.controller);
            bytes[72..104].copy_from_slice(&zone.topology);
            for (slot, value) in bytes[104..]
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip([zone.zone, zone.leds, zone.min, zone.max])
            {
                *slot = value.to_le_bytes();
            }
        } else if let Some(zone) = backend.zone {
            bytes[40] = if zone.topology.is_some() { 2 } else { 1 };
            bytes[41..49].copy_from_slice(&zone.sequence.to_le_bytes());
            if let Some(topology) = zone.topology {
                bytes[49..81].copy_from_slice(&topology);
            }
        }
        bytes
    }

    pub fn decode(bytes: [u8; WIRE_BYTES]) -> Option<Self> {
        let [version, kind, value, reserved] = bytes[..4].try_into().unwrap();
        let epoch = u64::from_le_bytes(bytes[4..12].try_into().unwrap());
        let seq = u64::from_le_bytes(bytes[12..20].try_into().unwrap());
        let tick = u64::from_le_bytes(bytes[20..28].try_into().unwrap());
        let pid = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        let generation = u64::from_le_bytes(bytes[32..40].try_into().unwrap());
        if version != 3
            || reserved != 0
            || epoch == 0
            || seq == 0
            || (!matches!(kind, 4 | 6) && (pid != 0 || generation != 0))
            || (!matches!(kind, 4 | 6) && bytes[40..].iter().any(|byte| *byte != 0))
        {
            return None;
        }
        match (kind, value) {
            (1..=3, 0) => Some(Self::Command {
                epoch,
                seq,
                tick,
                command: [Command::Heartbeat, Command::Pause, Command::Exit][kind as usize - 1],
            }),
            (4, 0 | 1 | 4 | 12) if value & 4 == 0 || (pid != 0 && generation != 0) => {
                let zone = match bytes[40] {
                    0 if bytes[41..].iter().all(|byte| *byte == 0) => None,
                    kind @ (1 | 2) if bytes[81..].iter().all(|byte| *byte == 0) => {
                        let sequence = u64::from_le_bytes(bytes[41..49].try_into().unwrap());
                        if sequence == 0
                            || sequence >= seq
                            || (kind == 1 && bytes[49..81].iter().any(|byte| *byte != 0))
                        {
                            return None;
                        }
                        Some(ZoneReport {
                            sequence,
                            topology: (kind == 2).then(|| bytes[49..81].try_into().unwrap()),
                        })
                    }
                    _ => return None,
                };
                Some(Self::Ready {
                    epoch,
                    seq,
                    tick,
                    reply: Reply {
                        phase: [Phase::Active, Phase::Paused, Phase::Closed][(value & 3) as usize],
                        backend: Backend {
                            pid,
                            generation,
                            ready: value & 4 != 0,
                            inventory_confirmed: value & 8 != 0,
                            zone,
                        },
                    },
                })
            }
            (5, 0..=2) => Some(Self::Ack {
                epoch,
                seq,
                tick,
                phase: [Phase::Active, Phase::Paused, Phase::Closed][value as usize],
            }),
            (6, 0) => {
                let read =
                    |offset| u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap());
                let zone = ZoneCommand {
                    pid,
                    generation,
                    controller: bytes[40..72].try_into().unwrap(),
                    topology: bytes[72..104].try_into().unwrap(),
                    zone: read(104),
                    leds: read(106),
                    min: read(108),
                    max: read(110),
                };
                zone.valid().then_some(Self::Command {
                    epoch,
                    seq,
                    tick,
                    command: Command::ConfigureZone(zone),
                })
            }
            _ => None,
        }
    }

    pub fn reply_for(self, expected_epoch: u64, expected_seq: u64, now: u64) -> Option<Reply> {
        match self {
            Self::Ready {
                epoch,
                seq,
                tick,
                reply,
            } if epoch == expected_epoch
                && seq == expected_seq
                && clock::fresh(tick, now, FRESH_MS) =>
            {
                Some(reply)
            }
            _ => None,
        }
    }

    pub fn ack_for(self, expected_epoch: u64, expected_seq: u64, now: u64) -> Option<Phase> {
        match self {
            Self::Ack {
                epoch,
                seq,
                tick,
                phase,
            } if epoch == expected_epoch
                && seq == expected_seq
                && clock::fresh(tick, now, FRESH_MS) =>
            {
                Some(phase)
            }
            _ => None,
        }
    }
}

pub struct Control {
    epoch: u64,
    seq: u64,
    tick: u64,
    deadline: u64,
    phase: Phase,
}

impl Control {
    /// Bootstrap uses the most recent request already authenticated by installed policy.
    pub fn new(epoch: u64, authorized_tick: u64, now: u64) -> Option<Self> {
        let deadline = authorized_tick.checked_add(LEASE_MS)?;
        (epoch != 0 && authorized_tick <= now && now < deadline).then_some(Self {
            epoch,
            seq: 0,
            tick: authorized_tick,
            deadline,
            phase: Phase::Active,
        })
    }

    pub fn deadline(&self) -> u64 {
        self.deadline
    }
    pub fn accept(&mut self, frame: Frame, now: u64, mut backend: Backend) -> Option<Frame> {
        let Frame::Command {
            epoch,
            seq,
            tick,
            command,
        } = frame
        else {
            return None;
        };
        if self.phase == Phase::Closed
            || now >= self.deadline
            || epoch != self.epoch
            || seq <= self.seq
            || tick < self.tick
            || !now.checked_sub(tick).is_some_and(|age| age < LEASE_MS)
        {
            return None;
        }
        if command == Command::Heartbeat {
            self.deadline = tick.checked_add(LEASE_MS)?;
        }
        self.seq = seq;
        self.tick = tick;
        match command {
            Command::Heartbeat | Command::ConfigureZone(_) => {}
            Command::Pause => self.phase = Phase::Paused,
            Command::Exit => self.phase = Phase::Closed,
        }
        if command != Command::Heartbeat {
            return Some(Frame::Ack {
                epoch,
                seq,
                tick: now,
                phase: self.phase,
            });
        }
        backend.ready &= self.phase == Phase::Active;
        backend.inventory_confirmed &= backend.ready;
        if self.phase != Phase::Active {
            backend.zone = None;
        }
        Some(Frame::Ready {
            epoch,
            seq,
            tick: now,
            reply: Reply {
                phase: self.phase,
                backend,
            },
        })
    }
}
