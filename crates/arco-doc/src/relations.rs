use std::collections::{BTreeMap, BTreeSet};

use arco_core::{Entity, GraphSnapshot, SourceLocation};
use arco_proto::{BranchId, Direction, RevSeq, Uid};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Citation {
    pub document: Uid,
    pub key: String,
    pub branch: BranchId,
    pub revision: RevSeq,
    pub location: SourceLocation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Relation {
    pub subject_uid: Uid,
    pub subject: Entity,
    pub predicate: String,
    pub object_uid: Uid,
    pub object: Entity,
    pub sources: Vec<Citation>,
}

/// Projected relations, grouped by canonical identities in a single authorized view.
pub struct CorpusGraph {
    relations: Vec<Relation>,
    outgoing: BTreeMap<Uid, Vec<usize>>,
    incoming: BTreeMap<Uid, Vec<usize>>,
}

impl CorpusGraph {
    pub fn build(view: &GraphSnapshot<'_>) -> arco_core::Result<Self> {
        let mut grouped = BTreeMap::new();
        for document in view.corpus_documents()? {
            for claim in document.claims {
                let Some(segment) = document.segments.get(claim.segment as usize) else {
                    return Err(arco_core::Error::Corrupt("missing claim segment"));
                };
                let entry = grouped
                    .entry((claim.subject_uid, claim.predicate.clone(), claim.object_uid))
                    .or_insert_with(|| Relation {
                        subject_uid: claim.subject_uid,
                        subject: claim.subject,
                        predicate: claim.predicate,
                        object_uid: claim.object_uid,
                        object: claim.object,
                        sources: Vec::new(),
                    });
                let citation = Citation {
                    document: document.uid,
                    key: document.key.clone(),
                    branch: document.branch,
                    revision: document.revision,
                    location: segment.location.clone(),
                };
                if !entry.sources.contains(&citation) {
                    entry.sources.push(citation);
                }
            }
        }
        let mut outgoing: BTreeMap<Uid, Vec<usize>> = BTreeMap::new();
        let mut incoming: BTreeMap<Uid, Vec<usize>> = BTreeMap::new();
        let relations: Vec<_> = grouped.into_values().collect();
        for (index, relation) in relations.iter().enumerate() {
            outgoing
                .entry(relation.subject_uid)
                .or_default()
                .push(index);
            incoming.entry(relation.object_uid).or_default().push(index);
        }
        Ok(Self {
            relations,
            outgoing,
            incoming,
        })
    }

    pub fn relations(&self) -> &[Relation] {
        &self.relations
    }

    pub fn traverse(
        &self,
        start: Uid,
        predicate: Option<&str>,
        hops: usize,
        direction: Direction,
    ) -> Vec<&Relation> {
        let mut reached = BTreeSet::new();
        let mut visited = BTreeSet::from([start]);
        let mut frontier = BTreeSet::from([start]);
        for _ in 0..hops {
            let mut next = BTreeSet::new();
            for uid in frontier {
                if matches!(direction, Direction::Forward | Direction::Both)
                    && let Some(edges) = self.outgoing.get(&uid)
                {
                    for &index in edges {
                        let relation = &self.relations[index];
                        if predicate.is_none_or(|name| name == relation.predicate) {
                            reached.insert(index);
                            if visited.insert(relation.object_uid) {
                                next.insert(relation.object_uid);
                            }
                        }
                    }
                }
                if matches!(direction, Direction::Reverse | Direction::Both)
                    && let Some(edges) = self.incoming.get(&uid)
                {
                    for &index in edges {
                        let relation = &self.relations[index];
                        if predicate.is_none_or(|name| name == relation.predicate) {
                            reached.insert(index);
                            if visited.insert(relation.subject_uid) {
                                next.insert(relation.subject_uid);
                            }
                        }
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            frontier = next;
        }
        reached
            .into_iter()
            .map(|index| &self.relations[index])
            .collect()
    }
}
