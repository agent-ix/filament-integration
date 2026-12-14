// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The receiver's model values in an FSL protocol state, read through FSL's
//! exported state-locus reader.
//!
//! FSL spells a state as `{key}`, the unpadded base64url of its canonical
//! octets; [`fsl_replay::shared_wire::StateLocus::read`] admits that spelling.
//! The adapter reads the `semantic` member only after FSL has matched the
//! full prefix, and resolves the receiver and its fields by identity, never by
//! position.

use std::collections::BTreeMap;

use fsl_replay::shared_wire::StateLocus;
use ix_trace_rs::implements;
use serde_json::Value;

/// Why a state projection was refused `ObservationProjectionInvalid`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ObservationProjectionInvalid {
    /// The locus, its key octets or its `semantic` member is malformed.
    #[error("state key is malformed")]
    MalformedKey,
    /// No object of the state has the receiver's identity.
    #[error("receiver object is missing")]
    MissingObject,
    /// More than one object of the state has the receiver's identity.
    #[error("receiver object is ambiguous")]
    AmbiguousObject,
    /// A requested field is missing from the receiver.
    #[error("receiver field is missing")]
    MissingField,
    /// A requested field appears more than once in the receiver.
    #[error("receiver field is duplicated")]
    DuplicateField,
}

/// The values of `fields` of the object `receiver` names in the state
/// `post_state` (an FR-331 state locus).
///
/// `receiver` is the typed reference an FR-822 record carries: its
/// `object_type` and `universe` must equal the state's object key, and its
/// lowercase hexadecimal `identity` must spell the key's identity octets.
///
/// # Errors
/// [`ObservationProjectionInvalid`] for a malformed key, a missing or
/// ambiguous object, or a missing or duplicated field.
#[implements("FSpec-FR-182-AC-12")]
pub fn receiver_fields(
    post_state: &Value,
    receiver: &Value,
    fields: &[&str],
) -> Result<BTreeMap<String, Value>, ObservationProjectionInvalid> {
    use ObservationProjectionInvalid as Invalid;
    let locus = StateLocus::read(post_state).map_err(|_| Invalid::MalformedKey)?;
    let state: Value =
        serde_json::from_slice(locus.key().as_bytes()).map_err(|_| Invalid::MalformedKey)?;
    let populations = map_entries(state.get("semantic").ok_or(Invalid::MalformedKey)?)?;
    let mut found = None;
    for population in populations {
        let objects = map_entries(population.get("value").ok_or(Invalid::MalformedKey)?)?;
        for object in objects {
            let key = object.get("key").ok_or(Invalid::MalformedKey)?;
            if names_receiver(key, receiver) {
                if found.is_some() {
                    return Err(Invalid::AmbiguousObject);
                }
                found = Some(object.get("value").ok_or(Invalid::MalformedKey)?);
            }
        }
    }
    let record = found.ok_or(Invalid::MissingObject)?;
    let members = record
        .get("fields")
        .and_then(Value::as_array)
        .ok_or(Invalid::MalformedKey)?;
    let mut values = BTreeMap::new();
    for field in fields {
        let mut matching = members
            .iter()
            .filter(|member| member.get("name").and_then(Value::as_str) == Some(*field));
        let member = matching.next().ok_or(Invalid::MissingField)?;
        if matching.next().is_some() {
            return Err(Invalid::DuplicateField);
        }
        let value = member.get("value").ok_or(Invalid::MalformedKey)?;
        values.insert((*field).to_owned(), value.clone());
    }
    Ok(values)
}

fn map_entries(value: &Value) -> Result<&Vec<Value>, ObservationProjectionInvalid> {
    if value.get("type").and_then(Value::as_str) != Some("map") {
        return Err(ObservationProjectionInvalid::MalformedKey);
    }
    value
        .get("entries")
        .and_then(Value::as_array)
        .ok_or(ObservationProjectionInvalid::MalformedKey)
}

fn names_receiver(key: &Value, receiver: &Value) -> bool {
    let typed = key.get("type").and_then(Value::as_str) == Some("reference")
        && receiver.get("type").and_then(Value::as_str) == Some("reference");
    let same = |member: &str| key.get(member).is_some() && key.get(member) == receiver.get(member);
    let identity = match (
        key.get("identity").and_then(Value::as_str),
        receiver.get("identity").and_then(Value::as_str),
    ) {
        (Some(octets), Some(hex)) => hex_of(octets.as_bytes()) == hex,
        _ => false,
    };
    typed && same("object_type") && same("universe") && identity
}

fn hex_of(octets: &[u8]) -> String {
    use std::fmt::Write;
    octets.iter().fold(String::new(), |mut text, octet| {
        let _ = write!(text, "{octet:02x}");
        text
    })
}
