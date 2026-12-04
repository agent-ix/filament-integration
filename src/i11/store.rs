// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Durable pending-before-transport history and the actual isolated transport.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::{
    authorize, canonical, decode, EffectDecisionReceipt, EffectRequest, I11Attempt, I11Fault,
    I11Limit, I11Limits, I11Refusal, I11RefusalReason, I11Success, I11Usage, Lineage,
    TransportReceipt,
};

/// The shared persisted-event type used by both committing and reopening.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryEvent {
    /// Complete binding durably committed before the first transport call.
    Pending {
        /// Exact supplied immutable binding and first dispatch instant.
        attempt: I11Attempt,
    },
    /// An identical retry, measured by an actual reconciliation operation.
    Retry {
        /// Explicit instant supplied to reconciliation.
        now_ns: String,
    },
    /// Actual local transport invocation and its returned acknowledgement.
    TransportCall {
        /// Complete request received by the isolated transport.
        request: EffectRequest,
        /// Exact acknowledgement returned by that invocation.
        receipt: TransportReceipt,
    },
    /// Attribution durably retained after the call returned.
    Received {
        /// Exact receipt, independently checked against the pending request.
        receipt: TransportReceipt,
    },
}

/// Actual on-disk canonical bytes and the event they admit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct StoredDocument {
    /// Owned output-relative filename in commit order.
    pub name: String,
    /// Exact persistent bytes read back from disk.
    pub bytes: Vec<u8>,
    /// Native strict-decoded event represented by those bytes.
    pub event: HistoryEvent,
}

/// A snapshot retains complete native history and measured effective usage.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct I11HistorySnapshot {
    /// Every committed event and its actual persistent bytes, in order.
    pub documents: Vec<StoredDocument>,
    /// Caller-configured resource ceilings.
    pub configured_limits: I11Limits,
    /// Owner-clamped ceilings enforced by this store.
    pub effective_limits: I11Limits,
    /// Reconstructed measured usage, never inferred from receipt count.
    pub usage: I11Usage,
}

/// A successfully authorized request whose pending record is already durable.
pub struct AuthorizedRequest {
    attempt: I11Attempt,
}

/// One exclusively owned append-only output directory.
///
/// Acknowledged commits sync both their canonical event file and the containing
/// directory. Reopen strictly reads those same bytes with the same writer/reader
/// type and validates event order. This supports the selected dropped-instance
/// interruption boundary; it makes no unsupported power-loss recovery claim.
pub struct I11HistoryStore {
    root: PathBuf,
    configured: I11Limits,
    effective: I11Limits,
    documents: Vec<StoredDocument>,
}

impl I11HistoryStore {
    /// Open only an existing fresh empty owned output directory.
    pub fn create_in(root: &Path, limits: I11Limits) -> Result<Self, I11Fault> {
        if !fs::symlink_metadata(root)?.file_type().is_dir() {
            return Err(I11Fault::InvalidHistory);
        }
        match fs::read_dir(root)?.next() {
            None => {}
            Some(Ok(_)) => return Err(I11Fault::InvalidHistory),
            Some(Err(error)) => return Err(I11Fault::Io(error)),
        }
        Ok(Self {
            root: root.to_owned(),
            configured: limits,
            effective: limits.effective(),
            documents: Vec::new(),
        })
    }

    /// Recover solely from complete durable output bytes after dropping a caller.
    #[implements("FSpec-FR-182-AC-4")]
    pub fn open_existing(root: &Path, limits: I11Limits) -> Result<Self, I11Fault> {
        if !fs::symlink_metadata(root)?.file_type().is_dir() {
            return Err(I11Fault::InvalidHistory);
        }
        let effective = limits.effective();
        let mut entries = Vec::new();
        for entry in fs::read_dir(root)? {
            if u64::try_from(entries.len()).map_err(|_| I11Fault::Limit(I11Limit::HistoryEvents))?
                >= effective.max_history_events
            {
                return Err(I11Fault::Limit(I11Limit::HistoryEvents));
            }
            entries.try_reserve(1).map_err(|_| I11Fault::Allocation)?;
            entries.push(entry?);
        }
        entries.sort_by_key(|entry| entry.file_name());
        let mut store = Self {
            root: root.to_owned(),
            configured: limits,
            effective,
            documents: Vec::new(),
        };
        for entry in entries {
            if !entry.file_type()?.is_file() {
                return Err(I11Fault::InvalidHistory);
            }
            let name = store.next_name();
            if entry.file_name() != std::ffi::OsStr::new(&name) {
                return Err(I11Fault::InvalidHistory);
            }
            let bytes = read_bounded(&entry.path(), store.effective.max_document_bytes)?;
            let event: HistoryEvent = decode(&bytes, store.effective)?;
            store.check_append(&event, bytes.len())?;
            store.validate_event(&event)?;
            store.documents.push(StoredDocument { name, bytes, event });
        }
        Ok(store)
    }

    /// Read actual files again and retain their exact canonical bytes.
    pub fn snapshot(&self) -> Result<I11HistorySnapshot, I11Fault> {
        let mut documents = Vec::new();
        for document in &self.documents {
            let bytes = read_bounded(
                &self.root.join(&document.name),
                self.effective.max_document_bytes,
            )?;
            if bytes != document.bytes {
                return Err(I11Fault::InvalidHistory);
            }
            documents.push(StoredDocument {
                name: document.name.clone(),
                event: decode(&bytes, self.effective)?,
                bytes,
            });
        }
        Ok(I11HistorySnapshot {
            documents,
            configured_limits: self.configured,
            effective_limits: self.effective,
            usage: self.usage()?,
        })
    }

    /// Authorize and durably sync pending before returning a dispatch capability.
    /// Dropping this store after return leaves a real reopenable pending request.
    #[implements(
        "FSpec-FR-182-AC-1",
        "FSpec-FR-182-AC-2",
        "FSpec-FR-182-AC-3",
        "FSpec-FR-329-AC-1",
        "FSpec-FR-329-AC-2",
        "FSpec-FR-329-AC-3"
    )]
    pub fn authorize_pending(
        &mut self,
        attempt: &I11Attempt,
    ) -> Result<Result<AuthorizedRequest, I11Refusal>, I11Fault> {
        if let Some(reason) = authorize(attempt, self.effective)? {
            return Ok(Err(I11Refusal {
                reason,
                attempt: attempt.clone(),
                history: self.snapshot()?,
            }));
        }
        if let Some(initial) = self.pending() {
            if initial.decision != attempt.decision
                || initial.authority_grant != attempt.authority_grant
                || initial.idempotency_key != attempt.idempotency_key
                || initial.effect_request != attempt.effect_request
                || initial.transport_receipt != attempt.transport_receipt
                || initial.manifest != attempt.manifest
            {
                return Ok(Err(I11Refusal {
                    reason: I11RefusalReason::KeyConflict,
                    attempt: attempt.clone(),
                    history: self.snapshot()?,
                }));
            }
            self.commit(HistoryEvent::Retry {
                now_ns: attempt.now_ns.clone(),
            })?;
        } else {
            self.commit(HistoryEvent::Pending {
                attempt: attempt.clone(),
            })?;
        }
        Ok(Ok(AuthorizedRequest {
            attempt: attempt.clone(),
        }))
    }

    /// Reconcile a real pending capability using only the isolated local transport.
    #[implements(
        "FSpec-FR-182-AC-1",
        "FSpec-FR-182-AC-2",
        "FSpec-FR-182-AC-4",
        "FSpec-FR-329-AC-1",
        "FSpec-FR-329-AC-2"
    )]
    pub fn reconcile(&mut self, authorized: AuthorizedRequest) -> Result<I11Success, I11Fault> {
        let attempt = authorized.attempt;
        let Some(initial) = self.pending() else {
            return Err(I11Fault::InvalidHistory);
        };
        if initial.effect_request != attempt.effect_request
            || initial.idempotency_key != attempt.idempotency_key
            || initial.decision != attempt.decision
            || initial.authority_grant != attempt.authority_grant
        {
            return Err(I11Fault::InvalidHistory);
        }
        let existing = self
            .documents
            .iter()
            .find_map(|document| match &document.event {
                HistoryEvent::Received { receipt }
                | HistoryEvent::TransportCall { receipt, .. } => Some(receipt.clone()),
                _ => None,
            });
        let receipt = match existing {
            Some(receipt) => receipt,
            None => {
                self.invoke_isolated_transport(&attempt.effect_request, &attempt.transport_receipt)?
            }
        };
        if !self
            .documents
            .iter()
            .any(|document| matches!(document.event, HistoryEvent::Received { .. }))
        {
            self.commit(HistoryEvent::Received {
                receipt: receipt.clone(),
            })?;
        }
        let retries = self
            .documents
            .iter()
            .filter_map(|document| match &document.event {
                HistoryEvent::Retry { now_ns } => Some(now_ns.clone()),
                _ => None,
            })
            .collect();
        let receipt = EffectDecisionReceipt {
            contract_version: "filament.effect-decision/v1".to_owned(),
            decision: attempt.decision,
            authority_grant: attempt.authority_grant,
            idempotency_key: attempt.idempotency_key,
            effect_request: attempt.effect_request,
            transport_receipt: receipt,
            lineage: Lineage {
                retries,
                ..Lineage::default()
            },
        };
        let receipt_bytes = canonical(&receipt, self.effective)?;
        let receipt_document =
            quire_canonical::read(&receipt_bytes, self.effective.max_document_bytes)?;
        Ok(I11Success {
            receipt,
            receipt_document,
            receipt_bytes,
            history: self.snapshot()?,
        })
    }

    // This is the actual transport boundary: it receives Q1, commits one real
    // call record and returns T1. It has no network/process implementation.
    #[implements("FSpec-FR-182-AC-1", "FSpec-FR-329-AC-1")]
    fn invoke_isolated_transport(
        &mut self,
        request: &EffectRequest,
        receipt: &TransportReceipt,
    ) -> Result<TransportReceipt, I11Fault> {
        self.commit(HistoryEvent::TransportCall {
            request: request.clone(),
            receipt: receipt.clone(),
        })?;
        Ok(receipt.clone())
    }

    fn pending(&self) -> Option<&I11Attempt> {
        self.documents
            .iter()
            .find_map(|document| match &document.event {
                HistoryEvent::Pending { attempt } => Some(attempt),
                _ => None,
            })
    }

    fn next_name(&self) -> String {
        format!("{:06}.json", self.documents.len())
    }

    fn usage(&self) -> Result<I11Usage, I11Fault> {
        let mut usage = I11Usage::default();
        for document in &self.documents {
            usage.history_bytes = usage
                .history_bytes
                .checked_add(
                    u64::try_from(document.bytes.len())
                        .map_err(|_| I11Fault::Limit(I11Limit::HistoryBytes))?,
                )
                .ok_or(I11Fault::Limit(I11Limit::HistoryBytes))?;
            usage.history_events += 1;
            if matches!(document.event, HistoryEvent::TransportCall { .. }) {
                usage.transport_calls += 1;
            }
        }
        Ok(usage)
    }

    fn check_append(&self, event: &HistoryEvent, bytes: usize) -> Result<(), I11Fault> {
        let usage = self.usage()?;
        let bytes = u64::try_from(bytes).map_err(|_| I11Fault::Limit(I11Limit::DocumentBytes))?;
        if bytes > self.effective.max_document_bytes {
            return Err(I11Fault::Limit(I11Limit::DocumentBytes));
        }
        if usage
            .history_bytes
            .checked_add(bytes)
            .is_none_or(|total| total > self.effective.max_history_bytes)
        {
            return Err(I11Fault::Limit(I11Limit::HistoryBytes));
        }
        if usage.history_events >= self.effective.max_history_events {
            return Err(I11Fault::Limit(I11Limit::HistoryEvents));
        }
        if matches!(event, HistoryEvent::TransportCall { .. })
            && usage.transport_calls >= self.effective.max_transport_calls
        {
            return Err(I11Fault::Limit(I11Limit::TransportCalls));
        }
        Ok(())
    }

    fn validate_event(&self, event: &HistoryEvent) -> Result<(), I11Fault> {
        match (self.pending(), event) {
            (None, HistoryEvent::Pending { attempt }) if authorize(attempt, self.effective)?.is_none() => Ok(()),
            (Some(_), HistoryEvent::Retry { now_ns }) if now_ns.parse::<i128>().is_ok() => Ok(()),
            (Some(pending), HistoryEvent::TransportCall { request, receipt })
                if *request == pending.effect_request && *receipt == pending.transport_receipt
                    && !self.documents.iter().any(|document| matches!(document.event, HistoryEvent::TransportCall { .. })) => Ok(()),
            (Some(pending), HistoryEvent::Received { receipt })
                if *receipt == pending.transport_receipt
                    && self.documents.iter().any(|document| matches!(&document.event, HistoryEvent::TransportCall { receipt: actual, .. } if actual == receipt))
                    && !self.documents.iter().any(|document| matches!(document.event, HistoryEvent::Received { .. })) => Ok(()),
            _ => Err(I11Fault::InvalidHistory),
        }
    }

    fn commit(&mut self, event: HistoryEvent) -> Result<(), I11Fault> {
        let bytes = canonical(&event, self.effective)?;
        self.check_append(&event, bytes.len())?;
        self.validate_event(&event)?;
        let name = self.next_name();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.root.join(&name))?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        File::open(&self.root)?.sync_all()?;
        self.documents.push(StoredDocument { name, bytes, event });
        Ok(())
    }
}

pub(super) fn read_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>, I11Fault> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(I11Fault::InvalidHistory);
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).map_err(|_| I11Fault::Limit(I11Limit::DocumentBytes))? > max_bytes
    {
        return Err(I11Fault::Limit(I11Limit::DocumentBytes));
    }
    Ok(bytes)
}
