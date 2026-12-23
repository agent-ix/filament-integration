// SPDX-License-Identifier: AGPL-3.0-or-later
//! Original quantity source acquisition and public closed-body observations.

use std::collections::BTreeMap;

use filament_exact::NodeKey;
use filament_semantic_value::unit::UnitGraph;
use filament_specification::{TestCase, vectors_of};
use fsl_replay::spine::{self, CheckedUnit};
use fsl_semantics::check::PackageDeclarations;
use fsl_semantics::model::intake::SelectedModels;

use crate::support::request_owner::RequestOwner;

const UNITS: &str = "dimension Distance; unit m : Distance = rational(1, 1); unit cm : Distance = rational(1, 100) * m; dimension Duration; unit s : Duration = rational(1, 1);";

/// Borrow and bind the selected public vector facts.
pub fn bind(id: &str, inputs: &[&str], expected: &[&str]) {
    let mut rows = vectors_of(TestCase::Tc187).filter(|row| row.id == id);
    let row = rows.next().expect("public quantity vector");
    assert!(rows.next().is_none(), "unique vector {id}");
    for fact in inputs {
        assert!(row.inputs.contains(fact), "{id}: {}", row.inputs);
    }
    for fact in expected {
        assert!(row.expected.contains(fact), "{id}: {}", row.expected);
    }
}

/// Original parsed and checked source with its admitted nominal unit graph.
pub struct Original {
    /// Original checked package; never reconstructed from a test body.
    pub package: CheckedUnit,
    /// Unit graph admitted from the original source declarations.
    pub units: UnitGraph,
    /// Genuine declaration keys indexed by their original source names.
    pub keys: BTreeMap<String, NodeKey>,
}

/// Parse, assemble and check the complete original source.
pub fn original(functions: &str) -> Original {
    original_with("", functions)
}

/// Check original functions with additional original unit declarations.
pub fn original_with(extra: &str, functions: &str) -> Original {
    let (package, units, keys) = check(extra, functions);
    Original {
        package: package.expect("original quantity source checks"),
        units,
        keys,
    }
}

/// The checker's refusal of functions it must not admit, as its debug text.
#[allow(dead_code)]
pub fn refusal(functions: &str) -> String {
    match check("", functions).0 {
        Ok(_) => panic!("original quantity source must be refused"),
        Err(failure) => format!("{failure:?}"),
    }
}

#[allow(clippy::type_complexity)]
fn check(
    extra: &str,
    functions: &str,
) -> (
    Result<CheckedUnit, spine::FrontEndFailure>,
    UnitGraph,
    BTreeMap<String, NodeKey>,
) {
    let source = source_text(extra, functions);
    let owner = RequestOwner::new();
    let parsed = spine::parse(
        &spine::ParseRequest {
            source: &fsl_foundation::SourceIdentity::new("agent-ix", "quantity-operations"),
            path: "quantity-operations.native",
            bytes: source.as_bytes(),
        },
        fsl_cst::SyntaxLimits::default(),
        &owner.cancel,
    )
    .expect("original quantity source parses");
    let forms = parsed.value().unit().clone();
    let declarations = PackageDeclarations::assemble(
        parsed.value().source().reference().clone(),
        "agent-ix/quantity-operations".to_owned(),
        forms,
        SelectedModels::default(),
        Vec::new(),
        &owner.bounds,
        &owner.workspace,
    )
    .expect("original units assemble");
    let keys = declarations
        .nominal_spans
        .iter()
        .map(|(key, span)| (source[span.start..span.end].to_owned(), key.clone()))
        .collect();
    let units = declarations.units;
    let models = spine::select(
        parsed.value(),
        &fsl_model_intake::ModelPackageInput::default(),
        fsl_semantics::model::accounting::ModelNormalizationLimits::default(),
        &owner.bounds,
        &owner.workspace,
    );
    let package = spine::check(
        parsed.value(),
        spine::UnitCheckOptions::new(
            "agent-ix/quantity-operations".to_owned(),
            models.expect("original selections admit").value(),
            &spine::DependencyInput::default(),
            spine::SpineLimits::default(),
            &owner.bounds,
            &owner.workspace,
        ),
    )
    .map(|checked| checked.into_value());
    (package, units, keys)
}

/// Evaluate the original closed body or its actual left checked child.
pub fn evaluate(
    original: &Original,
    name: &str,
    equality_child: bool,
    owner: &RequestOwner,
) -> filament_eval::Evaluation {
    let graph = original.package.package().checker_record();
    let identity = graph
        .function_identity(name)
        .expect("original function identity");
    let function = graph
        .checked()
        .functions()
        .function_by_identity(&identity)
        .expect("original function");
    let node = if equality_child {
        let children = function.body().children();
        let [left, _] = children.as_slice() else {
            panic!("original equality has two children");
        };
        *left
    } else {
        function.body()
    };
    let mut context = owner.eval_context();
    fsl_eval::value::evaluate_closed_with_frame(
        original.package.package(),
        node,
        function.slots(),
        Vec::new(),
        function.formed_units(),
        &mut context,
    )
    .expect("original closed body evaluates")
}

pub(crate) fn source_text(extra: &str, functions: &str) -> String {
    format!(
        "language \"ix:native\" edition \"1-draft\";\nprofile v = \"filament.value.complete/v1\";\n{UNITS}\n{extra}\n{functions}"
    )
}
