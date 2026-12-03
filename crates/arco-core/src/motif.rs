use arco_proto::{
    BranchId, BranchState, EdgeMeta, EpistemicStatus, PredId, ReadContext, RevSeq, Uid,
};
use fjall::Readable;
use rkyv::{Archive, Deserialize, Serialize};

use crate::history::branch_record;
use crate::storage::{ACL, EDGES, latest, posting_key, revised};
use crate::{ArchiveError, Error, GraphSnapshot, Result, Vault, aligned, next_revision};

pub type MotifHash = [u8; 16];

#[derive(Archive, Deserialize, Serialize)]
struct Vertex {
    uid: Uid,
    kind: String,
    status: EpistemicStatus,
}

#[derive(Archive, Deserialize, Serialize)]
struct Edge {
    predicate: PredId,
    name: String,
    status: EpistemicStatus,
}

#[derive(Archive, Deserialize, Serialize)]
struct Witness {
    vertices: Vec<Vertex>,
    edges: Vec<Edge>,
}

impl Vault {
    /// Adds an occurrence from an explicitly supplied active path.
    pub fn index_motif(
        &self,
        branch: BranchId,
        vertices: &[Uid],
        predicates: &[&str],
    ) -> Result<MotifHash> {
        self.write_motif(branch, vertices, predicates, None)
    }

    /// Checks branch and witness visibility on the same snapshot used for the mutation.
    pub fn index_motif_for(
        &self,
        branch: BranchId,
        vertices: &[Uid],
        predicates: &[&str],
        context: &ReadContext,
    ) -> Result<MotifHash> {
        self.write_motif(branch, vertices, predicates, Some(context))
    }

    fn write_motif(
        &self,
        branch: BranchId,
        vertices: &[Uid],
        predicates: &[&str],
        context: Option<&ReadContext>,
    ) -> Result<MotifHash> {
        if predicates.is_empty() || predicates.len().checked_add(1) != Some(vertices.len()) {
            return Err(Error::Invalid(
                "motif requires a path with at least one edge",
            ));
        }
        let _turn = self.writer.lock()?;
        let snapshot = match context {
            Some(context) => self.snapshot_for(branch, None, context)?,
            None => GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?,
        };
        let mut record = branch_record(&snapshot.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        let mut witness = Witness {
            vertices: Vec::with_capacity(vertices.len()),
            edges: Vec::with_capacity(predicates.len()),
        };
        for &uid in vertices {
            let node = snapshot
                .node(uid)?
                .ok_or(Error::Invalid("missing motif vertex"))?;
            witness.vertices.push(Vertex {
                uid,
                kind: node.kind,
                status: node.status,
            });
        }
        for (pair, &name) in vertices.windows(2).zip(predicates) {
            let predicate = snapshot
                .predicate_id(name)?
                .ok_or(Error::Invalid("unknown motif predicate"))?;
            let edge = snapshot
                .edge_meta(pair[0], predicate, pair[1])?
                .ok_or(Error::Invalid("inactive motif edge"))?;
            witness.edges.push(Edge {
                predicate,
                name: crate::text::canonical_label(name),
                status: edge.status,
            });
        }

        let hash = witness.hash();
        let bytes = rkyv::to_bytes::<ArchiveError>(&witness)?;
        record.head_rev = next_revision(&snapshot.inner, &self.keys)?;
        let mut key = motif_key(branch, &hash);
        key.extend(blake3::hash(&bytes).as_bytes());
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(
            &self.keys[ACL],
            revised(&key, record.head_rev),
            bytes.to_vec(),
        );
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(hash)
    }
}

impl GraphSnapshot<'_> {
    pub fn motif_roots(&self, hash: MotifHash) -> Result<roaring::RoaringTreemap> {
        let mut roots = roaring::RoaringTreemap::new();
        for &(branch, revision) in &self.lineage {
            let prefix = motif_key(branch, &hash);
            for entry in self.inner.prefix(&self.keys[ACL], &prefix) {
                let (key, bytes) = entry.into_inner()?;
                if key.len() != prefix.len() + 40 {
                    return Err(Error::Corrupt("invalid motif key"));
                }
                let at = RevSeq::from_be_bytes(crate::number(&key[key.len() - 8..])?);
                if at > revision {
                    continue;
                }
                let witness = rkyv::from_bytes::<Witness, ArchiveError>(&aligned(&bytes))?;
                if let Some(root) = witness.matching_root(self)? {
                    roots.insert(root);
                }
            }
        }
        Ok(roots)
    }

    pub(crate) fn edge_meta(
        &self,
        source: Uid,
        pred: PredId,
        target: Uid,
    ) -> Result<Option<EdgeMeta>> {
        self.edge_meta_in(source, pred, target, &self.lineage)
    }

    pub(crate) fn edge_meta_in(
        &self,
        source: Uid,
        pred: PredId,
        target: Uid,
        layers: &[(BranchId, RevSeq)],
    ) -> Result<Option<EdgeMeta>> {
        for &(branch, revision) in layers.iter().rev() {
            let mut key = posting_key(branch, pred, source).to_vec();
            key.extend(target.to_be_bytes());
            if let Some(bytes) = latest(&self.inner, &self.keys[EDGES], &key, revision)? {
                let meta = rkyv::from_bytes::<EdgeMeta, ArchiveError>(&aligned(&bytes))?;
                return Ok((!meta.is_deleted).then_some(meta));
            }
            if let Some(meta) = self.compact_metadata(branch, revision, pred, source, target)? {
                return Ok(Some(meta));
            }
        }
        Ok(None)
    }
}

impl Witness {
    fn hash(&self) -> MotifHash {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&(self.vertices.len() as u64).to_be_bytes());
        for vertex in &self.vertices {
            hash_label(&mut hasher, &vertex.kind, vertex.status);
        }
        for edge in &self.edges {
            hash_label(&mut hasher, &edge.name, edge.status);
        }
        let mut hash = [0; 16];
        hasher.finalize_xof().fill(&mut hash);
        hash
    }

    fn matching_root(&self, snapshot: &GraphSnapshot<'_>) -> Result<Option<Uid>> {
        if self.edges.is_empty() || self.edges.len() + 1 != self.vertices.len() {
            return Err(Error::Corrupt("invalid motif witness"));
        }
        for vertex in &self.vertices {
            let Some(node) = snapshot.node(vertex.uid)? else {
                return Ok(None);
            };
            if node.kind != vertex.kind || node.status != vertex.status {
                return Ok(None);
            }
        }
        for (vertices, edge) in self.vertices.windows(2).zip(&self.edges) {
            let active = snapshot.edge_meta(vertices[0].uid, edge.predicate, vertices[1].uid)?;
            if active.is_none_or(|meta| meta.status != edge.status) {
                return Ok(None);
            }
        }
        Ok(Some(self.vertices[0].uid))
    }
}

fn hash_label(hasher: &mut blake3::Hasher, label: &str, status: EpistemicStatus) {
    hasher.update(&(label.len() as u64).to_be_bytes());
    hasher.update(label.as_bytes());
    hasher.update(&[status as u8]);
}

fn motif_key(branch: BranchId, hash: &MotifHash) -> Vec<u8> {
    let mut key = vec![2];
    key.extend(branch.to_be_bytes());
    key.extend(hash);
    key
}

pub(crate) fn stage_merged_motifs(
    batch: &mut fjall::OwnedWriteBatch,
    child_view: &GraphSnapshot<'_>,
    child: BranchId,
    parent: BranchId,
    revision: RevSeq,
) -> Result<()> {
    let mut prefix = vec![2];
    prefix.extend(child.to_be_bytes());
    let mut seen = std::collections::BTreeSet::new();
    for entry in child_view
        .inner
        .prefix(&child_view.keys[ACL], &prefix)
        .rev()
    {
        let (key, bytes) = entry.into_inner()?;
        if key.len() != 65 {
            return Err(Error::Corrupt("invalid motif key"));
        }
        let suffix = &key[9..57];
        if seen.insert(suffix.to_vec()) {
            let mut destination = vec![2];
            destination.extend(parent.to_be_bytes());
            destination.extend(suffix);
            batch.insert(
                &child_view.keys[ACL],
                revised(&destination, revision),
                bytes,
            );
        }
    }
    Ok(())
}
