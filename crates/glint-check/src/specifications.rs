//! The ITU-T Recommendations on ASN.1 that a document uses, and those its reference lists name (W210, W211).

use std::fmt;
use std::ops::Range;
use std::sync::LazyLock;

use glint_extract::{ReferenceKind, ReferenceText, is_smi};
use glint_sema::{ModuleGraph, ModuleId, Notation, NotationUse, notation_uses};
use regex::Regex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Specification {
    X680,
    X681,
    X682,
    X683,
    X690,
    X691,
    X696,
}

impl fmt::Display for Specification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::X680 => "X.680",
            Self::X681 => "X.681",
            Self::X682 => "X.682",
            Self::X683 => "X.683",
            Self::X690 => "X.690",
            Self::X691 => "X.691",
            Self::X696 => "X.696",
        })
    }
}

impl Specification {
    const NOTATION: [Self; 4] = [Self::X680, Self::X681, Self::X682, Self::X683];

    /// The number of the ISO/IEC standard with the same text.
    pub fn iso_number(self) -> &'static str {
        match self {
            Self::X680 => "ISO/IEC 8824-1",
            Self::X681 => "ISO/IEC 8824-2",
            Self::X682 => "ISO/IEC 8824-3",
            Self::X683 => "ISO/IEC 8824-4",
            Self::X690 => "ISO/IEC 8825-1",
            Self::X691 => "ISO/IEC 8825-2",
            Self::X696 => "ISO/IEC 8825-7",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::X680 => "Abstract Syntax Notation One (ASN.1): Specification of basic notation",
            Self::X681 => "Abstract Syntax Notation One (ASN.1): Information object specification",
            Self::X682 => "Abstract Syntax Notation One (ASN.1): Constraint specification",
            Self::X683 => {
                "Abstract Syntax Notation One (ASN.1): Parameterization of ASN.1 specifications"
            }
            Self::X690 => {
                "ASN.1 encoding rules: Specification of Basic Encoding Rules (BER), Canonical Encoding Rules (CER) and Distinguished Encoding Rules (DER)"
            }
            Self::X691 => "ASN.1 encoding rules: Specification of Packed Encoding Rules (PER)",
            Self::X696 => "ASN.1 encoding rules: Specification of Octet Encoding Rules (OER)",
        }
    }

    /// Whether an informative reference will do. Documents name PER and OER in comparisons, and the text does not tell
    /// that from a use (RFC 4910).
    pub fn may_be_informative(self) -> bool {
        matches!(self, Self::X691 | Self::X696)
    }

    /// The specification of ITU-T number X.`number`. X.208 and X.209 (1988) are what X.680 and X.690 replaced: a
    /// document that references them has a reference for its notation and its encoding.
    fn of_itu_number(number: &str) -> Option<Self> {
        Some(match number {
            "680" | "208" => Self::X680,
            "681" => Self::X681,
            "682" => Self::X682,
            "683" => Self::X683,
            "690" | "209" => Self::X690,
            "691" => Self::X691,
            "696" => Self::X696,
            _ => return None,
        })
    }

    /// The specification of ISO/IEC `standard`-`part`. ISO/IEC 8824:1990 and 8825:1990, before the parts, are X.208 and
    /// X.209.
    fn of_iso_number(standard: &str, part: Option<&str>) -> Option<Self> {
        Some(match (standard, part) {
            ("8824", None | Some("1")) => Self::X680,
            ("8824", Some("2")) => Self::X681,
            ("8824", Some("3")) => Self::X682,
            ("8824", Some("4")) => Self::X683,
            ("8825", None | Some("1")) => Self::X690,
            ("8825", Some("2")) => Self::X691,
            ("8825", Some("7")) => Self::X696,
            _ => return None,
        })
    }
}

/// A specification named in a reference list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Citation {
    pub spec: Specification,
    pub kind: ReferenceKind,
    /// Where the number is, in the document.
    pub range: Range<usize>,
}

struct Patterns {
    itu: Regex,
    itu_range: Regex,
    iso_part: Regex,
    iso_whole: Regex,
    encoding_rules: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    Some(Patterns {
        // `X.680`, and `X680` in an anchor or in the name of an included file
        itu: Regex::new(r"(?i)\bX\.?(?<number>208|209|6[89]\d)(?:\b|_)").ok()?,
        // `X.680 - X.683`, `X.680 through X.683`
        itu_range: Regex::new(
            r"(?i)\bX\.?(?<first>68[0-3])\s*(?:-+|–|to|through)\s*(?:X\.?)?(?<last>68[0-3])\b",
        )
        .ok()?,
        iso_part: Regex::new(r"(?:^|\D)(?<number>(?<standard>882[45])-(?<part>\d+))\b").ok()?,
        // Without a part the number needs its publisher: RFC 8824 and RFC 8825 are other documents. In RFCXML the
        // two are attributes: `name="ISO/IEC" value="8824:1990"`.
        iso_whole: Regex::new(
            r"(?i)\b(?:ISO|IEC|International\s+Standard)(?:\W|value)*(?<number>(?<standard>882[45]))(?:[^-\d]|-\D|$)",
        )
        .ok()?,
        encoding_rules: Regex::new(
            r"\b(?:(?<x690>DER|BER|(?:Distinguished|Basic|Canonical)\s+Encoding\s+Rules)|(?<x691>UPER|Packed\s+Encoding\s+Rules)|(?<x696>C?OER|Octet\s+Encoding\s+Rules))\b",
        )
        .ok()?,
    })
});

/// The Recommendations that define the notation of `modules`, each with its first use. SMI modules are left out: SMI
/// has its own specifications.
pub(crate) fn notation(
    graph: &ModuleGraph<'_>,
    modules: &[ModuleId],
) -> Vec<(Specification, NotationUse)> {
    let mut found: Vec<(Specification, NotationUse)> = Vec::new();
    for &id in modules {
        let smi = graph
            .module(id)
            .is_none_or(|module| is_smi(&module.node.syntax().text().to_string()));
        if smi {
            continue;
        }
        for used in notation_uses(graph, id) {
            let spec = match used.notation {
                Notation::Basic => Specification::X680,
                Notation::InformationObjects => Specification::X681,
                Notation::Constraints => Specification::X682,
                Notation::Parameterization => Specification::X683,
            };
            if !found.iter().any(|(known, _)| *known == spec) {
                found.push((spec, used));
            }
        }
    }
    found
}

/// The encoding rules named in the parts `body` of `text`, each specification with its first mention. `PER`, `CER` and
/// `XER` alone are not taken: they are other things too often.
pub(crate) fn encoding_rules(
    text: &str,
    body: &[Range<usize>],
) -> Vec<(Specification, Range<usize>)> {
    let Some(patterns) = PATTERNS.as_ref() else {
        return Vec::new();
    };
    let mut found: Vec<(Specification, Range<usize>)> = Vec::new();
    for part in body {
        let Some(content) = text.get(part.clone()) else {
            continue;
        };
        for mention in patterns.encoding_rules.captures_iter(content) {
            let groups = [
                ("x690", Specification::X690),
                ("x691", Specification::X691),
                ("x696", Specification::X696),
            ];
            let Some((spec, words)) = groups
                .into_iter()
                .find_map(|(name, spec)| Some((spec, mention.name(name)?)))
            else {
                continue;
            };
            if !found.iter().any(|(known, _)| *known == spec) {
                found.push((spec, shifted(words.range(), part.start)));
            }
        }
    }
    found
}

/// The specifications that `references` name, by ITU-T or ISO/IEC number.
pub(crate) fn citations(text: &str, references: &[ReferenceText]) -> Vec<Citation> {
    let Some(patterns) = PATTERNS.as_ref() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for list in references {
        let Some(content) = text.get(list.range.clone()) else {
            continue;
        };
        let mut cite = |spec: Option<Specification>, range: Range<usize>| {
            if let Some(spec) = spec {
                found.push(Citation {
                    spec,
                    kind: list.kind,
                    range: shifted(range, list.range.start),
                });
            }
        };
        for name in patterns.itu.captures_iter(content) {
            if let (Some(whole), Some(number)) = (name.get(0), name.name("number")) {
                cite(
                    Specification::of_itu_number(number.as_str()),
                    whole.start()..number.end(),
                );
            }
        }
        for name in patterns.itu_range.captures_iter(content) {
            if let (Some(whole), Some(first), Some(last)) =
                (name.get(0), name.name("first"), name.name("last"))
            {
                let first = Specification::of_itu_number(first.as_str());
                let last = Specification::of_itu_number(last.as_str());
                for spec in Specification::NOTATION
                    .into_iter()
                    .skip_while(|spec| Some(*spec) != first)
                {
                    cite(Some(spec), whole.range());
                    if Some(spec) == last {
                        break;
                    }
                }
            }
        }
        for name in patterns
            .iso_part
            .captures_iter(content)
            .chain(patterns.iso_whole.captures_iter(content))
        {
            if let (Some(number), Some(standard)) = (name.name("number"), name.name("standard")) {
                cite(
                    Specification::of_iso_number(
                        standard.as_str(),
                        name.name("part").map(|part| part.as_str()),
                    ),
                    number.range(),
                );
            }
        }
    }
    found
}

fn shifted(range: Range<usize>, offset: usize) -> Range<usize> {
    range.start.saturating_add(offset)..range.end.saturating_add(offset)
}
