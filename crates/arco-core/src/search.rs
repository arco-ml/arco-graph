use std::collections::BTreeMap;

use arco_proto::{BranchId, RevSeq, Uid};
use rkyv::{Archive, Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{CorpusDocument, GraphSnapshot, Result, Segment, SourceLocation};

const BUCKETS: usize = 128;

#[derive(Archive, Serialize, Deserialize)]
struct Passage {
    text: String,
    vector: [u8; BUCKETS],
}

#[derive(Archive, Serialize, Deserialize)]
struct Posting {
    gram: [u8; 3],
    start: u32,
    end: u32,
}

/// Versioned, derived data for one immutable corpus document.
#[derive(Archive, Serialize, Deserialize)]
pub(crate) struct DocumentIndex {
    passages: Vec<Passage>,
    grams: Vec<Posting>,
    offsets: Vec<u32>,
}

impl DocumentIndex {
    /// The passage texts, for removing derived data keyed by their digest.
    pub(crate) fn passage_texts(&self) -> impl Iterator<Item = &str> {
        self.passages.iter().map(|passage| passage.text.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SearchHit {
    pub key: String,
    pub title: String,
    pub document: Uid,
    pub branch: BranchId,
    pub revision: RevSeq,
    pub location: SourceLocation,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SimilarHit {
    pub score: f64,
    #[serde(flatten)]
    pub source: SearchHit,
}

/// Built on one authorized snapshot. Callers must scope its reuse to that context.
pub struct SearchIndex {
    documents: Vec<(CorpusDocument, DocumentIndex)>,
}

fn normalized(text: &str) -> String {
    text.nfc().flat_map(char::to_lowercase).collect()
}

fn vector(text: &str) -> [u8; BUCKETS] {
    let mut result = [0_u8; BUCKETS];
    for token in text
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| !token.is_empty())
    {
        let bucket = usize::from(blake3::hash(token.as_bytes()).as_bytes()[0]) % BUCKETS;
        result[bucket] = result[bucket].saturating_add(1);
    }
    result
}

fn cosine(query: &[u8; BUCKETS], value: &[u8; BUCKETS]) -> Option<f64> {
    let [dot, a, b] = query
        .iter()
        .zip(value)
        .fold([0_u64; 3], |[dot, a, b], (&x, &y)| {
            let x = u64::from(x);
            let y = u64::from(y);
            [dot + x * y, a + x * x, b + y * y]
        });
    (dot > 0).then(|| dot as f64 / ((a as f64) * (b as f64)).sqrt())
}

impl DocumentIndex {
    pub(crate) fn build(title: &str, segments: &[Segment]) -> Result<Self> {
        let mut by_gram = BTreeMap::<[u8; 3], Vec<u32>>::new();
        let mut passages = Vec::with_capacity(segments.len());
        for (offset, segment) in segments.iter().enumerate() {
            let id = u32::try_from(offset)
                .map_err(|_| crate::Error::Invalid("too many search passages"))?;
            let text = if offset == 0 {
                normalized(&format!("{title}\n{}", segment.text))
            } else {
                normalized(&segment.text)
            };
            for window in text.as_bytes().windows(3) {
                let gram = [window[0], window[1], window[2]];
                let offsets = by_gram.entry(gram).or_default();
                if offsets.last() != Some(&id) {
                    offsets.push(id);
                }
            }
            passages.push(Passage {
                vector: vector(&text),
                text,
            });
        }
        let mut grams = Vec::with_capacity(by_gram.len());
        let mut offsets = Vec::new();
        for (gram, posting) in by_gram {
            let start = offsets.len() as u32;
            offsets.extend(posting);
            let end = u32::try_from(offsets.len())
                .map_err(|_| crate::Error::Invalid("too many search postings"))?;
            grams.push(Posting { gram, start, end });
        }
        Ok(Self {
            passages,
            grams,
            offsets,
        })
    }

    fn posting(&self, gram: [u8; 3]) -> Option<&[u32]> {
        let index = self
            .grams
            .binary_search_by_key(&gram, |posting| posting.gram)
            .ok()?;
        let posting = &self.grams[index];
        self.offsets
            .get(posting.start as usize..posting.end as usize)
    }

    fn candidates<'a>(&'a self, grams: &[[u8; 3]]) -> impl Iterator<Item = usize> + 'a {
        // Every match contains the rarest gram. The substring check verifies the other grams.
        let mut shortest = None::<&[u32]>;
        for &gram in grams {
            let posting = self.posting(gram).unwrap_or_default();
            if shortest.is_none_or(|current| posting.len() < current.len()) {
                shortest = Some(posting);
            }
            if posting.is_empty() {
                break;
            }
        }
        let (scan, posting) = match shortest {
            Some(posting) => (0..0, posting),
            None => (0..self.passages.len(), &[][..]),
        };
        scan.chain(posting.iter().map(|&offset| offset as usize))
    }
}

impl SearchIndex {
    /// Recomputes the index from the source passages in an authorized view.
    pub fn build(view: &GraphSnapshot<'_>) -> Result<Self> {
        Self::from_view(view, false)
    }

    /// Loads derived data for the selected and authorized corpus versions.
    pub fn load(view: &GraphSnapshot<'_>) -> Result<Self> {
        Self::from_view(view, true)
    }

    fn from_view(view: &GraphSnapshot<'_>, persisted: bool) -> Result<Self> {
        let mut documents = Vec::new();
        for (key, bytes) in view.corpus_versions()? {
            let mut document =
                rkyv::from_bytes::<CorpusDocument, crate::ArchiveError>(&crate::aligned(&bytes))?;
            if view.node(document.uid)?.is_none() {
                continue;
            }
            let index = match persisted
                .then(|| view.document_index(&key))
                .transpose()?
                .flatten()
            {
                Some(index) => index,
                None => DocumentIndex::build(&document.title, &document.segments)?,
            };
            if index.passages.len() != document.segments.len() {
                return Err(crate::Error::Corrupt(
                    "search index passage count differs from document",
                ));
            }
            document.claims = Vec::new();
            documents.push((document, index));
        }
        documents.sort_unstable_by(|(a, _), (b, _)| a.key.cmp(&b.key));
        Ok(Self { documents })
    }

    pub fn search(&self, needle: &str, limit: usize) -> Vec<SearchHit> {
        let needle = normalized(needle.trim());
        if needle.is_empty() || limit == 0 {
            return Vec::new();
        }
        let grams: Vec<_> = needle
            .as_bytes()
            .windows(3)
            .map(|g| [g[0], g[1], g[2]])
            .collect();
        self.documents
            .iter()
            .flat_map(|(document, index)| {
                index.candidates(&grams).filter_map(|offset| {
                    let passage = index.passages.get(offset)?;
                    passage
                        .text
                        .contains(&needle)
                        .then(|| hit(document, offset))
                })
            })
            .take(limit)
            .collect()
    }

    /// Ranked lexical similarity over quantized, hashed token counts.
    pub fn similar(&self, query: &str, limit: usize) -> Vec<SimilarHit> {
        let query = vector(&normalized(query));
        let mut candidates: Vec<_> = self
            .documents
            .iter()
            .enumerate()
            .flat_map(|(doc, (_, index))| {
                index
                    .passages
                    .iter()
                    .enumerate()
                    .filter_map(move |(offset, passage)| {
                        cosine(&query, &passage.vector).map(|score| (score, doc, offset))
                    })
            })
            .collect();
        candidates.sort_unstable_by(|(left, a, x), (right, b, y)| {
            right.total_cmp(left).then_with(|| (a, x).cmp(&(b, y)))
        });
        candidates
            .into_iter()
            .take(limit)
            .map(|(score, doc, offset)| SimilarHit {
                score,
                source: hit(&self.documents[doc].0, offset),
            })
            .collect()
    }
}

fn hit(document: &CorpusDocument, offset: usize) -> SearchHit {
    let segment = &document.segments[offset];
    SearchHit {
        key: document.key.clone(),
        title: document.title.clone(),
        document: document.uid,
        branch: document.branch,
        revision: document.revision,
        location: segment.location.clone(),
        excerpt: segment.text.clone(),
    }
}
