//! Which documents the loader follows to find definition relationships, and
//! how it joins the relationships it finds.

use xbrlkit_taxonomy_loader::{DimensionTaxonomy, TaxonomyLoader, TaxonomyLoaderError};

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
/// arcs `(arcrole, from, to)`.
fn definition_link(role: &str, schema: &str, arcs: &[(&str, &str, &str)]) -> String {
    let locators = arcs.iter().flat_map(|(_, from, to)| [from, to]).map(|name| {
        format!(
            r#"<link:loc xlink:type="locator" xlink:href="{schema}#t_{name}" xlink:label="{name}"/>"#
        )
    });
    let arcs = arcs.iter().map(|(arcrole, from, to)| {
        format!(
            r#"<link:definitionArc xlink:type="arc" xlink:from="{from}" xlink:to="{to}"
                xlink:arcrole="http://xbrl.org/int/dim/arcrole/{arcrole}"/>"#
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

/// Writes the documents to one directory and loads `entry.xsd`.
fn load(documents: &[(&str, &str)]) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
    let dir = tempfile::tempdir().expect("temp dir");
    for (name, content) in documents {
        std::fs::write(dir.path().join(name), content).expect("write document");
    }
    let entry = dir.path().join("entry.xsd");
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
            ("dimension-domain", "Axis", "Domain"),
            ("domain-member", "Domain", "OtherChild"),
        ],
    )
    .replace(
        "arcrole/dimension-domain\"",
        "arcrole/dimension-domain\" xbrldt:targetRole=\"urn:role:b\"",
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
    assert_eq!(domain.roots, ["{urn:t}Parent"]);
    assert_eq!(
        domain.path_to("{urn:t}Child"),
        ["{urn:t}Parent", "{urn:t}Child"]
    );
}
