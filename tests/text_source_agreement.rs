// SPDX-License-Identifier: AGPL-3.0-or-later
//! TC-186 text comparison through checked FSL source and the exact runtime.

use filament_eval::{CallFailure, FamilyOutcome};
use filament_exact::{
    ComparisonOperator, IllTyped, IllTypedCause, LimitKind, Outcome, Refusal, SemanticStop, Stop,
    Text, TextProfile, TextProvenance, TextType, Value, ValueLimits, admit_text, compare_text,
    text_from_str,
};
use filament_semantic_value::{
    checking::CheckingLimits,
    supplied_stop::{SuppliedCause, SuppliedLimit, SuppliedLimitKind},
};
use filament_specification::{QualificationVector, TestCase, vectors_of};
use fsl_eval::value::CheckedPackageEvaluation;
use fsl_foundation::QualifiedName;
use fsl_package::CheckedPackage;
use fsl_semantics::check::{CheckCause, PackageDeclarations};
use fsl_semantics::model::intake::SelectedModels;
use fsl_semantics::model::object_environment::ObjectEnvironment;
use ix_trace_rs::trace;
#[path = "support/mod.rs"]
mod support;

fn owner(limits: ValueLimits) -> support::request_owner::RequestOwner {
    support::request_owner::RequestOwner::with_limits(limits)
}

fn limits() -> ValueLimits {
    support::request_owner::test_value_limits()
}

fn text_length(text: &Text, owner: &support::request_owner::RequestOwner) -> u64 {
    text.text_type()
        .profile()
        .length(text.retained(), &owner.bounds, &owner.workspace)
        .expect("retained text length fits owner")
}

fn selected_vector(id: &str) -> &'static QualificationVector {
    // Branch-gating string comparison: only these explicit FSpec IDs own this slice.
    let rows: Vec<_> = vectors_of(TestCase::Tc186)
        .filter(|vector| vector.id == id)
        .collect();
    let [row] = rows.as_slice() else {
        panic!(
            "FSpec TC-186 must contain exactly one {id} row; found {}",
            rows.len()
        );
    };
    assert!(!row.inputs.is_empty(), "{id} has no authored inputs");
    assert!(!row.expected.is_empty(), "{id} has no authored expectation");
    row
}

fn codepoint_sequence(text: &str) -> String {
    let scalars: Vec<_> = text
        .split("U+")
        .skip(1)
        .map(|tail| {
            let digits: String = tail
                .chars()
                .take_while(|ch| ch.is_ascii_hexdigit())
                .collect();
            let codepoint =
                u32::from_str_radix(&digits, 16).expect("FSpec codepoint is hexadecimal");
            char::from_u32(codepoint).expect("FSpec codepoint is a Unicode scalar")
        })
        .collect();
    assert!(!scalars.is_empty(), "FSpec needs codepoint inputs: {text}");
    scalars.into_iter().collect()
}

fn text(payload: &str, profile: TextProfile) -> Text {
    let owner = support::request_owner::RequestOwner::new();
    text_from_str(
        payload,
        &TextType::new(0, 16, profile).expect("valid text bounds"),
        &owner.bounds,
        &owner.workspace,
    )
    .completed()
    .expect("both operands admit into the selected text type")
}

fn admit(
    payload: &str,
    bounds: (u64, u64),
    profile: TextProfile,
    owner: &support::request_owner::RequestOwner,
) -> Outcome<Text> {
    text_from_str(
        payload,
        &TextType::new(bounds.0, bounds.1, profile).expect("valid text bounds"),
        &owner.bounds,
        &owner.workspace,
    )
}

fn t01_operands() -> (String, String) {
    let row = selected_vector("T01");
    let (left, right) = row
        .inputs
        .split_once(" and ")
        .expect("T01 has two operands");
    (codepoint_sequence(left), codepoint_sequence(right))
}

fn source_literal(value: &str) -> String {
    serde_json::to_string(value).expect("FSpec Unicode scalar sequence is a source string")
}

fn checked_text_literal(
    bounds: (u64, u64),
    profile: TextProfile,
    literal: &str,
) -> Result<Text, CheckCause> {
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function literal using v(): Text[{}, {}; {}] pure {{ Text({literal}) }}\n",
        bounds.0,
        bounds.1,
        profile.as_str(),
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir-669"),
        "text-type.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses bounded Text");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds bounded Text");
    let request = support::request_owner::RequestOwner::new();
    let declarations = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &request.bounds,
        &request.workspace,
    )
    .expect("S3 assembles bounded Text");
    let checked = declarations
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .map_err(|mut refusals| {
            assert_eq!(refusals.len(), 1, "one Text literal admission refusal");
            *refusals.remove(0).cause
        })?;
    let package = CheckedPackage::link(checked);
    let mut context = request.eval_context();
    let evaluation = package
        .call(
            &QualifiedName::unqualified("literal", &request.bounds, &request.workspace)
                .expect("literal is an identifier"),
            Vec::new(),
            &ObjectEnvironment::default(),
            &mut context,
        )
        .expect("S6a calls checked Text literal function");
    assert!(
        evaluation.location.is_none(),
        "completed Text literal has no stop site"
    );
    let FamilyOutcome::Evaluated(Outcome::Completed(Value::Text(value))) = evaluation.outcome
    else {
        panic!(
            "checked Text literal did not complete: {:?}",
            evaluation.outcome
        );
    };
    assert!(evaluation.losses.is_empty(), "Text literal has no loss");
    Ok(value)
}

fn assert_checked_text_literal_refusal(
    bounds: (u64, u64),
    profile: TextProfile,
    value: &str,
    retained_length: u64,
) {
    let literal = source_literal(value);
    let refusal = checked_text_literal(bounds, profile, &literal)
        .expect_err("S4 refuses a Text literal outside its retained bounds");
    let CheckCause::TextLiteralOutsideBounds {
        argument,
        min,
        max,
        profile: actual_profile,
        retained_length: actual_retained_length,
    } = refusal
    else {
        panic!("expected exact Text literal bounds refusal: {refusal:?}");
    };
    assert_eq!(argument, value);
    assert_eq!(min, bounds.0);
    assert_eq!(max, bounds.1);
    assert_eq!(actual_profile, profile);
    assert_eq!(actual_retained_length, retained_length);
}

fn call_text_comparison(
    operator: ComparisonOperator,
    profile: TextProfile,
    bounds: (u64, u64),
    left: &Text,
    right: &Text,
    limits: ValueLimits,
) -> Result<filament_eval::Evaluation, CallFailure> {
    let symbol = match operator {
        ComparisonOperator::Equal => "=",
        ComparisonOperator::Less => "<",
        other => panic!("unsupported TC-186 checked comparison: {other:?}"),
    };
    let source = format!(
        "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function equal using v(a: Text[{min}, {max}; {profile}], b: Text[{min}, {max}; {profile}]): \
         Boolean pure {{ a {symbol} b }}\n",
        min = bounds.0,
        max = bounds.1,
        profile = profile.as_str(),
    );
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir-669"),
        "text.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses the text source");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds the text source");
    let request = owner(limits);
    let argument_owner = support::request_owner::RequestOwner::new();
    let package = CheckedPackage::link(
        PackageDeclarations::assemble(
            parsed.source().reference().clone(),
            "ir-669".to_owned(),
            unit,
            SelectedModels::default(),
            Vec::new(),
            &argument_owner.bounds,
            &argument_owner.workspace,
        )
        .expect("S3 assembles the text source")
        .check(
            filament_semantic_value::checking::CheckMode::Linked,
            CheckingLimits::default(),
            &fsl_eval::value::S6aRewardEvaluator,
        )
        .expect("S4 checks the text source"),
    );
    let mut context = request.eval_context();
    package.call(
        &QualifiedName::unqualified("equal", &request.bounds, &request.workspace)
            .expect("equal is an identifier"),
        vec![
            Value::Text(
                admit_text(
                    left.payload(),
                    left.text_type(),
                    &argument_owner.bounds,
                    &argument_owner.workspace,
                )
                .completed()
                .expect("left Text fits owner"),
            ),
            Value::Text(
                admit_text(
                    right.payload(),
                    right.text_type(),
                    &argument_owner.bounds,
                    &argument_owner.workspace,
                )
                .completed()
                .expect("right Text fits owner"),
            ),
        ],
        &ObjectEnvironment::default(),
        &mut context,
    )
}

fn checked_compare_with_limits(
    operator: ComparisonOperator,
    profile: TextProfile,
    bounds: (u64, u64),
    left: &Text,
    right: &Text,
    limits: ValueLimits,
) -> filament_eval::Evaluation {
    let evaluation = call_text_comparison(operator, profile, bounds, left, right, limits)
        .expect("S6a calls the checked text function");
    let FamilyOutcome::Evaluated(_) = &evaluation.outcome else {
        panic!(
            "FSL did not reach text evaluation: {:?}",
            evaluation.outcome
        );
    };
    assert!(evaluation.losses.is_empty(), "text equality has no loss");
    evaluation
}

/// Value ceilings are per value and FSL applies them to supplied arguments, so
/// a zero occurrence ceiling refuses the call and stops the runtime comparison.
fn assert_occurrence_stop_agrees(profile: TextProfile, left: &Text, right: &Text) {
    let bounded = ValueLimits {
        value_occurrences: 0,
        ..limits()
    };
    let refused = call_text_comparison(
        ComparisonOperator::Equal,
        profile,
        (0, 16),
        left,
        right,
        bounded,
    );
    let Err(CallFailure::Supplied(stop)) = refused else {
        panic!("argument admission refuses the call: {refused:?}")
    };
    assert!(matches!(
        stop.cause,
        SuppliedCause::Limit(SuppliedLimit {
            limit_kind: SuppliedLimitKind::ValueOccurrences,
            limit: 0,
            ..
        })
    ));
    let limited = owner(bounded);
    let runtime_stop = compare_text(
        ComparisonOperator::Equal,
        left,
        right,
        &limited.bounds,
        &limited.workspace,
    )
    .expect("same profile");
    assert!(matches!(
        runtime_stop,
        Outcome::Stopped(filament_exact::Stop::ValueLimit {
            limit: LimitKind::ValueOccurrences,
            ..
        })
    ));
}

fn checked_equal_with_limits(
    profile: TextProfile,
    left: &Text,
    right: &Text,
    limits: ValueLimits,
) -> filament_eval::Evaluation {
    checked_compare_with_limits(
        ComparisonOperator::Equal,
        profile,
        (0, 16),
        left,
        right,
        limits,
    )
}

fn checked_equal(profile: TextProfile, left: &Text, right: &Text) -> bool {
    let evaluation = checked_equal_with_limits(profile, left, right, limits());
    let FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(equal))) = evaluation.outcome
    else {
        panic!(
            "FSL did not complete text equality: {:?}",
            evaluation.outcome
        );
    };
    equal
}

fn assert_agreement(profile: TextProfile, left: &str, right: &str, expected: bool) {
    let left = text(left, profile);
    let right = text(right, profile);
    let qsl_equal = checked_equal(profile, &left, &right);
    let request = support::request_owner::RequestOwner::new();
    let runtime = compare_text(
        ComparisonOperator::Equal,
        &left,
        &right,
        &request.bounds,
        &request.workspace,
    )
    .expect("same-profile text operands type-check");
    let Outcome::Completed(runtime_equal) = runtime else {
        panic!("runtime did not complete text equality: {runtime:?}");
    };
    assert_eq!(
        qsl_equal, runtime_equal,
        "{profile:?} source/runtime equality"
    );
    assert_eq!(format!("{qsl_equal:?}"), format!("{runtime_equal:?}"));
    assert_eq!(qsl_equal, expected, "{profile:?} FSpec equality");
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn tc186_t01_t02_text_profiles_agree_from_checked_source_to_runtime() {
    let t01 = selected_vector("T01");
    let t02 = selected_vector("T02");
    // Branch-gating FSpec prose split: T01 authors the two scalar sequences.
    let (left, right) = t01
        .inputs
        .split_once(" and ")
        .expect("T01 has two operands");
    let composed = codepoint_sequence(left);
    let decomposed = codepoint_sequence(right);
    // Branch-gating FSpec reference: T02 must use T01's operands.
    assert!(t02.inputs.contains("T01"), "T02 must refer to T01 operands");
    assert_agreement(TextProfile::UnicodeScalars, &composed, &decomposed, false);
    for (profile, retained) in [
        (TextProfile::Nfc, composed.as_str()),
        (TextProfile::Nfd, decomposed.as_str()),
    ] {
        assert_eq!(text(&composed, profile).retained(), retained);
        assert_eq!(text(&decomposed, profile).retained(), retained);
        assert_agreement(profile, &composed, &decomposed, true);
    }
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn tc186_t03_compatibility_profiles_agree_from_checked_source_to_runtime() {
    let row = selected_vector("T03");
    // Branch-gating FSpec input spelling: T03 selects the ligature and ff.
    let (ligature, letters) = row
        .inputs
        .split_once(" and ")
        .expect("T03 has two operands");
    let ligature = codepoint_sequence(ligature);
    assert!(letters.contains("`ff`"), "T03's second operand is ff");
    // Branch-gating FSpec expected spelling: compatibility profiles agree.
    assert!(
        row.expected.contains("equal under compatibility profiles"),
        "T03 expects compatibility equality"
    );
    assert_agreement(TextProfile::Nfkc, &ligature, "ff", true);
    assert_agreement(TextProfile::Nfkd, &ligature, "ff", true);
    assert_agreement(TextProfile::Nfc, &ligature, "ff", false);
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
#[test]
fn tc186_t05b_bare_text_type_refuses_at_source_recognition() {
    selected_vector("T05b");
    let source = "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function invalid using v(a: Text): Boolean pure { a = a }\n";
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir-669"),
        "bare-text.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 recognizes the source envelope");
    assert!(!parsed.is_admissible(), "bare Text has no required bounds");
    assert!(
        parsed
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code == fsl_foundation::Code::InvalidSyntax),
        "S1 must report invalid syntax: {:?}",
        parsed.diagnostics()
    );
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
#[test]
fn tc186_t06_invalid_utf8_refuses_at_both_reader_boundaries() {
    let row = selected_vector("T06");
    // Branch-gating FSpec prose split: T06 authors two invalid UTF-8 bytes.
    let bytes = row
        .inputs
        .split_once("bytes ")
        .and_then(|(_, tail)| tail.split_once(" presented"))
        .map(|(hex, _)| {
            hex.trim_matches('`')
                .split_whitespace()
                .map(|byte| u8::from_str_radix(byte, 16).expect("FSpec byte is hexadecimal"))
                .collect::<Vec<_>>()
        })
        .expect("T06 names reader bytes");
    assert_eq!(bytes.len(), 2, "T06 has two reader bytes");
    let source_refusal = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir-669"),
        "invalid-text.native",
        &bytes,
        fsl_cst::SyntaxLimits::default(),
    )
    .expect_err("S1 rejects invalid UTF-8 before source parsing");
    assert_eq!(source_refusal.code, fsl_foundation::Code::InvalidUtf8);
    let runtime_refusal = std::str::from_utf8(&bytes)
        .expect_err("runtime payload reader rejects invalid UTF-8 before text admission");
    assert_eq!(runtime_refusal.valid_up_to(), 0);
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
#[test]
fn tc186_t04_t05_text_bounds_admit_and_refuse() {
    let t04 = selected_vector("T04");
    let t05 = selected_vector("T05");
    // Branch-gating FSpec bound spellings: reject changed row inputs.
    assert!(t04.inputs.contains("Text[1,1;nfc]"));
    assert!(t05.inputs.contains("Text[0,0;nfc]"));
    let composed = codepoint_sequence(t04.inputs);
    assert_eq!(composed, "é");
    let composed_literal = source_literal(&composed);
    let qsl_nfc = checked_text_literal((1, 1), TextProfile::Nfc, &composed_literal)
        .expect("S4 and S6a admit one normalized scalar");
    assert_eq!(qsl_nfc.retained(), composed);
    let qsl_owner = support::request_owner::RequestOwner::new();
    assert_eq!(text_length(&qsl_nfc, &qsl_owner), 1);
    assert_checked_text_literal_refusal((1, 1), TextProfile::BinaryUtf8, &composed, 2);
    assert_eq!(
        checked_text_literal((0, 0), TextProfile::Nfc, "\"\"")
            .expect("S4 and S6a admit empty Text")
            .retained()
            .chars()
            .count(),
        0
    );
    assert_checked_text_literal_refusal((0, 0), TextProfile::Nfc, "a", 1);
    assert_eq!(
        checked_text_literal((1, 1), TextProfile::Nfc, "\"a\"")
            .expect("S4 and S6a admit exact-bound Text")
            .retained(),
        "a"
    );
    let request = support::request_owner::RequestOwner::new();
    let admitted = admit(&composed, (1, 1), TextProfile::Nfc, &request)
        .completed()
        .expect("one normalized scalar admits");
    assert_eq!(text_length(&admitted, &request), 1);
    assert!(matches!(
        admit(
            &composed,
            (1, 1),
            TextProfile::BinaryUtf8,
            &support::request_owner::RequestOwner::new()
        ),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::TextLengthOutOfDomain { .. }
        )))
    ));
    assert_eq!(
        admit(
            "",
            (0, 0),
            TextProfile::Nfc,
            &support::request_owner::RequestOwner::new()
        )
        .completed()
        .expect("empty text admits")
        .retained()
        .chars()
        .count(),
        0
    );
    assert!(matches!(
        admit(
            "a",
            (0, 0),
            TextProfile::Nfc,
            &support::request_owner::RequestOwner::new()
        ),
        Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::TextLengthOutOfDomain { .. }
        )))
    ));
    assert_eq!(
        admit(
            "a",
            (1, 1),
            TextProfile::Nfc,
            &support::request_owner::RequestOwner::new()
        )
        .completed()
        .expect("exact bound admits")
        .retained()
        .chars()
        .count(),
        1
    );
}

#[trace(
    "TC-097",
    "IT-017-SC-01",
    "IT-017-SC-02",
    "IT-017-SC-03",
    "IT-017-SC-04"
)]
#[test]
fn tc186_t06b_checked_text_values_agree_with_runtime_bytes() {
    let row = selected_vector("T06b");
    // Branch-gating FSpec source spellings: this row owns both source forms.
    assert!(row.inputs.contains("\\u00e9"));
    assert!(row.inputs.contains("binary-utf8"));
    let raw_spelling = "\"é\"";
    let escaped_spelling = "\"\\u00e9\"";
    let raw = checked_text_literal((2, 2), TextProfile::BinaryUtf8, raw_spelling)
        .expect("S4 and S6a admit raw source Text");
    let escaped = checked_text_literal((2, 2), TextProfile::BinaryUtf8, escaped_spelling)
        .expect("S4 and S6a admit escaped source Text");
    let request = support::request_owner::RequestOwner::new();
    let runtime = text_from_str(
        "é",
        &TextType::new(2, 2, TextProfile::BinaryUtf8).expect("valid bounds"),
        &request.bounds,
        &request.workspace,
    )
    .completed()
    .expect("runtime bytes admit");
    assert_eq!(
        raw.payload().provenance(),
        &TextProvenance::SourceLiteral(raw_spelling.into())
    );
    assert_eq!(
        escaped.payload().provenance(),
        &TextProvenance::SourceLiteral(escaped_spelling.into())
    );
    assert_ne!(raw.payload().provenance(), escaped.payload().provenance());
    assert_eq!(runtime.payload().provenance(), &TextProvenance::Runtime);
    for value in [&raw, &escaped, &runtime] {
        assert_eq!(value.retained().as_bytes(), [0xc3, 0xa9]);
    }
    for (pair, left, right) in [
        ("raw/escaped", &raw, &escaped),
        ("raw/runtime", &raw, &runtime),
        ("escaped/runtime", &escaped, &runtime),
    ] {
        let qsl = checked_compare_with_limits(
            ComparisonOperator::Equal,
            TextProfile::BinaryUtf8,
            (2, 2),
            left,
            right,
            limits(),
        );
        let request = support::request_owner::RequestOwner::new();
        let runtime_equal = compare_text(
            ComparisonOperator::Equal,
            left,
            right,
            &request.bounds,
            &request.workspace,
        )
        .expect("same binary Text profile");
        assert!(
            matches!(
                &qsl.outcome,
                FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
            ),
            "{pair} checked FSL equality: {qsl:?}"
        );
        assert_eq!(
            runtime_equal,
            Outcome::Completed(true),
            "{pair} RT equality"
        );
    }
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
#[test]
fn tc186_t10_distinct_text_profiles_refuse() {
    let row = selected_vector("T10");
    // Branch-gating FSpec profile spelling: this row selects binary UTF-8.
    assert!(row.inputs.contains("binary-utf8"));
    let source = "language \"ix:native\" edition \"1-draft\";\n\
         profile v = \"filament.value.complete/v1\";\n\
         function wrong using v(a: Text[0, 16; nfc], b: Text[0, 16; binary-utf8]): \
         Boolean pure { a = b }\n";
    let parsed = fsl_cst::parse(
        &fsl_cst::ParserContext::new(),
        fsl_foundation::SourceIdentity::new("agent-ix", "ir-669"),
        "mixed-profiles.native",
        source.as_bytes(),
        fsl_cst::SyntaxLimits::default(),
    )
    .expect("S1 parses mixed profiles");
    assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
    let unit = fsl_forms::build_unit(&parsed).expect("S2 builds mixed profiles");
    let request = support::request_owner::RequestOwner::new();
    let refusals = PackageDeclarations::assemble(
        parsed.source().reference().clone(),
        "ir-669".to_owned(),
        unit,
        SelectedModels::default(),
        Vec::new(),
        &request.bounds,
        &request.workspace,
    )
    .expect("S3 assembles mixed profiles")
    .check(
        filament_semantic_value::checking::CheckMode::Linked,
        CheckingLimits::default(),
        &fsl_eval::value::S6aRewardEvaluator,
    )
    .expect_err("S4 refuses distinct text profiles");
    assert!(
        refusals
            .iter()
            .any(|refusal| refusal.cause.code() == fsl_foundation::Code::IllTyped)
    );
    let left = text("é", TextProfile::Nfc);
    let right = text("é", TextProfile::BinaryUtf8);
    let request = support::request_owner::RequestOwner::new();
    assert_eq!(
        compare_text(
            ComparisonOperator::Equal,
            &left,
            &right,
            &request.bounds,
            &request.workspace
        ),
        Err(IllTyped {
            cause: IllTypedCause::DistinctTextProfiles
        })
    );
}

fn assert_order_agreement(id: &str, profile: TextProfile, left: &str, right: &str) {
    let left = text(left, profile);
    let right = text(right, profile);
    let qsl = checked_compare_with_limits(
        ComparisonOperator::Less,
        profile,
        (0, 16),
        &left,
        &right,
        limits(),
    );
    let request = support::request_owner::RequestOwner::new();
    let runtime = compare_text(
        ComparisonOperator::Less,
        &left,
        &right,
        &request.bounds,
        &request.workspace,
    )
    .expect("same-profile T12 operands type-check");
    assert!(
        matches!(
            &qsl.outcome,
            FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
        ),
        "{id} FSL order: {qsl:?}"
    );
    assert_eq!(runtime, Outcome::Completed(true), "{id} runtime order");
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn tc186_t12_scalar_and_unsigned_utf8_order_agree() {
    selected_vector("T12");
    assert_order_agreement("T12 scalar", TextProfile::UnicodeScalars, "a", "b");
    assert_order_agreement("T12 binary", TextProfile::BinaryUtf8, "\u{7f}", "\u{80}");
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn tc186_t11_nfc_normalization_and_bounded_comparison_agree() {
    selected_vector("T11");
    let (composed, decomposed) = t01_operands();
    let (left, right) = (
        text(&composed, TextProfile::Nfc),
        text(&decomposed, TextProfile::Nfc),
    );
    let qsl = checked_equal_with_limits(TextProfile::Nfc, &left, &right, limits());
    let request = support::request_owner::RequestOwner::new();
    let runtime = compare_text(
        ComparisonOperator::Equal,
        &left,
        &right,
        &request.bounds,
        &request.workspace,
    )
    .expect("same profile");
    assert!(matches!(
        qsl.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
    ));
    assert_eq!(runtime, Outcome::Completed(true));
    assert_occurrence_stop_agrees(TextProfile::Nfc, &left, &right);
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-02", "IT-017-SC-03")]
#[test]
fn tc186_t14_non_normalizing_comparison_and_size_stop_agree() {
    selected_vector("T14");
    let (composed, decomposed) = t01_operands();
    for profile in [TextProfile::UnicodeScalars, TextProfile::BinaryUtf8] {
        let (left, right) = (text(&composed, profile), text(&decomposed, profile));
        let qsl = checked_equal_with_limits(profile, &left, &right, limits());
        assert!(matches!(
            qsl.outcome,
            FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(false)))
        ));
        assert_occurrence_stop_agrees(profile, &left, &right);
    }
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
#[test]
fn tc186_t13_normalized_length_controls_admission() {
    let row = selected_vector("T13");
    // Branch-gating FSpec bound spelling: this row authors NFD refusal.
    assert!(row.inputs.contains("Text[1,1;nfd]"));
    let (composed, decomposed) = t01_operands();
    let decomposed_literal = source_literal(&decomposed);
    let composed_literal = source_literal(&composed);
    let qsl_nfc = checked_text_literal((1, 1), TextProfile::Nfc, &decomposed_literal)
        .expect("S4 and S6a normalize decomposed source to one scalar");
    assert_eq!(qsl_nfc.retained(), composed);
    assert_checked_text_literal_refusal((1, 1), TextProfile::Nfd, &decomposed, 2);
    assert_checked_text_literal_refusal((1, 1), TextProfile::UnicodeScalars, &decomposed, 2);
    let qsl_nfd = checked_text_literal((2, 2), TextProfile::Nfd, &composed_literal)
        .expect("S4 and S6a normalize composed source to two scalars");
    assert_eq!(qsl_nfd.retained(), decomposed);
    assert_eq!(
        admit(
            &decomposed,
            (1, 1),
            TextProfile::Nfc,
            &support::request_owner::RequestOwner::new()
        )
        .completed()
        .expect("NFC normalizes to one scalar")
        .retained()
        .chars()
        .count(),
        1
    );
    for profile in [TextProfile::Nfd, TextProfile::UnicodeScalars] {
        assert!(matches!(
            admit(
                &decomposed,
                (1, 1),
                profile,
                &support::request_owner::RequestOwner::new()
            ),
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                Refusal::TextLengthOutOfDomain { .. }
            )))
        ));
    }
    let nfd = admit(
        &composed,
        (2, 2),
        TextProfile::Nfd,
        &support::request_owner::RequestOwner::new(),
    )
    .completed()
    .expect("NFD normalizes to two scalars");
    let length_owner = support::request_owner::RequestOwner::new();
    assert_eq!(text_length(&nfd, &length_owner), 2);
    assert_eq!(nfd.retained(), decomposed);
}

#[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
#[test]
fn tc186_t16_admission_limit_precedence_is_exact() {
    let row = selected_vector("T16");
    // Branch-gating FSpec limit spelling: this row authors normalized denial.
    assert!(row.inputs.contains("normalized_scalars: 1"));
    let (composed, decomposed) = t01_operands();
    assert_checked_text_literal_refusal((1, 1), TextProfile::Nfd, &decomposed, 2);
    assert_checked_text_literal_refusal((1, 1), TextProfile::UnicodeScalars, &decomposed, 2);
    assert_checked_text_literal_refusal((1, 1), TextProfile::BinaryUtf8, &composed, 2);
    let cases = [
        (
            &decomposed,
            TextProfile::Nfd,
            ValueLimits {
                normalized_scalars: 1,
                ..limits()
            },
            LimitKind::NormalizedScalars,
        ),
        (
            &decomposed,
            TextProfile::UnicodeScalars,
            ValueLimits {
                text_scalars: 1,
                ..limits()
            },
            LimitKind::TextScalars,
        ),
        (
            &composed,
            TextProfile::BinaryUtf8,
            ValueLimits {
                text_input_bytes: 1,
                ..limits()
            },
            LimitKind::TextInputBytes,
        ),
    ];
    for (payload, profile, bound, expected) in cases {
        let request = owner(bound);
        assert!(
            matches!(
                admit(payload, (1, 1), profile, &request),
                Outcome::Stopped(filament_exact::Stop::ValueLimit { limit, .. }) if limit == expected
            ),
            "T16 {profile:?} should stop on {expected:?}"
        );
    }
    let precedence = owner(ValueLimits {
        text_input_bytes: 1,
        normalized_scalars: 0,
        ..limits()
    });
    assert!(
        matches!(
            admit(&composed, (1, 1), TextProfile::BinaryUtf8, &precedence),
            Outcome::Stopped(filament_exact::Stop::ValueLimit {
                limit: LimitKind::TextInputBytes,
                ..
            })
        ),
        "the earliest input-size bound owns the typed stop"
    );
}

mod enum_rows {
    use filament_eval::{CallFailure, FamilyOutcome};
    use filament_exact::{ComparisonOperator, IllTypedCause, Outcome, Value, ValueLimits};
    use filament_semantic_value::enumeration::{EnumValue, compare_enum};
    use filament_semantic_value::{
        checking::CheckingLimits,
        supplied_stop::{SuppliedCause, SuppliedLimit, SuppliedLimitKind},
    };
    use filament_specification::{TestCase, vectors_of};
    use fsl_eval::value::CheckedPackageEvaluation;
    use fsl_foundation::QualifiedName;
    use fsl_package::CheckedPackage;
    use fsl_semantics::check::{EnumBinding, PackageDeclarations};
    use fsl_semantics::model::intake::SelectedModels;
    use fsl_semantics::model::object_environment::ObjectEnvironment;
    use ix_trace_rs::trace;

    fn request() -> super::support::request_owner::RequestOwner {
        super::support::request_owner::RequestOwner::new()
    }

    fn selected_vector(id: &str) {
        // Branch-gating FSpec ID comparison: each enum row must be published exactly once.
        let rows: Vec<_> = vectors_of(TestCase::Tc186)
            .filter(|vector| vector.id == id)
            .collect();
        let [row] = rows.as_slice() else {
            panic!(
                "FSpec TC-186 must contain exactly one {id} row; found {}",
                rows.len()
            );
        };
        assert!(!row.inputs.is_empty(), "{id} has no authored inputs");
        assert!(!row.expected.is_empty(), "{id} has no authored expectation");
    }

    fn assemble_with_package(body: &str, package_name: &str) -> PackageDeclarations {
        let source = format!(
            "language \"ix:native\" edition \"1-draft\";\n\
             profile v = \"filament.value.complete/v1\";\n{body}\n"
        );
        let parsed = fsl_cst::parse(
            &fsl_cst::ParserContext::new(),
            fsl_foundation::SourceIdentity::new("agent-ix", "ir-669"),
            "enum.native",
            source.as_bytes(),
            fsl_cst::SyntaxLimits::default(),
        )
        .expect("S1 parses enum source");
        assert!(parsed.is_admissible(), "{:?}", parsed.diagnostics());
        let unit = fsl_forms::build_unit(&parsed).expect("S2 builds enum source");
        let owner = request();
        PackageDeclarations::assemble(
            parsed.source().reference().clone(),
            package_name.to_owned(),
            unit,
            SelectedModels::default(),
            Vec::new(),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("S3 assembles enum source")
    }

    fn assemble(body: &str) -> PackageDeclarations {
        assemble_with_package(body, "ir-669")
    }

    fn member<'a>(binding: &'a EnumBinding, case: &str) -> &'a EnumValue {
        binding
            .members
            .iter()
            .find(|value| value.case() == case)
            .unwrap_or_else(|| panic!("admitted {} lacks {case}", binding.name))
    }

    fn checked_true(body: &str) {
        let package = CheckedPackage::link(
            assemble(body)
                .check(
                    filament_semantic_value::checking::CheckMode::Linked,
                    CheckingLimits::default(),
                    &fsl_eval::value::S6aRewardEvaluator,
                )
                .expect("S4 checks enum comparison"),
        );
        let owner = request();
        let mut context = owner.eval_context();
        let evaluation = package
            .call(
                &QualifiedName::unqualified("compare", &owner.bounds, &owner.workspace)
                    .expect("compare is an identifier"),
                Vec::new(),
                &ObjectEnvironment::default(),
                &mut context,
            )
            .expect("S6a calls checked enum function");
        let FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true))) = evaluation.outcome
        else {
            panic!(
                "checked enum comparison did not complete true: {:?}",
                evaluation.outcome
            );
        };
        assert!(evaluation.losses.is_empty(), "enum comparison has no loss");
    }

    fn checked_ill_typed(body: &str) {
        let refusals = assemble(body)
            .check(
                filament_semantic_value::checking::CheckMode::Linked,
                CheckingLimits::default(),
                &fsl_eval::value::S6aRewardEvaluator,
            )
            .expect_err("S4 refuses an ill-typed enum comparison");
        assert!(
            refusals
                .iter()
                .any(|refusal| refusal.cause.code() == fsl_foundation::Code::IllTyped),
            "{refusals:?}"
        );
    }

    #[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
    #[test]
    pub(super) fn tc186_t07_cross_declaration_is_ill_typed_at_source_and_runtime() {
        selected_vector("T07");
        let body = "enum A { READY }\nenum B { READY }\n\
                    function compare using v(): Boolean pure { A::READY = B::READY }";
        let declarations = assemble(body);
        let [left, right] = declarations.enums.as_slice() else {
            panic!("T07 admits exactly two enum declarations");
        };
        assert_ne!(left.declaration.key(), right.declaration.key());
        let owner = request();
        let error = compare_enum(
            ComparisonOperator::Equal,
            member(left, "READY"),
            member(right, "READY"),
            &owner.bounds,
            &owner.workspace,
        )
        .expect_err("distinct admitted declarations cannot compare");
        assert_eq!(error.cause, IllTypedCause::DistinctEnumDeclarations);
        checked_ill_typed(body);
    }

    #[trace(
        "TC-097",
        "IT-017-SC-01",
        "IT-017-SC-02",
        "IT-017-SC-03",
        "IT-017-SC-04"
    )]
    #[test]
    pub(super) fn tc186_t08_ordered_members_agree_and_unordered_order_refuses() {
        selected_vector("T08");
        let ordered = "ordered enum A { READY, DONE }\n\
                       function compare using v(): Boolean pure { A::READY < A::DONE }";
        let declarations = assemble(ordered);
        let [binding] = declarations.enums.as_slice() else {
            panic!("T08 admits one enum declaration");
        };
        let owner = request();
        let result = compare_enum(
            ComparisonOperator::Less,
            member(binding, "READY"),
            member(binding, "DONE"),
            &owner.bounds,
            &owner.workspace,
        )
        .expect("same ordered declaration compares");
        assert_eq!(result, Outcome::Completed(true));
        checked_true(ordered);

        let unordered = "enum A { READY, DONE }\n\
                         function compare using v(): Boolean pure { A::READY < A::DONE }";
        let declarations = assemble(unordered);
        let [binding] = declarations.enums.as_slice() else {
            panic!("T08 admits one unordered declaration");
        };
        let owner = request();
        let error = compare_enum(
            ComparisonOperator::Less,
            member(binding, "READY"),
            member(binding, "DONE"),
            &owner.bounds,
            &owner.workspace,
        )
        .expect_err("unordered enum cannot be ordered");
        assert_eq!(error.cause, IllTypedCause::UnorderedEnumOrdering);
        checked_ill_typed(unordered);
    }

    #[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
    #[test]
    pub(super) fn tc186_t09_changed_declaration_has_distinct_identity() {
        selected_vector("T09");
        let old = assemble("ordered enum A { READY, DONE }");
        let changed_owner =
            assemble_with_package("ordered enum A { READY, DONE }", "ir-669-other-owner");
        let old = &old.enums[0];
        let changed = &changed_owner.enums[0];
        assert_ne!(old.declaration.key(), changed.declaration.key());
        let owner = request();
        let error = compare_enum(
            ComparisonOperator::Equal,
            member(old, "READY"),
            member(changed, "READY"),
            &owner.bounds,
            &owner.workspace,
        )
        .expect_err("a changed admitted declaration has a new identity");
        assert_eq!(error.cause, IllTypedCause::DistinctEnumDeclarations);

        for (difference, source) in [
            ("case set", "ordered enum A { READY, DONE, FAILED }"),
            ("case order", "ordered enum A { DONE, READY }"),
        ] {
            let changed = assemble(source);
            let changed = &changed.enums[0];
            assert_eq!(
                old.declaration.key(),
                changed.declaration.key(),
                "{difference}: owner and qualified name still key the declaration"
            );
            let owner = request();
            let error = compare_enum(
                ComparisonOperator::Equal,
                member(old, "READY"),
                member(changed, "READY"),
                &owner.bounds,
                &owner.workspace,
            )
            .expect_err("changed admitted enum content is a distinct declaration");
            assert_eq!(
                error.cause,
                IllTypedCause::DistinctEnumDeclarations,
                "{difference}"
            );
        }

        let same = assemble("ordered enum A { READY, DONE }");
        let owner = request();
        assert_eq!(
            compare_enum(
                ComparisonOperator::Equal,
                member(old, "READY"),
                member(&same.enums[0], "READY"),
                &owner.bounds,
                &owner.workspace,
            ),
            Ok(Outcome::Completed(true))
        );
        checked_ill_typed(
            "ordered enum A { READY, DONE }\nordered enum B { READY, CLOSED }\n\
             function compare using v(): Boolean pure { A::READY = B::READY }",
        );
    }

    #[trace("TC-097", "IT-017-SC-01", "IT-017-SC-04")]
    #[test]
    pub(super) fn tc186_t15_precedence_is_ill_typed_before_value_bounds() {
        selected_vector("T15");
        let declarations = assemble("enum A { DONE, READY }\nenum B { READY }");
        let [a, b] = declarations.enums.as_slice() else {
            panic!("T15 admits two declarations");
        };
        for (operator, left, right, cause) in [
            (
                ComparisonOperator::Less,
                member(a, "READY"),
                member(a, "DONE"),
                IllTypedCause::UnorderedEnumOrdering,
            ),
            (
                ComparisonOperator::Equal,
                member(a, "READY"),
                member(b, "READY"),
                IllTypedCause::DistinctEnumDeclarations,
            ),
        ] {
            let owner = super::support::request_owner::RequestOwner::with_limits(ValueLimits {
                value_occurrences: 0,
                ..super::support::request_owner::test_value_limits()
            });
            let error = compare_enum(operator, left, right, &owner.bounds, &owner.workspace)
                .expect_err("type refusal precedes the value bound");
            assert_eq!(error.cause, cause);
        }
        checked_ill_typed(
            "enum A { DONE, READY }\nfunction compare using v(): Boolean pure { A::READY < A::DONE }",
        );
        checked_ill_typed(
            "enum A { READY }\nenum B { READY }\n\
             function compare using v(): Boolean pure { A::READY = B::READY }",
        );
    }
}

#[ix_trace_rs::string_edge]
fn t_route(id: &str) -> fn() {
    // Branch-gating FSpec ID match: a new row must have a runnable route.
    match id {
        "T01" | "T02" => tc186_t01_t02_text_profiles_agree_from_checked_source_to_runtime,
        "T03" => tc186_t03_compatibility_profiles_agree_from_checked_source_to_runtime,
        "T04" | "T05" => tc186_t04_t05_text_bounds_admit_and_refuse,
        "T05b" => tc186_t05b_bare_text_type_refuses_at_source_recognition,
        "T06" => tc186_t06_invalid_utf8_refuses_at_both_reader_boundaries,
        "T06b" => tc186_t06b_checked_text_values_agree_with_runtime_bytes,
        "T07" => enum_rows::tc186_t07_cross_declaration_is_ill_typed_at_source_and_runtime,
        "T08" => enum_rows::tc186_t08_ordered_members_agree_and_unordered_order_refuses,
        "T09" => enum_rows::tc186_t09_changed_declaration_has_distinct_identity,
        "T10" => tc186_t10_distinct_text_profiles_refuse,
        "T11" => tc186_t11_nfc_normalization_and_bounded_comparison_agree,
        "T12" => tc186_t12_scalar_and_unsigned_utf8_order_agree,
        "T13" => tc186_t13_normalized_length_controls_admission,
        "T14" => tc186_t14_non_normalizing_comparison_and_size_stop_agree,
        "T15" => enum_rows::tc186_t15_precedence_is_ill_typed_before_value_bounds,
        "T16" => tc186_t16_admission_limit_precedence_is_exact,
        other => panic!("unrouted FSpec TC-186 T vector {other}"),
    }
}

#[trace("TC-097", "IT-017-SC-01")]
#[test]
fn tc186_every_published_t_row_has_a_runnable_route() {
    let mut seen = 0usize;
    for row in vectors_of(TestCase::Tc186) {
        seen += 1;
        t_route(row.id)();
    }
    assert!(seen > 0, "FSpec TC-186 offers no vectors");
}
