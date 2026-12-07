use arco_proto::{
    BranchId, BranchRecord, Commit, EdgeCitation, EdgeMeta, EdgeProperties, EpistemicStatus,
    GraphBatch, LineRange, ReadContext, RevSeq, SourcedBatch, Uid,
};
use fjall::{OwnedWriteBatch, Readable};

use crate::acl::{branch_accepts, branch_visible};
use crate::history::branch_record;
use crate::storage::{Keyspaces, META};
use crate::{ArchiveError, Error, GraphSnapshot, Result, Vault, aligned};

const CITATION_HEADER: &str = r#"{"arco_citation_v1":["#;
const CITATION_FOOTER: &str = "]}";

/// Validate caller-supplied edge properties before writing or restoring a batch.
/// Citations have a reserved representation written only by the sourced path.
pub fn validate_edge_properties(properties: &EdgeProperties, sourced: bool) -> Result<()> {
    if properties.confidence > 100 || !properties.weight_cost.is_finite() {
        return Err(Error::Invalid("invalid edge confidence or weight"));
    }
    if !properties.attrs_json.is_empty() {
        if sourced {
            return Err(Error::Invalid(
                "sourced edge attributes reserved for citation",
            ));
        }
        let value: serde_json::Value = serde_json::from_slice(&properties.attrs_json)
            .map_err(|_| Error::Invalid("invalid JSON edge attributes"))?;
        if value.get("arco_citation_v1").is_some() {
            return Err(Error::Invalid("reserved edge citation attribute"));
        }
    }
    Ok(())
}

/// Returns true for an existing approval that should be left byte-for-byte intact.
/// A plain promotion of an extracted edge carries its pinned citation forward.
pub(crate) fn preserve_approval(
    previous: EdgeMeta,
    proposed: &mut EdgeProperties,
    citation: Option<&CitationRecord>,
    custom: bool,
) -> Result<bool> {
    if previous.status != EpistemicStatus::Approved {
        if proposed.status == EpistemicStatus::Approved
            && citation.is_none()
            && CitationRecord::decode(&previous.attrs_json)?.is_some()
        {
            if !proposed.attrs_json.is_empty() {
                return Err(Error::Invalid(
                    "approved edge attributes would replace its citation",
                ));
            }
            proposed.attrs_json = previous.attrs_json;
        }
        return Ok(false);
    }
    if !custom && citation.is_none() {
        return Ok(true);
    }
    let pinned = CitationRecord::decode(&previous.attrs_json)?;
    if let Some(citation) = citation
        && !pinned.is_some_and(|p| p.document == citation.0.document && p.lines == citation.0.lines)
    {
        return Err(Error::MergeConflict(
            "cannot replace an approved edge citation",
        ));
    }
    let attrs = if pinned.is_some() {
        &[][..]
    } else {
        previous.attrs_json.as_slice()
    };
    if custom
        && (proposed.status != previous.status
            || proposed.confidence != previous.confidence
            || proposed.weight_cost != previous.weight_cost
            || proposed.attrs_json != attrs)
    {
        return Err(Error::MergeConflict(
            "cannot replace approved edge properties",
        ));
    }
    Ok(true)
}

pub(crate) struct Sourcing {
    receipt: Vec<u8>,
    branch: BranchId,
    document: Uid,
    lines: Vec<LineRange>,
}

/// The rkyv bytes of the original request were the receipt identity in existing vaults.
/// Keep that representation for default metadata, including borrowed document bytes.
fn receipt_digest(input: &SourcedBatch) -> Result<blake3::Hash> {
    if input
        .nodes
        .iter()
        .any(|n| n.horizon != 0 || n.status != arco_proto::EpistemicStatus::Extracted)
        || input
            .edges
            .iter()
            .any(|e| e.edge.properties != EdgeProperties::default())
    {
        let mut hash =
            blake3::Hasher::new_derive_key("arco sourced batch with cognitive metadata v2");
        hash.update(&rkyv::to_bytes::<ArchiveError>(input)?);
        return Ok(hash.finalize());
    }

    #[derive(rkyv::Archive, rkyv::Serialize)]
    struct NodeV1<'a> {
        #[rkyv(with = rkyv::with::AsString)]
        kind: &'a str,
        #[rkyv(with = rkyv::with::AsVec)]
        original: &'a [u8],
        access_ring: arco_proto::AccessRing,
        scope_id: arco_proto::ScopeId,
    }
    #[derive(rkyv::Archive, rkyv::Serialize)]
    struct EdgeV1<'a> {
        source: arco_proto::Endpoint,
        #[rkyv(with = rkyv::with::AsString)]
        predicate: &'a str,
        target: arco_proto::Endpoint,
    }
    #[derive(rkyv::Archive, rkyv::Serialize)]
    struct SourcedEdgeV1<'a> {
        edge: EdgeV1<'a>,
        lines: LineRange,
    }
    #[derive(rkyv::Archive, rkyv::Serialize)]
    struct BatchV1<'a> {
        document: Uid,
        nodes: Vec<NodeV1<'a>>,
        edges: Vec<SourcedEdgeV1<'a>>,
    }
    let request = BatchV1 {
        document: input.document,
        nodes: input
            .nodes
            .iter()
            .map(|n| NodeV1 {
                kind: &n.kind,
                original: &n.original,
                access_ring: n.access_ring,
                scope_id: n.scope_id,
            })
            .collect(),
        edges: input
            .edges
            .iter()
            .map(|e| SourcedEdgeV1 {
                edge: EdgeV1 {
                    source: e.edge.source,
                    predicate: &e.edge.predicate,
                    target: e.edge.target,
                },
                lines: e.lines,
            })
            .collect(),
    };
    Ok(blake3::hash(&rkyv::to_bytes::<ArchiveError>(&request)?))
}

impl Vault {
    /// Returns the commit and whether this call wrote it. An exact retry on the
    /// same branch returns the original receipt without advancing its head.
    pub fn graph_put_sourced_batch_on(
        &self,
        branch: BranchId,
        input: SourcedBatch,
    ) -> Result<(Commit, bool)> {
        if input.edges.is_empty() {
            return Err(Error::Invalid("sourced batch has no edges"));
        }
        let mut receipt = b"arco_sourced_batch_v1:".to_vec();
        receipt.extend(branch.to_be_bytes());
        receipt.extend(receipt_digest(&input)?.as_bytes());
        let (edges, lines) = input
            .edges
            .into_iter()
            .map(|edge| (edge.edge, edge.lines))
            .unzip();
        self.apply_edges(
            branch,
            GraphBatch {
                nodes: input.nodes,
                edges,
            },
            false,
            None,
            Some(Sourcing {
                receipt,
                branch,
                document: input.document,
                lines,
            }),
        )
    }
}

impl Sourcing {
    pub(crate) fn previous_commit(&self, base: &GraphSnapshot<'_>) -> Result<Option<Commit>> {
        base.inner
            .get(&base.keys[META], &self.receipt)?
            .map(|bytes| Ok(rkyv::from_bytes::<Commit, ArchiveError>(&aligned(&bytes))?))
            .transpose()
    }

    pub(crate) fn record(
        &self,
        batch: &mut OwnedWriteBatch,
        keys: &Keyspaces,
        commit: &Commit,
    ) -> Result<()> {
        batch.insert(
            &keys[META],
            &self.receipt,
            rkyv::to_bytes::<ArchiveError>(commit)?.to_vec(),
        );
        Ok(())
    }

    pub(crate) fn validate(
        &self,
        base: &GraphSnapshot<'_>,
        branch: &BranchRecord,
        open_main: Option<arco_proto::AccessRing>,
    ) -> Result<()> {
        let document = base
            .node(self.document)?
            .ok_or(Error::Invalid("source document is not in the branch"))?;
        if !branch_accepts(branch, document.access_ring, document.scope_id, open_main) {
            return Err(Error::AclBranchViolation);
        }
        let bytes = base
            .original(self.document)?
            .ok_or(Error::Invalid("source document is missing"))?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| Error::Invalid("source document must be UTF-8"))?;
        let length = text.lines().count();
        if self.lines.iter().any(|range| {
            range.first == 0 || range.last < range.first || range.last as usize > length
        }) {
            return Err(Error::Invalid(
                "citation line range is outside the document",
            ));
        }
        Ok(())
    }

    pub(crate) fn citation_at(&self, index: usize, revision: RevSeq) -> CitationRecord {
        CitationRecord(EdgeCitation {
            document: self.document,
            branch: self.branch,
            revision,
            lines: self.lines[index],
        })
    }
}

pub(crate) struct CitationRecord(pub(crate) EdgeCitation);

impl CitationRecord {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let EdgeCitation {
            document,
            branch,
            revision,
            lines,
        } = self.0;
        format!(
            "{CITATION_HEADER}{document},{branch},{revision},{},{}{CITATION_FOOTER}",
            lines.first, lines.last
        )
        .into_bytes()
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Option<EdgeCitation>> {
        let Some(body) = bytes.strip_prefix(CITATION_HEADER.as_bytes()) else {
            return Ok(None);
        };
        let invalid = || Error::Corrupt("invalid edge citation");
        let body = body
            .strip_suffix(CITATION_FOOTER.as_bytes())
            .ok_or_else(invalid)?;
        let body = std::str::from_utf8(body).map_err(|_| invalid())?;
        let mut fields = body.split(',');
        let mut number = || {
            fields
                .next()
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or_else(invalid)
        };
        let document = number()?;
        let branch = number()?;
        let revision = number()?;
        let first = u32::try_from(number()?).map_err(|_| invalid())?;
        let last = u32::try_from(number()?).map_err(|_| invalid())?;
        if first == 0 || last < first || fields.next().is_some() {
            return Err(invalid());
        }
        Ok(Some(EdgeCitation {
            document,
            branch,
            revision,
            lines: LineRange { first, last },
        }))
    }
}

pub(crate) fn citation_visible(
    view: &GraphSnapshot<'_>,
    citation: EdgeCitation,
    context: &ReadContext,
) -> Result<bool> {
    let branch = branch_record(&view.inner, view.keys, citation.branch)?;
    if !branch_visible(&branch, context) {
        return Ok(false);
    }
    let mut cited = GraphSnapshot::open(
        view.inner.clone(),
        view.keys,
        citation.branch,
        Some(citation.revision),
    )?;
    cited.context = Some(context.clone());
    Ok(cited.node(citation.document)?.is_some())
}

impl GraphSnapshot<'_> {
    /// Read public edge properties through the same endpoint and evidence ACLs as the graph.
    pub fn edge_properties(
        &self,
        source: Uid,
        predicate: &str,
        target: Uid,
    ) -> Result<Option<EdgeProperties>> {
        let context = self
            .context
            .as_ref()
            .ok_or(Error::Corrupt("read context missing"))?;
        if self.node(source)?.is_none() || self.node(target)?.is_none() {
            return Ok(None);
        }
        let Some(pred) = self.predicate_id(predicate)? else {
            return Ok(None);
        };
        let Some(meta) = self.edge_meta(source, pred, target)? else {
            return Ok(None);
        };
        let attrs_json = if let Some(citation) = CitationRecord::decode(&meta.attrs_json)? {
            if !citation_visible(self, citation, context)? {
                return Ok(None);
            }
            Vec::new()
        } else {
            meta.attrs_json
        };
        Ok(Some(EdgeProperties {
            status: meta.status,
            weight_cost: meta.weight_cost,
            confidence: meta.confidence,
            attrs_json,
        }))
    }

    pub fn edge_citation(
        &self,
        source: Uid,
        predicate: &str,
        target: Uid,
    ) -> Result<Option<EdgeCitation>> {
        let context = self
            .context
            .as_ref()
            .ok_or(Error::Corrupt("read context missing"))?;
        if self.node(source)?.is_none() || self.node(target)?.is_none() {
            return Ok(None);
        }
        let Some(pred) = self.predicate_id(predicate)? else {
            return Ok(None);
        };
        let Some(meta) = self.edge_meta(source, pred, target)? else {
            return Ok(None);
        };
        let Some(citation) = CitationRecord::decode(&meta.attrs_json)? else {
            return Ok(None);
        };
        Ok(citation_visible(self, citation, context)?.then_some(citation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_proto::{Endpoint, NewEdge, NewNode, SourcedEdge};

    #[test]
    fn default_cognition_retains_the_original_receipt_identity() {
        let input = SourcedBatch {
            document: 17,
            nodes: vec![NewNode::public(
                "long component type label",
                b"old receipt fixture",
            )],
            edges: vec![SourcedEdge {
                edge: NewEdge {
                    properties: Default::default(),
                    source: Endpoint::Existing(17),
                    target: Endpoint::New(0),
                    predicate: "documents relationship".into(),
                },
                lines: LineRange { first: 3, last: 4 },
            }],
        };
        // Computed with the unmodified v1 SourcedBatch schema from commit cbe21f1.
        assert_eq!(
            receipt_digest(&input).unwrap().to_hex().as_str(),
            "2e20e442ba38f5bd724e45eea51cb89ae647d516ff4467da584bc2d2657caae0"
        );
        let before = receipt_digest(&input).unwrap();
        let mut updated = input;
        updated.nodes[0].status = arco_proto::EpistemicStatus::Approved;
        assert_ne!(before, receipt_digest(&updated).unwrap());
    }
}
