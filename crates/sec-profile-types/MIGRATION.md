# Migrating a saved SEC profile from alpha.4

If you use the embedded `sec/efm-77/opco` profile, keep using
`load_packaged_profile` or omit the CLI's `--profile-root`. The embedded pack
already declares its required fact namespaces.

If you saved the alpha.4 operating-company pack, copy it to a new root. Add
this top-level entry to `profiles/sec/efm-77/opco/profile.yaml` in that copy.
Keep the exact HTTP namespace spellings.

```yaml
required_fact_namespaces:
  dei:
    - http://xbrl.sec.gov/dei/2025
    - http://xbrl.sec.gov/dei/2026
```

For the same form policy as the embedded pack, also append this top-level
mapping to the copy of `profiles/sec/efm-77/opco/required_facts.yaml`.
Keep all fourteen names. Leave the three other files unchanged. A pack
with just the namespace fix resolves names but still applies every
unscoped requirement on every form.

```yaml
required_fact_forms:
  dei:CurrentFiscalYearEndDate: [10-K, 10-Q, 20-F, 40-F, 6-K]
  dei:DocumentAnnualReport: [10-K, 20-F, 40-F]
  dei:AuditorName: [10-K, 20-F, 40-F]
  dei:AuditorFirmId: [10-K, 20-F, 40-F]
  dei:AuditorLocation: [10-K, 20-F, 40-F]
```

With a usable submission header, this requires 14 names on a 10-K, 10 on
a 10-Q and nine on an ordinary 8-K. The Item 5.03 filing dependency is not
checked. A call with no form still checks the entire list. The checked
namespace list applies even to requirements inactive for one form.

Check the copy before using it to validate a submission. Replace the three
paths below with your own.

```sh
xbrlkit-cli --profile-root ./copy describe-profile --profile sec/efm-77/opco --json
xbrlkit-cli --profile-root ./copy validate-filing ./submission.txt --profile sec/efm-77/opco --taxonomy-cache ./cache --json
```

For a custom pack, bind each prefix used in `required_facts` to its own
nonempty list of exact namespace URIs. Include prefixes used only by
form-scoped rules. Derive these from the profile's intended namespace policy.
A filing's prefix, a schema download URL and the accepted taxonomy years
cannot establish those bindings. The operating-company pack lists 2024 as a
taxonomy year, but its required DEI namespace list contains only 2025 and
2026. The `http` scheme is significant.

A pack with no required facts needs no map. A requirement already expressed
as `{namespace}local` or an unqualified local name matches literally. For a
prefixed requirement, pass expanded concepts such as
`{http://xbrl.sec.gov/dei/2025}DocumentType` in a canonical report. A bare
`dei:DocumentType` has no namespace evidence. The lightweight
`validate-fixture` command and `validate_html_members` compare fixture names
as text. Use `validate-filing` or `validate_filing` to check namespace identity.

## Handling an incompatible profile

The CLI checks the pack before use. It exits **2**, identifies the first
unresolved requirement on stderr and emits no JSON report. Correct the
profile before retrying.

The library's file and string loaders still read legacy packs so callers can
inspect and migrate them. After loading, decoding or editing a pack, call
`profile.validate_required_fact_namespaces()?` for an explicit preflight.

If an incompatible pack reaches validation, the required-fact check emits
one `SEC.PROFILE.REQUIRED_FACT_NAMESPACES` error and skips all missing-fact
findings for that check. A filing receipt records an error and independent
findings remain. Treat this as a configuration problem. The filing's
required facts have not yet been assessed.

## Filing evidence after preflight

The filing path uses the parsed inline occurrence and context for `DocumentType`,
CIK and period end. Keep the parsed members, context declarations and header
when constructing `FilingRunInput`. Missing header evidence can produce
`SEC.REQUIRED_FACTS.HEADER_UNAVAILABLE`. Unverifiable values and ineligible
durations can produce `SEC.REQUIRED_FACTS.VALUE_UNVERIFIED` and
`SEC.DEI.REQUIRED_CONTEXT`. Existing Rust struct literals may need to specify
`required_fact_forms` as well as the namespace map.
