//! Finding constructors for dimensional validation.
//!
//! They exist so call sites cannot drift apart on rule IDs, severities,
//! messages and member/subject mapping. Dimension and
//! member names embedded in messages or finding fields are canonical
//! expanded-name keys (`{namespace}local`) when validation receives canonical
//! context and taxonomy identities.

use xbrlkit_contexts::DimensionMember;
use xbrlkit_report_types::ValidationFinding;

pub(super) fn missing_context(context_ref: &str, concept: &str) -> ValidationFinding {
    ValidationFinding::new(
        "XBRL.DIMENSION.MISSING_CONTEXT",
        "error",
        format!("Context {context_ref} not found for fact {concept}"),
    )
    .with_member(concept)
    .with_subject(context_ref)
}

pub(super) fn missing_required_dimension(
    concept_qname: &str,
    required_dimension: &str,
    context_id: &str,
) -> ValidationFinding {
    ValidationFinding::new(
        "XBRL.DIMENSION.MISSING_REQUIRED",
        "error",
        format!(
            "Concept {concept_qname} requires dimension {required_dimension} which is missing in context {context_id}"
        ),
    )
    .with_member(concept_qname)
    .with_subject(context_id)
}

pub(super) fn unknown_dimension(dimension: &str, member: &str) -> ValidationFinding {
    ValidationFinding::for_dimension_member(
        "XBRL.DIMENSION.UNKNOWN",
        "error",
        dimension,
        member,
        format!("Unknown dimension: {dimension}"),
    )
}

pub(super) fn invalid_member(
    member: &str,
    dimension: &str,
    domain_qname: &str,
) -> ValidationFinding {
    ValidationFinding::new(
        "XBRL.DIMENSION.INVALID_MEMBER",
        "error",
        format!("Member {member} is not valid for dimension {dimension} in domain {domain_qname}"),
    )
    .with_member(member)
    .with_subject(dimension)
}

pub(super) fn default_member_reported(member: &str, dimension: &str) -> ValidationFinding {
    ValidationFinding::new(
        "XBRL.DIMENSION.DEFAULT_MEMBER_REPORTED",
        "error",
        format!(
            "Member {member} is the default of dimension {dimension}; a context must omit the dimension instead of reporting its default"
        ),
    )
    .with_member(member)
    .with_subject(dimension)
}

pub(super) fn no_domain(dimension: &str, member: &str) -> ValidationFinding {
    ValidationFinding::for_dimension_member(
        "XBRL.DIMENSION.NO_DOMAIN",
        "error",
        dimension,
        member,
        format!("Dimension {dimension} has no domain defined"),
    )
}

/// The value type of a typed dimension is not one that the engine can check.
pub(super) fn typed_value_not_checked(
    dim_member: &DimensionMember,
    value_type: &str,
) -> ValidationFinding {
    ValidationFinding::new(
        "XBRL.DIMENSION.TYPED_VALUE_NOT_CHECKED",
        "info",
        format!(
            "Value of dimension {} was not checked against its type {value_type}",
            dim_member.dimension
        ),
    )
    .with_member(&dim_member.dimension)
}
