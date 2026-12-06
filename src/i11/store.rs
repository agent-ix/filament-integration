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
        let mut stray = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if is_stray_temp(&entry.file_name()) {
                stray.try_reserve(1).map_err(|_| I11Fault::Allocation)?;
                stray.push(entry);
                continue;
            }
            if u64::try_from(entries.len()).map_err(|_| I11Fault::Limit(I11Limit::HistoryEvents))?
                >= effective.max_history_events
            {
                return Err(I11Fault::Limit(I11Limit::HistoryEvents));
            }
            entries.try_reserve(1).map_err(|_| I11Fault::Allocation)?;
            entries.push(entry);
        }
        let next_name = format!("{:06}.json", entries.len());
        let expected_temp = temp_name(&next_name);
        for entry in stray {
            if entry.file_name() != std::ffi::OsStr::new(&expected_temp)
                || !entry.file_type()?.is_file()
            {
                return Err(I11Fault::InvalidHistory);
            }
            fs::remove_file(entry.path())?;
            File::open(root)?.sync_all()?;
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
        if self.pending().is_some() {
            if let Some(refusal) = self.key_conflict(attempt)? {
                return Ok(Err(refusal));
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

    /// Refuse a retained key that is already bound to different immutable inputs.
    ///
    /// The closed fixture policy fixes every input except the clock, so
    /// `authorize` refuses changed inputs first (the packet expects
    /// `approved_request_mismatch` for 1201); this stored-binding check is the
    /// independent idempotency guard and is exercised directly by a unit test.
    #[implements("FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
    fn key_conflict(&self, attempt: &I11Attempt) -> Result<Option<I11Refusal>, I11Fault> {
        match self.pending() {
            Some(initial) if key_binding_conflict(initial, attempt) => Ok(Some(I11Refusal {
                reason: I11RefusalReason::KeyConflict,
                attempt: attempt.clone(),
                history: self.snapshot()?,
            })),
            _ => Ok(None),
        }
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
        // Fixture contract: the packet (field-proof.md, "Complete native steps") expects a
        // resumed pending request to carry lineage retries ["2"], the same as an
        // identical retry, so a resume after a drop is recorded as a retry here.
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
            filament_canonical::read(&receipt_bytes, self.effective.max_document_bytes)?;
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
        // The fixture contract supplies T1 as an input (packet field-proof.md: the
        // raw T1 "stays an input"). The call boundary still refuses a receipt that
        // is not attributed to the request it is about to be recorded against.
        if receipt.request != request.identity || receipt.adapter != request.adapter {
            return Err(I11Fault::InvalidHistory);
        }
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
        let has_call = self
            .documents
            .iter()
            .any(|document| matches!(document.event, HistoryEvent::TransportCall { .. }));
        let has_received = self
            .documents
            .iter()
            .any(|document| matches!(document.event, HistoryEvent::Received { .. }));
        let valid =
            match (self.pending(), event) {
                (None, HistoryEvent::Pending { attempt }) => {
                    authorize(attempt, self.effective)?.is_none()
                }
                (Some(_), HistoryEvent::Retry { now_ns }) => now_ns.parse::<i128>().is_ok(),
                (Some(pending), HistoryEvent::TransportCall { request, receipt }) => {
                    *request == pending.effect_request
                        && *receipt == pending.transport_receipt
                        && !has_call
                }
                (Some(pending), HistoryEvent::Received { receipt }) => {
                    *receipt == pending.transport_receipt && self.documents.iter().any(|document| {
                        matches!(
                            &document.event,
                            HistoryEvent::TransportCall { receipt: actual, .. } if actual == receipt
                        )
                    }) && !has_received
                }
                _ => false,
            };
        if valid {
            Ok(())
        } else {
            Err(I11Fault::InvalidHistory)
        }
    }

    /// Commit one event atomically: a fully written and synced temporary file is
    /// linked into place under its final name, so a failed commit never leaves a
    /// partial event. `hard_link` fails with `AlreadyExists` for a genuinely
    /// existing event, unlike `rename`, which would silently replace it.
    fn commit(&mut self, event: HistoryEvent) -> Result<(), I11Fault> {
        let bytes = canonical(&event, self.effective)?;
        self.check_append(&event, bytes.len())?;
        self.validate_event(&event)?;
        let name = self.next_name();
        let final_path = self.root.join(&name);
        let temp_path = self.root.join(temp_name(&name));
        let written =
            write_synced(&temp_path, &bytes).and_then(|()| fs::hard_link(&temp_path, &final_path));
        if let Err(error) = written {
            let _ = fs::remove_file(&temp_path);
            return Err(I11Fault::Io(error));
        }
        // The event is now complete under its final name, so retain it even if the
        // cleanup or directory sync below reports a fault.
        self.documents.push(StoredDocument { name, bytes, event });
        let _ = fs::remove_file(&temp_path);
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }
}

/// Name of the unfinished-commit file for an event file name.
fn temp_name(name: &str) -> String {
    format!(".{name}.tmp")
}

fn is_stray_temp(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| name.starts_with('.') && name.ends_with(".json.tmp"))
}

/// Write all bytes to a (re)created file and sync it before returning.
fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// True when a retained key is already bound to different immutable inputs.
fn key_binding_conflict(initial: &I11Attempt, attempt: &I11Attempt) -> bool {
    initial.decision != attempt.decision
        || initial.authority_grant != attempt.authority_grant
        || initial.idempotency_key != attempt.idempotency_key
        || initial.effect_request != attempt.effect_request
        || initial.transport_receipt != attempt.transport_receipt
        || initial.manifest != attempt.manifest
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

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::*;

    fn attempt() -> I11Attempt {
        serde_json::from_value(serde_json::json!({
            "manifest": "refund-fixture/1",
            "decision": {
                "action": "refund:RF1",
                "actor": "fixture/operator",
                "identity": "decision:D1",
                "parameters": {"amount": {"type": "integer", "value": "1200"}},
                "result": "result:R1",
                "subject": "order:O1",
                "time_ns": "0"
            },
            "authority_grant": {
                "action": "refund:RF1",
                "actor": "fixture/operator",
                "expiry_ns": "1000",
                "rights": ["refund"],
                "scope": "order:O1/refunds",
                "subject": "order:O1"
            },
            "idempotency_key": "[\"fixture/refund-adapter/1\",\"decision:D1\",\"refund:RF1\"]",
            "effect_request": {
                "adapter": "fixture/refund-adapter/1",
                "arguments": {"amount": {"type": "integer", "value": "1200"}},
                "identity": "request:Q1",
                "operation": "refund"
            },
            "transport_receipt": {
                "adapter": "fixture/refund-adapter/1",
                "identity": "receipt:T1",
                "kind": "accepted",
                "request": "request:Q1",
                "time_ns": "1"
            },
            "now_ns": "1"
        }))
        .expect("typed fixture attempt")
    }

    fn limits() -> I11Limits {
        I11Limits {
            max_document_bytes: 131_072,
            max_history_bytes: 1_048_576,
            max_history_events: 16,
            max_transport_calls: 2,
        }
    }

    #[test]
    #[trace("FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
    fn same_key_with_changed_input_conflicts_with_the_stored_binding_before_any_dispatch() {
        let root = tempfile::tempdir().expect("owned output");
        let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
        let original = attempt();
        store
            .authorize_pending(&original)
            .expect("storage")
            .ok()
            .expect("authorization");
        let before = store.snapshot().expect("durable pending");
        assert!(store
            .key_conflict(&original)
            .expect("same inputs")
            .is_none());
        let mut changed = original.clone();
        changed.effect_request.arguments.amount.value = "1201".to_owned();
        let refusal = store
            .key_conflict(&changed)
            .expect("storage")
            .expect("changed input under the same key");
        assert_eq!(refusal.reason, I11RefusalReason::KeyConflict);
        assert_eq!(refusal.history, before);
        assert_eq!(refusal.history.usage.transport_calls, 0);
    }

    #[test]
    #[trace("FSpec-FR-182-AC-3", "FSpec-FR-329-AC-3")]
    fn authorize_pending_checks_a_retained_key_binding() {
        let root = tempfile::tempdir().expect("owned output");
        let mut store = I11HistoryStore::create_in(root.path(), limits()).expect("fresh store");
        let original = attempt();
        store
            .authorize_pending(&original)
            .expect("storage")
            .ok()
            .expect("authorization");

        // Model a durable pending record whose immutable binding differs from
        // this otherwise valid request. The public path must consult the guard.
        let mut retained = original.clone();
        retained.effect_request.arguments.amount.value = "1199".to_owned();
        let event = HistoryEvent::Pending { attempt: retained };
        let bytes = canonical(&event, store.effective).expect("canonical retained event");
        fs::write(root.path().join("000000.json"), &bytes).expect("replace retained record");
        store.documents[0] = StoredDocument {
            name: "000000.json".to_owned(),
            bytes,
            event,
        };

        let refusal = match store.authorize_pending(&original).expect("storage") {
            Err(refusal) => refusal,
            Ok(_) => panic!("retained key conflict must be refused"),
        };
        assert_eq!(refusal.reason, I11RefusalReason::KeyConflict);
        assert_eq!(refusal.history.usage.transport_calls, 0);
    }

    #[test]
    #[trace("FSpec-FR-182-AC-4")]
    fn reopen_removes_only_temps_named_for_the_next_event() {
        let root = tempfile::tempdir().expect("owned output");
        fs::write(root.path().join(".000000.json.tmp"), b"partial").expect("first temp");
        let reopened = I11HistoryStore::open_existing(root.path(), limits()).expect("reopen");
        assert!(reopened.documents.is_empty());
        assert!(!root.path().join(".000000.json.tmp").exists());

        fs::write(root.path().join(".000001.json.tmp"), b"wrong next event")
            .expect("misnamed temp");
        assert!(matches!(
            I11HistoryStore::open_existing(root.path(), limits()),
            Err(I11Fault::InvalidHistory)
        ));
        assert!(root.path().join(".000001.json.tmp").exists());
    }
}
