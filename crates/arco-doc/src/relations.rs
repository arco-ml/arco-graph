use std::collections::{BTreeMap, BTreeSet};

use arco_core::GraphSnapshot;
pub use arco_core::{CorpusCitation as Citation, CorpusRelation as Relation};
use arco_proto::{Direction, Uid};
use unicode_normalization::UnicodeNormalization;

/// Projected relations, grouped by canonical identities in a single authorized view.
pub struct CorpusGraph {
    relations: Vec<Relation>,
    outgoing: BTreeMap<Uid, Vec<usize>>,
    incoming: BTreeMap<Uid, Vec<usize>>,
}

impl CorpusGraph {
    pub fn build(view: &GraphSnapshot<'_>) -> arco_core::Result<Self> {
        let relations = view.corpus_relations(None, usize::MAX)?;
        let mut outgoing: BTreeMap<Uid, Vec<usize>> = BTreeMap::new();
        let mut incoming: BTreeMap<Uid, Vec<usize>> = BTreeMap::new();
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
        let canonical = predicate.map(|name| name.nfc().collect::<String>());
        let predicate = canonical.as_deref();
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
