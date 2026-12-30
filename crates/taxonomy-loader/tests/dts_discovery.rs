//! Which documents the loader follows to find definition relationships, and
//! how it joins the relationships it finds.

use anyhow::Context as _;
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
    let first = documents
        .first()
        .ok_or_else(|| TaxonomyLoaderError::MissingElement("test entrypoint".into()))?;
    let dir =
        tempfile::tempdir().map_err(|err| TaxonomyLoaderError::Io("test directory".into(), err))?;
    for (name, content) in documents {
        let path = dir.path().join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| TaxonomyLoaderError::Io(parent.display().to_string(), err))?;
        }
        std::fs::write(path, content)
            .map_err(|err| TaxonomyLoaderError::Io((*name).into(), err))?;
    }
    let entry = dir.path().join(first.0);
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
fn exact_decimal_order_handles_signed_and_nearly_equal_positions() -> anyhow::Result<()> {
    let taxonomy = load_links(&[(
        "a",
        &[
            ("dimension-domain", "Axis", "Domain"),
            (
                r#"domain-member order="1.0000000000000001""#,
                "Domain",
                "Child",
            ),
            (r#"domain-member order="+01.000""#, "Domain", "Parent"),
            (r#"domain-member order="-.2""#, "Domain", "OtherChild"),
            (r#"domain-member order="-10.0""#, "Domain", "OtherDomain"),
        ],
    )])?;
    let domain = taxonomy.domains.get("{urn:t}Domain").context("domain")?;
    anyhow::ensure!(
        domain.roots
            == ["Domain", "OtherDomain", "OtherChild", "Parent", "Child"]
                .map(|name| format!("{{urn:t}}{name}")),
        "{:?}",
        domain.roots
    );
    Ok(())
}

#[test]
fn definition_linkbases_are_selected_by_role_not_by_filename() -> anyhow::Result<()> {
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
        .context("definition linkbase loads")?;
        anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"), "{reference}");
        anyhow::ensure!(!accepts(&taxonomy, "Axis", "Child"), "{reference}");
    }

    Ok(())
}

#[test]
fn other_linkbases_are_not_read_even_when_named_like_a_definition_linkbase() -> anyhow::Result<()> {
    for kind in ["label", "presentation", "calculation", "reference"] {
        // The document is absent, so reading it would fail the load.
        load(&[(
            "entry.xsd",
            &schema(&linkbase_ref(kind, "definition_def.xml")),
        )])
        .with_context(|| format!("{kind} linkbase was read"))?;
    }

    Ok(())
}

#[test]
fn missing_definition_linkbase_fails_the_load() -> anyhow::Result<()> {
    let error = load(&[(
        "entry.xsd",
        &schema(&linkbase_ref("definition", "x-def-2024.xml")),
    )])
    .err()
    .context("missing definition linkbase")?;
    anyhow::ensure!(error.to_string().contains("x-def-2024.xml"), "{error}");

    Ok(())
}

#[test]
fn embedded_and_external_definition_linkbases_load_the_same_taxonomy() -> anyhow::Result<()> {
    let external = load(&[
        ("entry.xsd", &schema(&linkbase_ref("definition", "d.xml"))),
        (
            "d.xml",
            &linkbase(&definition_link("a", "entry.xsd", AXIS_ARCS)),
        ),
    ])
    .context("external linkbase")?;
    // A fragment-only locator names the schema the linkbase is embedded in.
    let embedded = load(&[(
        "entry.xsd",
        &schema(&linkbase(&definition_link("a", "", AXIS_ARCS))),
    )])
    .context("embedded linkbase")?;

    anyhow::ensure!(embedded == external);
    anyhow::ensure!(accepts(&embedded, "Axis", "Parent"));
    anyhow::ensure!(!accepts(&embedded, "Axis", "Child"));

    Ok(())
}

#[test]
fn schemas_reached_only_through_definition_locators_are_loaded() -> anyhow::Result<()> {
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
    .context("locator target loads")?;
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"));
    anyhow::ensure!(
        taxonomy
            .hypercubes
            .get("{urn:t}Table")
            .context("{urn:t}Table")?
            .dimension_qnames()
            == ["{urn:t}Axis"]
    );
    anyhow::ensure!(taxonomy.domains.len() == 1, "{:?}", taxonomy.domains);

    let error = load(&[("entry.xsd", entry), ("d.xml", &definitions)])
        .err()
        .context("missing locator target")?;
    anyhow::ensure!(error.to_string().contains("base.xsd"), "{error}");

    Ok(())
}

#[test]
fn a_schema_and_its_linkbase_can_refer_to_each_other_across_directories() -> anyhow::Result<()> {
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
        .with_context(|| entry.to_owned())?;
        anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"), "{entry}");
    }

    Ok(())
}

#[test]
fn chains_through_locators_count_toward_the_import_limit() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("temp dir")?;
    // The linkbase embedded in each schema locates the next one.
    for n in 1..=129 {
        let link = definition_link("a", &format!("{}.xsd", n + 1), AXIS_ARCS);
        let content = if n < 129 {
            schema(&linkbase(&link))
        } else {
            schema("")
        };
        std::fs::write(dir.path().join(format!("{n}.xsd")), content).context("write schema")?;
    }
    let load = |name| TaxonomyLoader::offline().load(&dir.path().join(name).to_string_lossy());

    let error = load("1.xsd").err().context("chain beyond the limit")?;
    anyhow::ensure!(
        matches!(&error, TaxonomyLoaderError::InvalidSchemaRef(message)
            if message.contains("import chain is longer")),
        "{error}"
    );
    load("2.xsd").context("chain at the limit")?;

    Ok(())
}

#[test]
fn members_join_their_domains_whatever_the_arc_and_document_order() -> anyhow::Result<()> {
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
    .context("load")?;

    for (axis, child, foreign) in [
        ("Axis", "Child", "OtherChild"),
        ("OtherAxis", "OtherChild", "Child"),
    ] {
        anyhow::ensure!(accepts(&taxonomy, axis, "Parent"), "{axis}");
        anyhow::ensure!(accepts(&taxonomy, axis, child), "{axis}");
        anyhow::ensure!(!accepts(&taxonomy, axis, foreign), "{axis}");
    }
    let child = taxonomy
        .domains
        .get("{urn:t}Domain")
        .context("{urn:t}Domain")?
        .members
        .get("{urn:t}Child")
        .context("child")?;
    anyhow::ensure!(child.parent.as_deref() == Some("{urn:t}Parent"));

    Ok(())
}

#[test]
fn member_networks_continue_in_the_target_role_and_tolerate_cycles() -> anyhow::Result<()> {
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
    .context("load")?;

    anyhow::ensure!(accepts(&taxonomy, "Axis", "Child"));
    anyhow::ensure!(!accepts(&taxonomy, "Axis", "OtherChild"));
    let domain = taxonomy
        .domains
        .get("{urn:t}Domain")
        .context("{urn:t}Domain")?;
    anyhow::ensure!(domain.roots == ["{urn:t}Domain", "{urn:t}Parent"]);
    anyhow::ensure!(domain.path_to("{urn:t}Child") == ["{urn:t}Parent", "{urn:t}Child"]);

    Ok(())
}

type Arc<'a> = (&'a str, &'a str, &'a str);

/// Loads one linkbase holding a definition link per `(role, arcs)`.
fn load_links(links: &[(&str, &[Arc<'_>])]) -> anyhow::Result<DimensionTaxonomy> {
    let links: Vec<String> = links
        .iter()
        .map(|(role, arcs)| definition_link(role, "entry.xsd", arcs))
        .collect();
    load(&[
        ("entry.xsd", &schema(&linkbase_ref("definition", "d.xml"))),
        ("d.xml", &linkbase(&links.concat())),
    ])
    .context("load")
}

#[test]
fn a_dimension_keeps_the_domains_of_every_role() -> anyhow::Result<()> {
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
    ])?;
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Child"));
    anyhow::ensure!(accepts(&taxonomy, "Axis", "OtherChild"));
    anyhow::ensure!(!accepts(&taxonomy, "Axis", "Parent"));

    Ok(())
}

#[test]
fn axes_that_share_a_domain_keep_their_own_members() -> anyhow::Result<()> {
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
    ])?;
    for (axis, accepted, rejected) in [
        ("Axis", ["Domain", "Child"].as_slice(), "OtherChild"),
        ("OtherAxis", &["OtherChild"], "Child"),
    ] {
        for member in accepted {
            anyhow::ensure!(accepts(&taxonomy, axis, member), "{axis} {member}");
        }
        anyhow::ensure!(!accepts(&taxonomy, axis, rejected), "{axis}");
    }
    anyhow::ensure!(!accepts(&taxonomy, "OtherAxis", "Domain"));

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
    ])?;
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Child"));
    anyhow::ensure!(accepts(&taxonomy, "Axis", "OtherChild"));
    anyhow::ensure!(taxonomy.dimension_members.is_empty());

    Ok(())
}

#[test]
fn members_are_ordered_by_the_number_in_their_order_attribute() -> anyhow::Result<()> {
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
    )])?;
    let domain = taxonomy
        .domains
        .get("{urn:t}Domain")
        .context("{urn:t}Domain")?;
    anyhow::ensure!(
        domain.roots
            == ["Domain", "OtherDomain", "Parent", "OtherChild"]
                .map(|name| format!("{{urn:t}}{name}"))
    );
    anyhow::ensure!(
        domain
            .members
            .get("{urn:t}Child")
            .context("child")?
            .parent
            .as_deref()
            == Some("{urn:t}Parent")
    );

    Ok(())
}

#[test]
fn a_domain_is_a_member_of_itself_unless_unusable() -> anyhow::Result<()> {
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
        )])?;
        anyhow::ensure!(accepts(&taxonomy, "Axis", "Domain") == usable, "{arc}");
        anyhow::ensure!(accepts(&taxonomy, "Axis", "Child"), "{arc}");
    }

    Ok(())
}

#[test]
fn unusable_members_are_left_out_but_their_children_stay() -> anyhow::Result<()> {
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
    ])?;
    anyhow::ensure!(!accepts(&taxonomy, "Axis", "Parent"));
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Child"));
    anyhow::ensure!(!accepts(&taxonomy, "Axis", "OtherChild"));
    anyhow::ensure!(accepts(&taxonomy, "OtherAxis", "Parent"));
    anyhow::ensure!(
        taxonomy
            .domains
            .get("{urn:t}Domain")
            .context("{urn:t}Domain")?
            .roots
            == ["{urn:t}Domain", "{urn:t}Child"]
    );

    Ok(())
}

#[test]
fn exclusions_span_roots_in_one_axis_role_only() -> anyhow::Result<()> {
    let roots: (&str, &[Arc<'_>]) = (
        "a",
        &[
            ("dimension-domain", "Axis", "Domain"),
            (
                r#"dimension-domain xbrldt:targetRole="urn:role:elsewhere""#,
                "Axis",
                "OtherDomain",
            ),
            ("domain-member", "Domain", "Child"),
            ("domain-member", "Child", "OtherChild"),
            ("dimension-domain", "OtherAxis", "Domain"),
        ],
    );
    let exclusion: (&str, &[Arc<'_>]) = (
        "elsewhere",
        &[(
            r#"domain-member xbrldt:usable="false""#,
            "OtherDomain",
            "Child",
        )],
    );
    let taxonomy = load_links(&[roots, exclusion])?;
    anyhow::ensure!(!accepts(&taxonomy, "Axis", "Child"));
    anyhow::ensure!(accepts(&taxonomy, "Axis", "OtherChild"));
    anyhow::ensure!(accepts(&taxonomy, "OtherAxis", "Child"));

    let taxonomy = load_links(&[
        roots,
        exclusion,
        (
            "b",
            &[
                ("dimension-domain", "Axis", "Domain"),
                ("domain-member", "Domain", "Child"),
            ],
        ),
    ])?;
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Child"));
    Ok(())
}

#[test]
fn prohibition_applies_to_equivalent_arcs_by_priority() -> anyhow::Result<()> {
    let base = r#"domain-member order="1.0" priority="1""#;
    for (other, kept) in [
        // Equal priority: the prohibition wins.
        (r#"domain-member use="prohibited" priority="1""#, false),
        (r#"domain-member use=" prohibited " priority=" 1 ""#, false),
        (
            r#"domain-member xbrldt:use="prohibited" priority="2""#,
            true,
        ),
        (r#"domain-member use="prohibited" priority="2""#, false),
        (r#"domain-member use="prohibited""#, true),
        (
            r#"domain-member use="prohibited" priority="2" order="+01.000""#,
            false,
        ),
        (
            r#"domain-member use="prohibited" priority="2" order="1.0000000000000001""#,
            true,
        ),
        // Another order makes another relationship.
        (
            r#"domain-member use="prohibited" priority="2" order="2""#,
            true,
        ),
        (r#"domain-member use="optional" priority="2""#, true),
    ] {
        // The arcs are in separate links of the same role, in either order.
        for arcs @ [first, second] in [[base, other], [other, base]] {
            let taxonomy = load_links(&[
                ("a", &[("dimension-domain", "Axis", "Domain")]),
                ("a", &[(first, "Domain", "Child")]),
                ("a", &[(second, "Domain", "Child")]),
            ])?;
            anyhow::ensure!(accepts(&taxonomy, "Axis", "Child") == kept, "{arcs:?}");
        }
    }

    Ok(())
}

#[test]
fn a_dimension_with_a_default_is_not_required() -> anyhow::Result<()> {
    let arcs = [
        ("all", "Child", "Table"),
        ("hypercube-dimension", "Table", "Axis"),
        ("hypercube-dimension", "Table", "OtherAxis"),
        ("dimension-domain", "Axis", "Domain"),
        ("domain-member", "Domain", "Parent"),
    ];
    let without_default = load_links(&[("a", &arcs)])?;
    anyhow::ensure!(
        without_default.required_dimensions_for_concept("{urn:t}Child")
            == ["{urn:t}Axis", "{urn:t}OtherAxis"]
    );
    anyhow::ensure!(accepts(&without_default, "Axis", "Domain"));

    // The default holds in every role, not only in the one declaring it.
    let with_default = load_links(&[
        ("a", &arcs),
        ("b", &[("dimension-default", "Axis", "Domain")]),
    ])?;
    anyhow::ensure!(
        with_default.required_dimensions_for_concept("{urn:t}Child") == ["{urn:t}OtherAxis"]
    );
    anyhow::ensure!(accepts(&with_default, "Axis", "Parent"));
    anyhow::ensure!(!accepts(&with_default, "Axis", "Domain"));

    Ok(())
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
fn an_arc_relates_every_locator_that_shares_its_labels() -> anyhow::Result<()> {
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
    let taxonomy = load_linkbase(&(domains + &members)).context("load")?;
    for axis in ["Axis", "OtherAxis"] {
        for member in ["Parent", "Child"] {
            anyhow::ensure!(accepts(&taxonomy, axis, member), "{axis} {member}");
        }
        anyhow::ensure!(!accepts(&taxonomy, axis, "OtherChild"), "{axis}");
    }

    Ok(())
}

#[test]
fn expanded_attribute_bytes_are_limited_across_arcs_before_cloning() -> anyhow::Result<()> {
    // Repeated locators keep the fixture small even if the budget regresses.
    let endpoints: Vec<_> = ["source", "target"]
        .into_iter()
        .flat_map(|label| std::iter::repeat_n((label, label.to_owned()), 200))
        .collect();
    let link = shared_label_link(
        &format!(r#"domain-member" custom="{}"#, "x".repeat(4096)),
        &endpoints,
    );
    let error = load_linkbase(&link.repeat(2))
        .err()
        .context("expanded bytes must be bounded")?;
    anyhow::ensure!(
        matches!(&error, TaxonomyLoaderError::InvalidLinkbaseRef(message)
        if message.contains("expanded relationship bytes")),
        "{error}"
    );
    Ok(())
}

#[test]
fn relationships_that_multiply_beyond_the_limit_are_refused() -> anyhow::Result<()> {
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
        let error = load_linkbase(&links)
            .err()
            .context("too many relationships")?;
        anyhow::ensure!(
            matches!(&error, TaxonomyLoaderError::InvalidLinkbaseRef(message)
                if message.contains("more than 1000000")),
            "{error}"
        );
    }

    Ok(())
}

#[test]
fn a_definition_linkbase_reference_must_lead_to_a_linkbase() -> anyhow::Result<()> {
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
            .err().context("not a linkbase")?;
        anyhow::ensure!(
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
            &schema(&named_linkbase("lb", &definition_link("a", "", AXIS_ARCS))),
        ),
    ])
    .context("embedded linkbase")?;
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"));

    Ok(())
}

#[test]
fn fragments_select_only_the_named_linkbases_even_on_repeat_reads() -> anyhow::Result<()> {
    let base = schema(
        &[
            named_linkbase("first", &definition_link("a", "", AXIS_ARCS)),
            named_linkbase(
                "second",
                &definition_link("a", "", &[("domain-member", "Domain", "Child")]),
            ),
            named_linkbase("other", &definition_link("a", "missing.xsd", AXIS_ARCS)),
        ]
        .concat(),
    );
    let first = linkbase_ref("definition", "base.xsd#f%69rst");
    let second = linkbase_ref("definition", "base.xsd#second");
    let run = |refs: &str| load(&[("entry.xsd", &schema(refs)), ("base.xsd", &base)]);
    let taxonomy = run(&first)?;
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"));
    anyhow::ensure!(!accepts(&taxonomy, "Axis", "Child"));
    let taxonomy = run(&format!("{first}{second}"))?;
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"));
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Child"));
    for id in ["missing", "t_Axis"] {
        let absent = linkbase_ref("definition", &format!("base.xsd#{id}"));
        anyhow::ensure!(matches!(
            run(&format!("{first}{absent}")),
            Err(TaxonomyLoaderError::InvalidLinkbaseRef(_))
        ));
    }
    Ok(())
}

fn named_linkbase(id: &str, links: &str) -> String {
    linkbase(links).replacen(
        "<link:linkbase ",
        &format!(r#"<link:linkbase id="{id}" "#),
        1,
    )
}

#[test]
fn an_import_or_self_reference_cannot_hide_a_missing_linkbase() -> anyhow::Result<()> {
    let import = r#"<xs:import schemaLocation="base.xsd" namespace="urn:base"/>"#;
    for href in ["base.xsd", "base.xsd#missing", "#missing"] {
        let reference = linkbase_ref("definition", href);
        let entry = plain_schema(
            "urn:t",
            &format!("{import}<xs:annotation><xs:appinfo>{reference}</xs:appinfo></xs:annotation>"),
        );
        let result = load(&[
            ("entry.xsd", &entry),
            ("base.xsd", &plain_schema("urn:base", "")),
        ]);
        anyhow::ensure!(
            matches!(result, Err(TaxonomyLoaderError::InvalidLinkbaseRef(_))),
            "{href}: {result:?}"
        );
    }
    Ok(())
}

#[test]
fn padded_or_percent_encoded_fragment_locators_resolve_the_actual_id() -> anyhow::Result<()> {
    for href in ["  #t_Axis  ", "#t_Ax%69s"] {
        let links = definition_link("a", "", AXIS_ARCS).replace("#t_Axis", href);
        let taxonomy = load(&[("entry.xsd", &schema(&linkbase(&links)))])?;
        anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"), "{href}");
    }
    Ok(())
}

#[test]
fn xml_base_applies_at_each_reference_and_its_ancestors() -> anyhow::Result<()> {
    let entry = plain_schema(
        "urn:entry",
        &format!(
            r#"<xs:annotation xml:base="links/"><xs:appinfo>{}</xs:appinfo></xs:annotation>"#,
            linkbase_ref("definition", "d.xml")
        ),
    );
    let links = definition_link("a", "schema.xsd", AXIS_ARCS)
        .replace(
            "<link:definitionLink ",
            r#"<link:definitionLink xml:base="../types/" "#,
        )
        .replace("<link:loc ", r#"<link:loc xml:base="v1/" "#);
    let taxonomy = load(&[
        ("entry.xsd", &entry),
        ("links/d.xml", &linkbase(&links)),
        ("types/v1/schema.xsd", &schema("")),
    ])?;
    anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"));
    Ok(())
}

#[test]
fn the_dts_digest_follows_the_content_of_every_document() -> anyhow::Result<()> {
    let entry = schema(&linkbase_ref("definition", "d.xml"));
    let digest = |entry: &str, definitions: &str| -> anyhow::Result<String> {
        let dir = tempfile::tempdir().context("temp dir")?;
        std::fs::write(dir.path().join("entry.xsd"), entry).context("write schema")?;
        std::fs::write(dir.path().join("d.xml"), definitions).context("write linkbase")?;
        let loader = TaxonomyLoader::offline();
        let path = dir.path().join("entry.xsd");
        loader.load(&path.to_string_lossy()).context("load")?;
        let digest = loader.dts_digest();
        loader.load(&path.to_string_lossy()).context("load again")?;
        anyhow::ensure!(loader.dts_digest() == digest);
        Ok(digest)
    };

    let empty = linkbase("");
    let original = digest(&entry, &empty)?;
    anyhow::ensure!(
        digest(&entry, &empty)? == original,
        "directory must not count"
    );
    anyhow::ensure!(digest(&entry, &format!("{empty} "))? != original);
    anyhow::ensure!(digest(&format!("{entry} "), &empty)? != original);

    Ok(())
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
fn typed_dimensions_take_the_type_of_their_domain_element() -> anyhow::Result<()> {
    let axes = [
        ("Date", "types.xsd#d_date"),
        ("Encoded", "types.xsd#d%5Fdate"),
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
    let taxonomy = load(&[("entry.xsd", &entry), ("types.xsd", types)]).context("load")?;
    let value_type = |axis: &str| -> anyhow::Result<&str> {
        match taxonomy
            .dimensions
            .get(&format!("{{urn:t}}{axis}"))
            .context("axis")?
        {
            Dimension::Typed { value_type, .. } => Ok(value_type.as_str()),
            explicit @ Dimension::Explicit { .. } => anyhow::bail!("{explicit:?}"),
        }
    };

    anyhow::ensure!(value_type("Date")? == "xs:date");
    anyhow::ensure!(value_type("Encoded")? == "xs:date");
    anyhow::ensure!(value_type("Alias")? == "xs:dateTime");
    anyhow::ensure!(value_type("Anonymous")? == "xs:dateTime");
    anyhow::ensure!(value_type("Local")? == "xs:positiveInteger");
    // Not the type of a supported check, so consumers report them as unchecked.
    anyhow::ensure!(value_type("Faceted")? == "{urn:d}faceted");
    anyhow::ensure!(value_type("Complex")? == "{urn:d}complex");
    anyhow::ensure!(value_type("Dangling")? == "types.xsd#d_missing");

    Ok(())
}

#[test]
fn locators_find_ids_in_the_schema_they_name() -> anyhow::Result<()> {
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
    .context("load")?;

    anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"));
    anyhow::ensure!(taxonomy.dimension_domains.keys().collect::<Vec<_>>() == ["{urn:t}Axis"]);

    Ok(())
}

#[test]
fn an_included_schema_without_a_namespace_takes_that_of_each_including_schema() -> anyhow::Result<()>
{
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
    .context("load")?;

    anyhow::ensure!(accepts(&taxonomy, "Axis", "Parent"));
    for namespace in ["urn:t", "urn:u"] {
        anyhow::ensure!(
            taxonomy
                .dimensions
                .contains_key(&format!("{{{namespace}}}Axis"))
        );
    }

    let error = load(&[
        ("entry.xsd", &plain_schema("urn:t", include)),
        ("chameleon.xsd", &plain_schema("urn:other", "")),
    ])
    .err()
    .context("an included schema has the namespace of the including one or none")?;
    anyhow::ensure!(
        matches!(&error, TaxonomyLoaderError::InvalidSchemaRef(message)
            if message.contains("urn:other")),
        "{error}"
    );

    Ok(())
}

#[test]
fn embedded_links_bind_to_each_including_namespace() -> anyhow::Result<()> {
    let chameleon = schema(&linkbase(&definition_link("a", "", AXIS_ARCS)))
        .replace(r#"targetNamespace="urn:t""#, "");
    let include = r#"<xs:include schemaLocation="chameleon.xsd"/>"#;
    let import = r#"<xs:import namespace="urn:u" schemaLocation="u.xsd"/>"#;
    let taxonomy = load(&[
        (
            "entry.xsd",
            &plain_schema("urn:t", &format!("{include}{import}")),
        ),
        ("u.xsd", &plain_schema("urn:u", include)),
        ("chameleon.xsd", &chameleon),
    ])?;
    for (own, other) in [("urn:t", "urn:u"), ("urn:u", "urn:t")] {
        let axis = format!("{{{own}}}Axis");
        taxonomy.validate_member(&axis, &format!("{{{own}}}Parent"))?;
        anyhow::ensure!(
            taxonomy
                .validate_member(&axis, &format!("{{{other}}}Parent"))
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn a_hypercube_declared_after_its_linkbase_keeps_its_dimensions() -> anyhow::Result<()> {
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
    .context("load")?;

    anyhow::ensure!(taxonomy.required_dimensions_for_concept("{urn:t}Parent") == ["{urn:t}Axis"]);

    Ok(())
}

#[test]
fn integer_priorities_order_beyond_machine_width() -> anyhow::Result<()> {
    for (positive, negative, kept) in [
        ("9223372036854775808", "1", true),
        ("2", "9223372036854775808", false),
        ("-9223372036854775809", "-2", false),
        ("-000", "+00", false),
        ("+0009223372036854775809", "9223372036854775808", true),
        ("1.9", "1", false),
    ] {
        let allow = format!(r#"domain-member priority="{positive}""#);
        let prohibit = format!(r#"domain-member priority="{negative}" use="prohibited""#);
        for [a, b] in [[&allow, &prohibit], [&prohibit, &allow]] {
            let taxonomy = load_links(&[
                ("r", &[("dimension-domain", "Axis", "Root")]),
                ("r", &[(a, "Root", "Child"), (b, "Root", "Child")]),
            ])?;
            anyhow::ensure!(
                accepts(&taxonomy, "Axis", "Child") == kept,
                "{positive} vs {negative}"
            );
        }
    }
    Ok(())
}
