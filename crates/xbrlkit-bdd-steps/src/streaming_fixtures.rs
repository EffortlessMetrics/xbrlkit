//! Deterministic XBRL instance generation and bounded-read plumbing for the
//! streaming acceptance scenarios.
//!
//! The scenarios previously asserted invented observations (a hardcoded 45 MB
//! peak and a single fabricated fact). These helpers build a real document and
//! parse it through the production streaming reader so the assertions observe
//! the handler's actual output.

use std::fmt::Write as _;
use std::io::{self, Read};
use xbrlkit_stream::{FactHandler, StreamingContext, StreamingFact, StreamingUnit};

/// Largest single read the parser may request. Anything larger means the
/// reader is trying to buffer the document instead of streaming it.
pub const MAX_READ_CHUNK: usize = 64 * 1024;

/// Build a synthetic XBRL instance with `fact_count` numeric facts.
///
/// When `missing_every` is `Some(n)`, every `n`-th fact references a context
/// that is never defined, so context completeness has real work to do.
#[must_use]
pub fn filing(fact_count: usize, missing_every: Option<usize>) -> String {
    let mut xml = String::with_capacity(fact_count * 128 + 512);
    xml.push_str("<?xml version=\"1.0\"?>\n");
    xml.push_str(concat!(
        "<xbrl xmlns=\"http://www.xbrl.org/2003/instance\" ",
        "xmlns:xbrli=\"http://www.xbrl.org/2003/instance\" ",
        "xmlns:us-gaap=\"http://fasb.org/us-gaap/2023\">\n"
    ));
    xml.push_str(
        "<xbrli:unit id=\"usd\"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>\n",
    );

    for index in 0..fact_count {
        let missing = missing_every.is_some_and(|every| every > 0 && index % every == 0);
        if !missing {
            write!(
                xml,
                concat!(
                    "<xbrli:context id=\"ctx-{index}\">",
                    "<xbrli:entity><xbrli:identifier scheme=\"http://www.sec.gov/CIK\">",
                    "0000000000</xbrli:identifier></xbrli:entity>",
                    "<xbrli:period><xbrli:instant>2024-12-31</xbrli:instant></xbrli:period>",
                    "</xbrli:context>\n"
                ),
                index = index
            )
            .expect("writing to String cannot fail");
        }
        write!(
            xml,
            concat!(
                "<us-gaap:Revenue contextRef=\"ctx-{index}\" unitRef=\"usd\" ",
                "decimals=\"0\">{index}</us-gaap:Revenue>\n"
            ),
            index = index
        )
        .expect("writing to String cannot fail");
    }

    xml.push_str("</xbrl>\n");
    xml
}

/// Facts whose `contextRef` has no matching collected context.
#[must_use]
pub fn missing_refs(facts: &[StreamingFact], contexts: &[StreamingContext]) -> Vec<String> {
    let ids = contexts
        .iter()
        .map(|context| context.id.as_str())
        .collect::<std::collections::HashSet<_>>();
    facts
        .iter()
        .filter(|fact| !ids.contains(fact.context_ref.as_str()))
        .map(|fact| fact.context_ref.clone())
        .collect()
}

/// The context references [`filing`] deliberately leaves undefined.
#[must_use]
pub fn expected_missing_refs(fact_count: usize, missing_every: Option<usize>) -> Vec<String> {
    let Some(every) = missing_every.filter(|every| *every > 0) else {
        return Vec::new();
    };
    (0..fact_count)
        .step_by(every)
        .map(|index| format!("ctx-{index}"))
        .collect()
}

/// Reader that fails if the consumer asks for more than [`MAX_READ_CHUNK`] in a
/// single read, proving the parser consumes the document incrementally.
pub struct CappedReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> CappedReader<'a> {
    #[must_use]
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
}

impl Read for CappedReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.len() > MAX_READ_CHUNK {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "parser requested a {} byte read; streaming must stay under {MAX_READ_CHUNK}",
                    buf.len()
                ),
            ));
        }
        let remaining = self.data.len().saturating_sub(self.pos);
        let count = buf.len().min(remaining);
        buf[..count].copy_from_slice(&self.data[self.pos..self.pos + count]);
        self.pos += count;
        Ok(count)
    }
}

/// Handler that records everything the parser emits.
#[derive(Default)]
pub struct CollectingHandler {
    pub facts: Vec<StreamingFact>,
    pub contexts: Vec<StreamingContext>,
    pub units: Vec<StreamingUnit>,
}

impl FactHandler for CollectingHandler {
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

/// Parse `xml` through the production streaming reader with the bounded reader.
pub fn parse_bounded(xml: &str) -> anyhow::Result<CollectingHandler> {
    use std::io::BufReader;
    use xbrlkit_stream::XbrlStreamReader;

    let reader = BufReader::new(CappedReader::new(xml.as_bytes()));
    let parsed = XbrlStreamReader::new(reader, CollectingHandler::default())
        .parse()
        .map_err(|error| anyhow::anyhow!("streaming parse failed: {error}"))?;
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_filing_parses_with_expected_counts() -> anyhow::Result<()> {
        let xml = filing(10, Some(2));
        let handler = parse_bounded(&xml)?;
        assert_eq!(handler.facts.len(), 10);
        assert_eq!(handler.contexts.len(), 5);
        assert_eq!(handler.units.len(), 1);
        assert_eq!(expected_missing_refs(10, Some(2)).len(), 5);
        Ok(())
    }

    #[test]
    fn capped_reader_rejects_document_sized_reads() {
        let data = vec![0u8; 8];
        let mut reader = CappedReader::new(&data);
        let mut big = vec![0u8; MAX_READ_CHUNK + 1];
        assert!(reader.read(&mut big).is_err());
    }
}
