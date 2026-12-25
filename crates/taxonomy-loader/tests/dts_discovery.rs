//! Which documents the loader follows to find definition relationships, and
//! how it joins the relationships it finds.

use xbrlkit_taxonomy_loader::{Dimension, DimensionTaxonomy, TaxonomyLoader, TaxonomyLoaderError};

/// Schema declaring `Table`, `Axis`, `OtherAxis`, `Domain`, `OtherDomain` and
/// the members, with `appinfo` in its annotation.
fn schema(appinfo: &str) -> String {
    let members = ["Domain", "OtherDomain", "Parent", "Child", "OtherChild"]
        .map(|name| format!(r#"<xs:element name="{name}" id="t_{name}" type="xs:string"/>"#))
        .concat();
    format!(
        r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
    xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
    xmlns:link="http://www.xbrl.org/2003/linkbase"
    xmlns:xlink="http://www.w3.org/1999/xlink"
    targetNamespace="urn:t">
  <xs:annotation><xs:appinfo>{appinfo}</xs:appinfo></xs:annotation>
  <xs:element name="Table" id="t_Table" substitutionGroup="xbrldt:hypercubeItem"/>
  <xs:element name="Axis" id="t_Axis" substitutionGroup="xbrldt:dimensionItem"/>
  <xs:element name="OtherAxis" id="t_OtherAxis" substitutionGroup="xbrldt:dimensionItem"/>
  {members}
</xs:schema>"#
    )
}

/// A definition link in `role` with one locator per name in `schema` and the
/// arcs `(arcrole, from, to)`. An arcrole can be followed by a space and more
/// attributes of the arc.
fn definition_link(role: &str, schema: &str, arcs: &[(&str, &str, &str)]) -> String {
    let locators = arcs.iter().flat_map(|(_, from, to)| [from, to]).map(|name| {
        format!(
            r#"<link:loc xlink:type="locator" xlink:href="{schema}#t_{name}" xlink:label="{name}"/>"#
        )
    });
    let arcs = arcs.iter().map(|(arcrole, from, to)| {
        let (arcrole, attributes) = arcrole.split_once(' ').unwrap_or((arcrole, ""));
        format!(
            r#"<link:definitionArc xlink:type="arc" xlink:from="{from}" xlink:to="{to}"
                xlink:arcrole="http://xbrl.org/int/dim/arcrole/{arcrole}" {attributes}/>"#
        )
    });
    let children: Vec<String> = locators.chain(arcs).collect();
    format!(
        r#"<link:definitionLink xlink:type="extended" xlink:role="urn:role:{role}">{}</link:definitionLink>"#,
        children.concat()
    )
}

fn linkbase(links: &str) -> String {
    format!(
        r#"<link:linkbase xmlns:link="http://www.xbrl.org/2003/linkbase"
    xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
    xmlns:xlink="http://www.w3.org/1999/xlink">{links}</link:linkbase>"#
    )
}

fn linkbase_ref(kind: &str, href: &str) -> String {
    format!(
        r#"<link:linkbaseRef xlink:type="simple" xlink:href="{href}"
            xlink:role="http://www.xbrl.org/2003/role/{kind}LinkbaseRef"/>"#
    )
}

/// Writes the documents below one directory and loads the first.
fn load(documents: &[(&str, &str)]) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
    let dir = tempfile::tempdir().expect("temp dir");
    for (name, content) in documents {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        std::fs::write(path, content).expect("write document");
    }
    let entry = dir.path().join(documents[0].0);
    TaxonomyLoader::offline().load(&entry.to_string_lossy())
}

fn accepts(taxonomy: &DimensionTaxonomy, axis: &str, member: &str) -> bool {
    taxonomy
        .validate_member(&format!("{{urn:t}}{axis}"), &format!("{{urn:t}}{member}"))
        .is_ok()
}

const AXIS_ARCS: &[(&str, &str, &str)] = &[
    ("hypercube-dimension", "Table", "Axis"),
    ("dimension-domain", "Axis", "Domain"),
    ("domain-member", "Domain", "Parent"),
];

#[test]
fn definition_linkbases_are_selected_by_role_not_by_filename() {
    let definitions = linkbase(&definition_link("a", "entry.xsd", AXIS_ARCS));
    for reference in [
        linkbase_ref("definition", "x-def-2024.xml"),
        // Without a role the content is unknown, so the linkbase is read.
        r#"<link:linkbaseRef xlink:type="simple" xlink:href="x-def-2024.xml"/>"#.to_string(),
    ] {
        let taxonomy = load(&[
            ("entry.xsd", &schema(&reference)),
            ("x-def-2024.xml", &definitions),
        ])
        .expect("definition linkbase loads");
        assert!(accepts(&taxonomy, "Axis", "Parent"), "{reference}");
        assert!(!accepts(&taxonomy, "Axis", "Child"), "{reference}");
    }
}

#[test]
fn other_linkbases_are_not_read_even_when_named_like_a_definition_linkbase() {
    for kind in ["label", "presentation", "calculation", "reference"] {
        // The document is absent, so reading it would fail the load.
        load(&[(
            "entry.xsd",
            &schema(&linkbase_ref(kind, "definition_def.xml")),
        )])
        .unwrap_or_else(|error| panic!("{kind} linkbase was read: {error}"));
    }
}

#[test]
fn missing_definition_linkbase_fails_the_load() {
    let error = load(&[(
        "entry.xsd",
        &schema(&linkbase_ref("definition", "x-def-2024.xml")),
    )])
    .expect_err("missing definition linkbase");
    assert!(error.to_string().contains("x-def-2024.xml"), "{error}");
}

#[test]
fn embedded_and_external_definition_linkbases_load_the_same_taxonomy() {
    let external = load(&[
        ("entry.xsd", &schema(&linkbase_ref("definition", "d.xml"))),
        (
            "d.xml",
            &linkbase(&definition_link("a", "entry.xsd", AXIS_ARCS)),
        ),
    ])
    .expect("external linkbase");
    // A fragment-only locator names the schema the linkbase is embedded in.
    let embedded = load(&[(
        "entry.xsd",
        &schema(&linkbase(&definition_link("a", "", AXIS_ARCS))),
    )])
    .expect("embedded linkbase");

    assert_eq!(embedded, external);
    assert!(accepts(&embedded, "Axis", "Parent"));
    assert!(!accepts(&embedded, "Axis", "Child"));
}

#[test]
fn schemas_reached_only_through_definition_locators_are_loaded() {
    let entry = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
        xmlns:link="http://www.xbrl.org/2003/linkbase"
        xmlns:xlink="http://www.w3.org/1999/xlink" targetNamespace="urn:entry">
      <xs:annotation><xs:appinfo>
        <link:linkbaseRef xlink:type="simple" xlink:href="d.xml"/>
      </xs:appinfo></xs:annotation>
    </xs:schema>"#;
    let definitions = linkbase(&definition_link("a", "base.xsd", AXIS_ARCS));

    // The target refers back to the linkbase it was found through.
    let taxonomy = load(&[
        ("entry.xsd", entry),
        ("d.xml", &definitions),
        ("base.xsd", &schema(&linkbase_ref("definition", "d.xml"))),
    ])
    .expect("locator target loads");
    assert!(accepts(&taxonomy, "Axis", "Parent"));
    assert_eq!(
        taxonomy.hypercubes["{urn:t}Table"].dimension_qnames(),
        ["{urn:t}Axis"]
    );
    assert_eq!(taxonomy.domains.len(), 1, "{:?}", taxonomy.domains);

    let error =
        load(&[("entry.xsd", entry), ("d.xml", &definitions)]).expect_err("missing locator target");
    assert!(error.to_string().contains("base.xsd"), "{error}");
}

#[test]
fn a_schema_and_its_linkbase_can_refer_to_each_other_across_directories() {
    for (entry, linkbase_name, to_linkbase, to_entry) in [
        ("s/a.xsd", "lb/a.xml", "../lb/a.xml", "../s/a.xsd"),
        ("entry.xsd", "def/d.xml", "def/d.xml", "../entry.xsd"),
    ] {
        let taxonomy = load(&[
            (entry, &schema(&linkbase_ref("definition", to_linkbase))),
            (
                linkbase_name,
                &linkbase(&definition_link("a", to_entry, AXIS_ARCS)),
            ),
        ])
        .unwrap_or_else(|error| panic!("{entry}: {error}"));
        assert!(accepts(&taxonomy, "Axis", "Parent"), "{entry}");
    }
}

#[test]
fn chains_through_locators_count_toward_the_import_limit() {
    // Schema `n` refers to linkbase `n`, which locates schema `n + 1`.
    let documents: Vec<(String, String)> = (1..=129)
        .flat_map(|n| {
            let reference = linkbase_ref("definition", &format!("{n}.xml"));
            let link = definition_link("a", &format!("{}.xsd", n + 1), AXIS_ARCS);
            [
                (format!("{n}.xsd"), schema(&reference)),
                (format!("{n}.xml"), linkbase(&link)),
            ]
        })
        .collect();
    let mut documents: Vec<(&str, &str)> = documents
        .iter()
        .map(|(name, content)| (name.as_str(), content.as_str()))
        .collect();
    let error = load(&documents).expect_err("chain beyond the limit");
    assert!(
        matches!(&error, TaxonomyLoaderError::InvalidSchemaRef(message)
            if message.contains("import chain is longer")),
        "{error}"
    );

    let last = schema("");
    documents.truncate(2 * 127);
    documents.push(("128.xsd", &last));
    load(&documents).expect("chain at the limit");
}

#[test]
fn members_join_their_domains_whatever_the_arc_and_document_order() {
    // `Parent` is a member of both domains. Each role puts one child below it,
    // and the arcs that reach `Parent` come last, in a later linkbase.
    let children = linkbase(
        &(definition_link("a", "entry.xsd", &[("domain-member", "Parent", "Child")])
            + &definition_link(
                "b",
                "entry.xsd",
                &[("domain-member", "Parent", "OtherChild")],
            )),
    );
    let domains = linkbase(
        &(definition_link(
            "a",
            "entry.xsd",
            &[
                ("domain-member", "Domain", "Parent"),
                ("dimension-domain", "Axis", "Domain"),
            ],
        ) + &definition_link(
            "b",
            "entry.xsd",
            &[
                ("domain-member", "OtherDomain", "Parent"),
                ("dimension-domain", "OtherAxis", "OtherDomain"),
            ],
        )),
    );
    let taxonomy = load(&[
        (
            "entry.xsd",
            &schema(
                &(linkbase_ref("definition", "children.xml")
                    + &linkbase_ref("definition", "domains.xml")),
            ),
        ),
        ("children.xml", &children),
        ("domains.xml", &domains),
    ])
    .expect("load");

    for (axis, child, foreign) in [
        ("Axis", "Child", "OtherChild"),
        ("OtherAxis", "OtherChild", "Child"),
    ] {
        assert!(accepts(&taxonomy, axis, "Parent"), "{axis}");
        assert!(accepts(&taxonomy, axis, child), "{axis}");
        assert!(!accepts(&taxonomy, axis, foreign), "{axis}");
    }
    let child = &taxonomy.domains["{urn:t}Domain"].members["{urn:t}Child"];
    assert_eq!(child.parent.as_deref(), Some("{urn:t}Parent"));
}

#[test]
fn member_networks_continue_in_the_target_role_and_tolerate_cycles() {
    let links = definition_link(
        "a",
        "entry.xsd",
        &[
            (
                r#"dimension-domain xbrldt:targetRole="urn:role:b""#,
                "Axis",
                "Domain",
            ),
            ("domain-member", "Domain", "OtherChild"),
        ],
    ) + &definition_link(
        "b",
        "entry.xsd",
        &[
            ("domain-member", "Domain", "Parent"),
            ("domain-member", "Parent", "Child"),
            ("domain-member", "Child", "Parent"),
            ("domain-member", "Child", "Domain"),
        ],
    );
    let taxonomy = load(&[
        ("entry.xsd", &schema(&linkbase_ref("definition", "d.xml"))),
        ("d.xml", &linkbase(&links)),
    ])
    .expect("load");

    assert!(accepts(&taxonomy, "Axis", "Child"));
    assert!(!accepts(&taxonomy, "Axis", "OtherChild"));
    let domain = &taxonomy.domains["{urn:t}Domain"];
    assert_eq!(domain.roots, ["{urn:t}Domain", "{urn:t}Parent"]);
    assert_eq!(
        domain.path_to("{urn:t}Child"),
        ["{urn:t}Parent", "{urn:t}Child"]
    );
}

type Arc<'a> = (&'a str, &'a str, &'a str);

/// Loads one linkbase holding a definition link per `(role, arcs)`.
fn load_links(links: &[(&str, &[Arc<'_>])]) -> DimensionTaxonomy {
    let links: Vec<String> = links
        .iter()
        .map(|(role, arcs)| definition_link(role, "entry.xsd", arcs))
        .collect();
    load(&[
        ("entry.xsd", &schema(&linkbase_ref("definition", "d.xml"))),
        ("d.xml", &linkbase(&links.concat())),
    ])
    .expect("load")
}

#[test]
fn a_dimension_keeps_the_domains_of_every_role() {
    let taxonomy = load_links(&[
        (
            "a",
            &[
                ("dimension-domain", "Axis", "Domain"),
                ("domain-member", "Domain", "Child"),
            ],
        ),
        (
            "b",
            &[
                ("dimension-domain", "Axis", "OtherDomain"),
                ("domain-member", "OtherDomain", "OtherChild"),
            ],
        ),
    ]);
    assert!(accepts(&taxonomy, "Axis", "Child"));
    assert!(accepts(&taxonomy, "Axis", "OtherChild"));
    assert!(!accepts(&taxonomy, "Axis", "Parent"));
}

#[test]
fn axes_that_share_a_domain_keep_their_own_members() {
    let unusable = r#"dimension-domain xbrldt:usable="false""#;
    let first: (&str, &[Arc<'_>]) = (
        "a",
        &[
            ("dimension-domain", "Axis", "Domain"),
            ("domain-member", "Domain", "Child"),
        ],
    );
    let taxonomy = load_links(&[
        first,
        (
            "b",
            &[
                (unusable, "OtherAxis", "Domain"),
                ("domain-member", "Domain", "OtherChild"),
            ],
        ),
    ]);
    for (axis, accepted, rejected) in [
        ("Axis", ["Domain", "Child"].as_slice(), "OtherChild"),
        ("OtherAxis", &["OtherChild"], "Child"),
    ] {
        for member in accepted {
            assert!(accepts(&taxonomy, axis, member), "{axis} {member}");
        }
        assert!(!accepts(&taxonomy, axis, rejected), "{axis}");
    }
    assert!(!accepts(&taxonomy, "OtherAxis", "Domain"));

    // Every role of one axis counts, and equal networks need no record.
    let taxonomy = load_links(&[
        first,
        (
            "b",
            &[
                ("dimension-domain", "Axis", "Domain"),
                ("domain-member", "Domain", "OtherChild"),
            ],
        ),
    ]);
    assert!(accepts(&taxonomy, "Axis", "Child"));
    assert!(accepts(&taxonomy, "Axis", "OtherChild"));
    assert!(taxonomy.dimension_members.is_empty());
}

#[test]
fn members_are_ordered_by_the_number_in_their_order_attribute() {
    // `Child` is below `Parent` and, at the same distance, below `OtherChild`.
    let taxonomy = load_links(&[(
        "a",
        &[
            ("dimension-domain", "Axis", "Domain"),
            (r#"domain-member order="10""#, "Domain", "OtherChild"),
            (r#"domain-member order="2""#, "Domain", "Parent"),
            (r#"domain-member order="1.5""#, "Domain", "OtherDomain"),
            ("domain-member", "OtherChild", "Child"),
            ("domain-member", "Parent", "Child"),
        ],
    )]);
    let domain = &taxonomy.domains["{urn:t}Domain"];
    assert_eq!(
        domain.roots,
        ["Domain", "OtherDomain", "Parent", "OtherChild"].map(|name| format!("{{urn:t}}{name}"))
    );
    assert_eq!(
        domain.members["{urn:t}Child"].parent.as_deref(),
        Some("{urn:t}Parent")
    );
}

#[test]
fn a_domain_is_a_member_of_itself_unless_unusable() {
    for (arc, usable) in [
        ("dimension-domain", true),
        (r#"dimension-domain xbrldt:usable="true""#, true),
        (r#"dimension-domain xbrldt:usable="false""#, false),
        (r#"dimension-domain xbrldt:usable="0""#, false),
    ] {
        let taxonomy = load_links(&[(
            "a",
            &[
                (arc, "Axis", "Domain"),
                ("domain-member", "Domain", "Child"),
            ],
        )]);
        assert_eq!(accepts(&taxonomy, "Axis", "Domain"), usable, "{arc}");
        assert!(accepts(&taxonomy, "Axis", "Child"), "{arc}");
    }
}

#[test]
fn unusable_members_are_left_out_but_their_children_stay() {
    let unusable = r#"domain-member xbrldt:usable="false""#;
    let taxonomy = load_links(&[
        (
            "a",
            &[
                ("dimension-domain", "Axis", "Domain"),
                (unusable, "Domain", "Parent"),
                ("domain-member", "Parent", "Child"),
                // One unusable arc outweighs the usable ones of its network.
                ("domain-member", "Child", "OtherChild"),
                (unusable, "Domain", "OtherChild"),
            ],
        ),
        (
            "b",
            &[
                ("dimension-domain", "OtherAxis", "OtherDomain"),
                ("domain-member", "OtherDomain", "Parent"),
            ],
        ),
    ]);
    assert!(!accepts(&taxonomy, "Axis", "Parent"));
    assert!(accepts(&taxonomy, "Axis", "Child"));
    assert!(!accepts(&taxonomy, "Axis", "OtherChild"));
    assert!(accepts(&taxonomy, "OtherAxis", "Parent"));
    assert_eq!(
        taxonomy.domains["{urn:t}Domain"].roots,
        ["{urn:t}Domain", "{urn:t}Child"]
    );
}

#[test]
fn prohibition_applies_to_equivalent_arcs_by_priority() {
    let base = r#"domain-member order="1.0" priority="1""#;
    for (other, kept) in [
        // Equal priority: the prohibition wins.
        (r#"domain-member use="prohibited" priority="1""#, false),
        (r#"domain-member use="prohibited" priority="2""#, false),
        (r#"domain-member use="prohibited""#, true),
        // Another order makes another relationship.
        (
            r#"domain-member use="prohibited" priority="2" order="2""#,
            true,
        ),
        (r#"domain-member use="optional" priority="2""#, true),
    ] {
        // The arcs are in separate links of the same role, in either order.
        for arcs in [[base, other], [other, base]] {
            let taxonomy = load_links(&[
                ("a", &[("dimension-domain", "Axis", "Domain")]),
                ("a", &[(arcs[0], "Domain", "Child")]),
                ("a", &[(arcs[1], "Domain", "Child")]),
            ]);
            assert_eq!(accepts(&taxonomy, "Axis", "Child"), kept, "{arcs:?}");
        }
    }
}

#[test]
fn a_dimension_with_a_default_is_not_required() {
    let arcs = [
        ("all", "Child", "Table"),
        ("hypercube-dimension", "Table", "Axis"),
        ("hypercube-dimension", "Table", "OtherAxis"),
        ("dimension-domain", "Axis", "Domain"),
        ("domain-member", "Domain", "Parent"),
    ];
    let without_default = load_links(&[("a", &arcs)]);
    assert_eq!(
        without_default.required_dimensions_for_concept("{urn:t}Child"),
        ["{urn:t}Axis", "{urn:t}OtherAxis"]
    );
    assert!(accepts(&without_default, "Axis", "Domain"));

    // The default holds in every role, not only in the one declaring it.
    let with_default = load_links(&[
        ("a", &arcs),
        ("b", &[("dimension-default", "Axis", "Domain")]),
    ]);
    assert_eq!(
        with_default.required_dimensions_for_concept("{urn:t}Child"),
        ["{urn:t}OtherAxis"]
    );
    assert!(accepts(&with_default, "Axis", "Parent"));
    assert!(!accepts(&with_default, "Axis", "Domain"));
}

/// One arc in role `a` from the label `source` to the label `target`, and a
/// locator `(label, element)` per entry.
fn shared_label_link(arcrole: &str, locators: &[(&str, String)]) -> String {
    let locators: Vec<String> = locators
        .iter()
        .map(|(label, name)| {
            format!(
                r#"<link:loc xlink:type="locator" xlink:href="entry.xsd#t_{name}" xlink:label="{label}"/>"#
            )
        })
        .collect();
    format!(
        r#"<link:definitionLink xlink:type="extended" xlink:role="urn:role:a">{}
        <link:definitionArc xlink:type="arc" xlink:from="source" xlink:to="target"
            xlink:arcrole="http://xbrl.org/int/dim/arcrole/{arcrole}"/></link:definitionLink>"#,
        locators.concat()
    )
}

fn load_linkbase(links: &str) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
    load(&[
        ("entry.xsd", &schema(&linkbase_ref("definition", "d.xml"))),
        ("d.xml", &linkbase(links)),
    ])
}

#[test]
fn an_arc_relates_every_locator_that_shares_its_labels() {
    let domains = shared_label_link(
        "dimension-domain",
        &[
            ("source", "Axis".to_string()),
            ("source", "OtherAxis".to_string()),
            ("target", "Domain".to_string()),
        ],
    );
    let members = shared_label_link(
        "domain-member",
        &[
            ("target", "Parent".to_string()),
            ("source", "Domain".to_string()),
            ("target", "Child".to_string()),
        ],
    );
    let taxonomy = load_linkbase(&(domains + &members)).expect("load");
    for axis in ["Axis", "OtherAxis"] {
        for member in ["Parent", "Child"] {
            assert!(accepts(&taxonomy, axis, member), "{axis} {member}");
        }
        assert!(!accepts(&taxonomy, axis, "OtherChild"), "{axis}");
    }
}

#[test]
fn relationships_that_multiply_beyond_the_limit_are_refused() {
    let both_ends = |count: usize| -> Vec<(&str, String)> {
        ["source", "target"]
            .into_iter()
            .flat_map(|label| (0..count).map(move |index| (label, format!("M{index}"))))
            .collect()
    };
    // One arc between two labels of 1001 locators each.
    let one_arc = shared_label_link("domain-member", &both_ends(1001));
    // 101 domains that each reach the same 101 x 101 member relationships.
    let mut domains = both_ends(101);
    domains.retain(|(label, _)| *label == "target");
    domains.push(("source", "Axis".to_string()));
    let shared_members = shared_label_link("dimension-domain", &domains)
        + &shared_label_link("domain-member", &both_ends(101));

    for links in [one_arc, shared_members] {
        let error = load_linkbase(&links).expect_err("too many relationships");
        assert!(
            matches!(&error, TaxonomyLoaderError::InvalidLinkbaseRef(message)
                if message.contains("more than 1000000")),
            "{error}"
        );
    }
}

#[test]
fn a_definition_linkbase_reference_must_lead_to_a_linkbase() {
    let entry = schema(&linkbase_ref("definition", "d.xml"));
    for substitute in [
        "<html/>",
        r#"<linkbase xmlns="urn:other"/>"#,
        &schema(""),
        &definition_link("a", "entry.xsd", &[]).replace(
            "<link:definitionLink",
            r#"<link:definitionLink xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink""#,
        ),
    ] {
        let error = load(&[("entry.xsd", &entry), ("d.xml", substitute)])
            .expect_err("not a linkbase");
        assert!(
            matches!(&error, TaxonomyLoaderError::InvalidLinkbaseRef(message)
                if message.contains("d.xml")),
            "{substitute}: {error}"
        );
    }

    // The reference can name a linkbase embedded in a schema.
    let taxonomy = load(&[
        (
            "entry.xsd",
            &schema(&linkbase_ref("definition", "base.xsd#lb")),
        ),
        (
            "base.xsd",
            &schema(&linkbase(&definition_link("a", "", AXIS_ARCS))),
        ),
    ])
    .expect("embedded linkbase");
    assert!(accepts(&taxonomy, "Axis", "Parent"));
}

#[test]
fn the_dts_digest_follows_the_content_of_every_document() {
    let entry = schema(&linkbase_ref("definition", "d.xml"));
    let digest = |entry: &str, definitions: &str| {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("entry.xsd"), entry).expect("write schema");
        std::fs::write(dir.path().join("d.xml"), definitions).expect("write linkbase");
        let loader = TaxonomyLoader::offline();
        let path = dir.path().join("entry.xsd");
        loader.load(&path.to_string_lossy()).expect("load");
        let digest = loader.dts_digest();
        loader.load(&path.to_string_lossy()).expect("load again");
        assert_eq!(loader.dts_digest(), digest);
        digest
    };

    let empty = linkbase("");
    let original = digest(&entry, &empty);
    assert_eq!(digest(&entry, &empty), original, "directory must not count");
    assert_ne!(digest(&entry, &format!("{empty} ")), original);
    assert_ne!(digest(&format!("{entry} "), &empty), original);
}

/// A schema with this target namespace, or none if it is empty. `t` is bound to
/// `urn:t`.
fn plain_schema(namespace: &str, body: &str) -> String {
    let target = if namespace.is_empty() {
        String::new()
    } else {
        format!(r#"targetNamespace="{namespace}""#)
    };
    format!(
        r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
    xmlns:xbrldt="http://xbrl.org/2005/xbrldt" xmlns:t="urn:t"
    xmlns:link="http://www.xbrl.org/2003/linkbase"
    xmlns:xlink="http://www.w3.org/1999/xlink" {target}>{body}</xs:schema>"#
    )
}

#[test]
fn typed_dimensions_take_the_type_of_their_domain_element() {
    let axes = [
        ("Date", "types.xsd#d_date"),
        ("Alias", "types.xsd#d_alias"),
        ("Anonymous", "types.xsd#d_anonymous"),
        ("Faceted", "types.xsd#d_faceted"),
        ("Complex", "types.xsd#d_complex"),
        ("Local", "#t_local"),
        ("Dangling", "types.xsd#d_missing"),
    ]
    .map(|(name, domain)| {
        format!(
            r#"<xs:element name="{name}" substitutionGroup="xbrldt:dimensionItem"
                xmlns:xbrli="http://www.xbrl.org/2003/instance" type="xbrli:stringItemType"
                xbrldt:typedDomainRef="{domain}"/>"#
        )
    })
    .concat();
    let entry = plain_schema(
        "urn:t",
        &format!(
            r#"<xs:import namespace="urn:d" schemaLocation="types.xsd"/>{axes}
            <xs:element name="local" id="t_local" type="xs:positiveInteger"/>"#
        ),
    );
    // XSD is the default namespace here, as in us-types.
    let types = r#"<schema xmlns="http://www.w3.org/2001/XMLSchema" xmlns:d="urn:d"
            targetNamespace="urn:d">
        <element name="date" id="d_date" type="date"/>
        <element name="alias" id="d_alias" type="d:alias"/>
        <element name="anonymous" id="d_anonymous">
            <simpleType><restriction base="d:alias"/></simpleType></element>
        <element name="faceted" id="d_faceted" type="d:faceted"/>
        <element name="complex" id="d_complex" type="d:complex"/>
        <simpleType name="alias"><annotation/><restriction><simpleType>
            <restriction base="dateTime"/></simpleType></restriction></simpleType>
        <simpleType name="faceted"><restriction base="token">
            <maxLength value="5"/></restriction></simpleType>
        <complexType name="complex"/>
    </schema>"#;
    let taxonomy = load(&[("entry.xsd", &entry), ("types.xsd", types)]).expect("load");
    let value_type = |axis: &str| match &taxonomy.dimensions[&format!("{{urn:t}}{axis}")] {
        Dimension::Typed { value_type, .. } => value_type.clone(),
        explicit @ Dimension::Explicit { .. } => panic!("{explicit:?}"),
    };

    assert_eq!(value_type("Date"), "xs:date");
    assert_eq!(value_type("Alias"), "xs:dateTime");
    assert_eq!(value_type("Anonymous"), "xs:dateTime");
    assert_eq!(value_type("Local"), "xs:positiveInteger");
    // Not the type of a supported check, so consumers report them as unchecked.
    assert_eq!(value_type("Faceted"), "{urn:d}faceted");
    assert_eq!(value_type("Complex"), "{urn:d}complex");
    assert_eq!(value_type("Dangling"), "types.xsd#d_missing");
}

#[test]
fn locators_find_ids_in_the_schema_they_name() {
    // Both schemas use every id.
    let entry = schema(&format!(
        r"{}</xs:appinfo></xs:annotation><xs:import namespace='urn:other'
            schemaLocation='other.xsd'/><xs:annotation><xs:appinfo>",
        linkbase_ref("definition", "d.xml")
    ));
    let other = schema("").replace("urn:t", "urn:other");
    let taxonomy = load(&[
        ("entry.xsd", &entry),
        ("other.xsd", &other),
        (
            "d.xml",
            &linkbase(&definition_link("a", "entry.xsd", AXIS_ARCS)),
        ),
    ])
    .expect("load");

    assert!(accepts(&taxonomy, "Axis", "Parent"));
    assert_eq!(
        taxonomy.dimension_domains.keys().collect::<Vec<_>>(),
        ["{urn:t}Axis"]
    );
}

#[test]
fn an_included_schema_without_a_namespace_takes_that_of_each_including_schema() {
    let chameleon = schema("").replace(r#"targetNamespace="urn:t""#, "");
    let include = r#"<xs:include schemaLocation="chameleon.xsd"/>"#;
    let reference = format!(
        "<xs:annotation><xs:appinfo>{}</xs:appinfo></xs:annotation>",
        linkbase_ref("definition", "d.xml")
    );
    let import = r#"<xs:import namespace="urn:u" schemaLocation="u.xsd"/>"#;
    let entry = plain_schema("urn:t", &[&reference, include, import].concat());
    let definitions = linkbase(&definition_link("a", "chameleon.xsd", AXIS_ARCS));
    let taxonomy = load(&[
        ("entry.xsd", &entry),
        ("u.xsd", &plain_schema("urn:u", include)),
        ("chameleon.xsd", &chameleon),
        ("d.xml", &definitions),
    ])
    .expect("load");

    assert!(accepts(&taxonomy, "Axis", "Parent"));
    for namespace in ["urn:t", "urn:u"] {
        assert!(
            taxonomy
                .dimensions
                .contains_key(&format!("{{{namespace}}}Axis"))
        );
    }

    let error = load(&[
        ("entry.xsd", &plain_schema("urn:t", include)),
        ("chameleon.xsd", &plain_schema("urn:other", "")),
    ])
    .expect_err("an included schema has the namespace of the including one or none");
    assert!(
        matches!(&error, TaxonomyLoaderError::InvalidSchemaRef(message)
            if message.contains("urn:other")),
        "{error}"
    );
}

#[test]
fn a_hypercube_declared_after_its_linkbase_keeps_its_dimensions() {
    // The first import brings the linkbase, the second the declarations.
    let reference = format!(
        "<xs:annotation><xs:appinfo>{}</xs:appinfo></xs:annotation>",
        linkbase_ref("definition", "d.xml")
    );
    let imports = r#"<xs:import namespace="urn:first" schemaLocation="first.xsd"/>
        <xs:import namespace="urn:t" schemaLocation="cubes.xsd"/>"#;
    let mut arcs = vec![("all", "Parent", "Table")];
    arcs.extend(AXIS_ARCS);
    let taxonomy = load(&[
        ("entry.xsd", &plain_schema("urn:entry", imports)),
        ("first.xsd", &plain_schema("urn:first", &reference)),
        ("cubes.xsd", &schema("")),
        (
            "d.xml",
            &linkbase(&definition_link("a", "cubes.xsd", &arcs)),
        ),
    ])
    .expect("load");

    assert_eq!(
        taxonomy.required_dimensions_for_concept("{urn:t}Parent"),
        ["{urn:t}Axis"]
    );
}
