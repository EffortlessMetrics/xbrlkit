//! XBRL Dimensions taxonomy support.
//!
//! This crate handles:
//! - Dimension definitions (explicit and typed)
//! - Domain hierarchies (parent-child member relationships)
//! - Hypercubes (collections of dimensions for validation)
//! - Arc roles: hypercube-dimension, dimension-domain, domain-member,
//!   dimension-default, all, notAll

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// A dimension definition (explicit or typed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dimension {
    /// Explicit dimension with a defined domain of members
    Explicit {
        /// Dimension `QName` (e.g., "us-gaap:StatementScenarioAxis")
        qname: String,
        /// Default domain if no member specified
        default_domain: Option<String>,
        /// Whether this dimension is required
        required: bool,
    },
    /// Typed dimension with a value space (e.g., dates, strings)
    Typed {
        /// Dimension `QName`
        qname: String,
        /// Type of the dimension value: `xs:` and the local name for a built-in
        /// XSD type (e.g., "xs:date"). Any other text names a type whose values
        /// cannot be checked, or a domain element whose type is unknown.
        value_type: String,
        /// Whether this dimension is required
        required: bool,
    },
}

impl Dimension {
    /// Get the `QName` of this dimension.
    #[must_use]
    pub fn qname(&self) -> &str {
        match self {
            Self::Explicit { qname, .. } | Self::Typed { qname, .. } => qname,
        }
    }

    /// Check if this is a typed dimension.
    #[must_use]
    pub fn is_typed(&self) -> bool {
        matches!(self, Self::Typed { .. })
    }

    /// Check if this dimension is required.
    #[must_use]
    pub fn is_required(&self) -> bool {
        match self {
            Self::Explicit { required, .. } | Self::Typed { required, .. } => *required,
        }
    }
}

/// A member in a domain hierarchy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DomainMember {
    /// Member `QName` (e.g., "us-gaap:ScenarioActualMember")
    pub qname: String,
    /// Parent member `QName` (None for root members: the domain itself and the
    /// members directly below it)
    pub parent: Option<String>,
    /// Order in the presentation hierarchy
    pub order: i32,
    /// Human-readable label
    pub label: Option<String>,
}

/// A domain containing a hierarchy of members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Domain {
    /// Domain `QName`
    pub qname: String,
    /// Members in this domain (indexed by `QName`)
    pub members: BTreeMap<String, DomainMember>,
    /// Root members (those without parents)
    pub roots: Vec<String>,
}

impl Domain {
    /// Create a new empty domain.
    #[must_use]
    pub fn new(qname: impl Into<String>) -> Self {
        Self {
            qname: qname.into(),
            members: BTreeMap::new(),
            roots: Vec::new(),
        }
    }

    /// Add a member to the domain, replacing an earlier entry for its `QName`.
    pub fn add_member(&mut self, member: DomainMember) {
        let is_root = member.parent.is_none();
        let replaced = self.members.insert(member.qname.clone(), member.clone());
        let was_root = replaced.is_some_and(|previous| previous.parent.is_none());
        if is_root && !was_root {
            self.roots.push(member.qname);
        } else if was_root && !is_root {
            self.roots.retain(|root| *root != member.qname);
        }
    }

    /// Check if a `QName` is a valid member of this domain.
    #[must_use]
    pub fn contains(&self, qname: &str) -> bool {
        self.members.contains_key(qname)
    }

    /// Get all descendants of a member (children, grandchildren, etc.).
    ///
    /// Each descendant is listed once, even when parent links form a cycle; the
    /// member itself is never listed.
    #[must_use]
    pub fn descendants(&self, qname: &str) -> Vec<String> {
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for (member_qname, member) in &self.members {
            if let Some(parent) = &member.parent {
                children.entry(parent).or_default().push(member_qname);
            }
        }

        let mut result = Vec::new();
        let mut pending = vec![qname];
        while let Some(current) = pending.pop() {
            if current != qname {
                result.push(current.to_string());
            }
            // Taking the children visits each member once.
            pending.extend(children.remove(current).into_iter().flatten().rev());
        }
        result
    }

    /// Get the path from root to this member.
    ///
    /// When parent links form a cycle there is no root, and the path starts at
    /// the last member before the cycle repeats.
    #[must_use]
    pub fn path_to(&self, qname: &str) -> Vec<String> {
        let mut path = Vec::new();
        let mut visited = HashSet::new();
        let mut current = qname;

        while let Some(member) = self.members.get(current)
            && visited.insert(current)
        {
            path.push(current.to_string());
            match &member.parent {
                Some(parent) => current = parent,
                None => break,
            }
        }

        path.reverse();
        path
    }
}

/// A hypercube defines which dimensions apply to a concept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Hypercube {
    /// Hypercube `QName`
    pub qname: String,
    /// Dimensions in this hypercube (`QName` -> `is_required`)
    pub dimensions: BTreeMap<String, bool>,
    /// Human-readable label
    pub label: Option<String>,
}

impl Hypercube {
    /// Create a new empty hypercube.
    #[must_use]
    pub fn new(qname: impl Into<String>) -> Self {
        Self {
            qname: qname.into(),
            dimensions: BTreeMap::new(),
            label: None,
        }
    }

    /// Add a dimension to the hypercube.
    pub fn add_dimension(&mut self, qname: impl Into<String>, required: bool) {
        self.dimensions.insert(qname.into(), required);
    }

    /// Get all dimension `QNames`.
    #[must_use]
    pub fn dimension_qnames(&self) -> Vec<String> {
        self.dimensions.keys().cloned().collect()
    }

    /// Get required dimensions.
    #[must_use]
    pub fn required_dimensions(&self) -> Vec<String> {
        self.dimensions
            .iter()
            .filter(|(_, required)| **required)
            .map(|(qname, _)| qname.clone())
            .collect()
    }
}

/// Association between a concept and its hypercubes.
///
/// Holds only the hypercubes attached to the concept itself. Hypercubes that a
/// concept inherits through `domain-member` arcs are not recorded here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ConceptHypercubes {
    /// Concept `QName`
    pub concept_qname: String,
    /// Hypercubes that apply (`QName` -> `is_all`)
    ///
    /// `is_all=true` records an `all` arc: a positive hypercube, which the
    /// concept must be valid against. `is_all=false` records a `notAll` arc:
    /// an excluding hypercube, which the concept must not be valid against.
    /// Neither says whether the hypercube is closed; that is the separate
    /// `xbrldt:closed` attribute, which this model does not hold.
    pub hypercubes: BTreeMap<String, bool>,
}

/// Complete dimension taxonomy for a DTS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DimensionTaxonomy {
    /// All dimensions (indexed by `QName`)
    pub dimensions: BTreeMap<String, Dimension>,
    /// All domains (indexed by `QName`)
    pub domains: BTreeMap<String, Domain>,
    /// All hypercubes (indexed by `QName`)
    pub hypercubes: BTreeMap<String, Hypercube>,
    /// Concept-to-hypercube associations
    pub concept_hypercubes: BTreeMap<String, ConceptHypercubes>,
    /// Dimension to its domains, over all link roles (for explicit dimensions)
    pub dimension_domains: BTreeMap<String, BTreeSet<String>>,
    /// The members a dimension may report, for each dimension whose domains also
    /// hold members that only other dimensions reach. Every other dimension
    /// accepts all members of its domains
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dimension_members: BTreeMap<String, BTreeSet<String>>,
    /// Dimension to its default member, which applies wherever a context does
    /// not report the dimension
    #[serde(default)]
    pub dimension_defaults: BTreeMap<String, String>,
}

impl DimensionTaxonomy {
    /// Create an empty dimension taxonomy.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a dimension.
    pub fn add_dimension(&mut self, dimension: Dimension) {
        self.dimensions
            .insert(dimension.qname().to_string(), dimension);
    }

    /// Add a domain.
    pub fn add_domain(&mut self, domain: Domain) {
        self.domains.insert(domain.qname.clone(), domain);
    }

    /// Add a hypercube.
    pub fn add_hypercube(&mut self, hypercube: Hypercube) {
        self.hypercubes.insert(hypercube.qname.clone(), hypercube);
    }

    /// Associate a concept with a hypercube.
    pub fn associate_concept_hypercube(
        &mut self,
        concept_qname: impl Into<String>,
        hypercube_qname: impl Into<String>,
        is_all: bool,
    ) {
        let concept_qname = concept_qname.into();
        let hypercube_qname = hypercube_qname.into();

        let entry = self
            .concept_hypercubes
            .entry(concept_qname.clone())
            .or_insert_with(|| ConceptHypercubes {
                concept_qname,
                hypercubes: BTreeMap::new(),
            });

        entry.hypercubes.insert(hypercube_qname, is_all);
    }

    /// Link a dimension to a domain, keeping the domains it already has.
    pub fn link_dimension_domain(
        &mut self,
        dimension_qname: impl Into<String>,
        domain_qname: impl Into<String>,
    ) {
        self.dimension_domains
            .entry(dimension_qname.into())
            .or_default()
            .insert(domain_qname.into());
    }

    /// Get hypercubes for a concept.
    #[must_use]
    pub fn hypercubes_for_concept(&self, concept_qname: &str) -> Vec<String> {
        self.concept_hypercubes
            .get(concept_qname)
            .map_or_default(|ch| ch.hypercubes.keys().cloned().collect())
    }

    /// Get all required dimensions for a concept.
    ///
    /// Counts every dimension of a hypercube attached with an `all` arc. A
    /// dimension with a default member is never required, because leaving it
    /// out reports the default. A `notAll` hypercube requires nothing: it
    /// excludes the combinations it matches. This is not hypercube validation:
    /// inherited hypercubes, the exclusions of `notAll` and `xbrldt:closed` are
    /// not considered.
    #[must_use]
    pub fn required_dimensions_for_concept(&self, concept_qname: &str) -> Vec<String> {
        let mut required = BTreeSet::new();

        if let Some(ch) = self.concept_hypercubes.get(concept_qname) {
            for (hypercube_qname, is_all) in &ch.hypercubes {
                if *is_all && let Some(hypercube) = self.hypercubes.get(hypercube_qname) {
                    required.extend(hypercube.dimension_qnames());
                }
            }
        }

        required.retain(|dimension| !self.dimension_defaults.contains_key(dimension));
        required.into_iter().collect()
    }

    /// Validate a dimension-member pair.
    ///
    /// Hypercubes are not considered: a member that the dimension reaches in any
    /// link role is accepted.
    ///
    /// # Errors
    ///
    /// Returns an error if the dimension is unknown or has no domain, or if the
    /// member is the default of an explicit dimension or in none of its
    /// domains.
    pub fn validate_member(
        &self,
        dimension_qname: &str,
        member_qname: &str,
    ) -> Result<(), DimensionValidationError> {
        // Check dimension exists
        let dimension = self.dimensions.get(dimension_qname).ok_or_else(|| {
            DimensionValidationError::UnknownDimension {
                dimension: dimension_qname.to_string(),
            }
        })?;

        // Typed dimensions accept any value of the correct type
        if dimension.is_typed() {
            return Ok(());
        }

        // A context must leave a dimension out to report its default
        // (XBRL Dimensions 1.0 section 2.7.1.2).
        if self
            .dimension_defaults
            .get(dimension_qname)
            .is_some_and(|default| default == member_qname)
        {
            return Err(DimensionValidationError::DefaultMemberReported {
                dimension: dimension_qname.to_string(),
                member: member_qname.to_string(),
            });
        }

        let domains: Vec<&Domain> = self
            .dimension_domains
            .get(dimension_qname)
            .into_iter()
            .flatten()
            .filter_map(|domain_qname| self.domains.get(domain_qname))
            .collect();
        if domains.is_empty() {
            return Err(DimensionValidationError::NoDomain {
                dimension: dimension_qname.to_string(),
            });
        }
        let is_member = self.dimension_members.get(dimension_qname).map_or_else(
            || domains.iter().any(|domain| domain.contains(member_qname)),
            |members| members.contains(member_qname),
        );
        if is_member {
            return Ok(());
        }
        let domains: Vec<&str> = domains.iter().map(|domain| domain.qname.as_str()).collect();
        Err(DimensionValidationError::InvalidMember {
            dimension: dimension_qname.to_string(),
            member: member_qname.to_string(),
            domain: domains.join(", "),
        })
    }
}

/// Errors during dimension validation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DimensionValidationError {
    #[error("unknown dimension: {dimension}")]
    UnknownDimension { dimension: String },

    #[error("dimension {dimension} has no domain defined")]
    NoDomain { dimension: String },

    #[error("invalid member {member} for dimension {dimension} in domain {domain}")]
    InvalidMember {
        dimension: String,
        member: String,
        /// The domains of the dimension, separated by commas
        domain: String,
    },

    #[error("member {member} is the default of dimension {dimension} and must not be reported")]
    DefaultMemberReported { dimension: String, member: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_domain_hierarchy() {
        let mut domain = Domain::new("us-gaap:StatementScenarioDomain");

        domain.add_member(DomainMember {
            qname: "us-gaap:ScenarioActualMember".to_string(),
            parent: None,
            order: 1,
            label: Some("Actual".to_string()),
        });

        domain.add_member(DomainMember {
            qname: "us-gaap:ScenarioBudgetMember".to_string(),
            parent: None,
            order: 2,
            label: Some("Budget".to_string()),
        });

        assert!(domain.contains("us-gaap:ScenarioActualMember"));
        assert!(domain.contains("us-gaap:ScenarioBudgetMember"));
        assert!(!domain.contains("us-gaap:NonExistentMember"));

        assert_eq!(domain.roots.len(), 2);
    }

    #[test]
    fn roots_list_each_parentless_member_once() {
        let member = |qname: &str, parent: Option<&str>| DomainMember {
            qname: qname.to_string(),
            parent: parent.map(str::to_string),
            ..DomainMember::default()
        };
        let mut domain = Domain::new("Domain");
        for added in [
            member("A", None),
            member("B", None),
            member("A", None),
            member("B", Some("A")),
        ] {
            domain.add_member(added);
        }
        assert_eq!(domain.roots, ["A"]);

        domain.add_member(member("B", None));
        assert_eq!(domain.roots, ["A", "B"]);
    }

    #[test]
    fn hierarchy_queries_end_on_parent_cycles() {
        let mut domain = Domain::new("Domain");
        for (qname, parent) in [
            ("A", Some("C")),
            ("B", Some("A")),
            ("C", Some("B")),
            ("D", Some("B")),
            ("Self", Some("Self")),
        ] {
            domain.add_member(DomainMember {
                qname: qname.to_string(),
                parent: parent.map(str::to_string),
                ..DomainMember::default()
            });
        }
        assert_eq!(domain.descendants("A"), ["B", "C", "D"]);
        assert_eq!(domain.path_to("D"), ["C", "A", "B", "D"]);
        assert_eq!(domain.descendants("Self"), [""; 0]);
        assert_eq!(domain.path_to("Self"), ["Self"]);
    }

    #[test]
    fn hierarchy_queries_handle_deep_domains() {
        let mut domain = Domain::new("Domain");
        for depth in 0..100_000_u32 {
            domain.add_member(DomainMember {
                qname: depth.to_string(),
                parent: depth.checked_sub(1).map(|parent| parent.to_string()),
                ..DomainMember::default()
            });
        }
        assert_eq!(domain.descendants("0").len(), 99_999);
        assert_eq!(domain.path_to("99999").len(), 100_000);
    }

    #[test]
    fn an_excluding_hypercube_requires_no_dimension() {
        let mut taxonomy = DimensionTaxonomy::new();
        let mut hypercube = Hypercube::new("Table");
        hypercube.add_dimension("Axis", true);
        taxonomy.add_hypercube(hypercube);

        taxonomy.associate_concept_hypercube("Excluded", "Table", false);
        taxonomy.associate_concept_hypercube("Included", "Table", true);
        assert_eq!(
            taxonomy.required_dimensions_for_concept("Excluded"),
            [""; 0]
        );
        assert_eq!(
            taxonomy.required_dimensions_for_concept("Included"),
            ["Axis"]
        );
    }

    #[test]
    fn test_hypercube_dimensions() {
        let mut hypercube = Hypercube::new("us-gaap:StatementTable");

        hypercube.add_dimension("us-gaap:StatementScenarioAxis", true);
        hypercube.add_dimension("us-gaap:StatementPeriodAxis", false);

        assert_eq!(hypercube.dimension_qnames().len(), 2);
        assert_eq!(hypercube.required_dimensions().len(), 1);
        assert!(
            hypercube
                .required_dimensions()
                .contains(&"us-gaap:StatementScenarioAxis".to_string())
        );
    }

    #[test]
    fn test_dimension_taxonomy() {
        let mut taxonomy = DimensionTaxonomy::new();

        // Add dimension
        taxonomy.add_dimension(Dimension::Explicit {
            qname: "us-gaap:StatementScenarioAxis".to_string(),
            default_domain: Some("us-gaap:StatementScenarioDomain".to_string()),
            required: true,
        });

        // Add domain
        let mut domain = Domain::new("us-gaap:StatementScenarioDomain");
        domain.add_member(DomainMember {
            qname: "us-gaap:ScenarioActualMember".to_string(),
            parent: None,
            order: 1,
            label: None,
        });
        taxonomy.add_domain(domain);

        // Link dimension to domain
        taxonomy.link_dimension_domain(
            "us-gaap:StatementScenarioAxis",
            "us-gaap:StatementScenarioDomain",
        );

        // Validate valid member
        assert!(
            taxonomy
                .validate_member(
                    "us-gaap:StatementScenarioAxis",
                    "us-gaap:ScenarioActualMember"
                )
                .is_ok()
        );

        // Validate invalid member
        assert!(
            taxonomy
                .validate_member("us-gaap:StatementScenarioAxis", "us-gaap:InvalidMember")
                .is_err()
        );
    }
}

mod dts;

pub use dts::{DtsDescriptor, NamespaceMapping};
