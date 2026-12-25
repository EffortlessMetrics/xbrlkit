# Status

| Area | Status | Notes |
|---|---|---|
| Control plane | Active | `doctor`, `feature-grid`, `impact`, `schema-check`, `bdd --tags @alpha-active`, and `alpha-check` work for the current alpha surface |
| Filing manifest | Stub | Identity, SGML, and attachment crates exist, but manifest derivation is still synthesized |
| IXDS assembly | Partial | Synthetic fixtures assemble several members. `validate-filing` validates only the primary document and refuses a submission with inline XBRL in other documents; a filing fee exhibit is reported as not validated |
| Taxonomy resolution | Active | Profile-pack loading, same-year checks, and standard-location resolution work for the active SEC slices |
| SEC rules | Active | Inline restriction and taxonomy-year checks consume real profile-pack data for the current fixtures |
| BDD runtime | Active | Active alpha slices execute real steps through the shared scenario runner; broader feature coverage is still pending |
| Contribution policy | Active | Public alpha posture is `AGPL-3.0-or-later` plus CLA for external contributions |
| Export and diff | Minimal | The JSON export dumps the internal report and is not an OIM format; its context and unit references are not resolved. The diff compares facts by those unresolved references |
| Oracle lane | Planned | Arelle differential lane not wired yet |
