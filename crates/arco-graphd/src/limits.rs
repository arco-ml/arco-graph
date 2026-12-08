//! Operational limits of the service, set by the optional `limits` block of the configuration.
//!
//! Every default is the fixed value of v0.4.0, so a configuration without the block answers as
//! before. Each value has an accepted range: a value outside it stops the service at startup.

use serde::Deserialize;

use crate::service::Result;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Limits {
    /// Largest page of `corpus_search` and `corpus_similar` (passages, and native node UIDs).
    pub(crate) search_hits: usize,
    /// Largest page of `corpus_relations`, `corpus_entity_relations` and `corpus_document_links`.
    pub(crate) relations: usize,
    /// Largest page of `corpus_paths` and of each list of `corpus_topic_context`.
    pub(crate) paths: usize,
    /// Visible relations a path search may visit before it stops with `truncated`.
    pub(crate) path_edge_budget: usize,
    /// Largest `limit` of `corpus_knowledge_path`.
    pub(crate) knowledge_hits: usize,
    /// Paths returned for each hit of `corpus_knowledge_path`.
    pub(crate) knowledge_paths_per_hit: usize,
    /// Largest `hops` of `graph_traverse` and `corpus_traverse`.
    pub(crate) traverse_hops: usize,
    /// Search indexes kept per vault, one per branch, revision and read context.
    pub(crate) search_indexes: usize,
    /// Documents in one `corpus_transaction`.
    pub(crate) transaction_operations: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            search_hits: 200,
            relations: 1000,
            paths: 100,
            path_edge_budget: 4096,
            knowledge_hits: 20,
            knowledge_paths_per_hit: 16,
            traverse_hops: 32,
            search_indexes: 8,
            transaction_operations: 100,
        }
    }
}

/// Reject a configured value outside its accepted range, naming the setting.
pub(crate) fn check<T: PartialOrd + std::fmt::Display>(
    name: &str,
    value: T,
    low: T,
    high: T,
) -> Result<()> {
    if value < low || value > high {
        return Err(format!("{name} must be between {low} and {high}").into());
    }
    Ok(())
}

impl Limits {
    pub(crate) fn validate(&self) -> Result<()> {
        check("limits.search_hits", self.search_hits, 1, 100_000)?;
        check("limits.relations", self.relations, 1, 1_000_000)?;
        check("limits.paths", self.paths, 1, 100_000)?;
        check(
            "limits.path_edge_budget",
            self.path_edge_budget,
            1,
            10_000_000,
        )?;
        check("limits.knowledge_hits", self.knowledge_hits, 1, 1_000)?;
        check(
            "limits.knowledge_paths_per_hit",
            self.knowledge_paths_per_hit,
            1,
            1_000,
        )?;
        check("limits.traverse_hops", self.traverse_hops, 1, 1_024)?;
        check("limits.search_indexes", self.search_indexes, 1, 1_024)?;
        check(
            "limits.transaction_operations",
            self.transaction_operations,
            1,
            10_000,
        )?;
        Ok(())
    }
}

/// One page of a list: the items after `offset`, at most `limit`, and the offset of the next
/// page when there is one. `fetched` holds the items from the start, one more than the page
/// when the list goes on.
pub(crate) fn page<T>(mut fetched: Vec<T>, offset: usize, limit: usize) -> (Vec<T>, Option<usize>) {
    let more = fetched.len() > offset + limit;
    fetched.truncate(offset + limit);
    let items: Vec<T> = fetched.into_iter().skip(offset).collect();
    (items, more.then_some(offset + limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_cover_a_list_once_and_say_where_the_next_starts() {
        let all: Vec<u32> = (0..7).collect();
        let fetch = |offset: usize, limit: usize| {
            all.iter()
                .copied()
                .take(offset + limit + 1)
                .collect::<Vec<_>>()
        };
        let mut seen = Vec::new();
        let mut offset = 0;
        loop {
            let (items, next) = page(fetch(offset, 3), offset, 3);
            seen.extend(items);
            match next {
                Some(next) => offset = next,
                None => break,
            }
        }
        assert_eq!(seen, all);
        assert_eq!(page(fetch(0, 7), 0, 7), (all.clone(), None));
        assert_eq!(page(fetch(9, 3), 9, 3), (vec![], None));
    }

    #[test]
    fn defaults_are_the_fixed_values_of_v040_and_ranges_are_checked() {
        let limits: Limits = serde_json::from_str("{}").unwrap();
        assert_eq!(
            (limits.search_hits, limits.relations, limits.paths),
            (200, 1000, 100)
        );
        limits.validate().unwrap();
        let wide: Limits = serde_json::from_str(r#"{"search_hits":0}"#).unwrap();
        assert_eq!(
            wide.validate().unwrap_err().to_string(),
            "limits.search_hits must be between 1 and 100000"
        );
        assert!(serde_json::from_str::<Limits>(r#"{"unknown":1}"#).is_err());
    }
}
