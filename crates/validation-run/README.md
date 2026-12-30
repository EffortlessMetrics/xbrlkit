# xbrlkit-validation

Validate inline members, contexts and dimensional data. See the [supported checks](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/docs/STATUS.md).

## 0.1.0-alpha.5 dependency

Use this exact version when it is available in your registry.

```toml
[dependencies]
xbrlkit-validation = "=0.1.0-alpha.5"
```

## Existing alpha.4 applications

Pinning the alpha.4 validator alone can select alpha.5 libraries.
Keep a verified all-alpha.4 application lockfile and build with `--locked`.
Follow the [upgrade guide](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/docs/how-to/alpha5-migration.md) before
using saved profiles with alpha.5.

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.

## SEC required facts in a filing

Use `validate_filing` with the assembled report, parsed members, context declarations and `FilingHeader`.
The operating-company profile selects the forms, accepted DEI namespaces and required names.
For a usable submission form, the packaged profile applies all 14 names on
10-K, ten on 10-Q and nine on an ordinary 8-K. The latter excludes fiscal
year end. This does not evaluate the Item 5.03 dependency. Both shorter
lists omit the annual indicator and three auditor fields. A missing form
leaves all 14 names active. See the [migration notes](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/crates/sec-profile-types/MIGRATION.md)
for updating a saved pack. Only applicable requirements opt into the
additional value comparisons below.
`efm::validate_required_facts` checks concept presence alone. The legacy `validate_html_members` fragment scanner has only lexical names and cannot establish a filing verdict.

| Finding | Level | Meaning |
| --- | --- | --- |
| `SEC.REQUIRED_FACT.<name>` | error | No required expanded name matched. |
| `SEC.PROFILE.REQUIRED_FACT_NAMESPACES` | error | Profile configuration cannot resolve a required name. Required fact checks stop without attributing missing facts to the filer. |
| `SEC.REQUIRED_FACTS.HEADER_UNAVAILABLE` · `SEC.REQUIRED_FACTS.FORM_NOT_DECLARED` | warning | One or more comparisons could not run. |
| `SEC.DEI.NIL` · `SEC.DEI.EMPTY` · `SEC.DEI.REQUIRED_CONTEXT` | error | No usable DocumentType or EntityCentralIndexKey in the required duration. |
| `SEC.REQUIRED_FACTS.VALUE_UNVERIFIED` | error | The parsed member cannot establish the required value. Formatted DocumentType and CIK are outside this supported subset. The raw source and parser warnings remain available. |
| `SEC.DEI.DOCUMENT_TYPE` | error | The value disagrees with the submitted form. An amendment allows the submitted spelling or the spelling without `/A`. A transition retains its `T`. |
| `SEC.DEI.CIK_VALUE` · `SEC.DEI.CIK_CONTEXT` · `SEC.DEI.CIK_SUBMISSION` | error | The CIK must have ten digits, be nonzero, match its context identifier and match a header CIK. A header CIK can omit leading zeroes. |
| `SEC.DEI.PERIOD_END` | warning | DocumentPeriodEndDate disagrees with the header period. |

DocumentPeriodEndDate value, source or context issues are warnings in this comparison.
An entirely absent required name still triggers the existing presence rule.
Other required concepts keep their presence checks.

A required duration has an SEC CIK identifier and no segment or scenario. Match entity,
start and end across DocumentType and CIK even when IDs differ. A matching duration
or a usable DocumentPeriodEndDate can corroborate the header period. When they do,
a multi-day duration must end on that date. A header discrepancy alone remains a
warning. This subset accepts a one-day duration on or after the corroborated date
as a possible submission date. The header lacks the actual submission date, so
the checker cannot confirm it, resolve every competing duration, or distinguish party roles in
`FilingHeader.ciks`. It does not implement the complete SEC form tables, XML Schema
validation, language requirements or unrelated filing rules.

See the SEC staff [April 2026](https://www.sec.gov/files/edgar/filer-information/specifications/xbrl-guide-2026-04-21.pdf#page=15)
and [October 2026](https://www.sec.gov/files/edgar/filer-information/specifications/xbrl-guide-2026-10-23.pdf#page=26)
EDGAR XBRL Guides, sections 3.1 through 3.1.7. Local findings describe this validator's
scope. They do not establish SEC acceptance.

## Sign checks

The negative-value rule checks explicitly prohibited concepts first.
Its local-name heuristic also recognizes count and headcount words
(including plurals) at separators and camel-case boundaries. For example,
`countOfCustomers` and `EmployeeHeadcount` trigger the check.
`AccountsReceivable` and `DiscountRate` allow signed changes unless an
explicit rule prohibits them. A concept name alone cannot establish
every valid sign for an extension taxonomy.
