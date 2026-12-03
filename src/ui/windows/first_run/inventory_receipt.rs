//! Bounded local evidence from SDK6 reads that first-run already performed.
use super::{CancellationReason, Phase};
use crate::{
    app::lighting_bindings::discovery::{SdkChannel, SdkMetadata},
    transport::openrgb::UnconfiguredArgb,
};
use serde::Serialize;
use std::{collections::BTreeMap, path::Path, sync::Arc};

const MAX_SNAPSHOTS: usize = 4;
const MAX_BOARDS: usize = 8;
const MAX_ZONES: usize = 16;
pub(super) const FILE_NAME: &str = "first-run-sdk-inventory.json";

#[derive(Default)]
pub(super) struct Receipt {
    run: Option<String>,
    context: Option<u64>,
    scope: u64,
    sequence: u64,
    recorded: u64,
    previous: Option<Arc<SdkMetadata>>,
    boards: BTreeMap<String, BoardIdentity>,
    snapshots: Vec<Snapshot>,
}

struct BoardIdentity {
    alias: usize,
    topology: String,
    revision: u64,
}

#[derive(Serialize)]
struct Snapshot {
    sequence: u64,
    utc_seconds: i64,
    attempt: u8,
    phase: Phase,
    cancellation_reason: Option<CancellationReason>,
    complete: bool,
    advertised: Option<usize>,
    unreadable: Option<usize>,
    ambiguous_motherboards: usize,
    motherboards_truncated: bool,
    motherboards: Vec<Board>,
    argb_preview_count: usize,
    visible_motherboards: Vec<VisibleBoard>,
}

#[derive(Serialize)]
struct Board {
    alias: usize,
    map_revision: u64,
    channels: Option<Vec<SdkChannel>>,
    channels_truncated: bool,
}

#[derive(Serialize)]
struct VisibleBoard {
    alias: usize,
    row: usize,
}

pub(super) struct Context {
    pub(super) revision: u64,
    pub(super) attempt: u8,
    pub(super) phase: Phase,
    pub(super) cancellation_reason: Option<CancellationReason>,
    pub(super) utc_seconds: i64,
}

impl Receipt {
    pub(super) fn new(installed: bool) -> Self {
        let mut bytes = [0; 16];
        let run = (installed && getrandom::fill(&mut bytes).is_ok())
            .then(|| format!("{:032x}", u128::from_le_bytes(bytes)));
        Self {
            run,
            ..Self::default()
        }
    }

    pub(super) fn run(&self) -> Option<&str> {
        self.run.as_deref()
    }

    pub(super) fn observe(
        &mut self,
        context: Context,
        read: &Arc<SdkMetadata>,
        complete: bool,
        previews: &[UnconfiguredArgb],
    ) {
        if self.context != Some(context.revision) {
            self.context = Some(context.revision);
            self.scope += 1;
            self.previous = None;
            self.boards.clear();
            self.snapshots.clear();
        }
        if self
            .previous
            .as_ref()
            .is_some_and(|previous| Arc::ptr_eq(previous, read))
        {
            return;
        }
        self.previous = Some(read.clone());
        self.sequence += 1;
        let mut motherboards = Vec::new();
        let mut motherboards_truncated = false;
        for read in &read.motherboards {
            let next_alias = self.boards.len() + 1;
            if next_alias > MAX_BOARDS && !self.boards.contains_key(&read.identity) {
                motherboards_truncated = true;
                continue;
            }
            let board = self
                .boards
                .entry(read.identity.clone())
                .or_insert_with(|| BoardIdentity {
                    alias: next_alias,
                    topology: read.topology.clone(),
                    revision: 1,
                });
            if board.topology != read.topology {
                board.topology.clone_from(&read.topology);
                board.revision += 1;
            }
            motherboards.push(Board {
                alias: board.alias,
                map_revision: board.revision,
                channels: read
                    .channels
                    .as_ref()
                    .map(|channels| channels.iter().take(MAX_ZONES).cloned().collect()),
                channels_truncated: read
                    .channels
                    .as_ref()
                    .is_some_and(|channels| channels.len() > MAX_ZONES),
            });
        }
        let visible_motherboards = previews
            .iter()
            .enumerate()
            .filter_map(|(index, preview)| {
                self.boards
                    .get(&preview.identity)
                    .map(|board| VisibleBoard {
                        alias: board.alias,
                        row: index + 1,
                    })
            })
            .collect();
        if self.snapshots.len() == MAX_SNAPSHOTS {
            self.snapshots.remove(0);
        }
        self.snapshots.push(Snapshot {
            sequence: self.sequence,
            utc_seconds: context.utc_seconds,
            attempt: context.attempt,
            phase: context.phase,
            cancellation_reason: context.cancellation_reason,
            complete,
            advertised: read.advertised,
            unreadable: read.unreadable,
            ambiguous_motherboards: read.ambiguous_motherboards,
            motherboards_truncated,
            motherboards,
            argb_preview_count: previews.len(),
            visible_motherboards,
        });
    }

    fn pending_bytes(&self) -> Option<Vec<u8>> {
        if self.recorded == self.sequence {
            return None;
        }
        let revision = option_env!("PRISMESTRA_BUILD_SHA").filter(|value| {
            value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "build_revision": revision,
            "run": self.run,
            "scope": self.scope,
            // Socket admission verifies each connection, not continuity across reads.
            "provider_continuity": "unknown",
            "snapshots": self.snapshots,
        }))
        .ok()
    }

    pub(super) fn persist(&mut self, state: &Path) {
        if let Some(bytes) = self.pending_bytes() {
            let _ = crate::storage::atomic_write(&state.join(FILE_NAME), &bytes, 32 * 1024);
            self.recorded = self.sequence;
        }
    }
}

#[test]
fn sdk_receipt_bounds_history_and_never_treats_an_unavailable_read_as_empty() {
    use crate::app::lighting_bindings::discovery::SdkMotherboard;

    let mut receipt = Receipt::new(true);
    let context = |revision| Context {
        revision,
        attempt: u8::MAX,
        phase: Phase::Discovering,
        cancellation_reason: None,
        utc_seconds: i64::MAX,
    };
    let metadata = || {
        Arc::new(SdkMetadata {
            advertised: Some(128),
            unreadable: Some(0),
            ambiguous_motherboards: 0,
            motherboards: (0..=MAX_BOARDS)
                .map(|id| SdkMotherboard {
                    identity: format!("fixture-{id}"),
                    topology: "fixture-map".into(),
                    channels: Some(
                        (0..=MAX_ZONES)
                            .map(|zone| SdkChannel {
                                zone: 128 - zone,
                                leds: 8192,
                                manual: false,
                                led_c: true,
                            })
                            .collect(),
                    ),
                })
                .collect(),
        })
    };
    for _ in 0..=MAX_SNAPSHOTS {
        receipt.observe(context(1), &metadata(), true, &[]);
    }
    assert_eq!(receipt.snapshots.len(), MAX_SNAPSHOTS);
    assert_eq!(receipt.snapshots[0].sequence, 2);
    assert!(receipt.snapshots[0].motherboards_truncated);
    assert_eq!(receipt.snapshots[0].motherboards.len(), MAX_BOARDS);
    assert!(receipt.snapshots[0].motherboards[0].channels_truncated);
    assert!(receipt.pending_bytes().unwrap().len() < 32 * 1024);

    let run = receipt.run().unwrap().to_owned();
    receipt.observe(context(2), &Arc::default(), false, &[]);
    assert_eq!(receipt.snapshots.len(), 1);
    assert_eq!(receipt.scope, 2);
    assert_eq!(receipt.run(), Some(run.as_str()));
    assert!(!receipt.snapshots[0].complete);
    assert_eq!(receipt.snapshots[0].advertised, None);
    assert_eq!(receipt.snapshots[0].unreadable, None);
    assert!(receipt.snapshots[0].motherboards.is_empty());
}
