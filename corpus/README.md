# Corpus

Imported suites and pinned filing corpora are described by `corpus.lock`.

Each pack is either `planned` (identified, not yet present) or `pinned` (every
artifact is in this repository, with bytes and a SHA-256 digest recorded in
`corpus.lock` and, for filing packs, in a manifest under `manifests/`).

## Retrieval is not acceptance

Fetching a pack is a separate, deliberate step. Acceptance runs read only the
files already pinned here, with no network access.

## Packs

| Pack | Status | Contents |
|------|--------|----------|
| `sec-public/77d-260217` | pinned | One complete unmodified SEC 10-K submission (`corpus/sec/aapl-10-k-2026/`) plus the offline taxonomy cache of the schemas and definition linkbases the loader reads (see [Taxonomy coverage](#taxonomy-coverage)). |
| `sec-public/boot-barn-v77` | pinned | v77-era complete SEC 10-K (Boot Barn, `corpus/sec/boot-barn-10-k-2026/`) for offline qualification with DEI 2025, all 14 required facts and a success receipt. |
| `inline-xbrl/1.1` | pinned | The filing's primary inline member as a real Inline XBRL 1.1 specimen (ix-2013 namespace). |

## Filing pack layout

```
corpus/sec/aapl-10-k-2026/
  0000320193-26-000026.txt   complete submission, all 105 <DOCUMENT> blocks
  taxonomy-cache/            SHA-256(url)-keyed cache used by the offline loader
corpus/manifests/sec-aapl-10-k-2026.yaml
```

Each manifest records the primary member, representative fact tuples, and
expected verdict. `crates/xbrlkit-cli/tests/filing_acceptance.rs` runs the built
CLI against both pinned filings from separate temporary directories; package
qualification also runs the installed CLI from the staged crate archives.

Validate the pinned filing:

```bash
xbrlkit-cli validate-filing \
  corpus/sec/aapl-10-k-2026/0000320193-26-000026.txt \
  --taxonomy-cache corpus/sec/aapl-10-k-2026/taxonomy-cache
```

## Arelle comparison lane (not a gate)

Arelle is used as an independent comparison tool, not as a requirement: the
acceptance gate does not invoke Arelle and does not require diagnostic parity.
When a comparison is run, it uses the same pinned corpus and the offline
taxonomy cache under `corpus/sec/aapl-10-k-2026/taxonomy-cache`, with no
network access. Record the Arelle version and the exact command in the
manifest's notes; differences are triaged as parser bugs or as honest
diagnostic divergences, never as silent skips.

The Arelle lane is intentionally not wired into `cargo xtask alpha-check` or
CI: it requires a Python environment and is run on demand.

## Offline verification

Run the packaged binary with egress blocked to prove the corpus is self-contained:

```bash
# Linux/macOS
unshare -n xbrlkit-cli validate-filing \\
  corpus/sec/aapl-10-k-2026/0000320193-26-000026.txt \\
  --taxonomy-cache corpus/sec/aapl-10-k-2026/taxonomy-cache
```

Missing or modified pinned inputs fail fixture verification (submission and payload
SHA-256, each taxonomy cache and its `manifest_sha256`). Unresolved
taxonomy in ordinary CLI use emits `XBRL.TAXONOMY.UNRESOLVED` at error
severity, with an `error` receipt and exit 1.

## Taxonomy coverage

The loader reads only the DTS documents that can hold dimension declarations
and relationships, and any of these that is missing is reported as above:

- schema imports and includes;
- definition linkbases, whether referenced from a schema or embedded in one;
- the schemas that definition linkbase locators point to.

It does not read label, presentation, calculation or reference linkbases, or
the targets of `roleRef` and `arcroleRef`, and it does not report them when they
are missing. The pinned caches are therefore not complete copies of each
filing's DTS: for example, `srt-roles-2026.xsd` is not in the Apple cache.

## Scope note on the Apple filing

The pinned Apple 10-K (accession `0000320193-26-000026`) was filed under EFM v78.
The shipped v77 profile checks extraction and a selected set of rules.
Boot Barn is the period-correct v77 fixture. Both pinned runs return
`success` with exit 0. Each manifest records the remaining informational
findings. A successful receipt covers only the checks this profile runs.


The cache is keyed by SHA-256 of the document URL, so refreshing it means
letting the loader fetch once. `--allow-network` stages the submission's own
schema and linkbases in a temporary directory and writes only newly fetched
remote documents into the cache:

```bash
xbrlkit-cli validate-filing \
  corpus/sec/aapl-10-k-2026/0000320193-26-000026.txt \
  --taxonomy-cache corpus/sec/aapl-10-k-2026/taxonomy-cache --allow-network
```

Re-record `bytes` and `manifest_sha256` in `corpus.lock` after a refresh.
