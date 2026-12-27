//! Filing-only DEI checks. The EDGAR XBRL Guide (2026), §§3.1–3.1.7,
//! distinguishes a required duration from other occurrences of a concept.
use super::{FilingRunInput, validate_required_facts, validate_required_facts_for_form};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use xbrlkit_contexts::{Context, Period};
use xbrlkit_inline::InlineFact;
use xbrlkit_profiles::{ProfilePack, base_form};
use xbrlkit_report_types::{Fact, ValidationFinding};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Document,
    Identifier,
    EndDate,
}

impl Field {
    // Resolve only profile declarations. Never infer a namespace from an
    // observed prefix, local name, instance declaration or calendar year.
    fn resolve(name: &str, profile: &ProfilePack) -> Option<(Self, Vec<String>)> {
        let dei = profile.required_fact_namespaces.get("dei")?;
        let (local, keys) = if let Some(rest) = name.strip_prefix('{') {
            let (ns, local) = rest.split_once('}')?;
            if !dei.iter().any(|n| n == ns) {
                return None;
            }
            (local, vec![name.to_owned()])
        } else {
            let (prefix, local) = name.split_once(':')?;
            let accepted = profile.required_fact_namespaces.get(prefix)?;
            if accepted.is_empty() || !accepted.iter().all(|n| dei.contains(n)) {
                return None;
            }
            (
                local,
                accepted
                    .iter()
                    .map(|ns| format!("{{{ns}}}{local}"))
                    .collect(),
            )
        };
        let field = match local {
            "DocumentType" => Self::Document,
            "EntityCentralIndexKey" => Self::Identifier,
            "DocumentPeriodEndDate" => Self::EndDate,
            _ => return None,
        };
        Some((field, keys))
    }
}

// SEC contexts have a fixed identifier scheme. Compare declarations, never
// the spelling or document order of their IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Duration<'a> {
    entity: &'a str,
    start: &'a str,
    end: &'a str,
}

fn required_duration(context: &Context) -> Option<Duration<'_>> {
    if context.entity_segment.is_some()
        || context.scenario.is_some()
        || context.entity.scheme != "http://www.sec.gov/CIK"
        || context.entity.value.is_empty()
    {
        return None;
    }
    match &context.period {
        Period::Duration { start, end } if !start.is_empty() && !end.is_empty() && start <= end => {
            Some(Duration {
                entity: &context.entity.value,
                start,
                end,
            })
        }
        _ => None,
    }
}

fn digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn compact_date(value: &str) -> Option<String> {
    if value.len() != 10 || value.as_bytes()[4] != b'-' || value.as_bytes()[7] != b'-' {
        return None;
    }
    let ymd = value.replace('-', "");
    (ymd.len() == 8 && digits(&ymd)).then_some(ymd)
}

fn date_matches(value: &str, ymd: &str) -> bool {
    compact_date(value).as_deref() == Some(ymd)
}

impl Duration<'_> {
    fn eligible_on(self, ymd: &str) -> bool {
        // §3.1 allows a one-day submission context. FilingHeader omits the
        // submission date. In this subset a day before the corroborated
        // reporting date cannot substitute for the reporting duration.
        compact_date(self.end)
            .is_some_and(|end| end == ymd || (self.start == self.end && end.as_str() > ymd))
    }
}

struct Header<'a> {
    form: Option<String>,
    ciks: Vec<String>,
    submitted_ciks: &'a [String],
    period: Option<&'a str>,
}

impl<'a> Header<'a> {
    fn read(input: &'a FilingRunInput<'_>) -> Self {
        let h = input.header;
        Self {
            form: h
                .and_then(|h| h.form.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_uppercase),
            submitted_ciks: h.map_or(&[], |h| h.ciks.as_slice()),
            ciks: h
                .into_iter()
                .flat_map(|h| &h.ciks)
                .map(|s| s.trim())
                .filter(|s| s.len() <= 10 && digits(s))
                .map(|s| format!("{s:0>10}"))
                .collect(),
            period: h
                .and_then(|h| h.period_of_report.as_deref())
                .map(str::trim)
                .filter(|s| s.len() == 8 && digits(s)),
        }
    }

    fn unavailable(&self, fields: &BTreeMap<Field, Vec<&Fact>>) -> Option<ValidationFinding> {
        let mut missing = Vec::new();
        if fields.contains_key(&Field::Document) && self.form.is_none() {
            missing.push("form");
        }
        if fields.contains_key(&Field::Identifier) && self.ciks.is_empty() {
            missing.push("ciks");
        }
        if fields.contains_key(&Field::EndDate) && self.period.is_none() {
            missing.push("period_of_report");
        }
        let fields = missing.join(", ");
        (!missing.is_empty()).then(|| {
            ValidationFinding::new(
                "SEC.REQUIRED_FACTS.HEADER_UNAVAILABLE",
                "warning",
                format!(
                    "Missing or unusable FilingHeader fields prevented DEI comparisons: {fields}"
                ),
            )
            .with_subject("FilingHeader")
        })
    }
}

fn finding(
    fact: &Fact,
    id: &str,
    severity: &str,
    reason: impl std::fmt::Display,
) -> ValidationFinding {
    ValidationFinding::for_fact(
        id,
        severity,
        fact,
        format!(
            "{} in context {:?} with value {:?}: {reason}",
            fact.concept, fact.context_ref, fact.value
        ),
    )
}

// One usable occurrence suffices even if a second occurrence has exactly
// the same flattened fields. Index by source evidence, not report position.
type SourceKey<'a> = (&'a str, &'a str, &'a str, &'a str);
type Sources<'a> = BTreeMap<SourceKey<'a>, &'a InlineFact>;

fn sources<'a>(input: &'a FilingRunInput<'_>, names: &BTreeSet<String>) -> Sources<'a> {
    let mut sources = Sources::new();
    for member in input.members {
        for f in &member.facts {
            if f.element != "nonNumeric" || f.nil || !names.contains(&f.concept) {
                continue;
            }
            let key = (
                member.member.as_str(),
                f.concept.as_str(),
                f.context_ref.as_deref().unwrap_or_default(),
                f.value.as_str(),
            );
            // Keep an unformatted source first. Among formatted sources,
            // prefer a changed value over the raw fallback of a failed transform.
            let best = sources.entry(key).or_insert(f);
            if f.format.is_none()
                || (best.format.is_some()
                    && best.raw.trim() == best.value
                    && f.raw.trim() != f.value)
            {
                *best = f;
            }
        }
    }
    sources
}

fn value_issue(fact: &Fact, field: Field, sources: &Sources<'_>) -> Option<ValidationFinding> {
    let severity = if field == Field::EndDate {
        "warning"
    } else {
        "error"
    };
    let reject = |id: &str, reason: &str| Some(finding(fact, id, severity, reason));
    if fact.nil {
        return reject("SEC.DEI.NIL", "the required fact is nil");
    }
    if fact.value.trim().is_empty() {
        return reject("SEC.DEI.EMPTY", "the required fact is blank");
    }

    let key = (
        fact.member.as_str(),
        fact.concept.as_str(),
        fact.context_ref.as_str(),
        fact.value.as_str(),
    );
    let Some(source) = sources.get(&key) else {
        return reject(
            "SEC.REQUIRED_FACTS.VALUE_UNVERIFIED",
            "no matching inline non-numeric source",
        );
    };
    // There is no per-fact transformation status in the report. The supported
    // DocumentType and CIK forms use unformatted text. Only use a formatted
    // date when extraction changed its text: rejected formats keep trimmed
    // source text, which cannot establish that a transformation succeeded.
    if let Some(format) = &source.format
        && (field != Field::EndDate || source.raw.trim() == source.value)
    {
        return reject(
            "SEC.REQUIRED_FACTS.VALUE_UNVERIFIED",
            &format!(
                "cannot verify required value from format {format:?}, raw text {:?}, inline order {}",
                source.raw, source.order
            ),
        );
    }
    None
}

fn compare(
    fact: &Fact,
    field: Field,
    entity: &str,
    h: &Header<'_>,
    out: &mut Vec<ValidationFinding>,
) {
    match field {
        Field::Document => {
            // base_form selects coverage, not the value. Retain the T on
            // transitions. An amendment can report either spelling.
            if let Some(form) = h.form.as_deref()
                && fact.value != form
                && form.strip_suffix("/A") != Some(fact.value.as_str())
            {
                out.push(finding(
                    fact,
                    "SEC.DEI.DOCUMENT_TYPE",
                    "error",
                    format_args!("not permitted by FilingHeader.form {form:?}"),
                ));
            }
        }
        Field::Identifier => {
            if fact.value.len() != 10 || !digits(&fact.value) || fact.value == "0000000000" {
                out.push(finding(
                    fact,
                    "SEC.DEI.CIK_VALUE",
                    "error",
                    "expected a nonzero ten-digit CIK",
                ));
                return;
            }
            if fact.value != entity {
                let reason = format!(
                    "does not match context entity identifier {entity:?} (http://www.sec.gov/CIK)"
                );
                out.push(finding(fact, "SEC.DEI.CIK_CONTEXT", "error", reason));
            }
            if !h.ciks.is_empty() && !h.ciks.contains(&fact.value) {
                out.push(finding(
                    fact,
                    "SEC.DEI.CIK_SUBMISSION",
                    "error",
                    format_args!(
                        "does not match any FilingHeader.ciks entry {:?}",
                        h.submitted_ciks
                    ),
                ));
            }
        }
        Field::EndDate => {
            if let Some(ymd) = h.period
                && !date_matches(&fact.value, ymd)
            {
                out.push(finding(
                    fact,
                    "SEC.DEI.PERIOD_END",
                    "warning",
                    format_args!("does not match FilingHeader.period_of_report {ymd:?}"),
                ));
            }
        }
    }
}

fn context_issue(
    fact: &Fact,
    field: Field,
    context: Option<&Context>,
    documents: &BTreeMap<Duration<'_>, &str>,
    report_end: Option<&str>,
) -> ValidationFinding {
    use std::fmt::Write as _;
    let mut reason = String::from("expected an SEC CIK duration without segment or scenario");
    if let Some(end) = report_end {
        let _ = write!(reason, " for FilingHeader.period_of_report {end}");
    }
    if !documents.is_empty() {
        let _ = write!(reason, ", matching DocumentType in {documents:?}");
    }
    if let Some(c) = context {
        let _ = write!(
            reason,
            ". Found entity {:?}, period {:?}, segment={}, scenario={}",
            c.entity,
            c.period,
            c.entity_segment.is_some(),
            c.scenario.is_some()
        );
    } else {
        reason.push_str(". Context not found");
    }
    let severity = if field == Field::EndDate {
        "warning"
    } else {
        "error"
    };
    finding(fact, "SEC.DEI.REQUIRED_CONTEXT", severity, reason)
}

fn check_values(
    input: &FilingRunInput<'_>,
    h: &Header<'_>,
    fields: &BTreeMap<Field, Vec<&Fact>>,
    sources: &Sources<'_>,
    out: &mut Vec<ValidationFinding>,
) {
    // Select durations before testing DocumentType or CIK values. The
    // report can corroborate the header period via a duration or via a
    // usable date value, even when all three facts share a stale context.
    // A header date discrepancy on its own remains a warning.
    let duration = |fact: &Fact| {
        input
            .contexts
            .get(&fact.context_ref)
            .and_then(required_duration)
    };
    let report_end = h.period.filter(|ymd| {
        fields.iter().any(|(&field, facts)| {
            facts.iter().any(|f| {
                duration(f).is_some_and(|d| {
                    date_matches(d.end, ymd)
                        || (field == Field::EndDate
                            && date_matches(&f.value, ymd)
                            && value_issue(f, field, sources).is_none())
                })
            })
        })
    });
    // Field order puts DocumentType first. Its eligible declarations anchor
    // the other required durations (EDGAR sevFacts, §3.1 of the guide).
    let mut documents = BTreeMap::new();
    for (&field, facts) in fields {
        let mut accepted = false;
        let mut rejected = None;
        for &fact in facts {
            let Some(key) = duration(fact) else {
                continue;
            };
            if report_end.is_some_and(|ymd| !key.eligible_on(ymd)) {
                continue;
            }
            if field != Field::Document && !documents.is_empty() && !documents.contains_key(&key) {
                continue;
            }
            if let Some(issue) = value_issue(fact, field, sources) {
                rejected.get_or_insert(issue);
                continue;
            }
            accepted = true;
            if field == Field::Document {
                documents.insert(key, fact.context_ref.as_str());
            }
            compare(fact, field, key.entity, h, out);
        }
        if !accepted && let Some(fact) = facts.first() {
            out.push(rejected.unwrap_or_else(|| {
                context_issue(
                    fact,
                    field,
                    input.contexts.get(&fact.context_ref),
                    &documents,
                    report_end,
                )
            }));
        }
    }
}

// The presence check is also used with fragment scans. Only canonical
// names are evidence here. Parsed filings normally borrow the whole slice.
fn presence(input: &FilingRunInput<'_>, form: Option<&str>) -> Vec<ValidationFinding> {
    let facts = input.report.facts.as_slice();
    let canonical = |f: &Fact| f.concept.starts_with('{') || !f.concept.contains(':');
    let usable: Cow<'_, [Fact]> = if facts.iter().all(canonical) {
        Cow::Borrowed(facts)
    } else {
        Cow::Owned(facts.iter().filter(|f| canonical(f)).cloned().collect())
    };
    match form {
        Some(form) => validate_required_facts_for_form(&usable, form, input.profile),
        None => validate_required_facts(&usable, input.profile),
    }
}

pub(super) fn validate(input: &FilingRunInput<'_>) -> Vec<ValidationFinding> {
    let profile = input.profile;
    if profile.required_facts.is_empty() && profile.required_fact_forms.is_empty() {
        return Vec::new();
    }
    let h = Header::read(input);
    let mut out = presence(input, h.form.as_deref());
    if out.iter().any(|f| f.rule_id.starts_with("SEC.PROFILE.")) {
        return out;
    }
    let required: Vec<_> = h.form.as_ref().map_or_else(
        || profile.required_facts.iter().map(String::as_str).collect(),
        |form| profile.required_facts_for(form).collect(),
    );
    // A directly constructed profile on a provider without preflight may
    // lack the DEI map. A name cannot be reported absent in that case.
    let needs_dei = required.iter().any(|&name| {
        matches!(
            name,
            "dei:DocumentType" | "dei:EntityCentralIndexKey" | "dei:DocumentPeriodEndDate"
        )
    });
    if needs_dei
        && profile
            .required_fact_namespaces
            .get("dei")
            .is_none_or(|uris| {
                uris.is_empty()
                    || uris
                        .iter()
                        .any(|s| s.is_empty() || s.contains(char::is_whitespace))
            })
    {
        let reason = "Cannot resolve required DEI concepts. Check required_fact_namespaces.dei in the profile.";
        return vec![
            ValidationFinding::new("SEC.PROFILE.REQUIRED_FACT_NAMESPACES", "error", reason)
                .with_subject(&profile.id),
        ];
    }
    let mut fields = BTreeMap::new();
    let mut names = BTreeSet::new();
    for name in required {
        if let Some((field, keys)) = Field::resolve(name, profile) {
            let matches = input
                .report
                .facts
                .iter()
                .filter(|f| keys.contains(&f.concept));
            fields.entry(field).or_insert_with(Vec::new).extend(matches);
            names.extend(keys);
        }
    }
    if fields.is_empty()
        || out
            .iter()
            .any(|f| f.rule_id == "SEC.REQUIRED_FACTS.FORM_NOT_DECLARED")
    {
        return out;
    }

    if let Some(form) = h.form.as_ref()
        && !profile.forms.contains(&base_form(form))
    {
        let scoped: Vec<_> = profile.required_fact_forms.keys().collect();
        let message = format!(
            "Profile {:?} does not declare form {form:?}. DEI values and form-specific requirements were not checked. Scoped facts: {scoped:?}",
            profile.id
        );
        out.push(
            ValidationFinding::new("SEC.REQUIRED_FACTS.FORM_NOT_DECLARED", "warning", message)
                .with_subject(form),
        );
        return out;
    }
    if let Some(warning) = h.unavailable(&fields) {
        out.push(warning);
    }
    check_values(input, &h, &fields, &sources(input, &names), &mut out);
    out
}
