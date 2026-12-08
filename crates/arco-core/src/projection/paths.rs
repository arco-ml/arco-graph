use super::{CorpusRelation, IN, OUT, incident_prefix};
use crate::{Entity, Error, GraphSnapshot, Result};
use arco_proto::{Direction, Uid};
use roaring::RoaringTreemap;

/// Visible relations a path search visits before it stops, unless the caller sets another budget.
pub const PATH_EDGE_BUDGET: usize = 4096;

#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct CorpusPaths {
    pub paths: Vec<Vec<CorpusRelation>>,
    /// There is another full path, or the visible expansion budget was exhausted.
    pub truncated: bool,
    /// The expansion budget ran out: a later page would stop at the same place.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub budget_exhausted: bool,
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
        if !(1..=ENTITY_RELATIONS_MAX).contains(&limit) {
            return Err(Error::Invalid("relation limit must be between 1 and 1000"));
        }
        self.corpus_entity_relations_page(entity, predicate, direction, 0, limit)
    }

    /// One page of [`Self::corpus_entity_relations`]: the relations after the first `offset`
    /// in the stable scan order of this snapshot, at most `limit`, sorted within the page.
    pub fn corpus_entity_relations_page(
        &self,
        entity: &Entity,
        predicate: Option<&str>,
        direction: Direction,
        offset: usize,
        limit: usize,
    ) -> Result<EntityRelations> {
        if entity.kind.trim().is_empty() || entity.name.trim().is_empty() {
            return Err(Error::Invalid("entity kind and name are required"));
        }
        if limit == 0 {
            return Err(Error::Invalid("relation limit must be at least 1"));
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
        let mut skip = offset;
        'entities: for uid in self.corpus_entity_uids(entity)? {
            if !visibility.bitmap.contains(uid) {
                continue;
            }
            result.entities.push(uid);
            for &tag in tags {
                let prefix = incident_prefix(tag, uid, predicate.as_deref());
                self.visit_relation_groups(&prefix, &visibility.bitmap, |row, _| {
                    let Some(row) = row else { return Ok(true) };
                    // With both directions a self-relation is read once, from its outgoing side,
                    // so that it counts once in the page and never appears on two pages.
                    if tag == IN && tags.len() == 2 && row.subject_uid == row.object_uid {
                        return Ok(true);
                    }
                    if skip > 0 {
                        skip -= 1;
                        return Ok(true);
                    }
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
        self.corpus_paths_page(topic, steps, 0, limit, PATH_EDGE_BUDGET)
    }

    /// One page of [`Self::corpus_paths`]: the full paths after the first `offset`, at most
    /// `limit`, visiting at most `budget` visible relations in all.
    pub fn corpus_paths_page(
        &self,
        topic: &Entity,
        steps: &[String],
        offset: usize,
        limit: usize,
        budget: usize,
    ) -> Result<CorpusPaths> {
        let steps = steps.iter().map(|p| (p.as_str(), None));
        self.matching_paths(topic, steps, offset, limit, budget)
    }

    /// Additionally require the documentary object at every hop to have the given kind.
    pub fn corpus_typed_paths(
        &self,
        topic: &Entity,
        steps: &[(&str, &str)],
        limit: usize,
    ) -> Result<CorpusPaths> {
        self.corpus_typed_paths_page(topic, steps, limit, PATH_EDGE_BUDGET)
    }

    /// [`Self::corpus_typed_paths`] with a caller-chosen expansion budget.
    pub fn corpus_typed_paths_page(
        &self,
        topic: &Entity,
        steps: &[(&str, &str)],
        limit: usize,
        budget: usize,
    ) -> Result<CorpusPaths> {
        let steps = steps.iter().map(|&(p, kind)| (p, Some(kind)));
        self.matching_paths(topic, steps, 0, limit, budget)
    }

    fn matching_paths<'s>(
        &self,
        topic: &Entity,
        steps: impl ExactSizeIterator<Item = (&'s str, Option<&'s str>)>,
        offset: usize,
        limit: usize,
        budget: usize,
    ) -> Result<CorpusPaths> {
        if topic.kind.trim().is_empty() || topic.name.trim().is_empty() {
            return Err(Error::Invalid("topic kind and name are required"));
        }
        if !(1..=4).contains(&steps.len()) {
            return Err(Error::Invalid(
                "expected one to four nonempty path predicates",
            ));
        }
        if limit == 0 || budget == 0 {
            return Err(Error::Invalid("path limit and budget must be at least 1"));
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
            skip: offset,
            limit,
            remaining: budget,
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
    skip: usize,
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
                    self.result.budget_exhausted = true;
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
                } else if self.skip > 0 {
                    self.skip -= 1;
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
