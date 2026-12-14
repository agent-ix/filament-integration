// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Append-only event directory mechanics shared by every effect history.
//!
//! One exclusively owned directory holds one canonical event per file, named by
//! its zero-based position. A commit writes and syncs a temporary file, links
//! it under its final name and syncs the directory, so a failed commit never
//! leaves a partial event. Reopen reads the same bytes back, removes only the
//! unfinished temporary file of the next event and refuses anything else. This
//! supports the dropped-instance interruption boundary; it makes no power-loss
//! recovery claim beyond the directory sync.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

use crate::i11::I11Limit;

/// Operational failure of the shared directory mechanics.
#[derive(Debug, thiserror::Error)]
pub enum LogFault {
    /// Durable storage could not complete its acknowledged boundary.
    #[error("event storage: {0}")]
    Io(#[from] std::io::Error),
    /// An explicitly configured resource bound was reached.
    #[error("event storage resource bound reached: {0:?}")]
    Limit(I11Limit),
    /// Stored state is not a sequence of complete events.
    #[error("invalid durable history")]
    InvalidHistory,
    /// Bounded collection allocation was unavailable.
    #[error("allocation unavailable")]
    Allocation,
}

/// File name of the event at `index`.
pub(crate) fn event_name(index: usize) -> String {
    format!("{index:06}.json")
}

/// Require an existing, empty, owned directory.
pub(crate) fn require_empty_dir(root: &Path) -> Result<(), LogFault> {
    require_dir(root)?;
    match fs::read_dir(root)?.next() {
        None => Ok(()),
        Some(Ok(_)) => Err(LogFault::InvalidHistory),
        Some(Err(error)) => Err(LogFault::Io(error)),
    }
}

/// Require that `root` is a directory and not a link to one.
pub(crate) fn require_dir(root: &Path) -> Result<(), LogFault> {
    if fs::symlink_metadata(root)?.file_type().is_dir() {
        Ok(())
    } else {
        Err(LogFault::InvalidHistory)
    }
}

/// Read every committed event's exact bytes in commit order.
///
/// At most `max_events` events are admitted. The only other entry tolerated is
/// the unfinished temporary file of the next event, which is removed.
pub(crate) fn read_log(
    root: &Path,
    max_events: u64,
    max_document_bytes: u64,
) -> Result<Vec<(String, Vec<u8>)>, LogFault> {
    require_dir(root)?;
    let mut entries = Vec::new();
    let mut stray = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if is_stray_temp(&entry.file_name()) {
            stray.try_reserve(1).map_err(|_| LogFault::Allocation)?;
            stray.push(entry);
            continue;
        }
        if u64::try_from(entries.len()).map_err(|_| LogFault::Limit(I11Limit::HistoryEvents))?
            >= max_events
        {
            return Err(LogFault::Limit(I11Limit::HistoryEvents));
        }
        entries.try_reserve(1).map_err(|_| LogFault::Allocation)?;
        entries.push(entry);
    }
    let expected_temp = temp_name(&event_name(entries.len()));
    for entry in stray {
        if entry.file_name() != OsStr::new(&expected_temp) || !entry.file_type()?.is_file() {
            return Err(LogFault::InvalidHistory);
        }
        fs::remove_file(entry.path())?;
        File::open(root)?.sync_all()?;
    }
    entries.sort_by_key(|entry| entry.file_name());
    let mut events = Vec::new();
    events
        .try_reserve(entries.len())
        .map_err(|_| LogFault::Allocation)?;
    for (index, entry) in entries.into_iter().enumerate() {
        let name = event_name(index);
        if !entry.file_type()?.is_file() || entry.file_name() != OsStr::new(&name) {
            return Err(LogFault::InvalidHistory);
        }
        let bytes = read_bounded(&entry.path(), max_document_bytes)?;
        events.push((name, bytes));
    }
    Ok(events)
}

/// Commit the event at `index` atomically.
///
/// `retain` runs once the event is complete under its final name, before the
/// cleanup and directory sync, so the caller keeps the event even when those
/// report a fault. `hard_link` fails with `AlreadyExists` for an existing
/// event, unlike `rename`, which would silently replace it.
pub(crate) fn commit_event(
    root: &Path,
    index: usize,
    bytes: &[u8],
    retain: impl FnOnce(String),
) -> Result<(), LogFault> {
    let name = event_name(index);
    let final_path = root.join(&name);
    let temp_path = root.join(temp_name(&name));
    let written =
        write_synced(&temp_path, bytes).and_then(|()| fs::hard_link(&temp_path, &final_path));
    if let Err(error) = written {
        let _ = fs::remove_file(&temp_path);
        return Err(LogFault::Io(error));
    }
    retain(name);
    let _ = fs::remove_file(&temp_path);
    File::open(root)?.sync_all()?;
    Ok(())
}

/// Read one regular file, refusing more than `max_bytes`.
pub(crate) fn read_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>, LogFault> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(LogFault::InvalidHistory);
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).map_err(|_| LogFault::Limit(I11Limit::DocumentBytes))? > max_bytes
    {
        return Err(LogFault::Limit(I11Limit::DocumentBytes));
    }
    Ok(bytes)
}

/// Name of the unfinished-commit file for an event file name.
fn temp_name(name: &str) -> String {
    format!(".{name}.tmp")
}

fn is_stray_temp(name: &OsStr) -> bool {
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
