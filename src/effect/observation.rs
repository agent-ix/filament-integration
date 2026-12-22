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

use filament_exact::{Bounds, Stop, StorageBudget};
use fsl_replay::shared_wire::StateLocus;
use ix_trace_rs::implements;
use serde_json::Value;

mod admission;
pub use admission::{ObservationEvidence, ObservationOutcome, ObservationRefusal, OriginRecording};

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

/// Why an FR-331 `assessed_root` could not be written for a receiver.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum UnreadableReceiver {
    /// The supplied reference is not an admitted FSL object reference.
    #[error("receiver reference has no FSL object reference")]
    Invalid,
    /// FSL observed this request's cancellation or physical/value stop.
    #[error("receiver reference conversion stopped: {0:?}")]
    Stopped(Stop),
}

/// The FR-331 `assessed_root` `{observation, subject}` that names the object
/// `receiver` refers to, as observed by `observation`.
///
/// `receiver` is the typed reference an FR-822 record carries, with its
/// lowercase hexadecimal identity. FSL's own reference reader
/// ([`fsl_eval::simulation::model::parse_reference`]) admits it and FSL's
/// runtime value-path writer writes the root; nothing is spelled here.
///
/// # Errors
/// [`UnreadableReceiver`] when the reference is not one FSL reads, with no
/// fallback.
#[implements("FSpec-FR-182-AC-12")]
pub fn assessed_root(
    receiver: &Value,
    observation: &super::DocumentReference,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<Value, UnreadableReceiver> {
    let identity = receiver
        .get("identity")
        .and_then(Value::as_str)
        .and_then(octets_of_hex)
        .and_then(|octets| String::from_utf8(octets).ok())
        .ok_or(UnreadableReceiver::Invalid)?;
    let native = serde_json::json!({
        "identity": identity,
        "object_type": receiver.get("object_type").ok_or(UnreadableReceiver::Invalid)?,
        "type": receiver.get("type").ok_or(UnreadableReceiver::Invalid)?,
        "universe": receiver.get("universe").ok_or(UnreadableReceiver::Invalid)?,
    });
    let text = filament_canonical::to_vec(&native, filament_canonical::Limits::new(ROOT_BYTES))
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or(UnreadableReceiver::Invalid)?;
    let object = fsl_eval::simulation::model::parse_reference(&text, bounds, storage)
        .map_err(UnreadableReceiver::Stopped)?
        .ok_or(UnreadableReceiver::Invalid)?;
    let mut owner = fsl_foundation::budget::OutputAdmission::new(
        fsl_foundation::budget::OutputAdmissionLimits {
            projected_nodes: 64,
        },
    );
    let mut path = fsl_replay::runtime_value_path_json(
        &fsl_replay::RuntimeValuePath {
            observation: fsl_replay::ObservationIdentity {
                authority: observation.authority.clone(),
                identity: observation.identity.clone(),
            },
            subject: fsl_replay::ValuePathSubject::Object(object),
            steps: Vec::new(),
        },
        Some(&mut owner),
        &fsl_foundation::identity_text::WireLimits::new(bounds, storage),
    )
    .map_err(|error| match error {
        fsl_replay::CauseCodecError::Stopped(stop) => UnreadableReceiver::Stopped(stop),
        _ => UnreadableReceiver::Invalid,
    })?;
    path.as_object_mut()
        .and_then(|members| members.remove("root"))
        .ok_or(UnreadableReceiver::Invalid)
}

/// Byte ceiling for writing one object root.
const ROOT_BYTES: u64 = 1024 * 1024;

#[implements("FSpec-FR-182-AC-12")]
fn octets_of_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2)
        || !hex
            .bytes()
            .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|start| u8::from_str_radix(hex.get(start..start + 2)?, 16).ok())
        .collect()
}
