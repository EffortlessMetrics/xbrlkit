//! SAX-style streaming XBRL parser for large filings.
//!
//! This crate provides memory-efficient parsing of large XBRL documents
//! using event-based (SAX-style) parsing via `quick-xml`.
//!
//! # Example
//! ```
//! # fn main() -> anyhow::Result<()> {
//! use xbrlkit_xbrl_stream::{XbrlStreamReader, StreamingFact, FactHandler};
//! use std::io::Cursor;
//!
//! #[derive(Default)]
//! struct PrintHandler {
//!     facts: Vec<StreamingFact>,
//! }
//!
//! impl FactHandler for PrintHandler {
//!     fn on_fact(&mut self, fact: StreamingFact) -> anyhow::Result<()> {
//!         println!("Fact: {} = {}", fact.concept, fact.value);
//!         self.facts.push(fact);
//!         Ok(())
//!     }
//! }
//!
//! let xml = r#"<xbrl xmlns:us-gaap="http://fasb.org/us-gaap/2023">
//!     <us-gaap:Revenue contextRef="ctx-1" unitRef="usd" decimals="-3">12345000</us-gaap:Revenue>
//! </xbrl>"#;
//!
//! let handler = PrintHandler::default();
//! let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
//! let handler = reader.parse()?;
//! assert_eq!(handler.facts.len(), 1);
//! # Ok(())
//! # }
//! ```

use quick_xml::Reader;
use quick_xml::events::Event;
use std::io::BufRead;

/// A streaming XBRL fact as extracted from the XML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamingFact {
    /// Full concept name (e.g., "us-gaap:Revenue")
    pub concept: String,
    /// Context reference ID
    pub context_ref: String,
    /// Optional unit reference
    pub unit_ref: Option<String>,
    /// Optional decimals attribute
    pub decimals: Option<String>,
    /// Fact value (normalized)
    pub value: String,
}

/// A streaming XBRL context definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamingContext {
    /// Context ID
    pub id: String,
    /// Entity identifier scheme
    pub entity_scheme: Option<String>,
    /// Entity identifier value
    pub entity_value: Option<String>,
    /// Period type (instant or duration)
    pub period: StreamingPeriod,
}

/// Period definition for streaming contexts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamingPeriod {
    /// Instant period with date
    Instant(String),
    /// Duration period with start and end dates
    Duration { start: String, end: String },
    /// Period not yet determined or invalid
    Unknown,
}

/// A streaming XBRL unit definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamingUnit {
    /// Unit ID
    pub id: String,
    /// Measure (e.g., "iso4217:USD")
    pub measure: Option<String>,
}

/// Callback trait for handling XBRL events during streaming parse.
pub trait FactHandler: Send {
    /// Called when a fact is fully parsed.
    fn on_fact(&mut self, fact: StreamingFact) -> anyhow::Result<()>;
    /// Called when a context definition is found.
    fn on_context(&mut self, context: StreamingContext) -> anyhow::Result<()> {
        let _ = context;
        Ok(())
    }
    /// Called when a unit definition is found.
    fn on_unit(&mut self, unit: StreamingUnit) -> anyhow::Result<()> {
        let _ = unit;
        Ok(())
    }
}

/// Error type for streaming XBRL parsing.
#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    /// XML parsing error.
    #[error("XML parsing error: {source}")]
    XmlError {
        /// Source XML error.
        #[source]
        source: quick_xml::Error,
    },

    /// Structural error (missing required element, etc.).
    #[error("Structure error: {0}")]
    StructureError(String),
    /// Handler callback error.
    #[error("Handler error: {0}")]
    HandlerError(#[source] anyhow::Error),
}

// Written out instead of `#[from]`: `thiserror`'s generated initializer trips
// clippy 1.100's `redundant_field_names` in derived code that item-level
// `allow` attributes cannot reach. Behavior (`?` conversion plus the
// `Error::source` chain via `#[source]`) is identical.
impl From<quick_xml::Error> for StreamError {
    fn from(source: quick_xml::Error) -> Self {
        Self::XmlError { source }
    }
}

/// Streaming XBRL parser using SAX-style event parsing.
pub struct XbrlStreamReader<R: BufRead, H: FactHandler> {
    reader: Reader<R>,
    handler: H,
    buffer: Vec<u8>,
}

impl<R: BufRead, H: FactHandler> XbrlStreamReader<R, H> {
    /// Create a new streaming XBRL parser.
    pub fn new(source: R, handler: H) -> Self {
        let reader = Reader::from_reader(source);
        // Do NOT trim text per event: a logical value split across Text /
        // GeneralRef / CData events would lose its internal spaces
        // ("Fish &amp; Chips" became "Fish&Chips"). Assemble raw chunks
        // and trim once at the completed value instead.
        Self {
            reader,
            handler,
            buffer: Vec::with_capacity(4096),
        }
    }

    /// Parse the XBRL document, invoking handler callbacks as events occur.
    ///
    /// # Errors
    /// Returns `StreamError` on XML parsing failures or handler errors.
    #[allow(clippy::too_many_lines)]
    pub fn parse(mut self) -> Result<H, StreamError> {
        let mut current_fact: Option<StreamingFactBuilder> = None;
        let mut current_context: Option<StreamingContextBuilder> = None;
        let mut current_unit: Option<StreamingUnitBuilder> = None;
        // Payload capture for the context/unit sub-elements. Text events are
        // accumulated here and assigned when the sub-element closes, so entity
        // and CDATA splitting cannot lose fragments.
        let mut context_field: Option<(ContextField, String)> = None;
        let mut unit_measure: Option<String> = None;
        let mut depth = 0u32;

        loop {
            self.buffer.clear();
            match self.reader.read_event_into(&mut self.buffer) {
                Ok(Event::Start(e)) => {
                    let name_bytes = e.name();
                    let name = std::str::from_utf8(name_bytes.as_ref()).map_err(|_| {
                        StreamError::StructureError("Invalid UTF-8 in tag name".into())
                    })?;
                    let name = name.to_string();
                    let local = Self::local_name(&name);

                    depth += 1;

                    // Check if this is a fact element (has contextRef attribute)
                    if let Some(builder) = Self::start_fact(&e, &name)? {
                        current_fact = Some(builder);
                    }

                    // Check for context definition
                    if (name == "xbrli:context" || name.ends_with(":context"))
                        && let Some(id) = Self::get_attr(&e, b"id")?
                    {
                        current_context = Some(StreamingContextBuilder {
                            id,
                            entity_scheme: None,
                            entity_value: None,
                            period_start: None,
                            period_end: None,
                            period_instant: None,
                        });
                    }

                    // Context payload sub-elements.
                    if current_context.is_some() {
                        match local {
                            "identifier" => {
                                if let Some(scheme) = Self::get_attr(&e, b"scheme")?
                                    && let Some(ctx) = &mut current_context
                                {
                                    ctx.entity_scheme = Some(scheme);
                                }
                                context_field = Some((ContextField::Identifier, String::new()));
                            }
                            "instant" => {
                                context_field = Some((ContextField::Instant, String::new()));
                            }
                            "startDate" => {
                                context_field = Some((ContextField::StartDate, String::new()));
                            }
                            "endDate" => {
                                context_field = Some((ContextField::EndDate, String::new()));
                            }
                            _ => {}
                        }
                    }

                    // Check for unit definition
                    if (name == "xbrli:unit" || name.ends_with(":unit"))
                        && let Some(id) = Self::get_attr(&e, b"id")?
                    {
                        current_unit = Some(StreamingUnitBuilder { id, measure: None });
                    }

                    // Unit measure sub-element.
                    if current_unit.is_some() && local == "measure" {
                        unit_measure = Some(String::new());
                    }
                }

                Ok(Event::Empty(e)) => {
                    // Self-closing elements never produce an End event;
                    // complete them immediately so empty facts are reported
                    // instead of silently dropped.
                    let name_bytes = e.name();
                    let name = std::str::from_utf8(name_bytes.as_ref()).map_err(|_| {
                        StreamError::StructureError("Invalid UTF-8 in tag name".into())
                    })?;
                    let name = name.to_string();
                    if let Some(builder) = Self::start_fact(&e, &name)? {
                        let fact = builder.build();
                        self.handler
                            .on_fact(fact)
                            .map_err(StreamError::HandlerError)?;
                    }
                }

                Ok(Event::Text(e)) => {
                    if current_fact.is_some() || context_field.is_some() || unit_measure.is_some() {
                        let text = e.xml10_content().map_err(|_| {
                            StreamError::StructureError("Invalid text content".into())
                        })?;
                        // xml10_content decodes + normalizes EOLs but does not
                        // expand entity references; unescape restores the
                        // pre-upgrade (BytesText::unescape) semantics.
                        let text = quick_xml::escape::unescape(&text).map_err(|_| {
                            StreamError::StructureError("Invalid text content".into())
                        })?;
                        if let Some(fact) = &mut current_fact {
                            fact.value.push_str(&text);
                        } else if let Some((_, buf)) = &mut context_field {
                            buf.push_str(&text);
                        } else if let Some(buf) = &mut unit_measure {
                            buf.push_str(&text);
                        }
                    }
                }

                Ok(Event::GeneralRef(e)) => {
                    // Entity references (`&amp;`, `&#65;`, ...) arrive as
                    // separate events; dropping them silently corrupts values.
                    if let Some(fact) = &mut current_fact {
                        let resolved = Self::resolve_reference(&e)?;
                        fact.value.push_str(&resolved);
                    }
                }

                Ok(Event::CData(e)) => {
                    // CDATA content is literal: decode + EOL normalization,
                    // but no entity expansion (per XML spec).
                    if let Some(fact) = &mut current_fact {
                        let text = e.xml10_content().map_err(|_| {
                            StreamError::StructureError("Invalid text content".into())
                        })?;
                        fact.value.push_str(&text);
                    }
                }

                Ok(Event::End(e)) => {
                    let name_bytes = e.name();
                    let name = std::str::from_utf8(name_bytes.as_ref()).map_err(|_| {
                        StreamError::StructureError("Invalid UTF-8 in end tag".into())
                    })?;
                    let name = name.to_string();
                    let local = Self::local_name(&name);

                    depth = depth.saturating_sub(1);

                    // Close a captured context payload sub-element.
                    if let Some((field, buf)) = context_field.take() {
                        if field.local_name() == local {
                            let value = buf.trim().to_string();
                            if let Some(ctx) = &mut current_context {
                                match field {
                                    ContextField::Identifier => ctx.entity_value = Some(value),
                                    ContextField::Instant => ctx.period_instant = Some(value),
                                    ContextField::StartDate => ctx.period_start = Some(value),
                                    ContextField::EndDate => ctx.period_end = Some(value),
                                }
                            }
                        } else {
                            context_field = Some((field, buf));
                        }
                    }

                    // Close a captured unit measure.
                    if unit_measure.is_some() && local == "measure" {
                        let value = unit_measure.take().unwrap_or_default().trim().to_string();
                        if let Some(unit) = &mut current_unit
                            && unit.measure.is_none()
                        {
                            unit.measure = Some(value);
                        }
                    }

                    // Finish fact if we're closing a fact element
                    if let Some(fact_builder) = current_fact.take() {
                        if Self::is_fact_end(&name, &fact_builder.concept) {
                            let fact = fact_builder.build();
                            self.handler
                                .on_fact(fact)
                                .map_err(StreamError::HandlerError)?;
                        } else {
                            // Not our fact, restore it
                            current_fact = Some(fact_builder);
                        }
                    }

                    // Finish context
                    if (name == "xbrli:context" || name.ends_with(":context"))
                        && current_context.is_some()
                        && let Some(ctx_builder) = current_context.take()
                    {
                        let context = ctx_builder.build();
                        self.handler
                            .on_context(context)
                            .map_err(StreamError::HandlerError)?;
                    }

                    // Finish unit
                    if (name == "xbrli:unit" || name.ends_with(":unit"))
                        && current_unit.is_some()
                        && let Some(unit_builder) = current_unit.take()
                    {
                        let unit = unit_builder.build();
                        self.handler
                            .on_unit(unit)
                            .map_err(StreamError::HandlerError)?;
                    }
                }

                Ok(Event::Eof) => break,

                Err(e) => {
                    return Err(StreamError::XmlError { source: e });
                }
                _ => {}
            }
        }

        Ok(self.handler)
    }

    /// Builds a fact accumulator for a start (or empty) element carrying
    /// a `contextRef` attribute. Returns `None` for non-fact elements.
    fn start_fact(
        e: &quick_xml::events::BytesStart<'_>,
        name: &str,
    ) -> Result<Option<StreamingFactBuilder>, StreamError> {
        if let Some(ctx_ref) = Self::get_attr(e, b"contextRef")? {
            let unit_ref = Self::get_attr(e, b"unitRef")?;
            let decimals = Self::get_attr(e, b"decimals")?;
            return Ok(Some(StreamingFactBuilder {
                concept: name.to_string(),
                context_ref: ctx_ref,
                unit_ref,
                decimals,
                value: String::new(),
            }));
        }
        Ok(None)
    }

    /// Local part of a possibly-prefixed XML qualified name.
    fn local_name(name: &str) -> &str {
        name.rsplit(':').next().unwrap_or(name)
    }

    fn resolve_reference(e: &quick_xml::events::BytesRef<'_>) -> Result<String, StreamError> {
        // Numeric character references (`&#65;`, `&#x41;`).
        if let Some(ch) = e
            .resolve_char_ref()
            .map_err(|_| StreamError::StructureError("Invalid entity reference".into()))?
        {
            return Ok(ch.to_string());
        }
        // Predefined general entities (`&amp;`, `&lt;`, ...). Unknown entity
        // names are an error, not silently dropped content.
        let name = e
            .decode()
            .map_err(|_| StreamError::StructureError("Invalid entity reference".into()))?;
        let raw = format!("&{name};");
        quick_xml::escape::unescape(&raw)
            .map(std::borrow::Cow::into_owned)
            .map_err(|_| StreamError::StructureError("Invalid entity reference".into()))
    }

    fn get_attr(
        e: &quick_xml::events::BytesStart<'_>,
        name: &[u8],
    ) -> Result<Option<String>, StreamError> {
        for attr in e.attributes() {
            let attr = attr.map_err(|_| StreamError::StructureError("Invalid attribute".into()))?;
            if attr.key.as_ref() == name {
                let value = attr
                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .map_err(|_| StreamError::StructureError("Invalid attribute value".into()))?;
                return Ok(Some(value.into_owned()));
            }
        }
        Ok(None)
    }

    fn is_fact_end(end_name: &str, concept: &str) -> bool {
        // Simple case: exact match
        if end_name == concept {
            return true;
        }
        // Handle namespace prefix variations
        if let Some(concept_local) = concept.split(':').nth(1)
            && end_name.ends_with(&format!(":{concept_local}"))
        {
            return true;
        }
        false
    }
}

// Builder pattern for constructing facts during parsing
struct StreamingFactBuilder {
    concept: String,
    context_ref: String,
    unit_ref: Option<String>,
    decimals: Option<String>,
    value: String,
}

impl StreamingFactBuilder {
    fn build(self) -> StreamingFact {
        StreamingFact {
            concept: self.concept,
            context_ref: self.context_ref,
            unit_ref: self.unit_ref,
            decimals: self.decimals,
            value: self.value.trim().to_string(),
        }
    }
}

struct StreamingContextBuilder {
    id: String,
    entity_scheme: Option<String>,
    entity_value: Option<String>,
    period_start: Option<String>,
    period_end: Option<String>,
    period_instant: Option<String>,
}

impl StreamingContextBuilder {
    fn build(self) -> StreamingContext {
        let period = if let Some(instant) = self.period_instant {
            StreamingPeriod::Instant(instant)
        } else if let (Some(start), Some(end)) = (self.period_start, self.period_end) {
            StreamingPeriod::Duration { start, end }
        } else {
            StreamingPeriod::Unknown
        };

        StreamingContext {
            id: self.id,
            entity_scheme: self.entity_scheme,
            entity_value: self.entity_value,
            period,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContextField {
    Identifier,
    Instant,
    StartDate,
    EndDate,
}

impl ContextField {
    fn local_name(self) -> &'static str {
        match self {
            Self::Identifier => "identifier",
            Self::Instant => "instant",
            Self::StartDate => "startDate",
            Self::EndDate => "endDate",
        }
    }
}

struct StreamingUnitBuilder {
    id: String,
    measure: Option<String>,
}

impl StreamingUnitBuilder {
    fn build(self) -> StreamingUnit {
        StreamingUnit {
            id: self.id,
            measure: self.measure,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[derive(Default)]
    struct TestHandler {
        facts: Vec<StreamingFact>,
        contexts: Vec<StreamingContext>,
        units: Vec<StreamingUnit>,
    }

    impl FactHandler for TestHandler {
        fn on_fact(&mut self, fact: StreamingFact) -> anyhow::Result<()> {
            self.facts.push(fact);
            Ok(())
        }

        fn on_context(&mut self, context: StreamingContext) -> anyhow::Result<()> {
            self.contexts.push(context);
            Ok(())
        }

        fn on_unit(&mut self, unit: StreamingUnit) -> anyhow::Result<()> {
            self.units.push(unit);
            Ok(())
        }
    }

    #[test]
    fn parses_simple_fact() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:us-gaap="http://fasb.org/us-gaap/2023">
    <us-gaap:Revenue contextRef="ctx-1" unitRef="usd" decimals="-3">12345000</us-gaap:Revenue>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.facts.len(), 1);
        let fact = &handler.facts[0];
        assert_eq!(fact.concept, "us-gaap:Revenue");
        assert_eq!(fact.context_ref, "ctx-1");
        assert_eq!(fact.unit_ref, Some("usd".to_string()));
        assert_eq!(fact.decimals, Some("-3".to_string()));
        assert_eq!(fact.value, "12345000");
        Ok(())
    }

    #[test]
    fn parses_multiple_facts() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns:us-gaap="http://fasb.org/us-gaap/2023">
    <us-gaap:Revenue contextRef="ctx-1" unitRef="usd">1000000</us-gaap:Revenue>
    <us-gaap:Assets contextRef="ctx-1" unitRef="usd">5000000</us-gaap:Assets>
    <us-gaap:Liabilities contextRef="ctx-1" unitRef="usd">2000000</us-gaap:Liabilities>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.facts.len(), 3);
        assert_eq!(handler.facts[0].concept, "us-gaap:Revenue");
        assert_eq!(handler.facts[1].concept, "us-gaap:Assets");
        assert_eq!(handler.facts[2].concept, "us-gaap:Liabilities");
        Ok(())
    }

    #[test]
    fn handles_empty_xbrl() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance">
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert!(
            handler.facts.is_empty(),
            "expected no facts, got {:?}",
            handler.facts
        );
        Ok(())
    }

    #[test]
    fn parses_context_definition() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:xbrli="http://www.xbrl.org/2003/instance">
    <xbrli:context id="ctx-1">
        <xbrli:entity>
            <xbrli:identifier scheme="http://www.sec.gov/CIK">0000320193</xbrli:identifier>
        </xbrli:entity>
        <xbrli:period>
            <xbrli:instant>2023-09-30</xbrli:instant>
        </xbrli:period>
    </xbrli:context>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.contexts.len(), 1);
        let context = &handler.contexts[0];
        assert_eq!(context.id, "ctx-1");
        assert_eq!(
            context.entity_scheme.as_deref(),
            Some("http://www.sec.gov/CIK")
        );
        assert_eq!(context.entity_value.as_deref(), Some("0000320193"));
        assert_eq!(
            context.period,
            StreamingPeriod::Instant("2023-09-30".to_string())
        );
        Ok(())
    }

    #[test]
    fn parses_duration_context_payload() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:xbrli="http://www.xbrl.org/2003/instance">
    <xbrli:context id="ctx-D">
        <xbrli:entity>
            <xbrli:identifier scheme="http://www.sec.gov/CIK">0000320193</xbrli:identifier>
        </xbrli:entity>
        <xbrli:period>
            <xbrli:startDate>2023-01-01</xbrli:startDate>
            <xbrli:endDate>2023-12-31</xbrli:endDate>
        </xbrli:period>
    </xbrli:context>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.contexts.len(), 1);
        assert_eq!(
            handler.contexts[0].period,
            StreamingPeriod::Duration {
                start: "2023-01-01".to_string(),
                end: "2023-12-31".to_string(),
            }
        );
        Ok(())
    }

    #[test]
    fn parses_unit_definition() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:xbrli="http://www.xbrl.org/2003/instance">
    <xbrli:unit id="usd">
        <xbrli:measure>iso4217:USD</xbrli:measure>
    </xbrli:unit>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.units.len(), 1);
        assert_eq!(handler.units[0].id, "usd");
        assert_eq!(handler.units[0].measure.as_deref(), Some("iso4217:USD"));
        Ok(())
    }

    #[test]
    fn expands_predefined_entities_in_fact_text() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:us-gaap="http://fasb.org/us-gaap/2023">
    <us-gaap:Name contextRef="ctx-1">AT&amp;T&lt;Corp&gt;&quot;Quoted&quot;&apos;A&apos;</us-gaap:Name>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.facts.len(), 1);
        assert_eq!(handler.facts[0].value, "AT&T<Corp>\"Quoted\"'A'");
        Ok(())
    }

    #[test]
    fn expands_numeric_character_references_in_fact_text() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:us-gaap="http://fasb.org/us-gaap/2023">
    <us-gaap:Code contextRef="ctx-1">A&#65;&#x42;</us-gaap:Code>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.facts.len(), 1);
        assert_eq!(handler.facts[0].value, "AAB");
        Ok(())
    }

    #[test]
    fn rejects_unknown_entity_references() {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:us-gaap="http://fasb.org/us-gaap/2023">
    <us-gaap:Name contextRef="ctx-1">Fish &chips;</us-gaap:Name>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        assert!(reader.parse().is_err());
    }

    #[test]
    fn expands_entities_in_attribute_values() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:us-gaap="http://fasb.org/us-gaap/2023">
    <us-gaap:Revenue contextRef="ctx-&amp;1" unitRef="usd" decimals="-3">12345000</us-gaap:Revenue>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.facts.len(), 1);
        assert_eq!(handler.facts[0].value, "12345000");
        assert_eq!(handler.facts[0].context_ref, "ctx-&1");
        Ok(())
    }

    #[test]
    fn reads_cdata_fact_content_literally() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:us-gaap="http://fasb.org/us-gaap/2023">
    <us-gaap:Note contextRef="ctx-1"><![CDATA[a &amp; b]]></us-gaap:Note>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse()?;

        assert_eq!(handler.facts.len(), 1);
        // CDATA sections are literal: no entity expansion applies.
        assert_eq!(handler.facts[0].value, "a &amp; b");
        Ok(())
    }

    #[test]
    fn reports_malformed_xml_as_a_parser_error() -> anyhow::Result<()> {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance">
    <unclosed>
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        match reader.parse() {
            Err(StreamError::XmlError { .. }) => Ok(()),
            Err(error) => anyhow::bail!("expected an XML parser error, got {error:?}"),
            Ok(_) => anyhow::bail!("malformed XML unexpectedly parsed"),
        }
    }

    #[test]
    fn preserves_internal_spaces_around_entity_references() {
        let xml = r#"<?xml version="1.0"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:us-gaap="http://fasb.org/us-gaap/2023">
    <us-gaap:Name contextRef="ctx-1">Fish &amp; Chips</us-gaap:Name>
    <us-gaap:Code contextRef="ctx-1">A&#65; B</us-gaap:Code>
    <us-gaap:Note contextRef="ctx-1">a <!-- a comment --> <![CDATA[b &amp; c]]> d<?pi data?></us-gaap:Note>
    <us-gaap:Empty contextRef="ctx-1"></us-gaap:Empty>
    <us-gaap:EmptySelfClosed contextRef="ctx-1" />
</xbrl>
"#;

        let handler = TestHandler::default();
        let reader = XbrlStreamReader::new(Cursor::new(xml), handler);
        let handler = reader.parse().expect("parse failed");

        assert_eq!(handler.facts.len(), 5);
        assert_eq!(handler.facts[0].value, "Fish & Chips");
        assert_eq!(handler.facts[1].value, "AA B");
        // CDATA sections are literal; comments and PIs contribute nothing
        // but the whitespace around them is preserved, as in DOM text.
        assert_eq!(handler.facts[2].value, "a  b &amp; c d");
        assert_eq!(handler.facts[3].value, "");
        assert_eq!(handler.facts[4].value, "");
    }
}
