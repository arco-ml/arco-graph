use std::collections::{BTreeMap, BTreeSet};

use arco_core::{PersistMode, Vault};
use arco_proto::{
    AccessRing, BranchPolicy, Direction, Endpoint, GraphBatch, NewEdge, NewNode, Pattern,
    ReadContext,
};
use proptest::prelude::*;

fn expected_walk(edges: &BTreeSet<(u64, u64)>, start: u64, hops: usize) -> BTreeSet<u64> {
    let mut reached = BTreeSet::from([start]);
    let mut frontier = BTreeSet::from([start]);
    for _ in 0..hops {
        let mut next = BTreeSet::new();
        for &(from, to) in edges {
            if frontier.contains(&from) && reached.insert(to) {
                next.insert(to);
            }
        }
        frontier = next;
    }
    reached.remove(&start);
    reached
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, .. ProptestConfig::default() })]
    #[test]
    fn generated_rewrites_forks_and_queries_match_reference(
        operations in proptest::collection::vec((any::<bool>(), 0u64..8, 0u64..8, any::<bool>()), 20..45)
    ) {
        let dir=tempfile::tempdir().unwrap();
        let vault=Vault::open(dir.path(),PersistMode::Buffer).unwrap();
        let root=vault.graph_put_batch(GraphBatch {
            nodes:(0..8).map(|i| NewNode::public("node",[i])).collect(),edges:vec![],
        }).unwrap();
        prop_assert_eq!(root.nodes,(1..=8).collect::<Vec<_>>());
        let context=ReadContext{max_ring:AccessRing::Operational,allowed_scopes:vec![2]};
        let mut child=None;
        let mut states=[BTreeSet::new(),BTreeSet::new()];
        let mut histories=BTreeMap::new();
        for (index,(branch,from,to,add)) in operations.into_iter().enumerate() {
            if index == 8 {
                child=Some(vault.fork_with_policy(0,"private","generated",Some(BranchPolicy{ring:context.max_ring,scopes:context.allowed_scopes.clone()})).unwrap().branch_id);
                states[1]=states[0].clone();
            }
            let slot=usize::from(branch && child.is_some());
            let id=if slot==0 {0} else {child.unwrap()};
            let edge=(from+1,to+1);
            let revision=if add && states[slot].insert(edge) {
                Some(vault.graph_put_batch_on(id,GraphBatch {
                    nodes:vec![],
                    edges:vec![NewEdge{properties:Default::default(),source:Endpoint::Existing(edge.0),predicate:"relation".into(),target:Endpoint::Existing(edge.1)}]
                }).unwrap().revision)
            } else if !add && states[slot].remove(&edge) {
                Some(vault.remove_edge_on(id,edge.0,"relation",edge.1).unwrap())
            } else { None };
            if let Some(revision)=revision { histories.insert((id,revision),states[slot].clone()); }
            let view=vault.snapshot_for(id,None,&context).unwrap();
            let expected=expected_walk(&states[slot],edge.0,4);
            let actual=view.traverse(edge.0,"relation",4,Direction::Forward).unwrap().into_iter().collect::<BTreeSet<_>>();
            prop_assert_eq!(actual,expected);
            let public=vault.snapshot().unwrap();
            let expected=states[0].iter().map(|edge|edge.0).collect::<BTreeSet<_>>();
            prop_assert_eq!(public.pattern_intersect(&Pattern::Predicate("relation".into())).unwrap().into_iter().collect::<BTreeSet<_>>(),expected);
            if let Some(child)=child { prop_assert!(vault.snapshot_on(child,None).is_err()); }
        }
        vault.flush().unwrap();
        drop(vault);
        let vault=Vault::open(dir.path(),PersistMode::Buffer).unwrap();
        for ((branch,at),edges) in histories {
            let view=vault.snapshot_for(branch,Some(at),&context).unwrap();
            for uid in 1..=8 {
                let expected=edges.iter().filter_map(|&(from,to)|(from==uid).then_some(to)).collect::<BTreeSet<_>>();
                prop_assert_eq!(view.outgoing(uid,"relation").unwrap().into_iter().collect::<BTreeSet<_>>(),expected);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, .. ProptestConfig::default() })]
    #[test]
    fn generated_disjoint_merges_are_atomic_and_scope_safe(
        left in proptest::collection::btree_set((1u64..5, 1u64..=8), 1..12),
        right in proptest::collection::btree_set((5u64..=8, 1u64..=8), 1..12),
        private in any::<bool>()
    ) {
        let dir=tempfile::tempdir().unwrap();
        let vault=Vault::open(dir.path(),PersistMode::Buffer).unwrap();
        vault.graph_put_batch(GraphBatch {
            nodes:(0..8).map(|id| NewNode::public("node",[id])).collect(),
            edges:vec![],
        }).unwrap();
        let branch=vault.fork_with_policy(0,"generated","merge generated disjoint writes",Some(BranchPolicy {
            ring:AccessRing::Operational,scopes:vec![7],
        })).unwrap().branch_id;
        let edges=|set:&BTreeSet<(u64,u64)>|set.iter().map(|&(source,target)| NewEdge {
            properties: Default::default(),
            source:Endpoint::Existing(source),predicate:"rel".into(),target:Endpoint::Existing(target),
        }).collect();
        let mut nodes=vec![];
        if private {
            let mut node=NewNode::public("note",b"private");
            node.scope_id=7;
            nodes.push(node);
        }
        vault.graph_put_batch_on(branch,GraphBatch{nodes,edges:edges(&left)}).unwrap();
        vault.graph_put_batch(GraphBatch{nodes:vec![],edges:edges(&right)}).unwrap();
        let parent_revision=vault.snapshot().unwrap().revision();
        let result=vault.merge(branch);
        let expected=if private {
            prop_assert!(matches!(result,Err(arco_core::Error::AclBranchViolation)));
            prop_assert_eq!(vault.snapshot().unwrap().revision(),parent_revision);
            right
        } else {
            prop_assert!(result.is_ok());
            left.union(&right).copied().collect()
        };
        let view=vault.snapshot().unwrap();
        for uid in 1..=8 {
            let actual=view.outgoing(uid,"rel").unwrap().into_iter().collect::<BTreeSet<_>>();
            let targets=expected.iter().filter_map(|&(source,target)| (source==uid).then_some(target)).collect::<BTreeSet<_>>();
            prop_assert_eq!(actual,targets);
        }
    }
}
