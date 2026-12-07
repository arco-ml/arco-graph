use super::{CorpusRelation, OUT, incident_prefix};
use crate::{Entity, Error, GraphSnapshot, Result};
use arco_proto::Uid;
use roaring::RoaringTreemap;

const EDGE_BUDGET: usize = 4096;

#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct CorpusPaths {
    pub paths: Vec<Vec<CorpusRelation>>,
    /// There is another full path, or the visible expansion budget was exhausted.
    pub truncated: bool,
}

impl GraphSnapshot<'_> {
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
