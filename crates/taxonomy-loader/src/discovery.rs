//! Per-load taxonomy discovery. Documents have one byte representation, but
//! includes and linkbase selectors can give the same document several views.

use crate::{
    DimensionTaxonomy, MAX_IMPORT_DEPTH, MAX_LOCAL_BYTES, TaxonomyLoader, TaxonomyLoaderError,
    linkbase::{self, DefinitionSource},
    schema::{self, NamespaceRule, SchemaIndex, SchemaRef},
    xml_util::{self, Reference},
};
use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

const MAX_VIEWS: usize = 1024;

pub(super) fn check_count(count: usize) -> Result<(), TaxonomyLoaderError> {
    if count > MAX_VIEWS {
        return Err(TaxonomyLoaderError::InvalidSchemaRef(format!(
            "taxonomy exceeds the limit of {MAX_VIEWS} document views"
        )));
    }
    Ok(())
}

pub(super) fn check_depth(path: &str, depth: usize) -> Result<(), TaxonomyLoaderError> {
    if depth > MAX_IMPORT_DEPTH {
        let location = if xml_util::has_uri_scheme(path) {
            crate::scrub_url_from_message(path, path)
        } else {
            path.to_string()
        };
        return Err(TaxonomyLoaderError::InvalidSchemaRef(format!(
            "import chain is longer than {MAX_IMPORT_DEPTH} schemas at {location}"
        )));
    }
    Ok(())
}

#[derive(Clone, Eq, Hash, PartialEq)]
enum Request {
    Schema(SchemaRef),
    Linkbase(Reference, String),
}

struct Discovery<'a> {
    loader: &'a TaxonomyLoader,
    pending: VecDeque<(Request, usize)>,
    scheduled: HashSet<Request>,
    documents: HashMap<String, Rc<str>>,
    // Each schema's declared namespace and the namespaces already expanded.
    schemas: HashMap<String, (String, HashSet<String>)>,
    remaining_bytes: u64,
    index: SchemaIndex,
    definitions: Vec<DefinitionSource>,
    taxonomy: DimensionTaxonomy,
}

pub(super) fn load(
    loader: &TaxonomyLoader,
    entrypoint: &str,
) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
    Discovery::new(loader).run(entrypoint)
}

impl<'a> Discovery<'a> {
    fn new(loader: &'a TaxonomyLoader) -> Self {
        Self {
            loader,
            pending: VecDeque::new(),
            scheduled: HashSet::new(),
            documents: HashMap::new(),
            schemas: HashMap::new(),
            remaining_bytes: MAX_LOCAL_BYTES,
            index: SchemaIndex::default(),
            definitions: Vec::new(),
            taxonomy: DimensionTaxonomy::new(),
        }
    }

    /// Bound sibling references before issuing any of their requests.
    fn schedule(&mut self, request: Request, depth: usize) -> Result<(), TaxonomyLoaderError> {
        if self.scheduled.insert(request.clone()) {
            check_count(self.scheduled.len())?;
            self.pending.push_back((request, depth));
        }
        Ok(())
    }

    fn run(mut self, entrypoint: &str) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
        self.schedule(
            Request::Schema(SchemaRef {
                path: xml_util::entrypoint_location(entrypoint),
                namespace: NamespaceRule::Any,
            }),
            1,
        )?;
        while let Some((request, depth)) = self.pending.pop_front() {
            let source = match request {
                Request::Schema(schema) => {
                    let Some(source) = self.schema(&schema, depth)? else {
                        continue;
                    };
                    source
                }
                Request::Linkbase(reference, namespace) => {
                    let content = self.read(&reference.document)?;
                    let source = DefinitionSource {
                        reference,
                        namespace,
                        content,
                    };
                    source.check_linkbase()?;
                    source
                }
            };
            self.discover_locators(source, depth)?;
        }
        // Bind locators only after the last imported declaration is indexed.
        self.index.set_typed_value_types(&mut self.taxonomy);
        let mut arcs = linkbase::DefinitionArcs::default();
        for source in &self.definitions {
            linkbase::parse_definition_linkbase(source, &mut arcs, &self.index)?;
        }
        arcs.add_to(&mut self.taxonomy)?;
        Ok(self.taxonomy)
    }

    /// Fetch once. Charge each parsed view, including another namespace or
    /// ID on an already cached document, against the same aggregate limit.
    fn read(&mut self, path: &str) -> Result<Rc<str>, TaxonomyLoaderError> {
        let over_budget = || {
            TaxonomyLoaderError::InvalidSchemaRef(format!(
                "taxonomy exceeds the {MAX_LOCAL_BYTES} byte limit"
            ))
        };
        if self.remaining_bytes == 0 {
            return Err(over_budget());
        }
        let content = if let Some(content) = self.documents.get(path) {
            Rc::clone(content)
        } else {
            let content: Rc<str> = self
                .loader
                .fetch_content(path, self.remaining_bytes)?
                .into();
            self.loader.document_digests.borrow_mut().insert(
                path.to_string(),
                format!("{:x}", Sha256::digest(content.as_bytes())),
            );
            self.documents.insert(path.to_string(), Rc::clone(&content));
            content
        };
        self.remaining_bytes = self
            .remaining_bytes
            .checked_sub(content.len() as u64)
            .ok_or_else(over_budget)?;
        Ok(content)
    }

    fn schema(
        &mut self,
        schema: &SchemaRef,
        depth: usize,
    ) -> Result<Option<DefinitionSource>, TaxonomyLoaderError> {
        let SchemaRef { path, namespace } = schema;
        if let Some((actual, targets)) = self.schemas.get(path) {
            let target = namespace.target(actual)?;
            if *namespace == NamespaceRule::Any || targets.contains(target) {
                return Ok(None);
            }
        }
        check_depth(path, depth)?;
        let content = self.read(path)?;
        let actual = schema::target_namespace(&content)?;
        let target = namespace.target(&actual)?.to_owned();
        self.schemas
            .entry(path.clone())
            .or_insert_with(|| (actual, HashSet::new()))
            .1
            .insert(target.clone());
        self.declarations(path, &target, &content, depth)?;
        for reference in linkbase::extract_linkbase_refs(&content, path)? {
            self.schedule(Request::Linkbase(reference, target.clone()), depth)?;
        }
        Ok(Some(DefinitionSource {
            reference: Reference {
                document: path.clone(),
                fragment: None,
            },
            namespace: target,
            content,
        }))
    }

    fn declarations(
        &mut self,
        path: &str,
        target: &str,
        content: &str,
        depth: usize,
    ) -> Result<(), TaxonomyLoaderError> {
        schema::parse_schema(content, path, target, &mut self.taxonomy, &mut self.index)?;
        for imported in schema::extract_import_refs(content, path, target)? {
            self.schedule(Request::Schema(imported), depth + 1)?;
        }
        self.loader
            .loaded_schemas
            .borrow_mut()
            .insert(path.to_owned());
        Ok(())
    }

    fn discover_locators(
        &mut self,
        mut source: DefinitionSource,
        depth: usize,
    ) -> Result<(), TaxonomyLoaderError> {
        let Some(mut schemas) = source.locator_schemas()? else {
            return Ok(());
        };
        let path = &source.reference.document;
        // A selected embedded linkbase may refer back to its own declarations.
        // Index those without implicitly selecting its sibling linkbases.
        if schemas.remove(path)
            && let Ok(actual) = schema::target_namespace(&source.content)
        {
            if !actual.is_empty() {
                source.namespace = actual;
            }
            if !self
                .schemas
                .get(path)
                .is_some_and(|(_, targets)| targets.contains(&source.namespace))
            {
                self.declarations(path, &source.namespace, &source.content, depth)?;
            }
        }
        for path in schemas {
            self.schedule(
                Request::Schema(SchemaRef {
                    path,
                    namespace: NamespaceRule::Any,
                }),
                depth + 1,
            )?;
        }
        self.definitions.push(source);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_requests_do_not_exhaust_the_view_limit() -> anyhow::Result<()> {
        let loader = TaxonomyLoader::offline();
        let mut discovery = Discovery::new(&loader);
        for id in 0..MAX_VIEWS {
            let request = Request::Linkbase(
                Reference {
                    document: "base.xsd".into(),
                    fragment: Some(id.to_string()),
                },
                "urn:test".into(),
            );
            discovery.schedule(request.clone(), 1)?;
            discovery.schedule(request, 1)?;
        }
        anyhow::ensure!(discovery.pending.len() == MAX_VIEWS);
        let extra = Request::Schema(SchemaRef {
            path: "extra.xsd".into(),
            namespace: NamespaceRule::Any,
        });
        anyhow::ensure!(discovery.schedule(extra, 1).is_err());
        Ok(())
    }

    #[test]
    fn byte_limit_spans_local_files_and_cached_or_reused_documents() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let local = dir.path().join("local.xsd");
        let url = "https://example.com/schema.xsd";
        let cache = TaxonomyLoader::url_to_cache_path(url, dir.path());
        let schema = r#"<schema xmlns="http://www.w3.org/2001/XMLSchema"/>"#;
        std::fs::write(&local, schema)?;
        std::fs::write(&cache, schema)?;
        let loader = TaxonomyLoader::offline_with_cache_dir(dir.path());
        let local = local.to_string_lossy();
        for second in [url, local.as_ref()] {
            let mut discovery = Discovery::new(&loader);
            discovery.remaining_bytes = (schema.len() * 2) as u64;
            discovery.read(&local)?;
            discovery.read(second)?;
            anyhow::ensure!(discovery.remaining_bytes == 0);
            anyhow::ensure!(discovery.read(second).is_err());

            let mut discovery = Discovery::new(&loader);
            discovery.remaining_bytes = (schema.len() * 2 - 1) as u64;
            discovery.read(&local)?;
            let error = discovery
                .read(second)
                .err()
                .ok_or_else(|| anyhow::anyhow!("accepted an oversized second document"))?;
            anyhow::ensure!(error.to_string().contains("byte limit"), "{error}");
        }
        Ok(())
    }
}
