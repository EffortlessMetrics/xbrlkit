//! The dimension taxonomy does not carry concept datatypes. Recognize only
//! direct, namespace-resolved declarations in the filing's entry schema.
//! Never search unrelated attachments, guess from a value, or fetch schemas.

use std::collections::BTreeMap;
use xbrlkit_rs::{CanonicalReport, ExpandedName, SubmissionAssembly};

pub(super) fn entry_types(
    assembly: &SubmissionAssembly,
    report: &CanonicalReport,
) -> BTreeMap<String, bool> {
    if report
        .findings
        .iter()
        .any(|finding| finding.rule_id == "XBRL.TAXONOMY.UNRESOLVED")
    {
        // Never reinterpret a rejected entry point.
        return BTreeMap::new();
    }
    let [entry] = assembly.schema_refs() else {
        return BTreeMap::new();
    };
    let mut schemas = assembly
        .taxonomy_documents()
        .filter(|doc| &doc.filename == entry);
    let Some(schema) = schemas.next().and_then(|doc| doc.content()) else {
        return BTreeMap::new();
    };
    if schemas.next().is_some() {
        return BTreeMap::new();
    }
    declared_types(schema)
}

fn declared_types(schema: &str) -> BTreeMap<String, bool> {
    const XS: &str = "http://www.w3.org/2001/XMLSchema";
    let mut types = BTreeMap::new();
    let Ok(document) = roxmltree::Document::parse(schema) else {
        return types;
    };
    let root = document.root_element();
    if !root.has_tag_name((XS, "schema")) {
        return types;
    }
    let target = root.attribute("targetNamespace").unwrap_or("");
    for node in root.children().filter(|n| n.has_tag_name((XS, "element"))) {
        let (Some(name), Some(datatype)) = (node.attribute("name"), node.attribute("type")) else {
            continue;
        };
        let reference = datatype.trim();
        let (prefix, local) = reference
            .split_once(':')
            .map_or((None, reference), |(p, l)| (Some(p), l));
        let Some(namespace) = node.lookup_namespace_uri(prefix) else {
            continue;
        };
        // OIM §3.3. A language code or Name is itself a non-text value.
        let text = match namespace {
            "http://www.xbrl.org/2003/instance" => match local {
                "stringItemType" | "normalizedStringItemType" | "tokenItemType" => true,
                "booleanItemType"
                | "dateItemType"
                | "dateTimeItemType"
                | "durationItemType"
                | "timeItemType"
                | "languageItemType"
                | "NameItemType"
                | "NCNameItemType"
                | "gYearMonthItemType"
                | "gYearItemType"
                | "gMonthDayItemType"
                | "gDayItemType"
                | "gMonthItemType"
                | "anyURIItemType"
                | "QNameItemType"
                | "hexBinaryItemType"
                | "base64BinaryItemType" => false,
                _ => continue,
            },
            // The pinned taxonomies use these two editions of the registry.
            "http://www.xbrl.org/dtr/type/2020-01-21"
            | "http://www.xbrl.org/dtr/type/2024-01-31"
                if matches!(
                    local,
                    "domainItemType" | "noLangTokenItemType" | "noLangStringItemType"
                ) =>
            {
                false
            }
            _ => continue,
        };
        let concept = ExpandedName::new(target, name).key();
        if types.insert(concept, text).is_some() {
            // An ambiguous declaration is not evidence for a datatype.
            return BTreeMap::new();
        }
    }
    types
}

#[cfg(test)]
mod tests {
    use super::declared_types;
    use std::collections::BTreeMap;

    #[test]
    fn accept_only_resolved_global_declarations_and_recognized_types() {
        let types = declared_types(
            r#"<s:schema targetNamespace="urn:test" xmlns:s="http://www.w3.org/2001/XMLSchema"
            xmlns:i="http://www.xbrl.org/2003/instance" xmlns:d="http://www.xbrl.org/dtr/type/2024-01-31">
            <s:element name="Label" type="i:stringItemType"/>
            <s:element name="Code" type="i:languageItemType"/>
            <s:element name="Identifier" type="d:noLangStringItemType"/>
            <s:element name="Flag" type="i:booleanItemType"/>
            <s:element name="Day" type="i:dateItemType"/>
            <s:element name="Spoof" xmlns:i="urn:unrelated" type="i:booleanItemType"/>
            <s:element name="Unknown" type="missing:stringItemType"/>
            <s:complexType name="Nested"><s:sequence><s:element name="Child" type="i:dateItemType"/></s:sequence></s:complexType>
        </s:schema>"#,
        );
        assert_eq!(
            types,
            BTreeMap::from([
                ("{urn:test}Label".into(), true),
                ("{urn:test}Code".into(), false),
                ("{urn:test}Identifier".into(), false),
                ("{urn:test}Flag".into(), false),
                ("{urn:test}Day".into(), false),
            ])
        );
    }
}
