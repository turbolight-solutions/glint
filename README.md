# Glint

> **Disclaimer:** This project is vibe-coded, and the code has undergone very little review. Expect bugs, and verify anything important independently before relying on it.
>
> A web UI is available at <https://glint.turbolightsolutions.com>.

Glint (binary `glint`) is an ASN.1 checker for Internet-Draft and RFC authors. It parses modules per ITU-T X.680–X.683 (2021), resolves `IMPORTS` against a corpus of every ASN.1 module published in an RFC or an active Internet-Draft, and verifies that ASN.1 quoted in a draft's prose matches the draft's own module. It also reports the ASN.1 specifications (X.680–X.683, X.690 and others) that a draft uses but does not normatively reference.

The full design is in [`docs/`](docs/). Work follows the milestones in that spec; **M1 (X.680 core syntax)**, **M2 (extraction)**, **M3 (corpus, imports, core semantics)**, **M4 (X.681–X.683)**, **M5 (snippet consistency)**, **M6 (web UI)** and **M7 (distribution)** are what exist today.

## Status

| Milestone | State |
| --- | --- |
| M1 — X.680 core syntax | lexer, recursive-descent parser, lossless CST, error recovery, `glint parse` |
| M2 — Extraction | RFCXML v2/v3, Markdown and plain-text extractors with source maps, `glint extract` |
| M3 — Corpus, imports, core semantics | `corpus-build`, the published data (`corpus.json`, `documents.bin`, schema and build id), overrides, active Internet-Drafts, import resolution, checks `W100`, `E101`–`E135`, `W140`, the OID label table (`W142`–`W144`, `I145`), `glint check`, `glint corpus` |
| M4 — X.681, X.682, X.683 | information object classes, objects and object sets with `WITH SYNTAX`, table and component relation constraints, parameterization, checks `E150`–`E168`, `W169`–`W173`, `E180`–`E185`, the resolved type model (`glint_sema::typemodel`) |
| M5 — Snippet consistency | X.680 Annex C.3 normal-form comparison of the assignments quoted in the text with the module definitions (`E300`, `W301`, `W302`, `I303`, `W304`, optional `W310`), `-- glint:` directives and elision comments |
| M6 — Web UI | a static site: `glint-wasm` in a Web Worker over the published data, TypeScript frontend (CodeMirror with completion, Bootstrap), documents by name, export of modules with their imports, corpus browser, OID lookup, corpus search |
| M7 — Distribution | SARIF output, `glint explain`, `check --draft`, `corpus update`, release and daily data workflows, GitHub Action, static deployment to GitHub Pages; see [`docs/distribution.md`](docs/distribution.md) |

## Use

```sh
cargo run -p glint-asn1 -- parse module.asn            # report syntax errors
cargo run -p glint-asn1 -- parse module.asn --tree     # also dump the concrete syntax tree
cargo run -p glint-asn1 -- parse old-rfc.asn --legacy-names --format json
```

```sh
cargo run -p glint-asn1 -- extract draft.xml                 # list the ASN.1 blocks found (also .md, .txt)
cargo run -p glint-asn1 -- extract draft.txt -o modules/     # write modules/<ModuleName>.asn for each module
cargo run -p glint-asn1 -- extract draft.md -o modules/ --fragments
```

```sh
corpus/fetch.sh                                  # mirror the RFCs, active drafts and errata into corpus/cache
cargo run --release -p glint-corpus-build -- --rfc-dir corpus/cache/rfc --drafts-dir corpus/cache/drafts \
    --overrides corpus/overrides --errata-dir corpus/errata --sources corpus/sources.toml --errata corpus/cache/errata.json \
    --iana corpus/cache/smi-numbers.xml --out corpus/out                             # corpus/out/data/v<schema>/... + report.md
# Modules that other standards bodies publish as files (ITU-T, ETSI, ...) are listed in corpus/sources.toml.

cargo run -p glint-asn1 -- corpus update                  # download the published data into the user cache
cargo run -p glint-asn1 -- corpus update --from corpus/out/data/v4/<build>/corpus.json   # or install a local build

cargo run -p glint-asn1 -- check draft.xml                # extract, parse, resolve imports, run the checks
cargo run -p glint-asn1 -- check draft.txt --format json --pin PKIX1Explicit88=rfc5280   # or --pin ERS=1.3.6.1.5.5.11.0.1.1
cargo run -p glint-asn1 -- corpus list --filter pkix      # also: corpus show <name|oid|document>, corpus oid <dotted>
cargo run -p glint-asn1 -- corpus search WITH SYNTAX      # every use of a clause, keyword or name in the modules
cargo run -p glint-asn1 -- corpus search ATTRIBUTE --definition rfc5912#PKIX-CommonTypes-2009   # only that definition's uses
cargo run -p glint-asn1 -- check draft.xml --format sarif > glint.sarif    # for GitHub code scanning
cargo run -p glint-asn1 -- check --draft draft-ietf-lamps-foo-03          # fetch from the IETF archive, then check
cargo run -p glint-asn1 -- closure --document rfc5280 -o pkix/    # its modules and everything they import, for other ASN.1 tools
cargo run -p glint-asn1 -- closure --module rfc5911#CryptographicMessageSyntax-2009 --rename -o cms/   # one module; also takes files
cargo run -p glint-asn1 -- explain E300                   # what a code means, with examples
cargo run -p glint-asn1 -- decode cert.pem                # asn1parse with names: the PEM label picks the type
cargo run -p glint-asn1 -- decode rfc5280#PKIX1Explicit88 Certificate cert.der --strict-der
cargo run -p glint-asn1 -- artifacts list rfc9500           # the PEM examples of RFCs and drafts, each identified as a type
cargo run -p glint-asn1 -- decode --artifact rfc9500-1     # also: artifacts get <id> --format pem|base64|der
```

```sh
cd web && npm install && npm run build    # web/build-wasm.sh (needs the wasm32 target and wasm-bindgen-cli), then Vite
cd web && npm run dev                     # the web UI, with the data in corpus/out served at /data
```

`glint closure` writes one file per module and `combined.asn`, a single file with all of them, for tools such as
asn1playground. Modules are written as published unless `--rename`, `--renumber` or `--builtin-strings` asks for a rewrite
that compilers often need; warnings say which. A set with an import that is not found is an error, unless
`--allow-missing` is given. In the web UI, the Modules tab of the checker exports the same single file.

RFC errata: Verified errata that correct ASN.1 are patches to the RFC sources in `corpus/errata`, applied before
extraction. `glint errata` triages them (`queue`, `show`, `edit`, `prove`, `record`, `check`; see
`corpus/errata/README.md`), and in Claude Code the `/errata-triage` skill drives a session.

Glint carries no corpus: `glint corpus update` downloads the data, or pass `--corpus <corpus.json>` or set
`GLINT_CORPUS`. Every result names the Glint version and the data build. Settings live in `glint.toml`
(see the design spec).

Exit codes: `0` no errors, `1` errors found (or warnings with `--deny-warnings`), `2` usage or I/O failure.

## Development

Besides a stable Rust toolchain, you need:

- for the web UI: the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` at exactly the version `Cargo.lock` pins for
  the `wasm-bindgen` crate, and Node.js with npm;
- for fuzzing: a nightly toolchain and `cargo-fuzz`.

```sh
spec/fetch.sh                      # download the pinned ITU-T texts into the git-ignored spec/ directory
cargo test --workspace
cargo clippy --workspace --all-targets
cd fuzz && cargo +nightly fuzz run parser
```

Crate layout, code conventions and diagnostic codes: see the design spec and [`docs/diagnostics.md`](docs/diagnostics.md).

## License

Apache-2.0, see [LICENSE](LICENSE). Fixtures taken from RFC text carry the IETF Trust notice in their headers.
