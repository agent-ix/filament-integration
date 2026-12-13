// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Full independent native values through the real public qualification assembly.
//!
//! Existing test-support selections run no lifecycle cases or generated parity
//! units. These tests accept only the native whole-value/staging behavior; they
//! provide no lifecycle, generated-parity or all-parts qualification acceptance.
//!
//! The historical packet's descriptor echo predates the explicit constructor-facts
//! reference. Only `original_descriptor` is materialized from the supplied source
//! descriptor file. Every semantic expectation remains the original packet value.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use filament_integration::i11::{I11Limits, IsolatedI11Facade};
use filament_observation::authority::{self, query};
use fsl_qualification::qualification::runtime_i11::NativeI11Caller;
use fsl_replay::Cancel;
use ix_trace_rs::trace;
use serde_json::{json, Value};

const CASES: [&str; 5] = [
    "initial",
    "retry",
    "restart",
    "changed-amount",
    "wrong-subject",
];
const CAPABILITY: &str = "V1-RUN-020";

fn packet() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/i11/native-facade")
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("immutable authored fixture"))
        .expect("independently authored fixture JSON")
}

fn expected(case: &str) -> Value {
    let mut expected = read_json(&packet().join(format!("{case}-observation.expected.json")));
    let source = fs::read(packet().join(format!("{case}-descriptor.json")))
        .expect("independently supplied original descriptor bytes");
    expected["original_descriptor"] = serde_json::to_value(source).expect("source byte oracle");
    expected
}

fn comparison_details(execution: &fsl_qualification::qualification::Execution) -> Value {
    fn differences(actual: &Value, expected: &Value, path: &str, found: &mut Vec<String>) {
        if found.len() >= 16 || actual == expected {
            return;
        }
        match (actual, expected) {
            (Value::Object(actual), Value::Object(expected)) => {
                let keys: std::collections::BTreeSet<_> =
                    actual.keys().chain(expected.keys()).collect();
                for key in keys {
                    differences(
                        actual.get(key).unwrap_or(&Value::Null),
                        expected.get(key).unwrap_or(&Value::Null),
                        &format!("{path}/{key}"),
                        found,
                    );
                }
            }
            (Value::Array(actual), Value::Array(expected)) => {
                if actual.iter().all(Value::is_number) && expected.iter().all(Value::is_number) {
                    let first = actual
                        .iter()
                        .zip(expected)
                        .position(|(actual, expected)| actual != expected);
                    found.push(format!(
                        "{path}: array lengths {} != {}, first differing index {first:?}",
                        actual.len(),
                        expected.len()
                    ));
                    return;
                }
                if actual.len() != expected.len() {
                    found.push(format!(
                        "{path}/length: {} != {}",
                        actual.len(),
                        expected.len()
                    ));
                }
                for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
                    differences(actual, expected, &format!("{path}/{index}"), found);
                    if found.len() >= 16 {
                        break;
                    }
                }
            }
            _ => found.push(format!(
                "{path}: actual={} expected={}",
                actual.to_string().chars().take(100).collect::<String>(),
                expected.to_string().chars().take(100).collect::<String>()
            )),
        }
    }
    let report: Value =
        serde_json::from_str(&execution.outcome.stdout).expect("original qualification report");
    let vectors = report["capabilities"][0]["vectors"]
        .as_array()
        .expect("native vector report");
    Value::Array(vectors.iter().map(|vector| {
        let mut found = Vec::new();
        differences(&vector["actual"], &vector["expected"]["value"], "", &mut found);
        json!({"id":vector["id"],"outcome":vector["outcome"],"differences":found,"error":vector["error"]})
    }).collect())
}

fn caller() -> IsolatedI11Facade {
    let configuration = read_json(&packet().join("limits-configuration.json"));
    let limits: I11Limits = serde_json::from_value(configuration["i11"].clone())
        .expect("the actual owner type decodes its authored configuration");
    // These two selections are explicitly owner_max in the immutable packet.
    // Every configured/effective field is compared in the whole expected value.
    IsolatedI11Facade::new(
        limits,
        authority::Limits::owner_max(),
        query::Limits::owner_max(),
    )
}

struct Corpus {
    root: tempfile::TempDir,
    fspec: tempfile::TempDir,
    document: Value,
}

impl Corpus {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("private corpus inputs");
        let fspec = tempfile::tempdir().expect("published FSpec schema view");
        for (path, bytes) in filament_specification::published_files("proposals/") {
            let target = fspec.path().join(path);
            fs::create_dir_all(target.parent().expect("published file parent"))
                .expect("schema directory");
            fs::write(target, bytes).expect("exact published FSpec bytes");
        }
        Self {
            root,
            fspec,
            document: json!({
                "contract_version":"filament.conformance-corpus/v1",
                "vectors":[], "results":[],
                "coverage":{"primary":[{"capability_id":CAPABILITY,
                    "applicability":{"consumer_types":["runtime"],
                        "semantic_profiles":["filament.value.complete/v1"]}}],
                    "criteria_rollups":[], "consumer_rollups":[]}
            }),
        }
    }

    fn add(&mut self, case: &str, id: &str, oracle: Value) {
        let descriptor_name = format!("{case}-descriptor.json");
        let original =
            fs::read(packet().join(&descriptor_name)).expect("exact original descriptor bytes");
        let listed: Vec<String> = serde_json::from_value(read_json(
            &packet().join(format!("{case}-listed-inputs.json")),
        ))
        .expect("independent complete listed closure");
        let native = caller();
        let prepared = native
            .prepare(&original, &Cancel::new())
            .expect("real pure owner preparation");
        assert_eq!(
            native.references(&prepared),
            listed.as_slice(),
            "complete references for {case}"
        );
        fs::write(self.root.path().join(&descriptor_name), original)
            .expect("raw corpus descriptor");
        let mut files = vec![json!({"kind":"input", "path":descriptor_name})];
        for relative in listed {
            // This constructs the raw corpus, not an execution staging utility.
            // Runtime alone admits this declaration and stages its complete closure.
            let target = self.root.path().join(&relative);
            let bytes =
                fs::read(packet().join("inputs").join(&relative)).expect("immutable raw provision");
            fs::create_dir_all(target.parent().expect("provision parent"))
                .expect("corpus directory");
            fs::write(target, bytes).expect("raw corpus provision");
            files.push(json!({"kind":"bytes", "path":relative}));
        }
        self.document["vectors"].as_array_mut().expect("authored vectors").push(json!({
            "id":id, "capability_id":CAPABILITY,
            "class":if case == "changed-amount" || case == "wrong-subject" { "refusal" } else { "positive" },
            "subject":{"consumer_type":"runtime", "operation":"run"},
            "applicability":{"consumer_types":["runtime"]}, "input":{"files":files},
            "expected":{"disposition":"value", "value":oracle}
        }));
    }

    fn execute(&self) -> fsl_qualification::qualification::Execution {
        fs::write(
            self.root.path().join("complete-v1.json"),
            serde_json::to_vec(&self.document).expect("authored corpus serialization"),
        )
        .expect("corpus document");
        fsl_qualification::qualify::execute_with_i11(
            &fsl_qualification::qualify::QualifyInputs {
                fspec: self.fspec.path().to_owned(),
                operands: vec![
                    OsString::from("--corpus"),
                    self.root.path().as_os_str().to_owned(),
                ],
                matrix: Some(Vec::new()),
                parity: None,
                parity_count: Some(0),
            },
            None,
            &caller(),
        )
        .expect("public qualification assembly with the real native facade")
    }
}

#[test]
#[trace(
    "FSL-FR-1061-AC-1",
    "FSL-FR-1061-AC-2",
    "FSL-FR-1061-AC-3",
    "FSL-FR-1061-AC-4",
    "FSL-FR-1061-AC-5",
    "FSpec-FR-182-AC-1",
    "FSpec-FR-182-AC-2",
    "FSpec-FR-182-AC-3",
    "FSpec-FR-182-AC-4",
    "FSpec-FR-182-AC-5"
)]
fn independent_whole_native_values_match_all_five_real_shared_runtime_routes() {
    let mut corpus = Corpus::new();
    for case in CASES {
        corpus.add(case, &format!("V1-RUN-020-{case}"), expected(case));
    }
    let execution = corpus.execute();
    assert_eq!(
        execution.outputs.len(),
        CASES.len(),
        "every native whole-value comparison must pass: {}",
        comparison_details(&execution)
    );
    for case in CASES {
        let id = format!("V1-RUN-020-{case}");
        let bytes = execution
            .outputs
            .get(&id)
            .expect("actual complete original owner observation");
        let actual: Value = serde_json::from_slice(bytes).expect("complete native operation bytes");
        assert_eq!(
            actual,
            expected(case),
            "whole independent native value for {case}"
        );
    }
}

#[test]
#[trace("FSL-FR-1061-AC-5")]
fn nested_expected_mutations_fail_whole_comparison_with_the_same_real_native_result() {
    let original = expected("initial");
    let mutations = [
        ("descriptor-byte", "/original_descriptor/0", json!(0)),
        (
            "request",
            "/steps/0/reconciled/receipt/effect_request/arguments/amount/value",
            json!("1201"),
        ),
        (
            "receipt",
            "/steps/0/reconciled/receipt/transport_receipt/identity",
            json!("receipt:T2"),
        ),
        (
            "grant",
            "/steps/0/reconciled/receipt/authority_grant/subject",
            json!("order:O2"),
        ),
        (
            "observation",
            "/business_evidence/observation/observation_id",
            json!("observation:foreign"),
        ),
        ("usage", "/business_evidence/query_usage/work", json!(29)),
        (
            "transport",
            "/steps/0/reconciled/history/usage/transport_calls",
            json!(2),
        ),
        (
            "limit",
            "/steps/0/reconciled/history/effective_limits/max_transport_calls",
            json!(3),
        ),
    ];
    let mut corpus = Corpus::new();
    corpus.add("initial", "V1-RUN-020-original", original.clone());
    let mut controls = Vec::new();
    for (name, pointer, replacement) in mutations {
        let mut changed = original.clone();
        *changed
            .pointer_mut(pointer)
            .expect("authored nested expected member") = replacement;
        assert_ne!(
            changed, original,
            "the expected-only mutation is substantive"
        );
        let id = format!("V1-RUN-020-mutation-{name}");
        corpus.add("initial", &id, changed);
        controls.push((id, original.clone()));
    }
    let mut reordered = original.clone();
    reordered
        .pointer_mut("/steps/0/reconciled/history/documents")
        .expect("actual expected history")
        .as_array_mut()
        .expect("ordered durable documents")
        .swap(0, 1);
    corpus.add("initial", "V1-RUN-020-mutation-history-order", reordered);
    controls.push((
        "V1-RUN-020-mutation-history-order".to_owned(),
        original.clone(),
    ));
    let mut absent = original.clone();
    assert_eq!(
        absent["business_evidence"]["activation"]["verdict"],
        Value::Null
    );
    absent["business_evidence"]["activation"]
        .as_object_mut()
        .expect("native activation payload")
        .remove("verdict")
        .expect("the original explicit native null");
    corpus.add("initial", "V1-RUN-020-mutation-null-absent", absent);
    controls.push((
        "V1-RUN-020-mutation-null-absent".to_owned(),
        original.clone(),
    ));
    let refused = expected("wrong-subject");
    for (name, pointer, replacement) in [
        (
            "refusal-reason",
            "/steps/0/refused/reason",
            json!("key_mismatch"),
        ),
        (
            "refused-grant",
            "/steps/0/refused/attempt/authority_grant/subject",
            json!("order:O1"),
        ),
    ] {
        let mut changed = refused.clone();
        *changed
            .pointer_mut(pointer)
            .expect("complete independently expected native refusal") = replacement;
        assert_ne!(changed, refused);
        let id = format!("V1-RUN-020-mutation-{name}");
        corpus.add("wrong-subject", &id, changed);
        controls.push((id, refused.clone()));
    }
    let execution = corpus.execute();
    let original_bytes = execution
        .outputs
        .get("V1-RUN-020-original")
        .unwrap_or_else(|| {
            panic!(
                "unchanged independent control passes: {}",
                comparison_details(&execution)
            )
        });
    assert_eq!(
        serde_json::from_slice::<Value>(original_bytes).expect("actual native value"),
        original
    );
    let report: Value =
        serde_json::from_str(&execution.outcome.stdout).expect("full Runtime vector report");
    let vectors = report["capabilities"][0]["vectors"]
        .as_array()
        .expect("failed comparison details");
    for (id, unchanged_native) in controls {
        assert!(!execution.outputs.contains_key(&id));
        let vector = vectors
            .iter()
            .find(|vector| vector["id"] == id)
            .expect("mutation's full vector report");
        assert_eq!(
            vector["outcome"], "failed",
            "expected-only mutation must fail comparison, not ingress"
        );
        assert_eq!(
            vector["actual"], unchanged_native,
            "native output is unchanged for {id}"
        );
        assert_eq!(vector["expected"]["disposition"], "value");
        assert_ne!(vector["expected"]["value"], unchanged_native);
    }
}

#[test]
#[trace("FSL-FR-1061-AC-6")]
fn real_shared_listed_stager_refuses_a_present_but_unlisted_native_provision() {
    let mut corpus = Corpus::new();
    corpus.add("initial", "V1-RUN-020-unlisted-grant", expected("initial"));
    let files = corpus.document["vectors"][0]["input"]["files"]
        .as_array_mut()
        .expect("declared closure");
    let old_len = files.len();
    files.retain(|file| file["path"] != "initial/authority-grant.json");
    assert_eq!(files.len() + 1, old_len);
    assert!(
        corpus
            .root
            .path()
            .join("initial/authority-grant.json")
            .is_file(),
        "ambient bytes still exist"
    );
    let execution = corpus.execute();
    assert!(execution.outputs.is_empty());
    let report: Value =
        serde_json::from_str(&execution.outcome.stdout).expect("full shared Runtime report");
    let vector = &report["capabilities"][0]["vectors"][0];
    assert_eq!(vector["id"], "V1-RUN-020-unlisted-grant");
    assert_eq!(vector["outcome"], "tool-failure");
}
