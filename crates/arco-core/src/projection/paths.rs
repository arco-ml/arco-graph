use super::{CorpusRelation, IN, OUT, incident_prefix};
use crate::{Entity, Error, GraphSnapshot, Result};
use arco_proto::{Direction, Uid};
use roaring::RoaringTreemap;

const EDGE_BUDGET: usize = 4096;

#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct CorpusPaths {
    pub paths: Vec<Vec<CorpusRelation>>,
    /// There is another full path, or the visible expansion budget was exhausted.
    pub truncated: bool,
}

/// Largest number of relations one entity lookup returns.
pub const ENTITY_RELATIONS_MAX: usize = 1000;

#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct EntityRelations {
    /// Visible entities with this kind and name (one per classification).
    pub entities: Vec<Uid>,
    pub relations: Vec<CorpusRelation>,
    /// There is at least one more visible relation than returned.
    pub truncated: bool,
}

impl GraphSnapshot<'_> {
    /// The visible documentary relations of an entity found by kind and name, optionally only
    /// those with one predicate, outgoing, incoming or both, with a truncation signal.
    pub fn corpus_entity_relations(
        &self,
        entity: &Entity,
        predicate: Option<&str>,
        direction: Direction,
        limit: usize,
    ) -> Result<EntityRelations> {
        if entity.kind.trim().is_empty() || entity.name.trim().is_empty() {
            return Err(Error::Invalid("entity kind and name are required"));
        }
        if !(1..=ENTITY_RELATIONS_MAX).contains(&limit) {
            return Err(Error::Invalid("relation limit must be between 1 and 1000"));
        }
        let predicate = predicate.map(crate::text::canonical_label);
        if predicate.as_deref().is_some_and(str::is_empty) {
            return Err(Error::Invalid("predicate must be nonempty"));
        }
        let visibility = self.read_visibility()?;
        let tags: &[u8] = match direction {
            Direction::Forward => &[OUT],
            Direction::Reverse => &[IN],
            Direction::Both => &[OUT, IN],
        };
        let mut result = EntityRelations::default();
        'entities: for uid in self.corpus_entity_uids(entity)? {
            if !visibility.bitmap.contains(uid) {
                continue;
            }
            result.entities.push(uid);
            for &tag in tags {
                let prefix = incident_prefix(tag, uid, predicate.as_deref());
                self.visit_relation_groups(&prefix, &visibility.bitmap, |row, _| {
                    let Some(row) = row else { return Ok(true) };
                    if result.relations.len() == limit {
                        result.truncated = true;
                        return Ok(false);
                    }
                    result.relations.push(row);
                    Ok(true)
                })?;
                if result.truncated {
                    break 'entities;
                }
            }
        }
        result.relations.sort_unstable_by(|a, b| {
            (a.subject_uid, &a.predicate, a.object_uid).cmp(&(
                b.subject_uid,
                &b.predicate,
                b.object_uid,
            ))
        });
        // A self-relation is seen from both sides when both directions are read.
        result
            .relations
            .dedup_by(|a, b| a.identity() == b.identity());
        Ok(result)
    }

    /// Follow a sequence of outgoing predicates through active documentary claims.
    /// Each hop retains all visible citations. No join is made on a display name.
    pub fn corpus_paths(
        &self,
        topic: &Entity,
        steps: &[String],
        limit: usize,
    ) -> Result<CorpusPaths> {
        self.matching_paths(topic, steps.iter().map(|p| (p.as_str(), None)), limit)
    }

    /// Additionally require the documentary object at every hop to have the given kind.
    pub fn corpus_typed_paths(
        &self,
        topic: &Entity,
        steps: &[(&str, &str)],
        limit: usize,
    ) -> Result<CorpusPaths> {
        self.matching_paths(topic, steps.iter().map(|&(p, kind)| (p, Some(kind))), limit)
    }

    fn matching_paths<'s>(
        &self,
        topic: &Entity,
        steps: impl ExactSizeIterator<Item = (&'s str, Option<&'s str>)>,
        limit: usize,
    ) -> Result<CorpusPaths> {
        if topic.kind.trim().is_empty() || topic.name.trim().is_empty() {
            return Err(Error::Invalid("topic kind and name are required"));
        }
        if !(1..=4).contains(&steps.len()) {
            return Err(Error::Invalid(
                "expected one to four nonempty path predicates",
            ));
        }
        if !(1..=100).contains(&limit) {
            return Err(Error::Invalid("path limit must be between 1 and 100"));
        }
        let mut predicates = Vec::with_capacity(steps.len());
        for (predicate, kind) in steps {
            if predicate.trim().is_empty() || kind.is_some_and(|k| k.trim().is_empty()) {
                return Err(Error::Invalid(
                    "path predicate and requested object kind must be nonempty",
                ));
            }
            predicates.push((
                crate::text::canonical_label(predicate),
                kind.map(crate::corpus::normalized),
            ));
        }
        let visibility = self.read_visibility()?;
        let mut search = PathSearch {
            view: self,
            visible: &visibility.bitmap,
            limit,
            remaining: EDGE_BUDGET,
            result: CorpusPaths::default(),
        };
        let mut path = Vec::with_capacity(predicates.len());
        for uid in self.corpus_entity_uids(topic)? {
            if visibility.bitmap.contains(uid) {
                search.follow(uid, &predicates, &mut path)?;
                if search.result.truncated {
                    break;
                }
            }
        }
        Ok(search.result)
    }
}

struct PathSearch<'a, 'vault> {
    view: &'a GraphSnapshot<'vault>,
    visible: &'a RoaringTreemap,
    limit: usize,
    remaining: usize,
    result: CorpusPaths,
}

impl PathSearch<'_, '_> {
    fn follow(
        &mut self,
        uid: Uid,
        steps: &[(String, Option<String>)],
        path: &mut Vec<CorpusRelation>,
    ) -> Result<()> {
        let (predicate, object_kind) = &steps[0];
        let prefix = incident_prefix(OUT, uid, Some(predicate));
        self.view
            .visit_relation_groups(&prefix, self.visible, |row, _| {
                let Some(row) = row else { return Ok(true) };
                // Every visible candidate costs a visit, including candidates
                // discarded by a type filter. Hidden postings never consume budget.
                if self.remaining == 0 {
                    self.result.truncated = true;
                    return Ok(false);
                }
                self.remaining -= 1;
                if object_kind
                    .as_ref()
                    .is_some_and(|want| crate::corpus::normalized(&row.object.kind) != *want)
                {
                    return Ok(true);
                }
                let target = row.object_uid;
                path.push(row);
                if steps.len() > 1 {
                    self.follow(target, &steps[1..], path)?;
                } else if self.result.paths.len() < self.limit {
                    self.result.paths.push(path.clone());
                } else {
                    self.result.truncated = true;
                }
                path.pop();
                Ok(!self.result.truncated)
            })
    }
}
