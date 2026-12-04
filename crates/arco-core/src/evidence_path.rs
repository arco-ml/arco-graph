//! Attach authorized documentary relations to an exact hit in a corpus snapshot.

use std::collections::{BTreeMap, BTreeSet};

use arco_proto::{EdgeCitation, EpistemicStatus, Uid};
use serde::Serialize;

use crate::{
    CorpusCitation, CorpusDocument, CorpusRelation, DOCUMENT_LINK_PREDICATE, Entity, GraphSnapshot,
    Result, SourceLocation,
};

#[derive(Clone, Debug, Serialize)]
pub struct EvidenceSource {
    #[serde(flatten)]
    pub citation: CorpusCitation,
    /// Zero-based index into this version of the document.
    pub segment: usize,
    pub excerpt: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvidenceNative {
    pub status: EpistemicStatus,
    pub confidence: u8,
    pub weight_cost: f32,
    pub citation: EdgeCitation,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvidenceEdge {
    pub subject_uid: Uid,
    pub subject: Entity,
    pub predicate: String,
    pub object_uid: Uid,
    pub object: Entity,
    pub sources: Vec<EvidenceSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native: Option<EvidenceNative>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvidencePath {
    pub anchor: EvidenceEdge,
    pub via_uid: Option<Uid>,
    pub next: Option<EvidenceEdge>,
}

/// The retrieval bank and the traversal read through the same revision and context.
pub struct EvidenceView<'view, 'vault> {
    snapshot: &'view GraphSnapshot<'vault>,
    documents: Vec<CorpusDocument>,
    by_uid: BTreeMap<Uid, usize>,
}

impl<'view, 'vault> EvidenceView<'view, 'vault> {
    pub fn load(snapshot: &'view GraphSnapshot<'vault>) -> Result<Self> {
        let mut documents = snapshot.corpus_documents()?;
        // A v1 archive can retain decomposed predicates after its projection has
        // been re-keyed to NFC. Compare in the projection's namespace.
        for claim in documents.iter_mut().flat_map(|doc| &mut doc.claims) {
            if !claim.predicate.is_ascii() && !unicode_normalization::is_nfc(&claim.predicate) {
                claim.predicate = crate::canonical_label(&claim.predicate);
            }
        }
        let by_uid = documents
            .iter()
            .enumerate()
            .map(|(i, d)| (d.uid, i))
            .collect();
        Ok(Self {
            snapshot,
            documents,
            by_uid,
        })
    }

    pub fn documents(&self) -> &[CorpusDocument] {
        &self.documents
    }

    /// The first round serves distinct anchors in their document order. For each
    /// anchor, follow outgoing relations of its object, then of its subject,
    /// in the projection's stable predicate/UID order. Extra routes come last.
    pub fn paths(&self, document: Uid, segment: usize, limit: usize) -> Result<Vec<EvidencePath>> {
        let Some(&index) = self.by_uid.get(&document) else {
            return Ok(vec![]);
        };
        let doc = &self.documents[index];
        if limit == 0 || segment >= doc.segments.len() {
            return Ok(vec![]);
        }
        let mut seen = BTreeSet::new();
        let mut anchors = Vec::new();
        for claim in doc
            .claims
            .iter()
            .filter(|claim| claim.segment as usize == segment)
        {
            let triple = (
                claim.subject_uid,
                claim.predicate.as_str(),
                claim.object_uid,
            );
            if !seen.insert(triple) {
                continue;
            }
            let sources = self
                .snapshot
                .corpus_edge_sources(triple.0, triple.1, triple.2)?;
            let relation = CorpusRelation {
                subject_uid: claim.subject_uid,
                subject: claim.subject.clone(),
                predicate: claim.predicate.clone(),
                object_uid: claim.object_uid,
                object: claim.object.clone(),
                sources,
            };
            let edge = self.edge(relation)?;
            if edge
                .sources
                .iter()
                .any(|s| s.citation.document == document && s.segment == segment)
            {
                anchors.push(edge);
                if anchors.len() == limit {
                    break;
                }
            }
        }

        if anchors.len() < limit
            && matches!(doc.segments[segment].location, SourceLocation::Lines { .. })
        {
            for link in self
                .snapshot
                .links_by_uid(Some(doc.uid), None, usize::MAX)?
            {
                if link
                    .sources
                    .iter()
                    .any(|source| contains_line(&doc.segments[segment].location, &source.location))
                {
                    anchors.push(self.edge(link)?);
                    if anchors.len() == limit {
                        break;
                    }
                }
            }
        }

        let mut extra_slots = limit - anchors.len();
        let mut primary = Vec::new();
        let mut extra = Vec::new();
        for anchor in anchors {
            let mut first = None;
            let mut visited = BTreeSet::new();
            'routes: for via in [anchor.object_uid, anchor.subject_uid] {
                if !visited.insert(via) {
                    continue;
                }
                // A keyed outgoing prefix avoids a vault-wide relation scan.
                for relation in self.snapshot.corpus_relations(Some(via), usize::MAX)? {
                    if relation.object_uid == anchor.subject_uid
                        || relation.object_uid == anchor.object_uid
                    {
                        continue;
                    }
                    let next = self.edge(relation)?;
                    if next.sources.is_empty() {
                        continue;
                    }
                    let path = EvidencePath {
                        anchor: anchor.clone(),
                        via_uid: Some(via),
                        next: Some(next),
                    };
                    if first.is_none() {
                        first = Some(path);
                    } else {
                        extra.push(path);
                        extra_slots -= 1;
                    }
                    if extra_slots == 0 {
                        break 'routes;
                    }
                }
            }
            primary.push(first.unwrap_or(EvidencePath {
                anchor,
                via_uid: None,
                next: None,
            }));
        }
        primary.extend(extra);
        Ok(primary)
    }

    fn link_evidence(&self, relation: &CorpusRelation) -> Result<Vec<EvidenceSource>> {
        let Some(&index) = self.by_uid.get(&relation.subject_uid) else {
            return Ok(vec![]);
        };
        let doc = &self.documents[index];
        let cited: BTreeMap<_, _> = relation
            .sources
            .iter()
            .filter(|c| {
                (c.document, c.key.as_str(), c.branch, c.revision)
                    == (doc.uid, doc.key.as_str(), doc.branch, doc.revision)
            })
            .filter_map(|c| Some((line_number(&c.location)?, c)))
            .collect();
        let Some(bytes) = self.snapshot.original(doc.uid)? else {
            return Ok(vec![]);
        };
        // Excerpts come from the physical original even when an RPC importer
        // supplied different presentation text or a segment spanning many lines.
        let original = String::from_utf8_lossy(&bytes);
        let mut excerpts = BTreeMap::new();
        for (index, line) in original.lines().enumerate() {
            if let Ok(number) = u32::try_from(index + 1)
                && let Some(&citation) = cited.get(&number)
            {
                excerpts.insert(number, (citation, line));
            }
        }
        let mut sources = Vec::new();
        for (index, chunk) in doc.segments.iter().enumerate() {
            if let SourceLocation::Lines { first, last } = chunk.location
                && first > 0
                && first <= last
            {
                for (_, &(citation, excerpt)) in excerpts.range(first..=last) {
                    sources.push(EvidenceSource {
                        citation: citation.clone(),
                        segment: index,
                        excerpt: excerpt.into(),
                    });
                }
            }
        }
        Ok(sources)
    }

    fn claim_evidence(&self, relation: &CorpusRelation) -> Vec<EvidenceSource> {
        let mut sources = Vec::new();
        let mut seen = BTreeSet::new();
        for citation in &relation.sources {
            let Some(&index) = self.by_uid.get(&citation.document) else {
                continue;
            };
            let doc = &self.documents[index];
            if (doc.key.as_str(), doc.branch, doc.revision)
                != (citation.key.as_str(), citation.branch, citation.revision)
            {
                continue;
            }
            // Two chunks may share the same printed page/row/line number. The
            // claim's own segment and exact triple identify the evidence.
            for claim in &doc.claims {
                if claim.subject_uid != relation.subject_uid
                    || claim.object_uid != relation.object_uid
                    || claim.predicate != relation.predicate
                {
                    continue;
                }
                let index = claim.segment as usize;
                if let Some(chunk) = doc.segments.get(index)
                    && chunk.location == citation.location
                    && seen.insert((doc.uid, index))
                {
                    sources.push(EvidenceSource {
                        citation: citation.clone(),
                        segment: index,
                        excerpt: chunk.text.clone(),
                    });
                }
            }
        }
        sources
    }

    fn edge(&self, relation: CorpusRelation) -> Result<EvidenceEdge> {
        let sources = if relation.predicate == DOCUMENT_LINK_PREDICATE
            && relation
                .sources
                .first()
                .is_some_and(|c| c.document == relation.subject_uid)
        {
            self.link_evidence(&relation)?
        } else {
            self.claim_evidence(&relation)
        };
        let triple = (
            relation.subject_uid,
            relation.predicate.as_str(),
            relation.object_uid,
        );
        let mut native = None;
        if let Some(citation) = self.snapshot.edge_citation(triple.0, triple.1, triple.2)?
            && self.by_uid.contains_key(&citation.document)
            && let Some(props) = self
                .snapshot
                .edge_properties(triple.0, triple.1, triple.2)?
        {
            native = Some(EvidenceNative {
                status: props.status,
                confidence: props.confidence,
                weight_cost: props.weight_cost,
                citation,
            });
        }
        Ok(EvidenceEdge {
            subject_uid: relation.subject_uid,
            subject: relation.subject,
            predicate: relation.predicate,
            object_uid: relation.object_uid,
            object: relation.object,
            sources,
            native,
        })
    }
}

fn line_number(location: &SourceLocation) -> Option<u32> {
    match location {
        SourceLocation::Lines { first, last } if first == last => Some(*first),
        _ => None,
    }
}

fn contains_line(segment: &SourceLocation, citation: &SourceLocation) -> bool {
    matches!((segment, line_number(citation)), (SourceLocation::Lines {first,last}, Some(line)) if (*first..=*last).contains(&line))
}
