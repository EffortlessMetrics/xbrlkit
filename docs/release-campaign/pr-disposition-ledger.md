# PR disposition ledger - campaign #499

Durable, receiver-readable disposition ledger for all 106 PRs that were open when the release campaign (#499) was scoped. The planning dispositions, ownership assignments, release relationships and inspected head/base identities come from issue #507 and are reproduced unchanged; that planning table is not a completion claim. The `Status` column is the only locally maintained field: it records what has actually landed on `chore/prefix-unpublished-crates`, not what is intended, reviewed, merged or published. Entries were checked against `git log --oneline -60` (branch head at the last reconciliation) and the integrator lane log in `docs/release-campaign/backlog-integration.md`; any PR whose code could not be attributed to a local commit remains `planned`. The Rust 1.100.1 toolchain migration is #500 and sits outside this 106-PR table. Later integration trains are listed under "Integration trains" below so a row does not need to be rewritten to stay accurate.

## Disposition totals

Disposition totals: consolidate: 25, defer: 7, integrate behavior: 32, refresh docs: 15, reject boundary: 4, release base: 1, repair and port: 17, superseded: 5.

## Disposition ledger (106 data rows)

| Source PR | Disposition | Primary work owner | Release relationship | Status |
| --- | --- | --- | --- | --- |
| #133 | release base | #499 | required | integrated locally in ae4d934 (namespace migration + publishable CLI; vehicle PR still awaiting review/merge) |
| #247 | repair and port | #214 | required | integrated locally in 6c177c0 (real taxonomy structure assertions; #247 salvage) |
| #279 | consolidate | #229 | conditional | closed 2026-12-14 (disposition in the reconciliation section) |
| #344 | integrate behavior | #502 | selected | integrated locally in d20c5f2 (dimensional-rules restructure; ok_or_else fix) |
| #351 | superseded | #214 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #352 | consolidate | #248 | optional | integrated locally in 40c326c (micro-hunks only: Self:: normalization) |
| #353 | integrate behavior | #502 | optional | integrated locally in 5f30595 (LazyLock regex cache) |
| #354 | integrate behavior | #286 | required | integrated locally in 8eaff81 (drop CLI render-md edge) |
| #355 | integrate behavior | #203 | selected | integrated locally in 4f39df1 (xbrl-stream async-tokio/tokio/xbrl-report-types cuts) |
| #356 | integrate behavior | #502 | required | integrated locally in 5a4d80b (scientific-notation truncation + DECIMAL BDD) |
| #357 | integrate behavior | #502 | selected | integrated locally in 5f30595 (streaming threshold overflow safety) |
| #358 | integrate behavior | #334 | required | integrated locally in 1317912 (export/facade errors reach the external consumer) |
| #359 | repair and port | #506 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #360 | integrate behavior | #502 | selected | integrated locally in d20c5f2 (shared sanitize_rule_id_component) |
| #361 | refresh docs | #123 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #362 | repair and port | #502 | selected | integrated locally in 5f30595 (shared finding constructors; #362 salvage) |
| #363 | integrate behavior | #286 | required | integrated locally in 8eaff81 (remove ten placeholder crates) |
| #364 | refresh docs | #505 | optional | integrated locally in 5f30595 (Errors docs) |
| #366 | consolidate | #248 | optional | integrated locally in 40c326c (micro-hunks only: qname move, domain_qname) |
| #367 | integrate behavior | #214 | selected | integrated locally in 528d0b8 (quoted-string parsing helpers) |
| #368 | consolidate | #214 | optional | integrated locally in 528d0b8 (dimension/member prefix or_else merge) |
| #369 | integrate behavior | #235 | required | integrated locally in 1317912 (CLI profile/output error paths verified on an installed binary) |
| #370 | defer | #349 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #371 | defer | #296 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #372 | consolidate | #214 | optional | integrated locally in f112381 (ensure_empty_findings centralized) |
| #373 | consolidate | #248 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #374 | consolidate | #214 | optional | integrated locally in f112381 (handler split into family handlers) |
| #375 | consolidate | #501 | optional | integrated locally in 5f30595 (panic-free context tests) |
| #378 | repair and port | #377 | required | integrated locally in 96bb52b (fail-closed fixture-path escape; merged with #472) |
| #380 | integrate behavior | #379 | required | integrated locally in 2d2fe13 (duplicate scenario identity rejected at grid compile and parse) |
| #382 | consolidate | #214 | optional | integrated locally in 6c177c0 (shared test_fixtures module) |
| #383 | repair and port | #214 | required | integrated locally in 528d0b8 (load_fixture_schema consolidation) |
| #384 | integrate behavior | #502 | required | integrated locally in d20c5f2 (Gregorian calendar validation) |
| #385 | reject boundary | #504 | none | integrated locally in 5f30595 (corpus-fs read centralization) |
| #386 | repair and port | #233 | selected | integrated locally in 40c326c (SHA-256 cache filenames) |
| #387 | repair and port | #267 | selected | integrated locally in 1317912 (optional `http` feature plus runtime offline policy; ADR-008 reconciled) |
| #389 | repair and port | #388 | required | integrated locally in 2d2fe13 (scenario identity + dispatch guard) |
| #390 | reject boundary | #214 | none | integrated locally in f112381 (BddWorldState rename) |
| #391 | integrate behavior | #203 | selected | integrated locally in 4f39df1 (receipt-types/scenario-contract serde_json cut) |
| #392 | refresh docs | #388 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #394 | superseded | #500 | none | integrated locally in 4f39df1 (thiserror 1.x evicted; content folded into dep cleanup) |
| #395 | consolidate | #338 | conditional | integrated locally in d20c5f2 (dimensional-rules restructure; commit cites range #395-#494) |
| #396 | refresh docs | #504 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #397 | reject boundary | #504 | none | integrated locally in 5f30595 (oracle receipt factory) |
| #398 | defer | #208 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #400 | repair and port | #248 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #401 | repair and port | #248 | required | integrated locally in 40c326c (loader visited.clear + cache tracking) |
| #403 | integrate behavior | #213 | required | integrated locally in 2d2fe13 (executed set must equal selected set) |
| #404 | refresh docs | #123 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #405 | integrate behavior | #203 | selected | integrated locally in 4f39df1 (xtask unused dependency cuts) |
| #406 | integrate behavior | #501 | selected | integrated locally in 5f30595 (fallible xbrl-stream tests) |
| #408 | repair and port | #250 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #409 | defer | #407 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #411 | refresh docs | #235 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #412 | consolidate | #501 | optional | integrated locally in cdc76ac (context/unit payload assertions; with #375,#406) |
| #415 | refresh docs | #123 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #416 | refresh docs | #123 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #417 | repair and port | #218 | conditional | closed 2026-12-14 (disposition in the reconciliation section) |
| #419 | superseded | #507 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #420 | consolidate | #506 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #421 | repair and port | #212 | required | closed 2026-12-14 (disposition in the reconciliation section) |
| #422 | consolidate | #338 | conditional | integrated locally in d20c5f2 (dimensional-rules restructure chain) |
| #424 | consolidate | #338 | conditional | integrated locally in d20c5f2 (dimensional-rules restructure chain) |
| #425 | consolidate | #338 | conditional | integrated locally in d20c5f2 (dimensional-rules restructure chain) |
| #426 | repair and port | #214 | selected | integrated locally in 528d0b8 (numeric validation BDD seam) |
| #427 | reject boundary | #502 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #428 | consolidate | #248 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #429 | refresh docs | #211 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #430 | refresh docs | #211 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #431 | refresh docs | #214 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #432 | refresh docs | #500 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #433 | consolidate | #214 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #435 | consolidate | #248 | optional | integrated locally in 40c326c (xml_util extraction + tests) |
| #436 | repair and port | #211 | required | integrated locally in 40c326c (HttpTransport seam) |
| #437 | refresh docs | #211 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #440 | integrate behavior | #504 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #442 | integrate behavior | #505 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #444 | repair and port | #504 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #446 | integrate behavior | #504 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #448 | superseded | #503 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #451 | integrate behavior | #502 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #453 | repair and port | #505 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #455 | integrate behavior | #469 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #457 | consolidate | #150 | selected | closed 2026-12-14 (disposition in the reconciliation section) |
| #459 | integrate behavior | #150 | required | closed 2026-12-14 (disposition in the reconciliation section) |
| #462 | integrate behavior | #503 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #464 | integrate behavior | #504 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #466 | integrate behavior | #150 | selected | closed 2026-12-14 (disposition in the reconciliation section) |
| #468 | integrate behavior | #504 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #470 | integrate behavior | #469 | required | integrated locally in 5f30595 (single-quote ixhtml attributes) |
| #472 | superseded | #377 | none | integrated locally in 96bb52b (fixture-path escape; superseded by the merged #378/#472 implementation) |
| #473 | refresh docs | #214 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #475 | integrate behavior | #203 | selected | integrated locally in 4f39df1 (unit-rules serde cut) |
| #477 | consolidate | #214 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #479 | consolidate | #503 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #481 | consolidate | #502 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #483 | consolidate | #504 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #485 | consolidate | #502 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #487 | defer | #504 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #489 | refresh docs | #488 | optional | closed 2026-12-14 (disposition in the reconciliation section) |
| #491 | integrate behavior | #203 | selected | integrated locally in 4f39df1 (validation-run edge cut) |
| #492 | integrate behavior | #203 | selected | integrated locally in 4f39df1 (dimensional-rules serde/thiserror cut) |
| #494 | consolidate | #338 | conditional | integrated locally in d20c5f2 (dimensional-rules restructure; commit cites range #395-#494) |
| #495 | integrate behavior | #286 | required | integrated locally in 8eaff81 (delete render-md stub) |
| #497 | defer | #496 | none | closed 2026-12-14 (disposition in the reconciliation section) |
| #498 | defer | #496 | none | closed 2026-12-14 (disposition in the reconciliation section) |

> Required refers to behavior/proof, not a demand to merge a branch. Preserve useful tests when their owner moves. Explicit deferrals (#370, #371, #398, #409) and the existing hosted CLA work (#496) do not become release prerequisites. A source branch being old is not evidence of supersession.

## Inspected PR head and base identities

These identify the investigated diffs. Refresh moved heads before porting; preserve the source identity of carried evidence.

| PR | Inspected head | Recorded base |
| --- | --- | --- |
| #133 | `ae4d934f49a5e0ac6afcb057922dc4daab631c45` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #247 | `bdd3c1e1ab1f2eec797cc8dc829cc4a8daeec81e` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #279 | `cd034f90fb84451a9d3200da740e8dc094f1f432` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #344 | `e7ba99c7ac75f9bb856869a706ef456433cc574a` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #351 | `801d6004dcf72a090f67ec7b130719b06f501aa2` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #352 | `2c8a6e353d03d7407090586e4e6295f9ae421903` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #353 | `a370b7297c70b20709ab2adeec97fbf38be966ef` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #354 | `2d0215fdeea5880f9ea6cafa41e8b1ca7d77078d` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #355 | `0244e412905d5eeb26afe2a0fa65094800b807d6` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #356 | `5dc7eaaa56fc07a4e284c0b7fd122d4f9b5ada3b` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #357 | `3ba7e0ad561cc556affe7303a8b98261a20101ed` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #358 | `79961cbe246caf316f5bc490b2fa1731629afd2c` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #359 | `f46cc5b2dc24f61ed65df41ce2cd37e255e4fa2c` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #360 | `f853fffb8bdd05b29b5753e5f935d6c7da6aaba5` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #361 | `1d85c8b27ee5fa25ea282708ca1dfed28d391a2d` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #362 | `b11a5a75d9adc7bab8bec625902a3f503e994cda` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #363 | `981b5d240d99d9ba266f4bb8be944a2f6f0f68c6` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #364 | `41cbc86da2ae30299cbe02209b0e9efc6e6023bc` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #366 | `ce3b843eebd4534497acbd0a1a50fc229cf5ad99` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #367 | `b90f041ea3d3d281dbccd3f71658f36c9235235f` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #368 | `2dc44319968d7ee6fecbbdd1fa27263f29cbf7f8` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #369 | `900fc83b2656e74308e1809002a0d808227f92e4` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #370 | `8563ae862628bbbfaf8910551263f09cd5b23c05` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #371 | `df350a5f99bfd5c723b1acf312cf601da96f2388` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #372 | `7f6d8c905494b251cc0a2d1cebb17a0982678ebd` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #373 | `ee9b4ae1dde9d0850d373b9a2dfc3fcd3e88977f` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #374 | `8a466017eba729b1dae9582321a33598c3cf6ce9` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #375 | `79218e0361d28578aeff3058195686d1a1684935` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #378 | `61177788328b9b8a2bbef58a800d8385df59d7fc` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #380 | `bda46dab5a3a83472fac7e185b5e3378323e97d0` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #382 | `8cda881200a6c630b7451e5993e1f74afe448046` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #383 | `c817e6f6467a6d82d5136e0fe61223937dce8f29` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #384 | `3b59560d912f527cc56b33ee1dd3db4e9c5179f8` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #385 | `629c7325409fbadb6a177f8a4e0371dcba53b55b` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #386 | `90ab770fc11dc1fbe0d32b6c482d506789c6b561` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #387 | `6d5353841cae8a54b2d2cd20519486d616606384` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #389 | `260531329da100d9cfa72d6a5b0523e74491f412` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #390 | `9be34e0506ae42054c138eca38f9e7c62c198c6f` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #391 | `d582d85fbd98247a3cb2a1c1a2b834bf2ad2a37e` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #392 | `cfcc90bd99ecb788caaf69cb2c0418985243e35e` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #394 | `dc078254e24400692809c75ed1c6983d822e6798` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #395 | `e3b4c56712cbd6aae987214d746881a2fd1b9acd` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #396 | `ad93cc02b8b93b9b2177891aad8bc25524669c9a` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #397 | `7e6e0aa843395f3993010927abe9ada6ea85b835` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #398 | `738b606c1740b07db8eea75b54c895e54ad9dd46` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #400 | `7f2c4a0443b1026fc532d942354e837b9b919410` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #401 | `8ee14719e2b9247fe8779fcc06adc55902eac372` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #403 | `57648f27e6c906c4d427aff87d6fc205f05aff49` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #404 | `884167ed8c236cb3ec0166751db4c4ad69c9961a` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #405 | `dbec1fa0a1a9fc4d1e1bc8284a4e33921f3f2320` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #406 | `14b0a6294ad9fdf38b1a152ecf48e7345cc428ca` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #408 | `6bc3ee3f871579c31b747a16dc140875e4803dc8` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #409 | `47f9f00c9faf71e69c11310e902a238561d4887b` | `b3d565bf416d61c572a029d31be55143bd422ffc` |
| #411 | `7f9431941d24b14e5e55e10846d5a871560c03eb` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #412 | `bd5476431de148fba055c96b13f64a358732fe34` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #415 | `29ccfc89ad0cd65fedcd8e29f065f2a88272c6b8` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #416 | `0eccd288698039af683c1beb42c82af50ab45bb8` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #417 | `1f18ee3b2f130d655c34562d8bb96ab37c29a863` | `57648f27e6c906c4d427aff87d6fc205f05aff49` |
| #419 | `a7878129c92c190bbb0957b2bc1aa1a5ed195ae6` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #420 | `fd50a1cc8a874a1a078cd58fda5ce97cc09f4554` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #421 | `b2011e442421258085f66ffa38f3831f1b93f6f1` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #422 | `d5a5c3adb786ff24cf06ce62c2b80cd5bc14418d` | `e3b4c56712cbd6aae987214d746881a2fd1b9acd` |
| #424 | `6e7c923f03610a3e801c36b89710f10b46176117` | `d5a5c3adb786ff24cf06ce62c2b80cd5bc14418d` |
| #425 | `a9f449cc22277c6e964f918c85de4fd15339c84e` | `6e7c923f03610a3e801c36b89710f10b46176117` |
| #426 | `5c3f97253b4178d22fa9fd5b4ab55007f5bfcdfa` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #427 | `01a976bd131295fc7713767ba3b15e12e584a396` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #428 | `0a68eb350eacdf05632eab3b47e75a49eed1a839` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #429 | `cce9647ae39da6bf24e6c92039274133c7ab8429` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #430 | `9b29ce3ef6cf2b3092e0785fb86c5475daacd1ad` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #431 | `be2284d15ed70ebda95ae0618fe24e4b7b44a85e` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #432 | `6fd10113c3b237f05ce27b026938f039673d13a4` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #433 | `20cee50e45071ed5747b3916a95a2b7f56fbc9f2` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #435 | `93e4c8b18a63353a690ce7a916aca0824a476cd1` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #436 | `d114fc15f13e1c28b328ad7fd3934ebdf19da07e` | `dfaa266a51d0cf72312d6b32dd93f4b2c99bee9e` |
| #437 | `9b537bafd2ccb92dd825a55cedce27b64ef1d255` | `d114fc15f13e1c28b328ad7fd3934ebdf19da07e` |
| #440 | `a4bdb48003f378e1137f10db28c9a64aeaf43a7f` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #442 | `fed5241795e463560cf97d63838a3b99043550be` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #444 | `e9b7e2bfe8e56ffc7b0ea682fddac070cabb3e48` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #446 | `a99af6ba92ccde70f2152a7c4086cc02d8a14037` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #448 | `66e7792f45f9f8dd833c2ab550eb66dba8ea92bd` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #451 | `6d311708ea4d0be2f96f4f446cdee31a21f5663d` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #453 | `169dc5f8eb175971d77aa77553e3c250f2648ec0` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #455 | `42d85fafcf32af2185492f476fa5e85785b4bf3b` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #457 | `b4bddc2cf38208732e956257b3047270fdd286b4` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #459 | `e56af7a7bb54e64194898451f0a87095b4d3b610` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #462 | `e2dd0e7fe4457dbaec44fe8c066d95535a840b25` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #464 | `18c84a9b2f293044d87b108f6f684e479630edcd` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #466 | `52811cd5743c8277611c2f232da76e2c65ef7332` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #468 | `1b19a600254a404b279bf1bfb03c7d5dab1087dc` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #470 | `3f4f4dcb180ac571820717b39415a1b67784e1a8` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #472 | `d956b47f03b322338fc1fe86c4fd71c36577f25b` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #473 | `f17a5ab8e233c8ffbd17e48e26f6654ebdafd0a3` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #475 | `54e7ca615e7ef3644bcf38b948a7d7d9ea403313` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #477 | `77312f3c8ceedacfe540a07b08ef0af4be383ea1` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #479 | `e6e8553a07f45854404c05d4d56582acfe38f542` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #481 | `81edac21964b2ede3463b96ae7605a5ca22a3903` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #483 | `2e279a4437a0267896d3e12631d8f594a1e9885e` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #485 | `7ba8c51c6361d10c423aae4dfddef87083017780` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #487 | `08f57f1a536b38136c15286f4aec69eb71497f36` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #489 | `c3c7caa57a3fbe65e1d2742da6c21ac6aec252f4` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #491 | `fcb39514751b0412e978566e95ef97522cdbbc1f` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #492 | `e71606ed86e40e6e07fc02cfb8141b19a9884833` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #494 | `95c809127588b0eea82b7856856432f4683e51a1` | `a9f449cc22277c6e964f918c85de4fd15339c84e` |
| #495 | `b840dc912f4ce98a1040920a203756063e2fe459` | `2d0215fdeea5880f9ea6cafa41e8b1ca7d77078d` |
| #497 | `879b88f5adb70072a5a0c744252d1a70c1c82ed7` | `e4d941c11ceb753866548a6a6b920917959dc456` |
| #498 | `6192304ccb7f754526143f3549686ad1b38cadde` | `e4d941c11ceb753866548a6a6b920917959dc456` |

## How to use

Status vocabulary. Each cell starts with one of these values, followed by the evidence:

- `planned` - planning disposition recorded; no integrated replacement exists on this branch yet. This is the default and is not a claim that the work is unwanted.
- `integrated locally` - the accepted behavior/test obligation has landed on `chore/prefix-unpublished-crates` in the named commit. Nothing about push, review, merge or publication is implied by this value.
- `verified on 1.100.1` - the integrated candidate was exercised under the selected Rust 1.100.1 baseline with a command/exit-status receipt recorded for the owning issue.
- `pushed/reviewed` - the candidate is on the vehicle PR (#133) and has human review; still not merged or published.
- `published` - the artifact or crate is on its distribution channel with a registry receipt.
- `superseded` - a concrete replacement exists (commit, merged scenario, or design decision); only then may the source PR be closed as superseded.
- `rejected` - the disposition is a boundary rejection; the code is intentionally not carried. Record the reason, not just the label.
- `deferred` - explicitly outside the release gate and tracked elsewhere; deferral never becomes a hidden release dependency.

Rules:

- A planning disposition (consolidate, integrate behavior, repair and port, refresh docs, release base) never means a branch was merged. It names where the behavior or decision is owned.
- A source PR is closed only when a replacement or an explicit disposition exists and is concrete; the existence of this ledger is not a remote action and does not authorize closure by itself.
- `Status` may disagree with `Disposition`. `reject boundary` governs a boundary decision about the source PR as a whole; it does not mean no hunk was carried. Rows marked `integrated locally` under that disposition name the ported hunk, and the source PR still needs its own explicit closure decision.
- Update a `Status` cell only from inspected local evidence (commit, receipt, registry entry), and keep the source PR and its original head/base identity attached to carried evidence. A donor PR or historical pass is not proof for the current candidate.
- Abbreviated SHAs resolve with `git show <sha>`; the full inspected heads for the source branches are in the identity table above.
- `docs/release-campaign/backlog-integration.md` remains the narrative lane log; this file is the row-level receiver ledger and does not replace it.

## Integration trains after the planning ledger

These local commits carry the campaign work on `chore/prefix-unpublished-crates`. They are local integration evidence, not reviewed main integration or publication.

| Commit | Delivers |
| --- | --- |
| `c0e8143` | #500 Rust 1.100.1 toolchain/MSRV/CI, advisory graph repair, alpha.3 version |
| `cdc76ac` | #501 case-sensitive context identity, real context/unit payloads, case-sensitive acceptance claim |
| `9f16150`, `57086b3`, `deb9a65`, `1981e72` | #504 final package ownership: 18 members / 11 public, placeholder surfaces removed, honest package inventory wording |
| `80d7d52` | #214 real streaming acceptance (bounded-read parse, exact handler counts, completeness findings) |
| `633a6a7` | #214/#229/#248 real taxonomy fixture loads, cache-hit and import proof, fresh world per scenario, domain-member parent fix, typed dimensions |
| `1317912` | #267/#211 optional HTTP + runtime offline policy, #505 facade exports + external consumer, #503 installed CLI independence, ADR-008 reconciliation |
| `2d2fe13` | #379/#388/#213 duplicate scenario identity and executed-set equality |

Publication has not happened for this cohort. Registry state is unchanged: five alpha.2 helpers exist (`xbrlkit-archive-zip`, `xbrlkit-calc11`, `xbrlkit-conform`, `xbrlkit-corpus-fs`, `xbrlkit-edgar-identity`); the 11 alpha.3 target names are unpublished.
## Backlog reconciliation (2026-12-14)

All 105 PRs that remained open after #133 merged were closed with an
individually attributable disposition comment on the PR itself:

- **52 integrated**: behavior is on `main` in the commit named in the row and
  shipped in v0.1.0-alpha.3 (published source `2237ef9`).
- **53 planned rows resolved** as superseded by the alpha.3 consolidation or a
  named replacement, rejected on package/interface boundaries, or deferred to a
  concrete tracking issue (#349, #296, #208, #250, #407, #496, #218, #229,
  #235, #248, #506). Later integrations from the post-publication correctness
  batch are `1317912` (offline policy, CLI/facade), `633a6a7` (fixtures,
  isolation), `80d7d52` (streaming evidence), `2d2fe13` (scenario identity) and
  `2e0965a` (declared execution modes, fallible export, contract validation,
  review findings).

Open PR count after the sweep: **0**. No source branch was deleted; every
closed PR can be reopened from its branch if a disposition is challenged.