#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

//! The decoder against corpus modules (Codegen and Decoder Design, Milestones: 2): a certificate decoded with the
//! RFC 5912 modules goes through the `ExtensionSet` table; decoded with the RFC 5280 modules, through the OID hint
//! table built from RFC 5912's object sets, marked heuristic.

use std::path::Path;

use glint_check::{CorpusOracle, lower_user_type};
use glint_corpus::{
    Corpus, CorpusData, Exports, ModuleRecord, ModuleSource, OidHint, ParseStatus, SourceKind,
    SyntaxEra,
};
use glint_decode::{Decoded, NoOracle, SchemaState, Tlv, decode, render_text, sniff};
use glint_ir::IrSet;
use glint_sema::{DraftSource, Options, analyze};
use glint_syntax::{ParseOptions, parse_source_with};

const RFC5912: [&str; 7] = [
    "AlgorithmInformation-2009",
    "PKIX-CommonTypes-2009",
    "PKIX-X400Address-2009",
    "PKIX1-PSS-OAEP-Algorithms-2009",
    "PKIXAlgs-2009",
    "PKIX1Explicit-2009",
    "PKIX1Implicit-2009",
];

fn read(path: &str) -> String {
    let full = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

fn rfc5912_texts() -> Vec<String> {
    RFC5912
        .iter()
        .map(|name| read(&format!("../glint-sema/tests/fixtures/rfc5912/{name}.asn")))
        .collect()
}

fn rfc5280_texts() -> Vec<String> {
    ["PKIX1Explicit88", "PKIX1Implicit88"]
        .iter()
        .map(|name| {
            read(&format!(
                "../glint-syntax/tests/fixtures/rfc5280/{name}.asn"
            ))
        })
        .collect()
}

fn certificate() -> Vec<u8> {
    let pem = read("tests/fixtures/decode/ec-ca.pem");
    sniff(pem.as_bytes()).unwrap().remove(0).bytes
}

/// A corpus record of an RFC 5912 module, with its module identifier so that imports by OID resolve.
fn record(name: &str, text: &str) -> ModuleRecord {
    let (empty, options) = (Corpus::default(), Options::default());
    let analysis = analyze(
        vec![DraftSource {
            parse: parse_source_with(text, ParseOptions::corpus()),
            text: text.to_owned(),
        }],
        &empty,
        &options,
    );
    let oid = analysis
        .graph
        .module(analysis.drafts[0])
        .unwrap()
        .oid
        .clone();
    ModuleRecord {
        name: name.to_owned(),
        oid,
        source: ModuleSource::rfc(5912, None, SourceKind::Extracted),
        rfc_status: None,
        obsoleted_by: Vec::new(),
        syntax_era: SyntaxEra::Y2002,
        text: text.to_owned(),
        exports: Exports::All,
        parse_status: ParseStatus::Clean,
        sha256: String::new(),
    }
}

/// A corpus of the RFC 5912 modules with the hint table corpus-build would give it.
fn rfc5912_corpus() -> Corpus {
    let modules: Vec<ModuleRecord> = RFC5912
        .iter()
        .zip(rfc5912_texts())
        .map(|(name, text)| record(name, &text))
        .collect();
    let plain = Corpus::from_data(CorpusData {
        modules: modules.clone(),
        ..CorpusData::default()
    });
    let mut hints = Vec::new();
    for module in &modules {
        let options = Options {
            home_document: Some("rfc5912".to_owned()),
            ..Options::default()
        };
        let analysis = analyze(
            vec![DraftSource {
                parse: parse_source_with(&module.text, ParseOptions::corpus()),
                text: module.text.clone(),
            }],
            &plain,
            &options,
        );
        let id = analysis.drafts[0];
        for row in glint_sema::ir::oid_hints(&analysis.graph, id) {
            hints.push(OidHint {
                oid: row.oid.parse().unwrap(),
                class: row.class,
                field: row.field,
                document: "rfc5912".to_owned(),
                module: module.name.clone(),
                set: row.set,
                ty: row.ty,
            });
        }
    }
    Corpus::from_data(CorpusData {
        modules,
        oid_hints: hints,
        ..CorpusData::default()
    })
}

fn find<'a>(decoded: &'a Decoded, pred: &dyn Fn(&Tlv) -> bool) -> Vec<&'a Tlv> {
    decoded
        .tlvs
        .iter()
        .flat_map(|t| t.walk())
        .filter(|t| pred(t))
        .collect()
}

fn lower(texts: &[String], corpus: &Corpus, module: &str, ty: &str) -> IrSet {
    lower_user_type(texts, corpus, module, ty).unwrap()
}

#[test]
fn rfc5912_certificate_decodes_every_extension_through_its_table() {
    let corpus = Corpus::default();
    let set = lower(
        &rfc5912_texts(),
        &corpus,
        "PKIX1Explicit-2009",
        "Certificate",
    );
    let decoded = decode(
        &certificate(),
        Some((&set, set.root)),
        &CorpusOracle::new(&corpus),
    );
    assert!(
        decoded.all_findings().is_empty(),
        "{:?}",
        decoded.all_findings()
    );
    let values = find(&decoded, &|t| t.field.as_deref() == Some("extnValue"));
    assert_eq!(values.len(), 6);
    for value in values {
        let [inner] = value.children.as_slice() else {
            panic!("extnValue at {} not decoded", value.offset);
        };
        assert_eq!(inner.schema, SchemaState::Matched);
        assert!(inner.type_name.is_some(), "{inner:?}");
    }
    insta::assert_snapshot!(render_text(&decoded));
}

#[test]
fn rfc5280_certificate_decodes_extensions_through_hints() {
    let corpus = rfc5912_corpus();
    let set = lower(&rfc5280_texts(), &corpus, "PKIX1Explicit88", "Certificate");
    let decoded = decode(
        &certificate(),
        Some((&set, set.root)),
        &CorpusOracle::new(&corpus),
    );
    assert!(
        decoded.all_findings().is_empty(),
        "{:?}",
        decoded.all_findings()
    );
    let values = find(&decoded, &|t| t.field.as_deref() == Some("extnValue"));
    assert_eq!(values.len(), 6);
    for value in values {
        let [inner] = value.children.as_slice() else {
            panic!("extnValue at {} not decoded", value.offset);
        };
        assert_eq!(
            inner.schema,
            SchemaState::Hinted {
                from: "rfc5912#PKIX1Implicit-2009".to_owned()
            }
        );
    }
    insta::assert_snapshot!(render_text(&decoded));
}

#[test]
fn without_hints_1988_extensions_stay_octet_strings() {
    let corpus = Corpus::default();
    let set = lower(&rfc5280_texts(), &corpus, "PKIX1Explicit88", "Certificate");
    let decoded = decode(&certificate(), Some((&set, set.root)), &NoOracle);
    let values = find(&decoded, &|t| t.field.as_deref() == Some("extnValue"));
    assert!(values.iter().all(|v| v.children.is_empty()));
}

#[test]
fn a_broken_component_is_decoded_without_a_schema_and_its_siblings_still_are() {
    let corpus = Corpus::default();
    let set = lower(
        &rfc5912_texts(),
        &corpus,
        "PKIX1Explicit-2009",
        "Certificate",
    );
    let mut bytes = certificate();
    // the version INTEGER (offset 10) becomes a BOOLEAN
    assert_eq!(bytes[10], 0x02);
    bytes[10] = 0x01;
    let decoded = decode(&bytes, Some((&set, set.root)), &NoOracle);
    let codes: Vec<&str> = decoded.all_findings().iter().map(|f| f.code).collect();
    // the stray BOOLEAN is also not DER (TRUE written as 02)
    assert_eq!(codes, ["W402", "E403"]);
    let broken = find(&decoded, &|t| t.offset == 10)[0];
    assert_eq!(broken.schema, SchemaState::Unmatched);
    let serial = find(&decoded, &|t| t.field.as_deref() == Some("serialNumber"));
    assert_eq!(serial[0].schema, SchemaState::Matched);
}

#[test]
fn ber_edge_cases_without_a_schema() {
    // indefinite-length SEQUENCE with a constructed OCTET STRING and a long-form length, then trailing data
    let bytes = [
        0x30, 0x80, //
        0x24, 0x80, 0x04, 0x01, 0xaa, 0x04, 0x01, 0xbb, 0x00, 0x00, //
        0x02, 0x81, 0x01, 0x05, //
        0x01, 0x01, 0x01, //
        0x00, 0x00, //
        0x05, 0x00,
    ];
    let decoded = decode(&bytes, None, &NoOracle);
    insta::assert_snapshot!(render_text(&decoded));
}

#[test]
fn ber_edge_cases_with_a_schema() {
    let module = "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN
  T ::= SEQUENCE {
    a OCTET STRING (SIZE (2)),
    b BOOLEAN DEFAULT FALSE,
    c SET OF INTEGER,
    d PrintableString
  }
END"
    .to_owned();
    let set = lower(&[module], &Corpus::default(), "M", "T");
    let bytes = [
        0x30, 0x80, //
        0xa0, 0x80, 0x04, 0x01, 0xaa, 0x04, 0x01, 0xbb, 0x00, 0x00, // a: constructed
        0x81, 0x01, 0x00, // b: DEFAULT encoded
        0xa2, 0x06, 0x02, 0x01, 0x07, 0x02, 0x01, 0x03, // c: out of order
        0x83, 0x01, 0x40, // d: '@' not printable
        0x00, 0x00,
    ];
    let decoded = decode(&bytes, Some((&set, set.root)), &NoOracle);
    insta::assert_snapshot!(render_text(&decoded));
}

const SIGNED: &str = "Signed DEFINITIONS ::= BEGIN
ALG ::= CLASS { &id OBJECT IDENTIFIER UNIQUE, &Params OPTIONAL, &Value OPTIONAL }
    WITH SYNTAX { IDENTIFIER &id [PARAMS &Params] [VALUE &Value] }
a-plain ALG ::= { IDENTIFIER { 1 2 3 } PARAMS NULL }
a-valued ALG ::= { IDENTIFIER { 1 2 4 } VALUE INTEGER }
Algs ALG ::= { a-plain | a-valued, ... }
Signed ::= SEQUENCE {
    data INTEGER,
    algorithmIdentifier SEQUENCE {
        algorithm ALG.&id({Algs}),
        parameters ALG.&Params({Algs}{@algorithmIdentifier.algorithm}) OPTIONAL },
    signature BIT STRING (CONTAINING ALG.&Value({Algs}{@algorithmIdentifier.algorithm})) }
END
";

/// RFC 5912 `SIGNED`: `parameters` is keyed by a path into the record that holds it, still being decoded; and a
/// signature whose algorithm object sets no `&Value` holds bits, which are not decoded as a TLV.
#[test]
fn signed_keys_parameters_by_an_open_record_and_leaves_plain_signatures_alone() {
    let set = lower_user_type(
        &[SIGNED.to_owned()],
        &Corpus::from_data(CorpusData::default()),
        "Signed",
        "Signed",
    )
    .unwrap();
    // Algorithm 1.2.3 (NULL parameters, no &Value); the signature's bits would read as a broken TLV.
    let plain = [
        0x30, 0x11, 0x02, 0x01, 0x05, 0x30, 0x06, 0x06, 0x02, 0x2A, 0x03, 0x05, 0x00, 0x03, 0x04,
        0x00, 0x30, 0x7F, 0x01,
    ];
    let decoded = decode(&plain, Some((&set, set.root)), &NoOracle);
    assert!(
        decoded.all_findings().is_empty(),
        "{}",
        render_text(&decoded)
    );
    let top = &decoded.tlvs[0];
    let parameters = &top.children[1].children[1];
    assert_eq!(parameters.field.as_deref(), Some("parameters"));
    assert_eq!(parameters.schema, SchemaState::Matched);
    assert!(top.children[2].children.is_empty());
    // Algorithm 1.2.4: the signature holds an INTEGER.
    let valued = [
        0x30, 0x0F, 0x02, 0x01, 0x05, 0x30, 0x04, 0x06, 0x02, 0x2A, 0x04, 0x03, 0x04, 0x00, 0x02,
        0x01, 0x07,
    ];
    let decoded = decode(&valued, Some((&set, set.root)), &NoOracle);
    assert!(
        decoded.all_findings().is_empty(),
        "{}",
        render_text(&decoded)
    );
    assert_eq!(decoded.tlvs[0].children[2].children.len(), 1);
}

const PRESENCE: &str = "Presence DEFINITIONS AUTOMATIC TAGS ::= BEGIN
Source ::= CHOICE { byInclusion OCTET STRING, byUri IA5String, byHash OCTET STRING }
Included ::= Source (WITH COMPONENTS { byInclusion PRESENT })
OnlyInclusion ::= Source (WITH COMPONENTS { byInclusion })
NotByUri ::= Source (WITH COMPONENTS { ..., byUri ABSENT })
Loose ::= Source (WITH COMPONENTS { byInclusion PRESENT }, ...)
Holder ::= SEQUENCE { source Included }
Both ::= SEQUENCE { a INTEGER OPTIONAL, b INTEGER OPTIONAL }
  (WITH COMPONENTS { ..., a PRESENT, b PRESENT } | WITH COMPONENTS { ..., a ABSENT, b ABSENT })
Versioned ::= SEQUENCE { version INTEGER, extra INTEGER OPTIONAL }
  (WITH COMPONENTS { ..., version (1), extra PRESENT } | WITH COMPONENTS { ..., version (0), extra ABSENT })
Exact ::= SEQUENCE { a INTEGER OPTIONAL, b INTEGER OPTIONAL } (WITH COMPONENTS { a })
Ints ::= SEQUENCE OF INTEGER
Small ::= Ints (WITH COMPONENT (0..9))
Outer ::= SEQUENCE { both Both } (WITH COMPONENTS { both (WITH COMPONENTS { ..., a PRESENT }) })
END
";

/// The constraint findings of decoding `hex` as `ty` of the module above.
fn constraint_findings(ty: &str, hex: &str) -> Vec<String> {
    let set = lower(&[PRESENCE.to_owned()], &Corpus::default(), "Presence", ty);
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let decoded = decode(&bytes, Some((&set, set.root)), &NoOracle);
    let all = decoded.all_findings();
    assert!(all.iter().all(|f| f.code == "E407"), "{ty} {hex}: {all:?}");
    all.iter().map(|f| f.message.clone()).collect()
}

// X.680 51.8: presence constraints, full specifications and the set arithmetic around them.
#[test]
fn with_components_constraints_are_checked() {
    let ok = |ty: &str, hex: &str| {
        let found = constraint_findings(ty, hex);
        assert!(found.is_empty(), "{ty} {hex}: {found:?}");
    };
    let fails = |ty: &str, hex: &str, needle: &str| {
        let found = constraint_findings(ty, hex);
        assert!(
            found.len() == 1 && found[0].contains(needle),
            "{ty} {hex}: {found:?}"
        );
    };
    let by_uri = "8108687474703a2f2f78"; // byUri "http://x"
    let by_inclusion = "80020102";
    let by_hash = "82020102";

    // a CHOICE restricted to one alternative, alone and as a component
    fails(
        "Included",
        by_uri,
        "the alternative `byUri` is chosen, but `byInclusion` must be PRESENT",
    );
    ok("Included", by_inclusion);
    fails(
        "Holder",
        &format!("300ca00a{by_uri}"),
        "`byInclusion` must be PRESENT",
    );
    ok("Holder", &format!("3006a004{by_inclusion}"));
    // a full specification makes what it does not list absent
    fails(
        "OnlyInclusion",
        by_hash,
        "the full specification does not list it",
    );
    ok("OnlyInclusion", by_inclusion);
    fails("NotByUri", by_uri, "but must be ABSENT");
    ok("NotByUri", by_hash);
    // extensible constraints are not checked
    ok("Loose", by_uri);

    // a union holds when either alternative does (RFC 5280 AuthorityKeyIdentifier)
    ok("Both", "3000");
    ok("Both", "3006800105810106");
    fails("Both", "3003800105", "no alternative holds");
    // inner value constraints decide between the alternatives
    ok("Versioned", "3006800101810107");
    ok("Versioned", "3003800100");
    fails(
        "Versioned",
        "3003800101",
        "`extra` is absent, but must be PRESENT",
    );
    fails("Versioned", "3006800100810107", "`version`: 0 is not 1");
    ok("Exact", "3003800105");
    fails(
        "Exact",
        "3006800105810106",
        "`b` is present, but the full specification does not list it",
    );
    // listed with no keyword, an OPTIONAL component of a full specification is PRESENT (X.680 51.8.10.3 a)
    fails("Exact", "3000", "`a` is absent, but must be PRESENT");

    // WITH COMPONENT constrains every element of a collection
    ok("Small", "3006020105020109");
    fails("Small", "300602010502010a", "element 1: 10 is outside 0..9");

    // a constraint on a component's components; the component's own constraint still applies
    fails(
        "Outer",
        "3002a000",
        "`both`: `a` is absent, but must be PRESENT",
    );
    ok("Outer", "3008a006800105810106");
    fails("Outer", "3005a003800105", "no alternative holds");
}

/// `RelatedCertificateDescriptor` with the constraint of lamps-wg/certificatediscovery#58, and with its second
/// alternative made partial; the E407 messages of decoding `der` as each.
fn certdiscovery(der: &[u8]) -> (Vec<String>, Vec<String>) {
    let written = read("tests/fixtures/decode/certdiscovery.asn");
    let partial = written.replace(
        "method (WITH COMPONENTS {byInclusion ABSENT })",
        "method (WITH COMPONENTS {..., byInclusion ABSENT })",
    );
    assert_ne!(written, partial);
    let run = |text: String| {
        let mut texts = rfc5912_texts();
        texts.push(text);
        let set = lower(
            &texts,
            &Corpus::default(),
            "CertDiscovery",
            "RelatedCertificateDescriptor",
        );
        let decoded = decode(der, Some((&set, set.root)), &NoOracle);
        let all = decoded.all_findings();
        assert!(all.iter().all(|f| f.code == "E407"), "{all:?}");
        all.iter().map(|f| f.message.clone()).collect::<Vec<_>>()
    };
    (run(written), run(partial))
}

/// A SEQUENCE of the TLVs.
fn sequence(parts: &[&[u8]]) -> Vec<u8> {
    let body: Vec<u8> = parts.concat();
    let mut out = vec![0x30];
    match body.len() {
        n @ 0..=0x7f => out.push(u8::try_from(n).unwrap()),
        n @ 0x80..=0xff => out.extend([0x81, u8::try_from(n).unwrap()]),
        n => out.extend([
            0x82,
            u8::try_from(n >> 8).unwrap(),
            u8::try_from(n & 0xff).unwrap(),
        ]),
    }
    out.extend(body);
    out
}

// The second alternative of the constraint is a full specification of `method` (X.680 51.8.7, 51.8.10.2): it lists only
// `byInclusion`, so every alternative is ABSENT and nothing satisfies it. Only `byInclusion` alone is valid.
#[test]
fn certdiscovery_constraint_admits_only_by_inclusion_as_written() {
    let by_uri: &[u8] = b"\x16\x08http://x";
    let cert = certificate();
    // [0] EXPLICIT AlgorithmIdentifier { ecdsa-with-SHA256 }
    let signature_algorithm: &[u8] = &[
        0xa0, 0x0c, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02,
    ];

    let (written, partial) = certdiscovery(&sequence(&[&cert]));
    assert!(
        written.is_empty() && partial.is_empty(),
        "{written:?} {partial:?}"
    );

    let (written, partial) = certdiscovery(&sequence(&[by_uri]));
    assert!(
        written.len() == 1
            && written[0]
                .contains("the alternative `byUri` is chosen, but `byInclusion` must be PRESENT")
            && written[0].contains(
                "the alternative `byUri` is chosen, but the full specification does not list it"
            ),
        "{written:?}"
    );
    assert!(partial.is_empty(), "{partial:?}");

    let (written, partial) = certdiscovery(&sequence(&[by_uri, signature_algorithm]));
    assert_eq!(written.len(), 1, "{written:?}");
    assert!(partial.is_empty(), "{partial:?}");

    let (written, partial) = certdiscovery(&sequence(&[b"\x05\x00"]));
    assert_eq!(written.len(), 1, "{written:?}");
    assert!(partial.is_empty(), "{partial:?}");

    // byInclusion with anything else breaks both alternatives either way
    let (written, partial) = certdiscovery(&sequence(&[&cert, signature_algorithm]));
    for found in [&written, &partial] {
        assert!(
            found.len() == 1
                && found[0].contains("`signatureAlgorithm` is present, but must be ABSENT")
                && found[0].contains(
                    "`method`: the alternative `byInclusion` is chosen, but must be ABSENT"
                ),
            "{found:?}"
        );
    }
}
