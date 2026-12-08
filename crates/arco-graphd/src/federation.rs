use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use arco_core::GraphSnapshot;
use arco_proto::{AccessRing, BranchId, LineRange, ReadContext, RevSeq, ScopeId, Uid};
use hyper::http::uri::Authority;
use rustls::pki_types::{CertificateDer, pem::PemObject};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

use crate::limits::check;
use crate::service::Result;

/// Limits of the federation, set by its optional `limits` block. The defaults are those of v0.4.0.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct FederationLimits {
    /// Links with the same source and predicate.
    links_per_lookup: usize,
    /// Largest page of `graph_federated_neighbors`.
    neighbors: usize,
    /// Largest answer read from a peer, in bytes.
    peer_response_bytes: u64,
    /// Time allowed for one peer call, in milliseconds.
    peer_timeout_ms: u64,
}

impl Default for FederationLimits {
    fn default() -> Self {
        Self {
            links_per_lookup: 8,
            neighbors: 100,
            peer_response_bytes: 8192,
            peer_timeout_ms: 750,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NodeRef {
    authority: String,
    vault: String,
    branch: BranchId,
    revision: RevSeq,
    uid: Uid,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PinnedNode {
    vault: String,
    branch: BranchId,
    revision: RevSeq,
    uid: Uid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceCitation {
    document: Uid,
    lines: LineRange,
}

#[derive(Serialize)]
struct Citation {
    document: NodeRef,
    lines: LineRange,
}

#[derive(Serialize)]
struct DocumentSource {
    document: NodeRef,
    key: String,
    location: arco_core::SourceLocation,
}

#[derive(Serialize)]
struct Neighbor {
    target: NodeRef,
    citation: Option<Citation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sources: Vec<DocumentSource>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    source: PinnedNode,
    predicate: String,
    target: NodeRef,
    ring: AccessRing,
    #[serde(default)]
    required_scopes: Vec<ScopeId>,
    citation: Option<SourceCitation>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PeerConfig {
    Loopback(SocketAddr),
    Https(HttpsPeer),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HttpsPeer {
    address: String,
    ca_certificate: PathBuf,
}

struct PeerClient {
    url: String,
    agent: ureq::Agent,
    max_response: u64,
}

impl PeerConfig {
    fn connect_config(&self, root: &Path, limits: &FederationLimits) -> Result<PeerClient> {
        let max_response = limits.peer_response_bytes;
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_millis(limits.peer_timeout_ms)));
        match self {
            Self::Loopback(addr) if addr.ip().is_loopback() && addr.port() != 0 => Ok(PeerClient {
                url: format!("http://{addr}/rpc"),
                agent: agent.build().into(),
                max_response,
            }),
            Self::Loopback(_) => {
                Err("plaintext federation endpoints require a loopback IP and port".into())
            }
            Self::Https(peer) => {
                let address: Authority = peer.address.parse()?;
                if address.as_str().contains('@') || address.port_u16().is_none_or(|port| port == 0)
                {
                    return Err(
                        "HTTPS peer address requires a certificate hostname or IP and a port"
                            .into(),
                    );
                }
                let certificates = CertificateDer::pem_file_iter(root.join(&peer.ca_certificate))?
                    .map(|cert| cert.map(|cert| Certificate::from_der(cert.as_ref()).to_owned()))
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                if certificates.is_empty() {
                    return Err("HTTPS peer requires at least one CA certificate".into());
                }
                let tls = TlsConfig::builder()
                    .root_certs(RootCerts::from(certificates))
                    .unversioned_rustls_crypto_provider(rustls_pure::provider().into())
                    .build();
                Ok(PeerClient {
                    url: format!("https://{address}/rpc"),
                    agent: agent.tls_config(tls).build().into(),
                    max_response,
                })
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Federation {
    authority: String,
    #[serde(default)]
    peers: BTreeMap<String, PeerConfig>,
    #[serde(skip)]
    clients: BTreeMap<String, PeerClient>,
    #[serde(default)]
    links: Vec<Link>,
    #[serde(default)]
    limits: FederationLimits,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Neighbors {
    pub(crate) vault: String,
    #[serde(default)]
    pub(crate) branch: BranchId,
    pub(crate) revision: Option<RevSeq>,
    uid: Uid,
    predicate: String,
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_limit() -> usize {
    50
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeResponse {
    jsonrpc: String,
    id: u64,
    result: Option<NodeRef>,
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

impl NodeRef {
    pub(crate) fn authority(&self) -> &str {
        &self.authority
    }

    pub(crate) fn vault(&self) -> &str {
        &self.vault
    }

    pub(crate) fn probe(&self, view: &GraphSnapshot<'_>) -> Result<Value> {
        Ok(serde_json::to_value(view.node(self.uid)?.map(|_| self))?)
    }

    pub(crate) fn branch(&self) -> BranchId {
        self.branch
    }

    pub(crate) fn revision(&self) -> RevSeq {
        self.revision
    }
}

impl Federation {
    pub(crate) fn authority(&self) -> &str {
        &self.authority
    }

    pub(crate) fn has_peer(&self, authority: &str) -> bool {
        self.peers.contains_key(authority)
    }

    pub(crate) fn validate(&mut self, root: &Path, has_vault: impl Fn(&str) -> bool) -> Result<()> {
        if !identifier(&self.authority) {
            return Err("invalid federation authority".into());
        }
        let limits = &self.limits;
        check(
            "federation.limits.links_per_lookup",
            limits.links_per_lookup,
            1,
            1_000,
        )?;
        check("federation.limits.neighbors", limits.neighbors, 1, 100_000)?;
        check(
            "federation.limits.peer_response_bytes",
            limits.peer_response_bytes,
            1024,
            64 * 1024 * 1024,
        )?;
        check(
            "federation.limits.peer_timeout_ms",
            limits.peer_timeout_ms,
            50,
            600_000,
        )?;
        for (authority, peer) in &self.peers {
            if !identifier(authority) || authority == &self.authority {
                return Err("federation peers require a distinct authority".into());
            }
            self.clients
                .insert(authority.clone(), peer.connect_config(root, &self.limits)?);
        }
        let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
        for link in &mut self.links {
            link.predicate = canonical_predicate(&link.predicate)?;
            if !has_vault(&link.source.vault)
                || !self.peers.contains_key(link.target.authority())
                || !identifier(link.target.vault())
                || link.source.uid == 0
                || link.target.uid == 0
                || link.citation.as_ref().is_some_and(|citation| {
                    citation.document == 0
                        || citation.lines.first == 0
                        || citation.lines.last < citation.lines.first
                })
            {
                return Err("invalid federation link".into());
            }
            link.required_scopes.retain(|&scope| scope != 0);
            link.required_scopes.sort_unstable();
            link.required_scopes.dedup();
            let group = groups.entry((&link.source, &link.predicate)).or_default();
            if !group.insert(&link.target) || group.len() > self.limits.links_per_lookup {
                return Err(
                    "duplicate federation destination or too many links for one lookup".into(),
                );
            }
        }
        Ok(())
    }

    pub(crate) fn neighbors(
        &self,
        request: Neighbors,
        view: &GraphSnapshot<'_>,
        context: &ReadContext,
        token_files: &BTreeMap<String, PathBuf>,
    ) -> Result<Value> {
        let predicate = canonical_predicate(&request.predicate)?;
        let limit = request.limit.min(self.limits.neighbors);
        let source = PinnedNode {
            vault: request.vault,
            branch: view.branch_id(),
            revision: view.revision(),
            uid: request.uid,
        };
        let local = |node: PinnedNode| NodeRef {
            authority: self.authority.clone(),
            vault: node.vault,
            branch: node.branch,
            revision: node.revision,
            uid: node.uid,
        };
        let mut neighbors = Vec::new();
        if limit > 0 && view.node(source.uid)?.is_some() {
            for uid in view
                .outgoing(source.uid, &predicate)?
                .into_iter()
                .take(limit)
            {
                let citation = view
                    .edge_citation(source.uid, &predicate, uid)?
                    .map(|citation| Citation {
                        document: local(PinnedNode {
                            vault: source.vault.clone(),
                            branch: citation.branch,
                            revision: citation.revision,
                            uid: citation.document,
                        }),
                        lines: citation.lines,
                    });
                let sources = view
                    .corpus_edge_sources(source.uid, &predicate, uid)?
                    .into_iter()
                    .map(|citation| DocumentSource {
                        document: local(PinnedNode {
                            vault: source.vault.clone(),
                            branch: citation.branch,
                            revision: citation.revision,
                            uid: citation.document,
                        }),
                        key: citation.key,
                        location: citation.location,
                    })
                    .collect();
                neighbors.push(Neighbor {
                    sources,
                    target: local(PinnedNode {
                        uid,
                        ..source.clone()
                    }),
                    citation,
                });
            }
            for link in &self.links {
                if neighbors.len() == limit {
                    break;
                }
                if source != link.source
                    || predicate != link.predicate
                    || link.ring > context.max_ring
                    || !link
                        .required_scopes
                        .iter()
                        .all(|id| context.allowed_scopes.contains(id))
                {
                    continue;
                }
                let citation = if let Some(citation) = &link.citation {
                    let Some(original) = view.original(citation.document)? else {
                        continue;
                    };
                    if !std::str::from_utf8(&original).is_ok_and(|text| {
                        text.lines()
                            .nth((citation.lines.last - 1) as usize)
                            .is_some()
                    }) {
                        continue;
                    }
                    Some(Citation {
                        document: local(PinnedNode {
                            uid: citation.document,
                            ..source.clone()
                        }),
                        lines: citation.lines,
                    })
                } else {
                    None
                };
                let Some(token_file) = token_files.get(link.target.authority()) else {
                    continue;
                };
                if peer_confirms(
                    &self.clients[link.target.authority()],
                    token_file,
                    &link.target,
                ) {
                    neighbors.push(Neighbor {
                        sources: vec![],
                        target: link.target.clone(),
                        citation,
                    });
                }
            }
        }
        Ok(json!({"source":local(source),"neighbors":neighbors}))
    }
}

fn canonical_predicate(value: &str) -> Result<String> {
    let predicate: String = value.nfc().collect();
    if predicate.trim().is_empty() || predicate.len() > 512 {
        return Err("invalid federation predicate".into());
    }
    Ok(predicate)
}

fn peer_confirms(peer: &PeerClient, token_file: &Path, target: &NodeRef) -> bool {
    let probe = || -> Result<bool> {
        let mut token = String::new();
        let file = File::open(token_file)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Ok(false);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Ok(false);
            }
        }
        file.take(1026).read_to_string(&mut token)?;
        let token = token.trim_end_matches(['\r', '\n']);
        if !(32..=1024).contains(&token.len()) || !token.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Ok(false);
        }

        let request = serde_json::to_vec(&json!({
            "jsonrpc":"2.0","id":1,"method":"graph_federation_probe","params":target,
        }))?;
        let mut response = peer
            .agent
            .post(&peer.url)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {token}"))
            .send(request.as_slice())?;
        if response.status().as_u16() != 200 {
            return Ok(false);
        }
        let mut body = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(peer.max_response + 1)
            .read_to_end(&mut body)?;
        if body.len() as u64 > peer.max_response {
            return Ok(false);
        }
        let reply: ProbeResponse = serde_json::from_slice(&body)?;
        Ok(reply.jsonrpc == "2.0" && reply.id == 1 && reply.result.as_ref() == Some(target))
    };
    probe().unwrap_or(false)
}
