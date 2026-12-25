//! Finds the reference lists of a document, and tells them from the rest of its text.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use quick_xml::Reader;
use quick_xml::events::Event;
use regex::Regex;

use crate::Format;
use crate::lines::split_lines;
use crate::text::{headings, page_line};
use crate::xml::{attribute, decode_entities, local_name, position};

/// Which list a reference is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceKind {
    Normative,
    Informative,
    /// A list that does not say, as RFCs had before they split their references in two.
    Unspecified,
}

/// Text of a reference list, or a citation that puts its target in one (`{{!X680}}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceText {
    pub kind: ReferenceKind,
    /// Byte range in the document.
    pub range: Range<usize>,
}

/// The text of a document, divided into its reference lists and the rest. Page furniture and XML comments are in
/// neither.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentText {
    /// Empty when the document has no reference list.
    pub references: Vec<ReferenceText>,
    /// Byte ranges in the document.
    pub body: Vec<Range<usize>>,
}

impl DocumentText {
    fn push_reference(&mut self, kind: ReferenceKind, range: Range<usize>) {
        match self.references.last_mut() {
            Some(last) if last.kind == kind && last.range.end == range.start => {
                last.range.end = range.end;
            }
            _ => self.references.push(ReferenceText { kind, range }),
        }
    }

    fn push_body(&mut self, range: Range<usize>) {
        match self.body.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => self.body.push(range),
        }
    }
}

struct Patterns {
    title: Regex,
    kramdown_citation: Regex,
    mmark_citation: Regex,
    element_start: Regex,
    element_anchor: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    Some(Patterns {
        title: Regex::new(
            r"(?i)^(?:(?<informative>non-normative|informative|informational)|(?<normative>normative))?\s*(?:references?|bibliography)$",
        )
        .ok()?,
        kramdown_citation: Regex::new(r"\{\{(?<mark>[!?])(?<target>[^{}]+)\}\}").ok()?,
        mmark_citation: Regex::new(r"[\[;]\s*@(?<mark>[!?]?)(?<target>[A-Za-z0-9][^\s;,\]]*)").ok()?,
        element_start: Regex::new(r"<reference(?:\s|$)").ok()?,
        element_anchor: Regex::new(r#"<reference\s[^>]*?\banchor\s*=\s*["'](?<anchor>[^"']+)"#).ok()?,
    })
});

/// The kind of the reference list titled `title`; `None` when it is not the title of one (`MIB References`).
fn list_kind(title: &str) -> Option<ReferenceKind> {
    let found = PATTERNS.as_ref()?.title.captures(title.trim())?;
    Some(if found.name("informative").is_some() {
        ReferenceKind::Informative
    } else if found.name("normative").is_some() {
        ReferenceKind::Normative
    } else {
        ReferenceKind::Unspecified
    })
}

/// Divides `source`, read as `format`, into its reference lists and the rest. A bare ASN.1 file is all body.
pub fn document_text(source: &str, format: Format) -> DocumentText {
    let mut out = DocumentText::default();
    match format {
        Format::Xml => read_xml(source, &mut out),
        Format::Markdown => read_markdown(source, &mut out),
        Format::Text => read_text(source, &mut out),
        Format::Bare => out.push_body(0..source.len()),
    }
    out
}

/// An open `<references>` element. Its title may follow its start tag, so its text waits until it closes.
#[derive(Default)]
struct OpenList {
    title: String,
    parts: Vec<Range<usize>>,
}

/// Closes the innermost list of `open`. A list whose title does not say its kind is of the kind of the list around it.
fn close_list(open: &mut Vec<OpenList>, out: &mut DocumentText) {
    let kind = open
        .iter()
        .rev()
        .filter_map(|list| list_kind(&list.title))
        .find(|kind| *kind != ReferenceKind::Unspecified)
        .unwrap_or(ReferenceKind::Unspecified);
    if let Some(list) = open.pop() {
        for part in list.parts {
            out.push_reference(kind, part);
        }
    }
}

/// `<references>` elements. An entry may be written out (`<reference>`) or included by a name that says what it is
/// (`<xi:include href="...reference.CCITT.X680.2002.xml"/>`, `<?rfc include="..."?>`, `&X680;`), so the markup counts
/// as text of the list; in the body only character data does.
fn read_xml(source: &str, out: &mut DocumentText) {
    let mut reader = Reader::from_str(source);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.allow_dangling_amp = true;

    let mut open: Vec<OpenList> = Vec::new();
    let mut parent: Option<String> = None;
    let mut in_list_name = false;
    loop {
        let before = position(&reader);
        let Ok(event) = reader.read_event() else {
            break;
        };
        let range = before..position(&reader);
        match &event {
            Event::Eof => break,
            Event::Comment(_) => continue,
            Event::Start(start) => {
                let name = local_name(start);
                if name == "references" {
                    open.push(OpenList {
                        title: attribute(start, "title").unwrap_or_default(),
                        parts: Vec::new(),
                    });
                }
                in_list_name = name == "name" && parent.as_deref() == Some("references");
                if in_list_name && let Some(list) = open.last_mut() {
                    // `<name>` replaces a `title` attribute
                    list.title.clear();
                }
                parent = Some(name);
            }
            Event::End(end) => {
                in_list_name = false;
                parent = None;
                if end.local_name().as_ref() == "references" {
                    close_list(&mut open, out);
                    continue;
                }
            }
            Event::Text(text) if in_list_name => {
                if let Some(list) = open.last_mut() {
                    list.title.push_str(&decode_entities(text));
                }
            }
            _ => {}
        }
        match open.last_mut() {
            Some(list) => list.parts.push(range),
            None if matches!(event, Event::Text(_) | Event::CData(_)) => out.push_body(range),
            None => {}
        }
    }
    while !open.is_empty() {
        close_list(&mut open, out);
    }
}

/// Sections titled `References`, `Normative References` and the like, up to the next heading, numbered or not. A
/// subsection titled otherwise (`7.1. IETF References` of `7. References`) is of the kind of its section.
fn read_text(source: &str, out: &mut DocumentText) {
    let lines = split_lines(source);
    let sections: HashMap<usize, (String, String)> = headings(source, &lines)
        .into_iter()
        .map(|(line, section, title)| (line, (section.number, title)))
        .collect();
    let mut list = None;
    let mut list_prefix: Option<String> = None;
    for (index, line) in lines.iter().enumerate() {
        let content = line.content(source);
        if page_line(content).is_some() {
            continue;
        }
        if let Some((number, title)) = sections.get(&index) {
            let own = list_kind(title);
            let continues = list_prefix
                .as_ref()
                .is_some_and(|prefix| number.starts_with(prefix));
            if own.is_some() || !continues {
                list = own;
            }
            if !continues {
                list_prefix = own.map(|_| format!("{number}."));
            }
        } else if content.starts_with(|c: char| c.is_ascii_uppercase()) {
            list = list_kind(content);
            list_prefix = None;
        }
        match list {
            Some(kind) => out.push_reference(kind, line.start..line.end),
            None => out.push_body(line.start..line.end),
        }
    }
}

/// The `normative:` and `informative:` keys of a kramdown-rfc header, the citations that say which list their target
/// goes in (`{{!X680}}`, mmark's `[@!X680]`; mmark's plain `[@X680]` is informative), and the `<reference>` elements
/// mmark takes, whose list only their citations tell.
fn read_markdown(source: &str, out: &mut DocumentText) {
    let Some(patterns) = PATTERNS.as_ref() else {
        return;
    };
    let mut in_header = source.trim_start_matches('\u{FEFF}').starts_with("---");
    let mut list = None;
    let mut cited = HashMap::new();
    let mut elements = Vec::new();
    let mut open_element: Option<usize> = None;
    for (index, line) in split_lines(source).iter().enumerate() {
        let content = line.content(source);
        let range = line.start..line.end;
        if in_header {
            if index > 0 && content.starts_with("---") {
                in_header = false;
                continue;
            }
            if content.trim_start().starts_with('#') {
                continue;
            }
            if content.starts_with(|c: char| c.is_ascii_alphabetic()) {
                list = match content.split(':').next() {
                    Some("normative") => Some(ReferenceKind::Normative),
                    Some("informative") => Some(ReferenceKind::Informative),
                    _ => None,
                };
            }
            if let Some(kind) = list {
                out.push_reference(kind, range);
            }
            continue;
        }
        if open_element.is_none() && patterns.element_start.is_match(content) {
            open_element = Some(line.start);
        }
        if let Some(start) = open_element {
            if content.contains("</reference>") {
                elements.push(start..line.end);
                open_element = None;
            }
            continue;
        }
        push_citations(patterns, content, line.start, &mut cited, out);
        out.push_body(range);
    }
    elements.extend(open_element.map(|start| start..source.len()));
    for element in elements {
        let kind = source
            .get(element.clone())
            .and_then(|text| patterns.element_anchor.captures(text))
            .and_then(|found| cited.get(found.name("anchor")?.as_str()).copied());
        out.push_reference(kind.unwrap_or(ReferenceKind::Unspecified), element);
    }
}

/// The citations in the line `content` that say a list. `cited` gets the list of each target: one normative citation is
/// enough to make it normative.
fn push_citations<'a>(
    patterns: &Patterns,
    content: &'a str,
    offset: usize,
    cited: &mut HashMap<&'a str, ReferenceKind>,
    out: &mut DocumentText,
) {
    for pattern in [&patterns.kramdown_citation, &patterns.mmark_citation] {
        for found in pattern.captures_iter(content) {
            let kind = match found.name("mark").map(|mark| mark.as_str()) {
                Some("!") => ReferenceKind::Normative,
                _ => ReferenceKind::Informative,
            };
            if let (Some(whole), Some(target)) = (found.get(0), found.name("target")) {
                let listed = cited.entry(target.as_str()).or_insert(kind);
                if kind == ReferenceKind::Normative {
                    *listed = kind;
                }
                out.push_reference(
                    kind,
                    offset.saturating_add(whole.start())..offset.saturating_add(whole.end()),
                );
            }
        }
    }
}
