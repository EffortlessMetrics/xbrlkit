# Implementation roadmap

## Current state (post-alpha.4, 2026-12-14)

- Rust stable 1.100.1 baseline; 18 workspace members / 11 public packages.
- alpha.3 (2237ef9) and alpha.4 (45dee33) published on crates.io.
- Expanded-name identity across schema, linkbase and instance contexts.
- Bounded resolver for preflight and connect-time DNS; offline loader policy.
- Authoritative scenario contract (explicit `direct|bdd`, lifecycle tags, exact executed IDs).
- Sensor/receipt contract with a negative control; fallible export API.
- Metadata-driven package readiness; BDD phase decomposition with isolation proof.

## Next functional milestone: a bounded SEC filing-processing vertical slice

1. Real EDGAR ingestion: parse submission identity, documents and attachments; replace `load_from_submission` scaffolding; provenance and meaningful errors. (Issue #496 remains separate governance work.)
2. Pinned real-filing corpus and initial independent (Arelle) oracle comparison.
3. Inline XBRL semantics: namespace-aware fact recognition, context/unit references, numeric transformations (sign/scale), continuations, hidden facts, nil values, multi-document relationships; reuse the expanded-name identity rather than a competing model.
4. Connect context completeness, dimensional validation and taxonomy resolution into one explicit filing-validation operation driven by the selected profile.
5. Complete the 26 remaining candidate scenarios (decimal precision 15, negative values 5, context completeness 4, finding construction 1, package readiness 1) by repairing the underlying production behavior.

## Subsequent expansion

- SEC profile applicability by form, period and taxonomy version.
- Unit definitions and references; precision/rounding without floating-point shortcuts.
- Semantic duplicate-fact identity; OIM-compatible export; performance on real filings.
- IFRS/ESEF profile expansion after the SEC foundation works.

Deferred intentionally: timing in receipts (#349), fixture caching (#296), Period union (#208), benchmarks (#250/#407), CLA activation (#496).