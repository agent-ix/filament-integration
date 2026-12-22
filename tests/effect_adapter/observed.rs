// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Drive the documented Review workflow through both FSL runs and the adapter.

use super::*;
use filament_integration::effect::observation::{
    ObservationEvidence, ObservationOutcome, ObservationRefusal, OriginRecording,
};
use filament_integration::effect::DocumentReference;

#[path = "native.rs"]
mod native;
#[path = "recovery.rs"]
mod recovery;

fn document(file: &str) -> Value {
    let path = support::fsl_root().join(file);
    serde_json::from_slice(&std::fs::read(path).expect("FSL fixture")).expect("JSON document")
}

fn example(file: &str) -> Value {
    document(&format!("examples/protocol-recommendation/{file}.json"))
}

fn observer(identity: &str) -> Value {
    json!({"authority":"counter-observer","identity":identity})
}

fn review(root: &std::path::Path) -> (EffectAdapter, String, ObservationEvidence) {
    review_case(root, Choice::Checkpoint)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Example,
    Checkpoint,
    OtherReceiver,
    OtherArgument,
    OrderedArguments,
}

fn selected_case(choice: Choice) -> fsl::Case {
    let case = fsl::Case::example();
    let dir = case.directory.path();
    if choice != Choice::Example {
        // FSL evaluates a constant false check at the latest prior observation.
        // Read the Seller's next event instead. Its record must be false, so
        // Blocked still deadlocks but stays pending at the Apply checkpoint.
        let path = dir.join("workflow.native");
        let source = std::fs::read_to_string(&path).unwrap();
        let amended = source.replace(
            "check Blocked using v { false };",
            "event Noted by Seller as (noted: Boolean) { noted = false };\n    check Blocked using v { noted };",
        );
        std::fs::write(path, amended).unwrap();
    }
    match choice {
        Choice::Example | Choice::Checkpoint => {}
        Choice::OtherReceiver => {
            let mut start = example("start");
            let mut other = start["populations"][0]["objects"][0].clone();
            other["key"] = json!("second");
            start["populations"][0]["objects"]
                .as_array_mut()
                .unwrap()
                .push(other);
            std::fs::write(dir.join("start.json"), start.to_string()).unwrap();
        }
        Choice::OtherArgument | Choice::OrderedArguments => {
            let mut model =
                document("fsl-command/tests/fixtures/cli-contract/counter.semantic-ir.json");
            let counter = &mut model["types"][1];
            // Use the same bounded Level type and required multiplicity as
            // the model's value field.
            let parameter = |name: &str| {
                let mut parameter = counter["fields"][0].clone();
                parameter["name"] = json!(name);
                let id = format!("ix://test/counter/Counter/inc/{name}");
                parameter["identity"] = json!(id);
                parameter["origin"]["generated"]["generatorIdentity"] = json!(id);
                parameter["origin"]["generated"]["inputIdentities"] = json!([id]);
                parameter
            };
            counter["operations"][0]["params"] = if choice == Choice::OrderedArguments {
                let path = dir.join("workflow.native");
                let source = std::fs::read_to_string(&path).unwrap();
                std::fs::write(
                    path,
                    source.replace(
                        "self.value < 2",
                        "self.value < 2 and upper = 2 and lower = 1",
                    ),
                )
                .unwrap();
                json!([parameter("upper"), parameter("lower")])
            } else {
                json!([parameter("amount")])
            };
            std::fs::write(dir.join("counter.json"), model.to_string()).unwrap();
        }
    }
    case
}

fn review_case(
    root: &std::path::Path,
    choice: Choice,
) -> (EffectAdapter, String, ObservationEvidence) {
    let mut adapter = fresh(root);
    let mut model = selected_case(choice);
    let analyzed = model.analyze();
    let record = fsl::recommendation(&analyzed);
    let approval = approval_for(record.clone(), "review-run");
    let grant = grant_for(record["receiver"].clone());
    let (key, _) = admitted(
        adapter
            .authorize(&record, &approval, &grant, Instant(3))
            .unwrap(),
    );
    let receipt = delivered(
        adapter
            .dispatch(&key, &mut LocalTransport::new(5), Instant(5))
            .unwrap(),
    );
    assert!(receipt.receipt.effect_observation.is_none());
    model.select_receipt("delivered", &receipt.bytes);
    for member in ["execution_instance", "assessed_root", "recording"] {
        assert!(model.request["request"]["items"][0].get(member).is_none());
    }
    let result = model.analyze();
    assert_eq!(result.document, analyzed.document);
    let prefix = if matches!(
        choice,
        Choice::Example | Choice::Checkpoint | Choice::OrderedArguments
    ) {
        let steps = result.document["items"][0]["counterexample"]["prefix"]
            .as_array()
            .unwrap();
        if choice == Choice::Checkpoint {
            assert_eq!(steps[2]["transition"]["step"], "event");
        }
        json!(&steps[..2])
    } else {
        native::with_review(&model, |walk| {
            walk.take("recommend", |step| match choice {
                Choice::OtherReceiver => step["recommendation"]["receiver"] != record["receiver"],
                Choice::OtherArgument => step["recommendation"] == record,
                Choice::Example | Choice::Checkpoint | Choice::OrderedArguments => unreachable!(),
            });
            walk.take("attempt", |step| {
                step["receiver"] == record["receiver"]
                    && (step["arguments"] != record["arguments"])
                        == (choice == Choice::OtherArgument)
            });
            json!(walk.prefix)
        })
    };
    let recording = json!({
        "format":"filament.protocol-recording/1","protocol":"Review",
        "identity":observer("review-recording"), "execution_instance":approval.occurrence.instance,
        "observations":[
            {"kind":"recommend","node":"Review::Main::Advise","role":"Auditor","record":prefix[0]["transition"]["recommendation"]},
            {"kind":"attempt","node":"Review::Main::Apply","role":"Seller",
             "instance":approval.occurrence.instance, "keys":{"attempt":key},"outcome":"successful"}
        ],
        "local_order":{"Auditor":[0],"Seller":[1]},"correlations":[],
        "lifecycle":{"initial_state":0,"prefix":prefix,
            "bindings":[{"observation":0,"transition":0},{"observation":1,"transition":1}],
            "horizon":{"observations":2,"checkpoint":2}},
        "closure":{"state":"open","premises":[]}
    });
    let mut invocation = example("source-invocation");
    invocation["identity"]["authority"] = json!("counter-observer");
    invocation["identity"]["identity"] = json!(key);
    let mut pre = example("source-pre");
    let mut post = example("source-post");
    if choice == Choice::OrderedArguments {
        invocation["parameters"] = json!({"lower":{"integer":"1"},"upper":{"integer":"2"}});
    }
    if choice == Choice::OtherArgument {
        let actual = &prefix[1]["transition"]["arguments"][0];
        assert_eq!(actual["type"], "integer");
        invocation["parameters"] = json!({"amount":{"integer":actual["value"]}});
    }
    if choice == Choice::OtherReceiver {
        let mut second = pre["populations"][0]["objects"][0].clone();
        second["key"] = json!("second");
        for snapshot in [&mut pre, &mut post] {
            snapshot["populations"][0]["objects"]
                .as_array_mut()
                .unwrap()
                .push(second.clone());
        }
        if record["receiver"]["identity"] != "636f756e746572" {
            invocation["self"]["key"] = json!("second");
            post["populations"][0]["objects"][0]["fields"]["value"]["integer"] = json!("0");
            post["populations"][0]["objects"][1]["fields"]["value"]["integer"] = json!("1");
        }
    }
    for (name, snapshot) in [("pre", &mut pre), ("post", &mut post)] {
        snapshot["identity"] = observer(name);
        snapshot["invocation"] = observer(&key);
        invocation[name]["identity"] = observer(name);
    }
    let reference: DocumentReference = serde_json::from_value(observer("post")).unwrap();
    let root = admitted_assessed_root(&record["receiver"], &reference).unwrap();
    let mut reentry = selected_case(choice);
    reentry.select_document("review-recording.json", &recording);
    reentry.select_document("invocation.json", &invocation);
    reentry.select_document("observed-pre.json", &pre);
    reentry.select_document("observed-post.json", &post);
    reentry.request["request"]["items"] = json!([{
        "claim":"Review","kind":"global-conformance","recording":recording["identity"],
        "execution_instance":approval.occurrence.instance,"assessed_root":root
    }]);
    let item = reentry.assessed_item();
    assert_eq!(
        item["instance_recovery"][0]["outcome"], "untriggered",
        "{}",
        item
    );
    if choice == Choice::Example {
        assert_eq!(item["global"]["label"], "refuted");
        assert!(item["obligations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["verdict"] == "violated"
                && row["cause"] == "unexpected"
                && row["obligation"]["node"] == "Review::Main::Blocked"));
    } else {
        assert_ne!(
            item["global"]["label"], "refuted",
            "{}",
            item["obligations"]
        );
    }
    (
        adapter,
        key,
        ObservationEvidence {
            origin: OriginRecording { recording, item },
            invocation,
            pre,
            post,
            model: serde_json::from_slice(
                &std::fs::read(model.directory.path().join("counter.json")).unwrap(),
            )
            .unwrap(),
        },
    )
}

#[test]
#[trace("FSpec-FR-182-AC-12")]
fn arguments_follow_declaration_order_and_swapped_assignments_are_refused() {
    let owner = support::request_owner::RequestOwner::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut adapter, key, evidence) = review_case(dir.path(), Choice::OrderedArguments);
    let receipt = delivered(adapter.outcome(&key).unwrap());
    assert_eq!(
        receipt.receipt.decision["arguments"],
        json!([{"type":"integer","value":"2"},{"type":"integer","value":"1"}])
    );
    let original = history_bytes(&adapter);
    let mut changed = evidence.clone();
    changed.invocation["parameters"] = json!({"lower":{"integer":"2"},"upper":{"integer":"1"}});
    assert_eq!(
        observe(&mut adapter, &key, &changed, &owner).unwrap(),
        ObservationOutcome::Refused(ObservationRefusal::ObservationSubjectMismatch)
    );
    assert_eq!(history_bytes(&adapter), original);
    assert_eq!(
        observe(&mut adapter, &key, &evidence, &owner).unwrap(),
        ObservationOutcome::Advanced
    );
}

#[test]
#[trace("FSpec-FR-182-AC-12")]
fn another_enabled_recommendation_or_application_is_not_the_approval() {
    let owner = support::request_owner::RequestOwner::new();
    use filament_integration::effect::observation::receiver_fields;
    for choice in [Choice::OtherReceiver, Choice::OtherArgument] {
        let dir = tempfile::tempdir().unwrap();
        let (mut adapter, key, evidence) = review_case(dir.path(), choice);
        let original = history_bytes(&adapter);
        let receipt = delivered(adapter.outcome(&key).unwrap());
        let approval = &receipt.receipt.decision;
        let prefix = &evidence.origin.recording["lifecycle"]["prefix"];
        let advice = &prefix[0]["transition"]["recommendation"];
        let applied = &prefix[1]["transition"];
        if choice == Choice::OtherReceiver {
            assert_ne!(advice["receiver"], approval["receiver"]);
        } else {
            assert_eq!(advice, approval);
            assert_ne!(applied["arguments"], approval["arguments"]);
            assert_eq!(
                applied["arguments"][0]["value"],
                evidence.invocation["parameters"]["amount"]["integer"]
            );
        }
        assert_eq!(applied["receiver"], approval["receiver"]);
        for (index, snapshot) in [(0, &evidence.pre), (1, &evidence.post)] {
            let fields = receiver_fields(
                &prefix[index]["post_state"],
                &applied["receiver"],
                &["value"],
            )
            .unwrap();
            let object = snapshot["populations"][0]["objects"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["key"] == evidence.invocation["self"]["key"])
                .unwrap();
            assert_eq!(
                fields["value"]["value"],
                object["fields"]["value"]["integer"]
            );
        }
        assert_eq!(
            observe(&mut adapter, &key, &evidence, &owner).unwrap(),
            ObservationOutcome::Refused(ObservationRefusal::ObservationSubjectMismatch)
        );
        assert_eq!(history_bytes(&adapter), original);
        assert!(adapter.observed_snapshot(&key).is_none());
    }
}

#[test]
#[trace("FSpec-FR-182-AC-5", "FSpec-FR-182-AC-12", "FSpec-FR-520-AC-22")]
fn attributed_origin_recording_advances_review_once() {
    let owner = support::request_owner::RequestOwner::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut adapter, key, evidence) = review(dir.path());
    let initial = delivered(adapter.outcome(&key).unwrap());
    assert!(
        !adapter.recovered(&key, &evidence.origin).unwrap(),
        "untriggered"
    );
    let outcome = observe(&mut adapter, &key, &evidence, &owner).unwrap();
    assert_eq!(outcome, ObservationOutcome::Advanced);
    let observed = delivered(adapter.outcome(&key).unwrap());
    assert_eq!(
        observed.receipt.effect_request,
        initial.receipt.effect_request
    );
    assert_eq!(
        observed.receipt.transport_receipt,
        initial.receipt.transport_receipt
    );
    assert_eq!(
        serde_json::to_value(observed.receipt.effect_observation).unwrap(),
        observer("post")
    );
    let mut next = selected_case(Choice::Checkpoint);
    // FR-106 initial admission needs a current snapshot and an initialization
    // anchor. The observer's original post document keeps its role and identity.
    let post = adapter.observed_snapshot(&key).unwrap();
    let start = json!({
        "format":"filament.state.snapshot/v1", "identity":observer("next-start"),
        "observation":"current","anchor":{"kind":"initialization","name":key},
        "model":post["model"],"populations":post["populations"]
    });
    next.select_document("observed.json", &start);
    next.request["request"]["subject"]["initial_states"] = json!([start["identity"]]);
    next.request["request"]["subject"]["universes"] = json!([start["identity"]]);
    let next_run = next.analyze();
    assert_eq!(next_run.exit, 10, "{}", next_run.document);
    let prefix = &next_run.document["items"][0]["counterexample"]["prefix"];
    let before = filament_integration::effect::observation::receiver_fields(
        &prefix[0]["post_state"],
        &initial.receipt.decision["receiver"],
        &["value"],
    )
    .unwrap();
    assert_eq!(before["value"], json!({"type":"integer","value":"1"}));
    let values = filament_integration::effect::observation::receiver_fields(
        &prefix[1]["post_state"],
        &initial.receipt.decision["receiver"],
        &["value"],
    )
    .unwrap();
    assert_eq!(values["value"], json!({"type":"integer","value":"2"}));
}

#[test]
#[trace("FSpec-FR-182-AC-12")]
fn replayed_observation_does_not_advance_twice() {
    let owner = support::request_owner::RequestOwner::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut adapter, key, evidence) = review(dir.path());
    assert_eq!(
        observe(&mut adapter, &key, &evidence, &owner).unwrap(),
        ObservationOutcome::Advanced
    );
    let bytes = history_bytes(&adapter);
    let receipt = adapter.outcome(&key).unwrap();
    drop(adapter);
    let mut adapter = reopen(dir.path());
    assert_eq!(
        observe(&mut adapter, &key, &evidence, &owner).unwrap(),
        ObservationOutcome::AlreadyObserved
    );
    assert_eq!(adapter.outcome(&key).unwrap(), receipt);
    assert_eq!(adapter.observed_snapshot(&key), Some(&evidence.post));
    assert_eq!(history_bytes(&adapter), bytes);
    assert_eq!(adapter.transport_calls(), 1);
    let last = adapter.history().last().unwrap();
    let mut forged = serde_json::to_value(&last.event).unwrap();
    forged["evidence"]["origin"]["recording"]["observations"][1]["outcome"] = json!("failed");
    std::fs::write(dir.path().join(&last.name), canonical(&forged)).unwrap();
    drop(adapter);
    assert!(matches!(
        reopen_with(dir.path(), manifest(), limits()),
        Err(EffectFault::InvalidHistory)
    ));
}

fn reenter(evidence: &ObservationEvidence) -> fsl::Case {
    let mut case = selected_case(Choice::Checkpoint);
    case.select_document("review-recording.json", &evidence.origin.recording);
    case.select_document("invocation.json", &evidence.invocation);
    case.select_document("observed-pre.json", &evidence.pre);
    case.select_document("observed-post.json", &evidence.post);
    let original = &evidence.origin.item["request"];
    case.request["request"]["items"] = json!([{
        "claim":"Review","kind":"global-conformance","recording":original["recording"],
        "execution_instance":original["execution_instance"],"assessed_root":original["assessed_root"]
    }]);
    case
}

#[test]
#[trace("FSpec-FR-182-AC-12", "FSpec-FR-737-AC-17")]
fn recording_without_the_advise_observation_does_not_advance() {
    let owner = support::request_owner::RequestOwner::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut adapter, key, mut evidence) = review(dir.path());
    let original = history_bytes(&adapter);
    let recording = &mut evidence.origin.recording;
    recording["observations"].as_array_mut().unwrap().remove(0);
    recording["local_order"] = json!({"Seller":[0]});
    recording["lifecycle"]["bindings"] = json!([{"observation":0,"transition":1}]);
    recording["lifecycle"]["horizon"]["observations"] = json!(1);
    let result = reenter(&evidence).analyze();
    evidence.origin.item = result.document["items"][0].clone();
    assert_eq!(
        evidence.origin.item["record"]["cause"]["kind"], "incomplete-input",
        "{}",
        result.document
    );
    assert_eq!(
        observe(&mut adapter, &key, &evidence, &owner).unwrap(),
        ObservationOutcome::Unobserved
    );
    assert_eq!(history_bytes(&adapter), original);
}

#[test]
#[trace("FSpec-FR-520-AC-22", "FSpec-FR-737-AC-4")]
fn recording_header_mismatch_is_refused_for_authority_and_identity() {
    let owner = support::request_owner::RequestOwner::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut adapter, key, evidence) = review(dir.path());
    let original = history_bytes(&adapter);
    for (name, value) in [
        ("authority", json!("another-host")),
        ("identity", json!([3])),
    ] {
        let mut changed = evidence.clone();
        changed.origin.recording["execution_instance"][name] = value;
        let result = reenter(&changed).analyze();
        changed.origin.item = result.document["items"][0].clone();
        assert_eq!(
            changed.origin.item["record"]["result"], "declined",
            "{}",
            result.document
        );
        let diagnostic = &changed.origin.item["record"]["diagnostic"];
        assert_eq!(diagnostic["code"], "invalid_runtime_input");
        assert_eq!(diagnostic["cause"], "invalid-value");
        assert_eq!(
            diagnostic["detail"]["pointer"],
            format!("/execution_instance/{name}")
        );
        assert_eq!(
            observe(&mut adapter, &key, &changed, &owner).unwrap(),
            ObservationOutcome::Refused(ObservationRefusal::InstanceMismatch)
        );
    }
    assert_eq!(history_bytes(&adapter), original);
}

#[test]
#[trace("FSpec-FR-182-AC-12")]
fn mismatched_observation_documents_write_nothing() {
    let owner = support::request_owner::RequestOwner::new();
    use ObservationRefusal::*;
    let dir = tempfile::tempdir().unwrap();
    let (mut adapter, key, evidence) = review(dir.path());
    let original = history_bytes(&adapter);
    for (pointer, value, expected) in [
        (
            "/invocation/identity/authority",
            json!("other"),
            ObservationAuthorityMismatch,
        ),
        (
            "/origin/recording/identity/authority",
            json!("other"),
            ObservationAuthorityMismatch,
        ),
        (
            "/origin/item/request/assessed_root/observation/authority",
            json!("other"),
            ObservationAuthorityMismatch,
        ),
        (
            "/invocation/self/key",
            json!("other"),
            ObservationSubjectMismatch,
        ),
        (
            "/invocation/operation",
            json!("decrement"),
            ObservationSubjectMismatch,
        ),
        (
            "/invocation/parameters",
            json!({"n":1}),
            ObservationSubjectMismatch,
        ),
        (
            "/post/invocation/identity",
            json!("other"),
            ObservationSubjectMismatch,
        ),
        (
            "/post/populations/0/objects/0/key",
            json!("other"),
            ObservationSubjectMismatch,
        ),
        (
            "/post/populations/0/objects/0/fields/value/integer",
            json!("0"),
            NoDomainChange,
        ),
        (
            "/post/populations/0/objects/0/fields/value/integer",
            json!("2"),
            DomainChangeMismatch,
        ),
        (
            "/origin/recording/observations/0/record/receiver/identity",
            json!("61"),
            ObservationSubjectMismatch,
        ),
        (
            "/origin/recording/lifecycle/prefix/1/transition/arguments",
            json!([1]),
            ObservationSubjectMismatch,
        ),
    ] {
        let mut changed = serde_json::to_value(&evidence).unwrap();
        *changed.pointer_mut(pointer).expect(pointer) = value;
        let changed = serde_json::from_value(changed).unwrap();
        assert_eq!(
            observe(&mut adapter, &key, &changed, &owner).unwrap(),
            ObservationOutcome::Refused(expected),
            "{pointer}"
        );
        assert_eq!(history_bytes(&adapter), original);
    }
    let mut other = evidence;
    other.origin.item["request"]["execution_instance"]["identity"] = json!([9]);
    other.origin.recording["execution_instance"]["identity"] = json!([9]);
    assert_eq!(
        observe(&mut adapter, &key, &other, &owner).unwrap(),
        ObservationOutcome::Refused(InstanceMismatch)
    );
    assert_eq!(history_bytes(&adapter), original);
    assert_eq!(adapter.observed_snapshot(&key), None);
}

#[test]
#[trace("FSpec-FR-182-AC-5", "FSpec-FR-182-AC-12")]
fn failed_pending_or_unbound_attempts_do_not_advance() {
    let owner = support::request_owner::RequestOwner::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut adapter, key, evidence) = review(dir.path());
    let original = history_bytes(&adapter);
    for outcome in ["pending", "timed-out", "failed"] {
        let mut changed = evidence.clone();
        changed.origin.recording["observations"][1]["outcome"] = json!(outcome);
        assert_eq!(
            observe(&mut adapter, &key, &changed, &owner).unwrap(),
            ObservationOutcome::Unobserved
        );
    }
    for index in [0, 1] {
        let mut changed = evidence.clone();
        changed.origin.recording["lifecycle"]["bindings"]
            .as_array_mut()
            .unwrap()
            .remove(index);
        assert_eq!(
            observe(&mut adapter, &key, &changed, &owner).unwrap(),
            ObservationOutcome::Unobserved
        );
    }
    let mut missing = evidence;
    missing
        .origin
        .item
        .as_object_mut()
        .unwrap()
        .remove("instance_recovery");
    assert_eq!(
        observe(&mut adapter, &key, &missing, &owner).unwrap(),
        ObservationOutcome::Unobserved
    );
    assert_eq!(history_bytes(&adapter), original);
    assert_eq!(adapter.observed_snapshot(&key), None);
}

#[test]
#[trace("FSpec-FR-182-AC-12")]
fn original_review_with_refuted_blocked_control_does_not_advance() {
    let owner = support::request_owner::RequestOwner::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut adapter, key, evidence) = review_case(dir.path(), Choice::Example);
    let original = history_bytes(&adapter);
    assert_eq!(
        observe(&mut adapter, &key, &evidence, &owner).unwrap(),
        ObservationOutcome::Unobserved
    );
    assert_eq!(history_bytes(&adapter), original);
    assert!(adapter.observed_snapshot(&key).is_none());
}
