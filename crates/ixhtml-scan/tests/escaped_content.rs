//! Inline XBRL 1.1 §§4, 5 and 11. Assert serialized values, not rendered text.
use xbrlkit_inline::{assemble, parse_inline_document, scan_inline_fragments};

const IX: &str = "http://www.xbrl.org/2013/inlineXBRL";

fn doc(body: &str) -> String {
    format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:i="{IX}" xmlns:t="urn:test" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><head><base href="https://reports.example/a/b/doc.htm"/></head><body>{body}</body></html>"#
    )
}

fn fact(attr: &str, body: &str) -> String {
    format!(r#"<i:nonNumeric name="t:Note" contextRef="c" {attr}>{body}</i:nonNumeric>"#)
}

fn both(body: &str, expected: &[&str]) {
    let xml = doc(body);
    let parsed = parse_inline_document(&xml, "doc.htm").unwrap();
    assert!(parsed.findings.is_empty(), "{:?}", parsed.findings);
    let report = assemble(&[("doc.htm", &xml)]);
    assert!(report.findings.is_empty(), "{:?}", report.findings);
    let values: Vec<_> = parsed.facts.iter().map(|f| f.value.as_str()).collect();
    assert_eq!(values, expected);
    let assembled: Vec<_> = report.facts.iter().map(|f| f.value.as_str()).collect();
    assert_eq!(assembled, expected);
    let fragments = scan_inline_fragments(&xml);
    let scanned: Vec<_> = fragments
        .iter()
        .filter(|f| f.element_name == "ix:nonNumeric")
        .map(|f| f.value.as_str())
        .collect();
    assert_eq!(scanned, expected);
}

#[test]
fn keeps_only_relevant_markup_across_every_link() {
    for (escape, value) in [
        ("true", "<b>A &amp; B</b><i> C</i>"),
        ("1", "<b>A &amp; B</b><i> C</i>"),
        ("false", "A & B C"),
        ("0", "A & B C"),
    ] {
        let head = fact(
            &format!(r#"escape="{escape}" continuedAt="a""#),
            "<b>A &amp; B</b><i:exclude>gone</i:exclude>",
        );
        both(
            &format!(
                r#"<i:continuation id="b"><i> C</i></i:continuation>{head}<i:continuation id="a" continuedAt="b"><i:exclude><em>gone</em></i:exclude></i:continuation>"#
            ),
            &[value],
        );
    }
}

#[test]
fn escaped_and_plain_nesting_are_independent() {
    let nested = fact(r#"escape="0" continuedAt="t""#, "<i>B</i>");
    let tail = r#"<i:continuation id="t"><em> C</em></i:continuation>"#;
    let excluded = fact(r#"escape="true""#, "<u>also extracted</u>");
    let outer = fact(
        r#"escape="1""#,
        &format!("<b>A{nested}</b><i:exclude>{excluded}</i:exclude> D"),
    );
    both(
        &format!("{outer}{tail}"),
        &["<b>A<i>B</i></b> D", "B C", "<u>also extracted</u>"],
    );
    both(
        &fact("", &fact(r#"escape="true""#, "<i>Q</i>")),
        &["Q", "<i>Q</i>"],
    );
}

#[test]
fn preserves_whitespace_and_escapes_decoded_data_once() {
    let xml = r#" <span z="a&quot;b&amp;c" class="note">  &lt;x&gt; &amp;amp; &#160;&#x2014;<![CDATA[<&>]]><!--ignored--><?p ignored?></span><br/><b/> "#;
    both(
        &fact(r#"escape="true""#, xml),
        &[
            " <span class=\"note\" z=\"a&quot;b&amp;c\">  &lt;x&gt; &amp;amp; \u{a0}—&lt;&amp;&gt;</span><br/><b></b> ",
        ],
    );
    both(&fact(r#"escape="true""#, "\n \tA  B\n"), &["\n \tA  B\n"]);
    both(&fact(r#"escape="false""#, "  <i>A  B</i>  "), &["A  B"]);
    both(&fact(r#"escape="1" xsi:nil="true""#, ""), &[""]);
}

#[test]
fn qnames_distinguish_markup_from_inline_wrappers() {
    both(
        &fact(
            r#"escape="1""#,
            r#"<i:exclude>drop</i:exclude><span xml:lang="fr" title="t">Z</span><t:exclude>shown</t:exclude>"#,
        ),
        &[r#"<span title="t" xml:lang="fr">Z</span><t:exclude>shown</t:exclude>"#],
    );
}

#[test]
fn uri_resolution_is_local_to_selected_html_attributes() {
    both(
        &fact(
            r#"escape="true""#,
            r##"<a title="../x" href="../p q?a=b&amp;y=1#f">here</a><img src="/chart.png" alt="x"/><q cite="#id">q</q><a href="//host.example/h">r</a>"##,
        ),
        &[
            r#"<a href="https://reports.example/a/p%20q?a=b&amp;y=1#f" title="../x">here</a><img alt="x" src="https://reports.example/chart.png"/><q cite="https://reports.example/a/b/doc.htm#id">q</q><a href="https://host.example/h">r</a>"#,
        ],
    );
}

#[test]
fn cross_member_continuation_uses_the_target_members_base() {
    let first = doc(&fact(r#"escape="1" continuedAt="c""#, "<b>A</b>"));
    let second = doc(r#"<i:continuation id="c"> <a href="z">Z</a></i:continuation>"#)
        .replace("a/b/doc.htm", "second/index.htm");
    for members in [
        [("a.htm", first.as_str()), ("b.htm", second.as_str())],
        [("b.htm", second.as_str()), ("a.htm", first.as_str())],
    ] {
        let report = assemble(&members);
        assert!(report.findings.is_empty(), "{:?}", report.findings);
        assert_eq!(report.facts.len(), 1);
        assert_eq!(report.facts[0].member, "a.htm");
        assert_eq!(
            report.facts[0].value,
            r#"<b>A</b> <a href="https://reports.example/second/z">Z</a>"#
        );
    }
    let single = parse_inline_document(&first, "a.htm").unwrap();
    assert!(
        single
            .findings
            .iter()
            .any(|v| v.rule_id == "XBRL.INLINE.CONTINUATION")
    );
}

#[test]
fn loose_html_uses_decoded_characters_and_void_tags() {
    let body = "<ix:nonNumeric name='note' escape=1><b title='a&gt;b'>A&nbsp;&amp;B</b><br>ok</ix:nonNumeric>";
    let result = assemble(&[("raw.htm", body)]);
    assert!(result.findings.is_empty(), "{:?}", result.findings);
    assert_eq!(
        result.facts[0].value,
        "<b title=\"a>b\">A\u{a0}&amp;B</b><br/>ok"
    );
    assert!(parse_inline_document(body, "raw.htm").is_err());
}

#[test]
fn broken_cyclic_shared_duplicate_and_nested_chains_fail_visibly() {
    let first = fact(r#"escape="1" continuedAt="a""#, "<b>start</b>");
    let a = r#"<i:continuation id="a">A</i:continuation>"#;
    let cases = [
        first.clone(),
        format!(
            r#"{first}<i:continuation id="a" continuedAt="b">A</i:continuation><i:continuation id="b" continuedAt="a">B</i:continuation>"#
        ),
        format!("{first}{a}{a}"),
        format!("{first}{first}{a}"),
        fact(r#"escape="1" continuedAt="a""#, a),
    ];
    for body in cases {
        let xml = doc(&body);
        for report in [
            parse_inline_document(&xml, "a.htm").unwrap().to_report(),
            assemble(&[("a.htm", &xml)]),
        ] {
            assert!(
                report
                    .findings
                    .iter()
                    .any(|x| x.rule_id == "XBRL.INLINE.CONTINUATION" && x.severity == "error"),
                "{body} {report:?}"
            );
            assert!(report.facts.iter().all(|f| f.value.is_empty()));
        }
    }
}

#[test]
fn invalid_escape_is_never_a_trusted_plain_fact() {
    let xml = doc(&fact(r#"escape="yes""#, "<b>bad</b>"));
    for report in [
        parse_inline_document(&xml, "a.htm").unwrap().to_report(),
        assemble(&[("a.htm", &xml)]),
    ] {
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.rule_id == "XBRL.INLINE.ESCAPE" && f.severity == "error")
        );
        assert_eq!(report.facts[0].value, "");
    }
}
#[test]
fn literal_whitespace_is_normalized_before_references_are_decoded() {
    both(
        &fact(
            "escape='1'",
            "<span title='a\tb\r\nc&#9;d'>a\r\nb\rc&#13;d</span>",
        ),
        &["<span title=\"a b c\td\">a\nb\nc\rd</span>"],
    );
}

#[test]
fn base_must_be_explicit_and_never_uses_the_local_filesystem() {
    let html = doc(&fact("escape='1'", r#"<a href="../more">go</a>"#));
    let no_base = html.replace(r#"<base href="https://reports.example/a/b/doc.htm"/>"#, "");
    let address = "https://host.example/news/a/report.htm";
    let expected = r#"<a href="https://host.example/news/more">go</a>"#;
    let strict = parse_inline_document(&no_base, address).unwrap();
    let ixds = assemble(&[(address, &no_base)]);
    assert_eq!(strict.facts[0].value, expected);
    assert_eq!(ixds.facts[0].value, expected);
    assert_eq!(strict.schema_refs, Vec::<String>::new());
    assert_eq!(scan_inline_fragments(&no_base)[0].value, "");

    for member in [
        no_base,
        html.replace("https://reports.example", ".."),
        html.replace("<head>", r#"<head><base href="https://other.example/"/>"#),
        html.replace("../more", "bad%GG"),
    ] {
        let label = "/tmp/private/doc.htm";
        for report in [
            parse_inline_document(&member, label).unwrap().to_report(),
            assemble(&[(label, &member)]),
        ] {
            assert_eq!(report.facts[0].value, "");
            assert!(
                report
                    .findings
                    .iter()
                    .any(|v| v.rule_id == "XBRL.INLINE.ESCAPE" && v.severity == "error")
            );
        }
    }
}

#[test]
fn markup_and_urls_remain_untrusted_data() {
    let data = r#"<script type="text/javascript">example</script><span onclick="void(0)">x</span><a href="javascript:void(0)">test</a><img alt="icon" src="data:text/plain,ok"/><a href="file:///never/open">file</a>"#;
    let body = fact("escape='1'", data);
    both(&body, &[data]);
    assert_eq!(
        parse_inline_document(&doc(&body), "doc.htm")
            .unwrap()
            .schema_refs,
        Vec::<String>::new()
    );
    both(&fact("escape='0'", data), &["examplextestfile"]);
    both(
        &fact(
            "escape='1'",
            r#"<b title="a&lt;b">check</b><i:exclude><a href="%ZZ">omit</a></i:exclude>"#,
        ),
        &[r#"<b title="a&lt;b">check</b>"#],
    );
}

#[test]
fn object_references_use_codebase_and_space_delimited_archive() {
    both(
        &fact(
            "escape='1'",
            r#"<object data="view" archive="a.bin b.bin" codebase="objects"/>"#,
        ),
        &[
            r#"<object archive="https://reports.example/a/b/objects/a.bin https://reports.example/a/b/objects/b.bin" codebase="https://reports.example/a/b/objects" data="https://reports.example/a/b/objects/view"></object>"#,
        ],
    );
}

#[test]
fn loose_unsupported_escaped_content_is_reported() {
    for body in [
        "<em>missing end tag",
        "unknown &notAnEntity;",
        "invalid &#xD800;",
        "invalid &#0;",
        "<em title='&notAnEntity;'>x</em>",
        "<em title='1' title='2'>x</em>",
    ] {
        let input = format!("<ix:nonNumeric name='ex:x' escape='1'>{body}</ix:nonNumeric>");
        let result = assemble(&[("raw.htm", &input)]);
        assert!(result.facts[0].value.is_empty(), "{body}");
        assert!(
            result
                .findings
                .iter()
                .any(|f| f.rule_id == "XBRL.INLINE.ESCAPE")
        );
    }
    let input =
        "<ix:nonNumeric escape='1'>a<ix:exclude>&notAnEntity;</ix:exclude>b</ix:nonNumeric>";
    assert_eq!(scan_inline_fragments(input)[0].value, "ab");
}

#[test]
fn continuation_ids_are_unique_across_the_set() {
    let first = doc(&fact("escape='1' continuedAt='a'", "<i>start</i>"));
    for collision in [
        "<i:nonNumeric id='a' name='t:Other' contextRef='c'>unrelated</i:nonNumeric>",
        "<b id='a'>not a continuation</b>",
    ] {
        let second = doc(&format!(
            "<i:continuation id='a'>tail</i:continuation>{collision}"
        ));
        let report = assemble(&[("a.htm", &first), ("b.htm", &second)]);
        assert_eq!(report.facts[0].value, "");
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.rule_id == "XBRL.INLINE.CONTINUATION")
        );
    }
}

#[test]
fn existing_continuation_limit_returns_no_truncated_fact() {
    use std::fmt::Write as _;
    for count in [256, 257] {
        let mut body = fact("escape='1' continuedAt='c0'", "<b>start</b>");
        for n in 0..count {
            let next = if n + 1 == count {
                String::new()
            } else {
                format!("continuedAt='c{}'", n + 1)
            };
            write!(
                &mut body,
                "<i:continuation id='c{n}' {next}>.</i:continuation>"
            )
            .unwrap();
        }
        let xml = doc(&body);
        for report in [
            parse_inline_document(&xml, "x.htm").unwrap().to_report(),
            assemble(&[("x.htm", &xml)]),
        ] {
            if count == 256 {
                assert_eq!(
                    report.facts[0].value,
                    format!("<b>start</b>{}", ".".repeat(256))
                );
            } else {
                assert_eq!(report.facts[0].value, "");
                assert!(
                    report
                        .findings
                        .iter()
                        .any(|v| v.rule_id == "XBRL.INLINE.CONTINUATION"
                            && v.message.contains("256"))
                );
            }
        }
    }
}

#[test]
fn wrapped_base_agrees_across_scanner_and_document() {
    let body = fact("escape='true'", r#"<a href="../item">item</a>"#);
    let src = format!("\u{feff} <XBRL>\n{}\n</XBRL>\n", doc(&body));
    let expected = r#"<a href="https://reports.example/a/item">item</a>"#;
    assert_eq!(
        parse_inline_document(&src, "local.htm").unwrap().facts[0].value,
        expected
    );
    assert_eq!(scan_inline_fragments(&src)[0].value, expected);
    for member in ["local.htm", "https://different.example/title.htm"] {
        let result = assemble(&[(member, &src)]);
        assert!(result.findings.is_empty(), "{:?}", result.findings);
        assert_eq!(result.facts[0].value, expected);
    }
}

#[test]
fn surrounding_xml_space_is_trimmed_on_uri_and_declared_base() {
    let text = fact(
        "escape='1'",
        r#"<a href=" https://one.example/p q ">A</a><a href=" ../m n ">B</a>"#,
    );
    let input = doc(&text).replace(
        "https://reports.example/a/b/doc.htm",
        "  https://reports.example/a/b/doc.htm  ",
    );
    let expected = r#"<a href="https://one.example/p%20q">A</a><a href="https://reports.example/a/m%20n">B</a>"#;
    assert_eq!(
        parse_inline_document(&input, "local.htm").unwrap().facts[0].value,
        expected
    );
    assert_eq!(assemble(&[("local.htm", &input)]).facts[0].value, expected);
    assert_eq!(scan_inline_fragments(&input)[0].value, expected);
}

fn invalid_escaped_capture(body: &str) {
    let input = doc(&(fact("escape='1'", body) + &fact("escape='1'", "intact")));
    let result = assemble(&[("member.htm", &input)]);
    assert_eq!(result.facts[0].value, "");
    assert_eq!(result.facts[1].value, "intact");
    assert_eq!(
        result
            .findings
            .iter()
            .filter(|v| v.rule_id == "XBRL.INLINE.ESCAPE" && v.severity == "error")
            .count(),
        1
    );
}

#[test]
fn missing_exclude_end_rejects_partial_text() {
    invalid_escaped_capture("a<i:exclude>b");
    both(
        &fact("escape='1'", "a<i:exclude>hidden</i:exclude>b"),
        &["ab"],
    );
}

#[test]
fn unmatched_end_includes_nonvoid_markup_only() {
    invalid_escaped_capture("a</em>b");
    invalid_escaped_capture("a</t:br>b");
    both(&fact("escape='1'", "a<br></br>b"), &["a<br/>b"]);
    // A void tag can locally escape a foreign default or prefix binding.
    // Consume its explicit end before looking up the restored binding.
    both(
        &fact(r#"escape="1" xmlns="urn:other""#, r#"a<br xmlns=""></br>b"#),
        &["a<br/>b"],
    );
    both(
        &fact(
            r#"escape="1" xmlns:h="urn:other""#,
            r#"a<h:br xmlns:h="http://www.w3.org/1999/xhtml"></h:br>b"#,
        ),
        &["a<h:br/>b"],
    );
    both(
        &fact(
            r#"escape="1" xmlns="urn:other""#,
            r#"<br>a<br xmlns=""></br>b</br>"#,
        ),
        &["<br>a<br/>b</br>"],
    );
    both(
        &fact("escape='1'", r#"a<br xmlns="urn:other">x</br>b"#),
        &["a<br>x</br>b"],
    );
    for body in [
        r#"a<br xmlns=""/></br>b"#,
        r#"a<br xmlns="">x</br>b"#,
        r#"a<br xmlns=""></br></br>b"#,
        r#"a<br xmlns=""><i>x</i></br>b"#,
    ] {
        let raw = fact(r#"escape="1" xmlns="urn:other""#, body);
        let report = assemble(&[("doc.htm", &doc(&raw))]);
        assert_eq!(report.findings[0].rule_id, "XBRL.INLINE.ESCAPE", "{body}");
        assert_eq!(report.facts[0].value, "", "{body}");
    }
}
