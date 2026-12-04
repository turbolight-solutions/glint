//! The content of actual parameters (X.683 9.5-9.6).
//!
//! The parser keeps an actual parameter as raw tokens, since whether `{ a b }` is a value, a value set, an object or
//! an object set depends on the dummy reference it stands for. Once the callee is known, each actual is read as what
//! its dummy makes it and checked like the same construct written anywhere else: the references it uses (X.680
//! 14.4-14.7), its value against the governor (X.683 8.12), its objects against the class (X.681 11, 12).

use glint_syntax::{PrefixKind, SyntaxKind, SyntaxNode, TextRange};

use super::Ctx;
use super::references::check_reference;
use crate::graph::ModuleId;
use crate::model::Symbol;
use crate::sem::toks::{flatten, inner};
use crate::sem::{ClassRes, Dummy, SymRef, dummies_of, range_of};
use crate::view::{child, defined_type_ref, is_type_node, type_child};

/// Words that read as an upper-case name but are values (X.680 12.38, as in `T { TRUE }`).
const VALUE_WORDS: &[&str] = &[
    "TRUE",
    "FALSE",
    "NULL",
    "MIN",
    "MAX",
    "PLUS-INFINITY",
    "MINUS-INFINITY",
    "NOT-A-NUMBER",
];

/// What an actual parameter stands for, decided by its dummy (X.683 8.3).
enum Role {
    TypeOrClass,
    Value {
        governor: SyntaxNode,
        module: ModuleId,
    },
    ValueSet {
        governor: SyntaxNode,
        module: ModuleId,
    },
    Object(SymRef),
    ObjectSet(SymRef),
    /// The governor is not available, so the actual cannot be read.
    Unknown,
}

/// Checks the actual parameter `params[index]`, given to `target` from inside `caller`.
pub(super) fn check_actual(
    ctx: &mut Ctx<'_, '_, '_>,
    caller: &Symbol,
    target: SymRef,
    dummies: &[Dummy],
    params: &[SyntaxNode],
    index: usize,
) {
    let (Some(param), Some(dummy)) = (params.get(index), dummies.get(index)) else {
        return;
    };
    let toks = flatten(param);
    // a dummy of the caller passed on: what it stands for is checked where the caller is used
    if let [only] = toks.as_slice()
        && caller.parameters.iter().any(|p| p == &only.text)
    {
        return;
    }
    match role(ctx, caller, target, dummies, params, dummy) {
        Role::TypeOrClass => check_type_or_class(ctx, caller, param),
        Role::Value { governor, module } => {
            check_value_actual(ctx, caller, param, module, &governor)
        }
        Role::ValueSet { governor, module } => {
            check_value_set_actual(ctx, caller, param, module, &governor);
        }
        Role::Object(class) => check_object_actual(ctx, caller, param, class, true),
        Role::ObjectSet(class) => check_object_actual(ctx, caller, param, class, false),
        Role::Unknown => check_unknown_actual(ctx, caller, param),
    }
}

fn role(
    ctx: &Ctx<'_, '_, '_>,
    caller: &Symbol,
    target: SymRef,
    dummies: &[Dummy],
    params: &[SyntaxNode],
    dummy: &Dummy,
) -> Role {
    let lower = dummy.name.chars().next().is_some_and(char::is_lowercase);
    // X.683 8.3 DummyGovernor: the governor is whatever the governing dummy's actual parameter is
    let governing = dummy
        .governor_name
        .as_ref()
        .and_then(|name| dummies.iter().position(|d| &d.name == name))
        .or_else(|| {
            let reference = defined_type_ref(dummy.governor.as_ref()?)?;
            if reference.module.is_some() {
                return None;
            }
            dummies.iter().position(|d| d.name == reference.name)
        });
    let (governor, module) = if let Some(at) = governing {
        let Some(param) = params.get(at) else {
            return Role::Unknown;
        };
        let Some(ty) = reparse(ctx, param, PrefixKind::Type) else {
            return Role::Unknown;
        };
        if let Some(reference) = defined_type_ref(&ty)
            && reference.module.is_none()
            && caller.parameters.iter().any(|p| p == &reference.name)
        {
            return Role::Unknown;
        }
        (ty, ctx.module)
    } else if let Some(governor) = &dummy.governor {
        (governor.clone(), target.module)
    } else if dummy.governor_name.is_some() {
        return Role::Unknown;
    } else {
        return Role::TypeOrClass;
    };
    match ctx.sem.class_of(module, &governor) {
        ClassRes::Class(class) if lower => Role::Object(class),
        ClassRes::Class(class) => Role::ObjectSet(class),
        ClassRes::NotClass if lower => Role::Value { governor, module },
        ClassRes::NotClass => Role::ValueSet { governor, module },
        ClassRes::Unknown => Role::Unknown,
    }
}

/// Parses the actual parameter `param` as `kind`; `None` unless the whole of it reads as one.
fn reparse(ctx: &Ctx<'_, '_, '_>, param: &SyntaxNode, kind: PrefixKind) -> Option<SyntaxNode> {
    reparse_range(ctx, range_of(param), kind)
}

fn reparse_range(ctx: &Ctx<'_, '_, '_>, range: TextRange, kind: PrefixKind) -> Option<SyntaxNode> {
    if range.is_empty() {
        return None;
    }
    let parsed = glint_syntax::parse_prefix(
        ctx.sem.source_text(ctx.module),
        usize::from(range.start()),
        usize::from(range.end()),
        kind,
        ctx.sem.parse_options(ctx.module),
    );
    if !parsed.ok || parsed.end != range.end() {
        return None;
    }
    parsed.parse.syntax().children().find(|n| match kind {
        PrefixKind::Type => is_type_node(n.kind()),
        PrefixKind::Value => n.kind() == SyntaxKind::Value,
        PrefixKind::ElementSet => n.kind() == SyntaxKind::Constraint,
    })
}

fn check_type_or_class(ctx: &mut Ctx<'_, '_, '_>, caller: &Symbol, param: &SyntaxNode) {
    let Some(ty) = reparse(ctx, param, PrefixKind::Type) else {
        return;
    };
    // a lone name may be a class as well as a type (X.683 9.5 DefinedObjectClass)
    if child(&ty, SyntaxKind::ActualParameterList).is_none()
        && let Some(reference) = defined_type_ref(&ty)
    {
        check_reference(
            ctx,
            caller,
            reference.module.as_deref(),
            &reference.name,
            reference.range,
            "type or class",
        );
        return;
    }
    check_type_fragment(ctx, caller, &ty);
}

/// Checks a type that was parsed apart from its assignment (an actual parameter, a type setting of an object): its
/// references, the actual parameters it gives, its DEFAULT values and its constraints.
pub(super) fn check_type_fragment(ctx: &mut Ctx<'_, '_, '_>, symbol: &Symbol, root: &SyntaxNode) {
    super::references::check_fragment(ctx, symbol, root);
    for node in std::iter::once(root.clone()).chain(root.descendants()) {
        if inside_raw(&node) {
            continue;
        }
        match node.kind() {
            SyntaxKind::DefinedType => {
                let passed_on = defined_type_ref(&node).is_some_and(|r| {
                    r.module.is_none() && symbol.parameters.iter().any(|p| p == &r.name)
                });
                if !passed_on {
                    super::x683::check_type_use(ctx, symbol, &node);
                }
            }
            SyntaxKind::Value => super::x683::check_value_use(ctx, symbol, &node),
            SyntaxKind::ComponentType => super::values::check_default(ctx, symbol, &node),
            SyntaxKind::ConstrainedType => {
                if let (Some(inner_type), Some(constraint)) =
                    (type_child(&node), child(&node, SyntaxKind::Constraint))
                {
                    super::constraints::check_constraint(
                        ctx,
                        symbol,
                        ctx.module,
                        &inner_type,
                        &constraint,
                    );
                }
                super::x682::check_constrained(ctx, symbol, &node, false);
            }
            _ => {}
        }
    }
}

/// Whether `node` lies in raw tokens (an actual parameter list or a brace group) that a later step reads.
fn inside_raw(node: &SyntaxNode) -> bool {
    node.ancestors().skip(1).any(|a| {
        matches!(
            a.kind(),
            SyntaxKind::ActualParameter | SyntaxKind::BraceGroup
        )
    })
}

// X.683 8.12: an actual value must suit the governor of its dummy
fn check_value_actual(
    ctx: &mut Ctx<'_, '_, '_>,
    caller: &Symbol,
    param: &SyntaxNode,
    module: ModuleId,
    governor: &SyntaxNode,
) {
    let Some(value) = reparse(ctx, param, PrefixKind::Value) else {
        return;
    };
    let before = ctx.findings.len();
    super::values::check_value_in(
        ctx,
        caller,
        module,
        governor,
        &super::values::elems_of(&value),
        false,
    );
    for finding in ctx.findings.iter_mut().skip(before) {
        if finding.code == "E131" {
            finding.code = "E167";
        }
    }
    for node in std::iter::once(value.clone()).chain(value.descendants()) {
        if node.kind() == SyntaxKind::Value && !inside_raw(&node) {
            super::x683::check_value_use(ctx, caller, &node);
        }
    }
}

// X.683 8.12, X.680 16.7: a value set is `{ ElementSetSpecs }` of values of the governor
fn check_value_set_actual(
    ctx: &mut Ctx<'_, '_, '_>,
    caller: &Symbol,
    param: &SyntaxNode,
    module: ModuleId,
    governor: &SyntaxNode,
) {
    let Some(group) = whole_brace_group(param) else {
        return;
    };
    let before = ctx.findings.len();
    super::constraints::check_value_set(ctx, caller, module, governor, &group);
    for finding in ctx.findings.iter_mut().skip(before) {
        if finding.code == "E131" {
            finding.code = "E167";
        }
    }
}

/// The brace group that is the whole of `param`, as in `{ a | b }`.
fn whole_brace_group(param: &SyntaxNode) -> Option<SyntaxNode> {
    let mut significant = param.children_with_tokens().filter(|e| match e.as_token() {
        Some(t) => !t.kind().is_trivia(),
        None => true,
    });
    let only = significant.next()?.into_node()?;
    if significant.next().is_some() || only.kind() != SyntaxKind::BraceGroup {
        return None;
    }
    Some(only)
}

// X.681 11.3, 12.10: an object or object set of the class that governs the dummy
fn check_object_actual(
    ctx: &mut Ctx<'_, '_, '_>,
    caller: &Symbol,
    param: &SyntaxNode,
    class: SymRef,
    object: bool,
) {
    let Some(info) = ctx.sem.class_info(class) else {
        return;
    };
    if let Some(group) = whole_brace_group(param) {
        if object {
            super::x681::check_object_body(ctx, caller, &info, &inner(&group), range_of(&group));
        } else {
            super::x681::check_object_set_body(ctx, caller, &info, &group, true);
        }
        return;
    }
    // a reference, `name`, `Module.name` or `name.&field...`; a parameterized one is left to its own use
    let toks = flatten(param);
    let simple = toks.iter().all(|t| {
        matches!(
            t.kind,
            SyntaxKind::UpperName
                | SyntaxKind::LowerName
                | SyntaxKind::Dot
                | SyntaxKind::FieldUpper
                | SyntaxKind::FieldLower
        )
    });
    if simple && toks.first().is_some_and(|t| t.kind.is_name()) {
        let scope = dummies_of(&caller.node);
        super::x681::check_named_object(ctx, caller, &scope, &info, &toks, object);
    }
}

/// With the governor unavailable, only a lone type or class name can be told for what it is.
fn check_unknown_actual(ctx: &mut Ctx<'_, '_, '_>, caller: &Symbol, param: &SyntaxNode) {
    let toks = flatten(param);
    let (qualifier, name) = match toks.as_slice() {
        [name] => (None, name),
        [module, dot, name] if dot.kind == SyntaxKind::Dot => (Some(module.text.as_str()), name),
        _ => return,
    };
    if name.kind != SyntaxKind::UpperName || VALUE_WORDS.contains(&name.text.as_str()) {
        return;
    }
    check_reference(
        ctx,
        caller,
        qualifier,
        &name.text,
        name.range,
        "type or class",
    );
}
