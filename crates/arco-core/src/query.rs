use arco_proto::{BranchRecord, BranchState, Direction, GuardHint, Pattern, Uid};
use fjall::Readable;
use roaring::RoaringTreemap;

use crate::acl::{Visibility, branch_visible};
use crate::storage::{BRANCHES, FORWARD, REVERSE};
use crate::{ArchiveError, Error, GraphSnapshot, Result, aligned};

impl GraphSnapshot<'_> {
    /// Returns nodes reachable in one to `max_hops` steps for the selected predicate.
    pub fn traverse(
        &self,
        start: Uid,
        predicate: &str,
        max_hops: usize,
        direction: Direction,
    ) -> Result<RoaringTreemap> {
        let visibility = self.read_visibility()?;
        let visible = &visibility.bitmap;
        let native = self.predicate_id(predicate)?;
        let name = crate::text::canonical_label(predicate);
        let projected = self.has_projected_predicate(&name)?;
        if !visible.contains(start) || (native.is_none() && !projected) {
            return Ok(RoaringTreemap::new());
        }
        let spaces: &[&str] = match direction {
            Direction::Forward => &[FORWARD],
            Direction::Reverse => &[REVERSE],
            Direction::Both => &[FORWARD, REVERSE],
        };
        let mut frontier = RoaringTreemap::from_iter([start]);
        let mut visited = frontier.clone();
        let mut checked_index = false;
        let mut outgoing_sources = None;
        let mut touched = None;
        for _ in 0..max_hops {
            if let Some(pred) = native
                && !checked_index
                && (self.full_branch_access || frontier.len() >= 64)
                && matches!(direction, Direction::Forward)
            {
                checked_index = true;
                if self.all_nodes_visible(&visibility)? {
                    touched = self.forward_posting_layers(pred)?;
                    if touched.is_none() && crate::predicate_index::ready(&self.inner, self.keys)? {
                        outgoing_sources = Some(self.indexed_predicate_sources(pred)?);
                    }
                }
            }
            if let Some(sources) = &outgoing_sources {
                // Reached leaves remain in visited. They do not need storage lookups.
                if !projected {
                    frontier &= sources;
                }
            }
            let mut next = RoaringTreemap::new();
            for uid in frontier {
                if projected {
                    next |= self.projected_neighbors(uid, &name, direction, visible)?;
                }
                let Some(pred) = native else {
                    continue;
                };
                if let Some(layers) = &touched {
                    let mut matches = layers.iter().filter(|layer| layer.sources.contains(uid));
                    let Some(first) = matches.next() else {
                        continue;
                    };
                    let second = matches.next();
                    if second.is_none()
                        && let Some(epoch) = first.materialized
                    {
                        self.union_forward_targets(first.branch, pred, uid, epoch, &mut next)?;
                        continue;
                    }
                    let mut neighbors = RoaringTreemap::new();
                    for layer in std::iter::once(first).chain(second).chain(matches) {
                        if let Some(epoch) = layer.materialized {
                            self.apply_forward_checkpoint(
                                layer.branch,
                                pred,
                                uid,
                                epoch,
                                &mut neighbors,
                            )?;
                        } else {
                            self.apply_adjacency_layer(
                                FORWARD,
                                pred,
                                uid,
                                (layer.branch, layer.revision),
                                &mut neighbors,
                            )?;
                        }
                    }
                    next |= neighbors;
                } else {
                    for space in spaces {
                        next |= self.adjacency(space, pred, uid, &self.lineage)?;
                    }
                }
            }
            next &= visible;
            next -= &visited;
            if next.is_empty() {
                break;
            }
            visited |= &next;
            frontier = next;
        }
        visited.remove(start);
        Ok(visited)
    }

    pub fn pattern_intersect(&self, pattern: &Pattern) -> Result<RoaringTreemap> {
        let visible = self.read_visibility()?;
        let mut can_use_index = None;
        self.evaluate(pattern, &visible.bitmap, &visible, &mut can_use_index)
    }

    /// Bounded text search over the native nodes in this authorized snapshot.
    pub fn search_node_text(&self, query: &str, limit: usize) -> Result<RoaringTreemap> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Ok(RoaringTreemap::new());
        }
        self.text_matches(&self.read_visibility()?.bitmap, query, limit)
    }

    fn text_matches(
        &self,
        candidates: &RoaringTreemap,
        query: &str,
        limit: usize,
    ) -> Result<RoaringTreemap> {
        let needle = crate::text::canonical_label(query).to_lowercase();
        let mut result = RoaringTreemap::new();
        for uid in candidates {
            if self.normalized_text(uid)?.is_some_and(|record| {
                record.normalized_body.to_lowercase().contains(&needle)
                    || record.canonical_title.to_lowercase().contains(&needle)
            }) {
                result.insert(uid);
                if result.len() >= limit as u64 {
                    break;
                }
            }
        }
        Ok(result)
    }

    pub fn orthogonal_guard(&self, anchor: Uid) -> Result<Vec<GuardHint>> {
        let context = self
            .context
            .as_ref()
            .ok_or(Error::Corrupt("read context missing"))?;
        if self.node(anchor)?.is_none() {
            return Ok(vec![]);
        }
        let mut hits = Vec::new();
        for entry in self.inner.iter(&self.keys[BRANCHES]) {
            let record = rkyv::from_bytes::<BranchRecord, ArchiveError>(&aligned(&entry.value()?))?;
            if record.anchor_uid != Some(anchor)
                || record.min_queryable_rev > self.catalog_revision
                || !branch_visible(&record, context)
            {
                continue;
            }
            let finalized = match record.state {
                BranchState::Active => false,
                BranchState::Discarded => self.catalog_revision >= record.head_rev,
                BranchState::Merged => record
                    .merged_into_rev
                    .is_some_and(|rev| self.catalog_revision >= rev),
            };
            hits.push(GuardHint {
                name: record.name,
                premise: record.premise,
                outcome: if finalized {
                    record.outcome_note
                } else {
                    String::new()
                },
                state: if finalized {
                    record.state
                } else {
                    BranchState::Active
                },
            });
        }
        Ok(hits)
    }

    fn evaluate(
        &self,
        pattern: &Pattern,
        visible: &RoaringTreemap,
        allowed_targets: &Visibility,
        can_use_index: &mut Option<bool>,
    ) -> Result<RoaringTreemap> {
        match pattern {
            Pattern::Motif(hash) => Ok(self.motif_roots(*hash)? & visible),
            Pattern::All(conditions) => {
                let Some((first, rest)) = conditions.split_first() else {
                    return Ok(visible.clone());
                };
                if visible.is_empty() {
                    return Ok(RoaringTreemap::new());
                }
                let mut result = self.evaluate(first, visible, allowed_targets, can_use_index)?;
                for condition in rest {
                    if result.is_empty() {
                        break;
                    }
                    result = self.evaluate(condition, &result, allowed_targets, can_use_index)?;
                }
                Ok(result)
            }
            Pattern::Any(conditions) => {
                let mut result = RoaringTreemap::new();
                for condition in conditions {
                    result |= self.evaluate(condition, visible, allowed_targets, can_use_index)?;
                }
                Ok(result)
            }
            Pattern::Not(condition) => {
                Ok(visible - self.evaluate(condition, visible, allowed_targets, can_use_index)?)
            }
            Pattern::Predicate(predicate) => {
                let projected = self.projected_sources(
                    &crate::text::canonical_label(predicate),
                    &allowed_targets.bitmap,
                )? & visible;
                let Some(pred) = self.predicate_id(predicate)? else {
                    return Ok(projected);
                };
                let indexed = match *can_use_index {
                    Some(indexed) => indexed,
                    None => {
                        let indexed = crate::predicate_index::ready(&self.inner, self.keys)?
                            && self.all_nodes_visible(allowed_targets)?;
                        *can_use_index = Some(indexed);
                        indexed
                    }
                };
                if indexed {
                    return Ok((self.indexed_predicate_sources(pred)? & visible) | projected);
                }
                Ok(
                    self.sources_with_visible_targets(pred, visible, &allowed_targets.bitmap)?
                        | projected,
                )
            }
            Pattern::Text(text) => self.text_matches(visible, text, usize::MAX),
            Pattern::Status(_) | Pattern::Horizon(_) => {
                let mut result = RoaringTreemap::new();
                for uid in visible {
                    let Some(node) = self.node(uid)? else {
                        return Err(Error::Corrupt("visibility index references missing node"));
                    };
                    let matches = match pattern {
                        Pattern::Status(status) => node.status == *status,
                        Pattern::Horizon(horizon) => node.horizon == *horizon,
                        _ => false,
                    };
                    if matches {
                        result.insert(uid);
                    }
                }
                Ok(result)
            }
        }
    }
}
