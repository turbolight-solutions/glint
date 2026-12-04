//! M4 acceptance: the RFC 5912 modules parse and check clean when read together as one document.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use std::path::Path;

use common::{Rec, corpus};
use glint_sema::{DraftSource, Options, analyze};
use glint_syntax::{ParseOptions, parse_source_with};

fn modules() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rfc5912");
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    out.sort();
    out
}

#[test]
fn rfc_5912_modules_parse_without_syntax_errors() {
    for (name, text) in modules() {
        let parse = parse_source_with(&text, ParseOptions::corpus());
        let errors: Vec<_> = parse
            .errors()
            .iter()
            .filter(|e| e.severity == glint_syntax::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:?}");
    }
}

#[test]
fn rfc_5912_modules_check_with_no_findings_besides_unused_imports() {
    let sources: Vec<DraftSource> = modules()
        .into_iter()
        .map(|(_, text)| DraftSource {
            parse: parse_source_with(&text, ParseOptions::corpus()),
            text,
        })
        .collect();
    let options = Options {
        oid_collisions: false,
        policy_checks: false,
        resolution_notes: false,
        ..Options::default()
    };
    let empty = corpus(&[] as &[Rec<'_>]);
    let analysis = analyze(sources, &empty, &options);
    let unexpected: Vec<String> = analysis
        .findings
        .iter()
        .filter(|f| f.code != "W112" && f.code != "W100" && f.code != "W102")
        .map(|f| format!("{} {}", f.code, f.message))
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:#?}");
}

/// The ASN.1 module of draft-ietf-plants-merkle-tree-certs as it stood before its upstream commit bd7bfa5, which added
/// the missing `PUBLIC-KEY` import: the class is used only inside the actual parameters of `AlgorithmIdentifier`.
const MTC_MODULE: &str = "MerkleTreeCertificates
  { iso(1) identified-organization(3) dod(6) internet(1)
    security(5) mechanisms(5) pkix(7) id-mod(0) id-mod-mtc-2025(999) }
DEFINITIONS IMPLICIT TAGS ::=
BEGIN
IMPORTS
  SIGNATURE-ALGORITHM, AlgorithmIdentifier{}
  FROM AlgorithmInformation-2009
    { iso(1) identified-organization(3) dod(6) internet(1)
      security(5) mechanisms(5) pkix(7) id-mod(0)
      id-mod-algorithmInformation-02(58) }
  Extensions{}, EXTENSION
  FROM PKIX-CommonTypes-2009
    { iso(1) identified-organization(3) dod(6) internet(1)
      security(5) mechanisms(5) pkix(7) id-mod(0)
      id-mod-pkixCommon-02(57) }
  CertExtensions
  FROM PKIX1Implicit-2009
    { iso(1) identified-organization(3) dod(6) internet(1)
      security(5) mechanisms(5) pkix(7) id-mod(0)
      id-mod-pkix1-implicit-02(59) }
  Version, Name, Validity, UniqueIdentifier, PublicKeyAlgorithms
  FROM PKIX1Explicit-2009
    { iso(1) identified-organization(3) dod(6) internet(1)
      security(5) mechanisms(5) pkix(7) id-mod(0)
      id-mod-pkix1-explicit-02(51) } ;

TBSCertificateLogEntry ::= SEQUENCE {
    version               [0] EXPLICIT Version DEFAULT v1,
    issuer                    Name,
    validity                  Validity,
    subject                   Name,
    subjectPublicKeyAlgorithm AlgorithmIdentifier{PUBLIC-KEY,
                                  {PublicKeyAlgorithms}},
    subjectPublicKeyInfoHash  OCTET STRING,
    issuerUniqueID        [1] IMPLICIT UniqueIdentifier OPTIONAL,
    subjectUniqueID       [2] IMPLICIT UniqueIdentifier OPTIONAL,
    extensions            [3] EXPLICIT Extensions{{CertExtensions}}
                                           OPTIONAL
}

id-alg-mtcProof OBJECT IDENTIFIER ::= {
    iso(1) identified-organization(3) dod(6) internet(1) security(5)
    mechanisms(5) pkix(7) algorithms(6) 67 }

sa-mtcProof SIGNATURE-ALGORITHM ::= {
    IDENTIFIER id-alg-mtcProof
    PARAMS ARE absent
}

MTCCertificationAuthority ::= SEQUENCE {
    sigAlg    AlgorithmIdentifier{SIGNATURE-ALGORITHM, {...}},
    minSerial INTEGER,
    maxSerial INTEGER
}

END
";

fn check_with_rfc_5912(module: &str) -> Vec<String> {
    let mut sources: Vec<DraftSource> = modules()
        .into_iter()
        .map(|(_, text)| DraftSource {
            parse: parse_source_with(&text, ParseOptions::corpus()),
            text,
        })
        .collect();
    sources.push(DraftSource {
        parse: parse_source_with(module, ParseOptions::default()),
        text: module.to_owned(),
    });
    let options = Options {
        oid_collisions: false,
        policy_checks: false,
        resolution_notes: false,
        ..Options::default()
    };
    let empty = corpus(&[] as &[Rec<'_>]);
    analyze(sources, &empty, &options)
        .findings
        .iter()
        .filter(|f| !matches!(f.code, "W112" | "W100" | "W102"))
        .map(|f| format!("{} {}", f.code, f.message))
        .collect()
}

#[test]
fn a_class_used_only_in_actual_parameters_must_be_imported() {
    let found = check_with_rfc_5912(MTC_MODULE);
    assert_eq!(
        found,
        ["E110 type or class `PUBLIC-KEY` is not defined in this module or imported"],
    );
    let fixed = MTC_MODULE.replace(
        "  SIGNATURE-ALGORITHM, AlgorithmIdentifier{}",
        "  PUBLIC-KEY, SIGNATURE-ALGORITHM, AlgorithmIdentifier{}",
    );
    let found = check_with_rfc_5912(&fixed);
    assert!(found.is_empty(), "{found:#?}");
}
