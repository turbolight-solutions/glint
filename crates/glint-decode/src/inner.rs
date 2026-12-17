//! Constraints on values that hold other values: `WITH COMPONENTS`, `WITH COMPONENT` (X.680 51.8) and the set
//! arithmetic around them (X.680 50), judged against what the walk decoded.
//!
//! A constraint either holds, fails, or cannot be judged here (a value constraint on a record, a size, a component the
//! walk did not decode). Only a constraint that fails is reported: a union fails only when every alternative does, so a
//! value the decoder cannot judge is never rejected.

use glint_ir::{
    Bound, ComponentConstraint, Constraint, ElementSet, IrSet, Kind, PresenceConstraint, Type,
    Value,
};

use crate::finding::DecodeFinding;
use crate::value::Rendered;

/// How deep constraints may nest inside each other here, against reference cycles through contained subtypes.
const MAX_DEPTH: usize = 64;

/// What a decoded value holds, as far as the constraints of the value that holds it need to know.
#[derive(Debug, Clone)]
pub(crate) enum Shape {
    /// A `SEQUENCE` or `SET`: every component, present or not.
    Record(Vec<Part>),
    /// A `CHOICE`.
    Choice {
        alternatives: Vec<String>,
        chosen: String,
        value: Option<Box<Shape>>,
    },
    /// A `SEQUENCE OF` or `SET OF`: its elements.
    Collection(Vec<Option<Shape>>),
    /// A primitive value.
    Leaf(Rendered),
}

/// A component of a record.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub(crate) name: String,
    /// Marked `OPTIONAL`: the only components a full specification leaves out makes absent.
    pub(crate) optional: bool,
    pub(crate) present: bool,
    /// The value, when it was decoded.
    pub(crate) shape: Option<Shape>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    Holds,
    /// Why not.
    Fails(String),
    Unknown,
}

/// An `E407` for each constraint that is not extensible and that the value fails. Extensible constraints are not
/// checked, as elsewhere in the decoder.
pub(crate) fn violations(
    set: &IrSet,
    constraints: &[&Constraint],
    shape: &Shape,
) -> Vec<DecodeFinding> {
    constraints
        .iter()
        .filter(|c| !c.extensible)
        .filter_map(|c| match satisfies(set, &c.root, shape, 0) {
            Verdict::Fails(reason) => Some(DecodeFinding::new(
                "E407",
                format!("{reason} (constraint {})", c.text),
            )),
            Verdict::Holds | Verdict::Unknown => None,
        })
        .collect()
}

/// Whether `shape` is in the element set.
fn satisfies(set: &IrSet, es: &ElementSet, shape: &Shape, depth: usize) -> Verdict {
    if depth > MAX_DEPTH {
        return Verdict::Unknown;
    }
    let depth = depth.saturating_add(1);
    match es {
        ElementSet::All => Verdict::Holds,
        ElementSet::Union(items) => {
            let mut reasons = Vec::new();
            let mut unknown = false;
            for item in items {
                match satisfies(set, item, shape, depth) {
                    Verdict::Holds => return Verdict::Holds,
                    Verdict::Fails(reason) => reasons.push(reason),
                    Verdict::Unknown => unknown = true,
                }
            }
            match reasons.len() {
                _ if unknown => Verdict::Unknown,
                1 => Verdict::Fails(reasons.remove(0)),
                _ => {
                    let numbered: Vec<String> = reasons
                        .iter()
                        .enumerate()
                        .map(|(i, reason)| format!("({}) {reason}", i.saturating_add(1)))
                        .collect();
                    Verdict::Fails(format!("no alternative holds: {}", numbered.join("; ")))
                }
            }
        }
        ElementSet::Intersection(items) => {
            all(items.iter().map(|item| satisfies(set, item, shape, depth)))
        }
        ElementSet::Except(a, b) => match satisfies(set, a, shape, depth) {
            Verdict::Holds => match satisfies(set, b, shape, depth) {
                Verdict::Holds => Verdict::Fails("the value is in the set it EXCEPTs".to_owned()),
                Verdict::Fails(_) => Verdict::Holds,
                Verdict::Unknown => Verdict::Unknown,
            },
            other => other,
        },
        ElementSet::WithComponents { partial, items } => {
            with_components(set, *partial, items, shape, depth)
        }
        ElementSet::WithComponent(inner) => {
            let Shape::Collection(elements) = shape else {
                return Verdict::Unknown;
            };
            if inner.extensible {
                return Verdict::Holds;
            }
            all(elements
                .iter()
                .enumerate()
                .map(|(index, element)| match element {
                    Some(element) => match satisfies(set, &inner.root, element, depth) {
                        Verdict::Fails(reason) => {
                            Verdict::Fails(format!("element {index}: {reason}"))
                        }
                        other => other,
                    },
                    None => Verdict::Unknown,
                }))
        }
        ElementSet::ContainedSubtype(ty) => contained(set, ty, shape, depth),
        ElementSet::Value(value) => match shape {
            Shape::Leaf(rendered) => match equals(rendered, value) {
                Some(true) => Verdict::Holds,
                Some(false) => Verdict::Fails(format!(
                    "{} is not {}",
                    leaf_text(rendered),
                    value_text(value)
                )),
                None => Verdict::Unknown,
            },
            _ => Verdict::Unknown,
        },
        ElementSet::Range { lo, hi } => match shape {
            Shape::Leaf(rendered) => in_range(rendered, lo, hi),
            _ => Verdict::Unknown,
        },
        // Sizes, alphabets and tables have their own checks; the rest cannot be judged from a decode.
        ElementSet::Size(_)
        | ElementSet::From(_)
        | ElementSet::Pattern(_)
        | ElementSet::Contents { .. }
        | ElementSet::Table(_)
        | ElementSet::Settings(_)
        | ElementSet::UserDefined(_)
        | ElementSet::Opaque(_) => Verdict::Unknown,
    }
}

/// The conjunction: the first failure, else unknown if any part is.
fn all(verdicts: impl Iterator<Item = Verdict>) -> Verdict {
    let mut unknown = false;
    for verdict in verdicts {
        match verdict {
            Verdict::Fails(reason) => return Verdict::Fails(reason),
            Verdict::Unknown => unknown = true,
            Verdict::Holds => {}
        }
    }
    if unknown {
        Verdict::Unknown
    } else {
        Verdict::Holds
    }
}

/// `(T)`: the value satisfies the constraints of `T` and of the types it refers to (X.680 51.3).
fn contained(set: &IrSet, ty: &Type, shape: &Shape, depth: usize) -> Verdict {
    let mut verdicts = Vec::new();
    let mut current = ty;
    for _ in 0..=set.types.len().min(MAX_DEPTH) {
        for c in current.constraints.iter().filter(|c| !c.extensible) {
            verdicts.push(satisfies(set, &c.root, shape, depth));
        }
        match &current.kind {
            Kind::Reference { target } => match set.get(*target) {
                Some(def) => current = &def.ty,
                None => return Verdict::Unknown,
            },
            _ => break,
        }
    }
    all(verdicts.into_iter())
}

/// A presence or inner constraint on the components of a record, or the alternatives of a choice (X.680 51.8.5-51.8.10).
fn with_components(
    set: &IrSet,
    partial: bool,
    items: &[ComponentConstraint],
    shape: &Shape,
    depth: usize,
) -> Verdict {
    let mut unknown = false;
    match shape {
        Shape::Record(parts) => {
            for item in items {
                let Some(part) = parts.iter().find(|p| p.name == item.name) else {
                    unknown = true;
                    continue;
                };
                // an empty presence constraint on an OPTIONAL component of a full specification is PRESENT
                // (X.680 51.8.10.3 a)
                let presence = match item.presence {
                    None if !partial && part.optional => Some(PresenceConstraint::Present),
                    presence => presence,
                };
                match (presence, part.present) {
                    (Some(PresenceConstraint::Present), false) => {
                        return Verdict::Fails(format!(
                            "`{}` is absent, but must be PRESENT",
                            item.name
                        ));
                    }
                    (Some(PresenceConstraint::Absent), true) => {
                        return Verdict::Fails(format!(
                            "`{}` is present, but must be ABSENT",
                            item.name
                        ));
                    }
                    _ => {}
                }
                if part.present {
                    match component(set, item, part.shape.as_ref(), depth) {
                        Verdict::Fails(reason) => return Verdict::Fails(reason),
                        Verdict::Unknown => unknown = true,
                        Verdict::Holds => {}
                    }
                }
            }
            if !partial
                && let Some(part) = parts
                    .iter()
                    .find(|p| p.optional && p.present && !items.iter().any(|i| i.name == p.name))
            {
                // a full specification: an OPTIONAL component it does not list is absent (X.680 51.8.7, 51.8.10)
                return Verdict::Fails(format!(
                    "`{}` is present, but the full specification does not list it, so it must be absent",
                    part.name
                ));
            }
        }
        Shape::Choice {
            alternatives,
            chosen,
            value,
        } => {
            for item in items {
                if !alternatives.contains(&item.name) {
                    unknown = true;
                    continue;
                }
                let present = *chosen == item.name;
                match (item.presence, present) {
                    (Some(PresenceConstraint::Present), false) => {
                        return Verdict::Fails(format!(
                            "the alternative `{chosen}` is chosen, but `{}` must be PRESENT",
                            item.name
                        ));
                    }
                    (Some(PresenceConstraint::Absent), true) => {
                        return Verdict::Fails(format!(
                            "the alternative `{chosen}` is chosen, but must be ABSENT"
                        ));
                    }
                    _ => {}
                }
                if present {
                    match component(set, item, value.as_deref(), depth) {
                        Verdict::Fails(reason) => return Verdict::Fails(reason),
                        Verdict::Unknown => unknown = true,
                        Verdict::Holds => {}
                    }
                }
            }
            if !partial && !items.iter().any(|i| i.name == *chosen) {
                // a full specification: an alternative it does not list is absent (X.680 51.8.7, 51.8.10.2)
                return Verdict::Fails(format!(
                    "the alternative `{chosen}` is chosen, but the full specification does not list it, so it must be absent"
                ));
            }
        }
        Shape::Collection(_) | Shape::Leaf(_) => return Verdict::Unknown,
    }
    if unknown {
        Verdict::Unknown
    } else {
        Verdict::Holds
    }
}

/// The constraint an item puts on a present component's value.
fn component(
    set: &IrSet,
    item: &ComponentConstraint,
    value: Option<&Shape>,
    depth: usize,
) -> Verdict {
    let Some(constraint) = item.constraint.as_ref().filter(|c| !c.extensible) else {
        return Verdict::Holds;
    };
    let Some(value) = value else {
        return Verdict::Unknown;
    };
    match satisfies(set, &constraint.root, value, depth) {
        Verdict::Fails(reason) => Verdict::Fails(format!("`{}`: {reason}", item.name)),
        other => other,
    }
}

fn integer(rendered: &Rendered) -> Option<i128> {
    match rendered {
        Rendered::Integer { decimal, .. } | Rendered::Enumerated { decimal, .. } => {
            decimal.parse().ok()
        }
        _ => None,
    }
}

/// Whether a decoded value is the value; `None` when this cannot tell.
fn equals(rendered: &Rendered, value: &Value) -> Option<bool> {
    match (rendered, value) {
        (Rendered::Boolean { value: a }, Value::Boolean(b)) => Some(a == b),
        (Rendered::Null, Value::Null) => Some(true),
        (Rendered::Oid { dotted, .. }, Value::Oid(b)) => Some(dotted == b),
        (Rendered::Integer { .. } | Rendered::Enumerated { .. }, Value::Integer(b)) => {
            integer(rendered).map(|a| a == *b)
        }
        (
            Rendered::Integer { name, .. } | Rendered::Enumerated { name, .. },
            Value::Identifier(b),
        ) => {
            // a number with no name may still be the value an identifier names elsewhere
            name.as_ref().map(|a| a == b)
        }
        _ => None,
    }
}

fn in_range(rendered: &Rendered, lo: &Bound, hi: &Bound) -> Verdict {
    let Some(v) = integer(rendered) else {
        return Verdict::Unknown;
    };
    let bound = |b: &Bound| match b {
        Bound::Min | Bound::Max => Some(None),
        Bound::Inclusive(Value::Integer(n)) => Some(Some((*n, true))),
        Bound::Exclusive(Value::Integer(n)) => Some(Some((*n, false))),
        _ => None,
    };
    let (Some(l), Some(h)) = (bound(lo), bound(hi)) else {
        return Verdict::Unknown;
    };
    let above = l.is_none_or(|(n, inclusive)| if inclusive { v >= n } else { v > n });
    let below = h.is_none_or(|(n, inclusive)| if inclusive { v <= n } else { v < n });
    if above && below {
        Verdict::Holds
    } else {
        let end = |b: Option<(i128, bool)>, word: &str, lower: bool| match b {
            None => word.to_owned(),
            Some((n, true)) => n.to_string(),
            Some((n, false)) if lower => format!("{n}<"),
            Some((n, false)) => format!("<{n}"),
        };
        Verdict::Fails(format!(
            "{v} is outside {}..{}",
            end(l, "MIN", true),
            end(h, "MAX", false)
        ))
    }
}

fn leaf_text(rendered: &Rendered) -> String {
    match rendered {
        Rendered::Boolean { value } => if *value { "TRUE" } else { "FALSE" }.to_owned(),
        Rendered::Null => "NULL".to_owned(),
        Rendered::Oid { dotted, .. } => dotted.clone(),
        Rendered::Integer { decimal, name, .. } | Rendered::Enumerated { decimal, name } => {
            match name {
                Some(name) => format!("{name}({decimal})"),
                None => decimal.clone(),
            }
        }
        _ => "the value".to_owned(),
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Boolean(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        Value::Integer(n) => n.to_string(),
        Value::Null => "NULL".to_owned(),
        Value::Oid(dotted) => dotted.clone(),
        Value::Identifier(name) => name.clone(),
        other => format!("{other:?}"),
    }
}
