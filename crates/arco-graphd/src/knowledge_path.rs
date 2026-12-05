use arco_core::{EvidenceView, GraphSnapshot, Vault};
use serde_json::{Value, json};

use crate::semantic_encoder::SemanticEncoder;
use crate::service::Result;

pub(crate) const MAX_HITS: usize = 20;
const MAX_PATHS_PER_HIT: usize = 16;

pub(crate) fn search(
    vault: &Vault,
    view: &GraphSnapshot<'_>,
    query: &str,
    limit: usize,
    encoder: &SemanticEncoder,
) -> Result<Value> {
    let evidence = EvidenceView::load(view)?;
    // corpus_documents orders documents by key. Segment order breaks remaining score ties.
    let mut positions = Vec::new();
    let mut texts = Vec::new();
    for doc in evidence.documents() {
        for (index, segment) in doc.segments.iter().enumerate() {
            if !segment.text.trim().is_empty() {
                positions.push((doc, index));
                texts.push(segment.text.as_str());
            }
        }
    }
    let mut hits = Vec::new();
    for (offset, score) in encoder.rank(vault, query, &texts, limit)? {
        let (doc, index) = positions[offset];
        let segment = &doc.segments[index];
        hits.push(json!({
            "document": doc.uid,
            "segment": index,
            "key": doc.key,
            "title": doc.title,
            "branch": doc.branch,
            "revision": doc.revision,
            "location": segment.location,
            "excerpt": segment.text,
            "score": score,
            "paths": evidence.paths(doc.uid, index, MAX_PATHS_PER_HIT)?,
        }));
    }
    Ok(json!({"revision":view.revision(), "hits":hits}))
}
