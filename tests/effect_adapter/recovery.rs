// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Two independently registered effects. A successful compensating call
//! still needs the associated recovery relation to hold.

use super::*;

fn workflow() -> fsl::Case {
    let mut case = fsl::Case::example();
    let directory = case.directory.path();
    let source = std::fs::read_to_string(directory.join("workflow.native")).unwrap();
    // Four increments are possible, two forward and two compensating. The
    // recovery relation deliberately depends on a separate recovery report.
    let mut model = document("fsl-command/tests/fixtures/cli-contract/counter.semantic-ir.json");
    let bounds = model["types"][0]["constraints"].as_array_mut().unwrap();
    bounds
        .iter_mut()
        .find(|bound| bound["keyword"] == "max")
        .unwrap()["operands"]["value"] = json!("5");
    std::fs::write(directory.join("counter.json"), model.to_string()).unwrap();
    let mut unit = source.split_once("  run sequence Main").unwrap().0
        .replace("self.value < 2","self.value < 5")
        .replace("model M =", "profile t0 = \"filament.temporal.timed/v1\";\nmodel M =")
        .replace("protocol Review", "record Attempt { n: Int[0,0]; }\nrecord Recovery { balance: Int[0,1]; }\nprotocol Review");
    for effect in ["First", "Second"] {
        unit.push_str(&format!(
            r#"
  compensate Undo{effect} for Main::{effect} as (forward: M::Counter)
  by Seller on M::Counter::inc using t0 clock "c" {{
    activate first (failure: Boolean) when {{ failure }} {{ }}
    within [0,10];
    attempts 2 of Attempt;
    retry (earlier: Attempt, later: Attempt) {{ true }};
    commit never;
    recover (report: Recovery) {{ report.balance = 0 }};
  }}
"#
        ));
    }
    unit.push_str("  run sequence Main {\n");
    for effect in ["First", "Second", "UndoFirst", "UndoSecond"] {
        unit.push_str(&format!(
            r#"
    recommend Advise{effect} by Auditor on M::Counter::inc contracts [SpaceAvailable]
      as (advice{effect}: Boolean) {{ true }};
"#
        ));
    }
    for effect in ["First", "Second"] {
        unit.push_str(&format!(
            r#"
    attempt Apply{effect} by Seller on M::Counter::inc contracts [SpaceAvailable, AppendOne]
      as (applied{effect}: Boolean) {{ true }};
    effect {effect} of Main::Apply{effect} as (result{effect}: M::Counter) {{ true }};
"#
        ));
    }
    unit.push_str(
        r#"
    event Fail by Seller as (failureEvent: Boolean) { true };
    check Blocked using v { false };
  }
  finish Closed as (closed: Boolean) { true };
}
"#,
    );
    std::fs::write(directory.join("workflow.native"), unit).unwrap();
    case.request["request"]["clocks"] = json!({"c":{"kind":"timed","unit":"s"}});
    case
}

struct Recording {
    rows: Vec<Value>,
    bindings: Vec<Value>,
    auditor: Vec<usize>,
    seller: Vec<usize>,
    instance: Value,
}

impl Recording {
    fn add(&mut self, transition: usize, mut row: Value) {
        let at = self.rows.len();
        if row["kind"] == "recommend" {
            self.auditor.push(at);
            row["role"] = json!("Auditor");
        } else {
            self.seller.push(at);
            row["role"] = json!("Seller");
        }
        row["instance"] = self.instance.clone();
        self.rows.push(row);
        self.bindings
            .push(json!({"observation":at,"transition":transition}));
    }

    fn finish(self, prefix: &[Value]) -> Value {
        json!({
            "format":"filament.protocol-recording/1","protocol":"Review",
            "identity":observer("compensated-review"),"execution_instance":self.instance,
            "observations":self.rows,"correlations":[],
            "local_order":{"Seller":self.seller,"Auditor":self.auditor},
            "closure":{"state":"open","premises":[]},
            "lifecycle":{"initial_state":0,"prefix":prefix,"bindings":self.bindings,
                "horizon":{"observations":self.rows.len(),"checkpoint":prefix.len()}}
        })
    }
}

fn issue(
    adapter: &mut EffectAdapter,
    decision: &Value,
    result: &str,
    compensation: bool,
) -> String {
    let approved = approval_for(decision.clone(), result);
    let grant = grant_for(decision["receiver"].clone());
    let authorization = if compensation {
        adapter.authorize_compensation(decision, &approved, &grant, Instant(5))
    } else {
        adapter.authorize(decision, &approved, &grant, Instant(5))
    }
    .unwrap();
    let (key, retry) = admitted(authorization);
    assert!(!retry);
    delivered(
        adapter
            .dispatch(&key, &mut LocalTransport::new(5), Instant(5))
            .unwrap(),
    );
    key
}

/// Each value is an independently supplied CEnd report. None leaves
/// both registrations activated, with no compensation dispatch.
fn exercise(reports: Option<[u8; 2]>, expected: &str) {
    let dir = tempfile::tempdir().unwrap();
    // The complete two-effect checkpoint includes four applications and
    // their native state keys in addition to both recovery reports.
    let budget = I11Limits {
        max_document_bytes: 262_144,
        ..limits()
    };
    let mut adapter = EffectAdapter::create_in(dir.path(), manifest(), budget).unwrap();
    let mut case = workflow();
    let instance = json!(approval().occurrence.instance);
    let mut requests = Vec::new();
    let mut decisions = Vec::new();
    let recording = native::with_review(&case, |walk| {
        let mut log = Recording {
            rows: vec![],
            bindings: vec![],
            seller: vec![],
            auditor: vec![],
            instance: instance.clone(),
        };
        // Keep all Auditor observations before the Seller's first apply.
        // An ordering from a Seller effect to an Auditor recommendation
        // would require an actual causal channel.
        for effect in ["First", "Second", "UndoFirst", "UndoSecond"] {
            let advice = walk.take("recommend", |_| true)["recommendation"].clone();
            log.add(walk.prefix.len()-1,json!({"kind":"recommend","node":format!("Review::Main::Advise{effect}"),"record":advice}));
            decisions.push(advice);
        }
        for (effect, advice) in ["First", "Second"].into_iter().zip(&decisions) {
            let key = issue(&mut adapter, advice, effect, false);
            walk.take("attempt", |step| step["receiver"] == advice["receiver"]);
            log.add(walk.prefix.len()-1,json!({"kind":"attempt","node":format!("Review::Main::Apply{effect}"),"keys":{"attempt":key},"outcome":"successful"}));
            let event = walk.take("event", |step| step.get("effect_occurrence").is_some());
            let occurrence = &event["effect_occurrence"];
            let ordinal: u64 = occurrence["ordinal"].as_str().unwrap().parse().unwrap();
            log.add(walk.prefix.len()-1,json!({
                "kind":"effect","node":format!("Review::Main::{effect}"),
                "record":{"reference":{"population":"ix://test/counter/counters","key":"counter"}},
                "keys":{"attempt":key,"business_effect":format!("applied-{effect}"),"registration":effect},
                "occurrence":{"path":occurrence["path"],"ordinal":ordinal}
            }));
            requests.push(key);
        }
        let trigger = log.rows.len();
        walk.take("event", |step| step["record"]["value"] == true);
        log.add(
            walk.prefix.len() - 1,
            json!({"kind":"event","node":"Review::Main::Fail","keys":{},"record":true}),
        );
        for effect in ["First", "Second"] {
            let definition = walk.definition(&format!("Undo{effect}"));
            log.add(walk.prefix.len()-1,json!({"kind":"activate","node":format!("Review::Main::{effect}"),
                "keys":{"registration":effect},"evidence":{"trigger":trigger,"checkpoint":walk.prefix.len(),"definition":definition}}));
        }
        if let Some(reports) = reports {
            for ((effect, balance), decision) in ["First", "Second"]
                .into_iter()
                .zip(reports)
                .zip(&decisions[2..])
            {
                let template = format!("Review::Undo{effect}");
                let definition = walk.definition(&format!("Undo{effect}")).clone();
                let key = issue(
                    &mut adapter,
                    decision,
                    &format!("compensate-{effect}"),
                    true,
                );
                let node = format!("Review::Main::{effect}");
                walk.take("cattempt", |step| step["template"] == template);
                log.add(walk.prefix.len()-1,json!({
                    "kind":"compensation-attempt","node":node,"keys":{"registration":effect,"compensation_attempt":key},
                    "record":{"n":0},"outcome":"successful","clocks":{"c":"1"},"evidence":{"definition":definition}
                }));
                let expected_balance = Value::String(balance.to_string());
                walk.take("cend", |step| {
                    step["template"] == template
                        && step["record"]["fields"][0]["value"]["value"] == expected_balance
                });
                log.add(walk.prefix.len()-1,json!({
                    "kind":"recovery","node":node,"keys":{"registration":effect},
                    "record":{"balance":balance},"outcome":if balance==0 {"successful"}else{"failed"},
                    "clocks":{"c":"1"},"evidence":{"definition":definition,"checkpoint":walk.prefix.len()}
                }));
            }
        }
        assert_eq!(walk.recovery(), expected);
        log.finish(&walk.prefix)
    });
    let root = assessed_root(
        &decisions[0]["receiver"],
        &DocumentReference {
            authority: "counter-observer".into(),
            identity: "compensation-state".into(),
        },
    )
    .unwrap();
    case.select_document("compensated.json", &recording);
    case.request["request"]["items"] = json!([{
        "claim":"Review","kind":"global-conformance","recording":recording["identity"],
        "execution_instance":instance,"assessed_root":root
    }]);
    let item = case.assessed_item();
    assert_eq!(
        item["instance_recovery"],
        json!([{"instance":instance,"outcome":expected}]),
        "{item}"
    );
    let origin = OriginRecording { item, recording };
    let original = adapter.outcome(&requests[0]).unwrap();
    drop(adapter);
    let mut adapter = EffectAdapter::open_existing(dir.path(), manifest(), budget).unwrap();
    let calls = adapter.transport_calls();
    for key in &requests {
        assert_eq!(
            adapter.recovered(key, &origin).unwrap(),
            expected == "recovered"
        );
    }
    assert_eq!(adapter.transport_calls(), calls);
    if expected == "recovered" {
        let file = case.directory.path().join("compensated.json");
        // The count stays two, but one observer key names another request.
        // FSL can still settle both registrations. The adapter cannot claim
        // coverage of the compensation it actually issued.
        let mut substituted = origin.recording.clone();
        let row = substituted["observations"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["kind"] == "compensation-attempt")
            .unwrap();
        row["keys"]["compensation_attempt"] = json!("other-request");
        std::fs::write(&file, substituted.to_string()).unwrap();
        let item = case.assessed_item();
        assert_eq!(
            item["instance_recovery"][0]["outcome"], "recovered",
            "{item}"
        );
        let wrong_key = OriginRecording {
            item,
            recording: substituted,
        };
        assert!(!adapter.recovered(&requests[0], &wrong_key).unwrap());

        // Lose one native recommendation binding and obtain a fresh refusal.
        // An absent instance summary cannot settle the workflow.
        let mut incomplete = origin.recording.clone();
        incomplete["lifecycle"]["bindings"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        std::fs::write(&file, incomplete.to_string()).unwrap();
        let item = case.assessed_item();
        assert_eq!(
            item["record"]["cause"]["kind"], "incomplete-input",
            "{}",
            item
        );
        assert!(item.get("instance_recovery").is_none());
        let absent = OriginRecording {
            item,
            recording: incomplete,
        };
        assert!(!adapter.recovered(&requests[0], &absent).unwrap());
        external_recovery(&decisions[0], &origin, &absent, budget);

        // An actually issued third request is absent from this genuine,
        // otherwise recovered recording. Never infer its coverage by count.
        let approved = approval_for(decisions[2].clone(), "additional-compensation");
        let grant = grant_for(decisions[2]["receiver"].clone());
        let (third, _) = admitted(
            adapter
                .authorize_compensation(&decisions[2], &approved, &grant, Instant(5))
                .unwrap(),
        );
        assert!(adapter.recovered(&requests[0], &origin).unwrap());
        assert_eq!(adapter.transport_calls(), calls);
        assert_eq!(
            adapter
                .dispatch(&third, &mut LocalTransport::new(5).gated(), Instant(5))
                .unwrap(),
            DeliveryOutcome::UncertainDelivery
        );
        drop(adapter);
        adapter = EffectAdapter::open_existing(dir.path(), manifest(), budget).unwrap();
        assert_eq!(
            adapter.outcome(&third).unwrap(),
            DeliveryOutcome::UncertainDelivery
        );
        assert!(!adapter.recovered(&requests[0], &origin).unwrap());
        assert_eq!(adapter.transport_calls(), calls + 1);
    }
    assert_eq!(adapter.outcome(&requests[0]).unwrap(), original);
}

#[test]
#[trace("FSpec-FR-182-AC-13", "FSpec-FR-182-AC-10", "FSpec-FR-182-AC-12")]
fn recovered_instance_requires_every_issued_compensation() {
    exercise(Some([0, 0]), "recovered");
}

// Reuse the genuine FSL assessment with a store whose only local call was
// the forward request. Another actor handled all compensating dispatches.
fn external_recovery(
    decision: &Value,
    origin: &OriginRecording,
    absent: &OriginRecording,
    budget: I11Limits,
) {
    for refusal in [
        None,
        Some(ObservationRefusal::ObservationAuthorityMismatch),
        Some(ObservationRefusal::InstanceMismatch),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut config = manifest_value();
        let mut approved = approval_for(decision.clone(), "First");
        if refusal == Some(ObservationRefusal::ObservationAuthorityMismatch) {
            config["operations"][0]["observer"] = json!("another-observer");
        }
        if refusal == Some(ObservationRefusal::InstanceMismatch) {
            approved.occurrence.instance.identity = vec![3];
        }
        let manifest =
            EffectAdapterManifest::admit(&canonical(&config), budget.max_document_bytes).unwrap();
        let mut adapter = EffectAdapter::create_in(dir.path(), manifest, budget).unwrap();
        let grant = grant_for(decision["receiver"].clone());
        let (key, _) = admitted(
            adapter
                .authorize(decision, &approved, &grant, Instant(5))
                .unwrap(),
        );
        delivered(
            adapter
                .dispatch(&key, &mut LocalTransport::new(5), Instant(5))
                .unwrap(),
        );
        let before = history_bytes(&adapter);
        match refusal {
            None => {
                assert!(adapter.recovered(&key, origin).unwrap());
                assert!(!adapter.recovered(&key, absent).unwrap());
            }
            Some(reason) => assert!(
                matches!(adapter.recovered(&key,origin),Err(EffectFault::RecoveryRefused(actual)) if actual == reason)
            ),
        }
        assert_eq!(history_bytes(&adapter), before);
        assert_eq!(adapter.transport_calls(), 1);
    }
}

#[test]
#[trace("FSpec-FR-182-AC-13")]
fn partially_recovered_instance_is_not_recovered() {
    exercise(Some([0, 1]), "partially-recovered");
}

#[test]
#[trace("FSpec-FR-182-AC-13")]
fn failed_recovery_despite_two_successful_attempts_is_not_recovered() {
    exercise(Some([1, 1]), "unrecovered");
}

#[test]
#[trace("FSpec-FR-182-AC-13")]
fn activated_compensations_without_completion_stay_pending() {
    exercise(None, "pending");
}
