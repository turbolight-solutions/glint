//! An import closure as one file: a header of ASN.1 comments that says what it holds and what was rewritten, then every
//! module, dependencies first.

use crate::closure::{Closure, Role, Warning, written_sites};

/// Every module of `closure` in one file. `build` is the data build of the corpus it was resolved against.
pub fn combined_file(closure: &Closure, build: &str) -> String {
    let mut file = header(closure, build);
    for module in &closure.modules {
        file.push('\n');
        file.push_str(&module.text);
        file.push('\n');
    }
    file
}

/// Lines of `--` comments. What they quote (file names, text of documents) cannot end them.
#[derive(Default)]
struct Comments(String);

impl Comments {
    fn line(&mut self, text: &str) {
        self.0.push_str("--");
        if !text.is_empty() {
            self.0.push(' ');
            self.0.push_str(&comment_text(text));
        }
        self.0.push('\n');
    }

    /// A blank comment line, then `title`.
    fn section(&mut self, title: &str) {
        self.line("");
        self.line(title);
    }

    fn item(&mut self, text: &str) {
        self.line(&format!("  {text}"));
    }
}

/// `text` with nothing in it that ends a `--` comment, which another `--` or a line break does (X.680 12.6.3): the
/// hyphens of a pair are set apart, and a control character or a Unicode line break becomes a space.
fn comment_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '-' && out.ends_with('-') {
            out.push(' ');
        }
        out.push(if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
            ' '
        } else {
            c
        });
    }
    out
}

/// What fixes `warning`; nothing does a missing module, which has a notice of its own. The options are named without their `--`, which would end the comment.
fn remedy(warning: &Warning) -> Option<&'static str> {
    Some(match warning {
        Warning::Missing(_) => return None,
        Warning::ImportName(_) => "the rename option renames the import",
        Warning::Placeholder { .. } => "the renumber option gives it a number",
        Warning::PublishedPlaceholder { .. } => {
            "only a correction of the document, such as an RFC erratum, can number it; the renumber option numbers \
             drafts and input files only"
        }
        Warning::BuiltinString(_) => "the builtin-strings option comments it out",
    })
}

/// Asks the user to report a published module that the corpus lacks, in two lines that read as one sentence.
pub const REPORT_MISSING: [&str; 2] = [
    "If a missing module is published, please report its canonical URL (where its publisher hosts it) to the Glint",
    "maintainers or at https://github.com/turbolight-solutions/glint/issues/ so that it can be added.",
];

fn header(closure: &Closure, build: &str) -> String {
    let mut out = Comments::default();
    let missing: Vec<&Warning> = closure
        .warnings
        .iter()
        .filter(|w| matches!(w, Warning::Missing(_)))
        .collect();
    let left_as_written: Vec<String> = closure
        .warnings
        .iter()
        .filter_map(|warning| Some(format!("{warning} ({})", remedy(warning)?)))
        .collect();
    if !missing.is_empty() {
        out.line("INCOMPLETE: these modules are imported but were not found, so a compiler will probably reject the file:");
        for import in missing {
            out.item(&import.to_string());
        }
        for line in REPORT_MISSING {
            out.line(line);
        }
        out.line("");
    }
    let labels: Vec<&str> = closure
        .modules
        .iter()
        .filter(|m| m.role == Role::Input)
        .map(|m| m.source.as_str())
        .collect();
    out.line(&format!("Import closure of {}", labels.join(", ")));
    out.line(&format!(
        "glint {}, corpus data {build}",
        env!("CARGO_PKG_VERSION")
    ));
    out.section("Modules, dependencies first:");
    for module in &closure.modules {
        out.item(&format!(
            "{}  {}  {}",
            module.name,
            module.role.as_str(),
            module.source
        ));
    }
    if !closure.module_renames.is_empty() {
        out.section("Modules renamed, since the set needs two modules of their name:");
        for rename in &closure.module_renames {
            out.item(&format!(
                "{}: {} -> {}",
                rename.source, rename.from, rename.to
            ));
        }
    }
    if !closure.renames.is_empty() {
        out.section("Imports renamed to the module they resolve to:");
        for rename in &closure.renames {
            out.item(&format!(
                "{}: {} -> {}",
                rename.importer, rename.from, rename.to
            ));
        }
    }
    if !closure.builtin_definitions.is_empty() {
        builtin_strings(&mut out, closure);
    }
    if !closure.arcs.is_empty() {
        out.section("Object identifier arcs that had no number:");
        for fill in &closure.arcs {
            out.item(&format!(
                "{}: {}, {}, in {}",
                fill.key,
                fill.arc,
                fill.origin,
                written_sites(&fill.sites)
            ));
        }
    }
    if !left_as_written.is_empty() {
        out.section("Left as written, though a compiler may reject it:");
        for warning in &left_as_written {
            out.item(warning);
        }
    }
    if !closure.cycles.is_empty() {
        out.section("Import cycles (order approximate):");
        for cycle in &closure.cycles {
            out.item(&cycle.join(" -> "));
        }
    }
    out.0
}

fn builtin_strings(out: &mut Comments, closure: &Closure) {
    out.section("Definitions of built-in types commented out (/* */ in the module text):");
    for line in [
        "These modules are written in 1988 ASN.1 (X.208), which has no UniversalString, BMPString or",
        "UTF8String, so they define them with the universal tag a later edition gave the type, e.g.",
        "UniversalString ::= [UNIVERSAL 28] IMPLICIT OCTET STRING. In current ASN.1 these are built-in",
        "types: their names are reserved words (X.680 12.38) that no type reference may be (12.2.2), and",
        "no module may assign universal tags (31.2.5), so a compiler rejects the definition. The built-in",
        "type is encoded alike. Only a definition with exactly the type's own tag is commented out, as",
        "RFC 5280's PKIX1Implicit88 says to do \"if 'new' types are supported\"; imports of it are too.",
    ] {
        out.item(line);
    }
    for definition in &closure.builtin_definitions {
        out.item(&format!("{}: {}", definition.module, definition.name));
    }
    for import in &closure.builtin_imports {
        out.item(&format!(
            "{}: import of {} from {}",
            import.importer, import.name, import.from
        ));
    }
}
