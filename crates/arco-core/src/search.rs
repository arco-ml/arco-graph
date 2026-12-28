use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use arco_proto::{BranchId, RevSeq, Uid};
use rkyv::{Archive, Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::decompose_canonical;

use crate::{
    CorpusDocument, DocumentFields, Entity, FieldValue, GraphSnapshot, Result, Segment,
    SourceLocation,
};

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

/// A row of the word search: where the passage is, how much its document weighs for the
/// query, what the document says of itself and whether another one has taken its place.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RankedHit {
    #[serde(flatten)]
    pub source: SearchHit,
    /// Words of the query the document holds, plus a hundredth for each in the passage, plus
    /// a hundred when the passage holds the whole query.
    pub score: f64,
    /// The important words of the query that the document holds.
    pub matched: Vec<String>,
    pub superseded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<Entity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<BTreeMap<String, FieldValue>>,
}

/// The answer to a word search.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Ranked {
    pub hits: Vec<RankedHit>,
    /// The important words of the query: all but the common ones.
    pub words: Vec<String>,
    /// No document holds enough of them: the rows are there, and are probably not the answer.
    pub weak: bool,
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
    described: BTreeMap<Uid, DocumentFields>,
    /// Superseded document to the key of the one that took its place.
    superseded: BTreeMap<Uid, String>,
}

fn normalized(text: &str) -> String {
    text.nfc().flat_map(char::to_lowercase).collect()
}

/// The spelling the word search compares: lowercase and without accents, so that "parita"
/// finds "parità". Only the combining diacritics of Latin, Greek and Cyrillic are dropped:
/// the marks of other scripts change the letter. The text given is already lowercase.
fn folded(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        // Nothing below U+00C0 has a decomposition.
        if c < '\u{c0}' {
            result.push(c);
        } else if matches!(c, '\u{2018}' | '\u{2019}' | '\u{2bc}') {
            result.push('\'');
        } else if matches!(c, '\u{2010}' | '\u{2011}') {
            result.push('-');
        } else {
            decompose_canonical(c, |part| {
                if !('\u{300}'..='\u{36f}').contains(&part) {
                    result.push(part);
                }
            });
        }
    }
    result
}

/// Words that are in almost every Italian or English text: when another word of the query is
/// found, they neither select nor weigh. Sorted.
const COMMON: [&str; 76] = [
    "a", "ai", "al", "alla", "an", "and", "are", "as", "at", "be", "by", "che", "chi", "ci",
    "come", "con", "cosa", "da", "dal", "dei", "del", "della", "delle", "di", "e", "ed", "for",
    "from", "gli", "ha", "i", "il", "in", "is", "it", "la", "le", "lo", "ma", "may", "mi", "ne",
    "nei", "nel", "nella", "non", "not", "o", "of", "on", "or", "per", "piu", "quando", "se", "si",
    "sono", "su", "sul", "sulla", "that", "the", "their", "there", "this", "to", "un", "una",
    "uno", "was", "were", "what", "when", "which", "with", "without",
];

/// An answer is weak when no document holds this share of what the important words of the
/// question weigh. Words the documents do not hold weigh the most.
const ENOUGH: f64 = 0.25;

/// What a query asks for: the phrases between quotes, which a passage must hold as they are,
/// and the words, of which it must hold at least one.
struct Query {
    whole: String,
    phrases: Vec<String>,
    words: Vec<String>,
}

/// More words than this only add noise.
const WORDS: usize = 32;

impl Query {
    fn parse(needle: &str) -> Self {
        let text = folded(&normalized(needle.trim())).replace(['«', '»', '“', '”'], "\"");
        let mut phrases = Vec::new();
        let mut rest = String::new();
        for (at, part) in text.split('"').enumerate() {
            // Odd parts are inside quotes; a quote never closed opens no phrase.
            if at % 2 == 1 && at < text.matches('"').count() {
                if !part.trim().is_empty() {
                    phrases.push(part.trim().to_owned());
                }
            } else {
                rest.push_str(part);
                rest.push(' ');
            }
        }
        let whole = rest.split_whitespace().collect::<Vec<_>>().join(" ");
        let words = words(&rest);
        // Only punctuation, such as "->": it is looked for as it is.
        if words.is_empty() && phrases.is_empty() && !whole.is_empty() {
            phrases.push(whole.clone());
        }
        Self {
            whole,
            phrases,
            words,
        }
    }
}

/// Elided articles and prepositions: of "l'errore" only "errore" is a word to look for.
const ELIDED: [&str; 16] = [
    "l", "d", "c", "s", "m", "t", "v", "n", "un", "all", "dall", "dell", "nell", "sull", "quell",
    "quest",
];

fn separates(c: char) -> bool {
    c.is_whitespace()
        || (c.is_ascii_punctuation() && !"-_.,+#'".contains(c))
        || "…–—·•«»“”‹›¿¡、。，！？；：（）".contains(c)
}

/// The words of a query, without the punctuation around them. A compound such as
/// "qsa-selector-v4" is looked for whole and also by its parts, so that the texts holding it
/// whole come first and those writing it apart are still found.
fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut add = |word: &str| {
        let word = word.trim_matches(['-', '_', '.', ',', '\'']);
        if !word.is_empty() && words.len() < WORDS && !words.iter().any(|w| w == word) {
            words.push(word.to_owned());
        }
    };
    let pieces: Vec<&str> = text
        .split(separates)
        .flat_map(|piece| {
            // A comma separates unless it is a decimal one.
            let mut parts = Vec::new();
            let mut from = 0;
            for (at, _) in piece.match_indices(',') {
                let decimal = piece[..at].ends_with(|c: char| c.is_ascii_digit())
                    && piece[at + 1..].starts_with(|c: char| c.is_ascii_digit());
                if !decimal {
                    parts.push(&piece[from..at]);
                    from = at + 1;
                }
            }
            parts.push(&piece[from..]);
            parts
        })
        .map(|piece| {
            let mut piece = piece.trim_matches('\'');
            while let Some((head, tail)) = piece.split_once('\'') {
                if !ELIDED.contains(&head) || tail.is_empty() {
                    break;
                }
                piece = tail;
            }
            piece
        })
        .collect();
    for piece in &pieces {
        add(piece);
    }
    // The parts after every whole word, so that the limit drops parts first.
    for piece in &pieces {
        if piece.contains(['-', '_', '.', '\'']) {
            for part in piece.split(['-', '_', '.', '\'']) {
                let worth = part.chars().count() > 1 && part.chars().any(char::is_alphabetic);
                if worth && !ELIDED.contains(&part) {
                    add(part);
                }
            }
        }
    }
    words
}

/// A word of one or two letters counts only as a whole word: "di" is in almost every text.
fn holds(text: &str, word: &str) -> bool {
    if word.chars().count() > 2 {
        return text.contains(word);
    }
    text.match_indices(word).any(|(at, _)| {
        !text[..at].ends_with(char::is_alphanumeric)
            && !text[at + word.len()..].starts_with(char::is_alphanumeric)
    })
}

/// How little the first places of an order count more than the next ones when two orders are
/// put together.
const FUSION: f64 = 20.0;

/// Four letters of a word, or three when they are its beginning or its end.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Piece {
    text: String,
    starts: bool,
    ends: bool,
}

impl Piece {
    fn is_at(&self, passage: &str, at: usize) -> bool {
        let within = |c: char| c.is_alphanumeric() || c == '_';
        passage.as_bytes()[at..].starts_with(self.text.as_bytes())
            && (!self.starts || !passage[..at].ends_with(within))
            && (!self.ends || !passage[at + self.text.len()..].starts_with(within))
    }
}

/// The first two bytes of a text.
fn pair(bytes: &[u8]) -> usize {
    usize::from(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// The pieces of the words that are not common ones, with how often the query holds each.
fn pieces(words: &[String]) -> BTreeMap<Piece, u32> {
    let mut pieces = BTreeMap::new();
    for word in words {
        if COMMON.binary_search(&word.as_str()).is_ok() {
            continue;
        }
        for part in word.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            // A space on each side marks where the word starts and ends.
            let marked: Vec<char> = format!(" {part} ").chars().collect();
            if marked.len() < 5 {
                continue;
            }
            for four in marked.windows(4) {
                let piece = Piece {
                    text: four.iter().filter(|c| **c != ' ').collect(),
                    starts: four[0] == ' ',
                    ends: four[3] == ' ',
                };
                *pieces.entry(piece).or_insert(0) += 1;
            }
        }
    }
    pieces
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
        let mut passages = Vec::with_capacity(segments.len());
        for (offset, segment) in segments.iter().enumerate() {
            let text = if offset == 0 {
                normalized(&format!("{title}\n{}", segment.text))
            } else {
                normalized(&segment.text)
            };
            passages.push(Passage {
                vector: vector(&text),
                text,
            });
        }
        let mut by_gram = BTreeMap::<[u8; 3], Vec<u32>>::new();
        for (offset, passage) in passages.iter().enumerate() {
            let id = u32::try_from(offset)
                .map_err(|_| crate::Error::Invalid("too many search passages"))?;
            for window in passage.text.as_bytes().windows(3) {
                let gram = [window[0], window[1], window[2]];
                let offsets = by_gram.entry(gram).or_default();
                if offsets.last() != Some(&id) {
                    offsets.push(id);
                }
            }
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

    /// The same passages compared without accents. The persisted index keeps the accents, so
    /// this is done in memory when the index is loaded; the similarity vectors do not change.
    /// The trigrams of a changed document no longer hold, so all its passages are read.
    fn fold(&mut self) {
        let mut changed = false;
        for passage in &mut self.passages {
            if passage.text.is_ascii() {
                continue;
            }
            let text = folded(&passage.text);
            if text != passage.text {
                passage.text = text;
                changed = true;
            }
        }
        if changed {
            self.grams = Vec::new();
            self.offsets = Vec::new();
        }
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
        // A document without trigrams has every passage read.
        for &gram in grams.iter().filter(|_| !self.grams.is_empty()) {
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
        let mut described_as = BTreeMap::new();
        for (key, bytes) in view.corpus_versions()? {
            let mut document =
                rkyv::from_bytes::<CorpusDocument, crate::ArchiveError>(&crate::aligned(&bytes))?;
            if view.node(document.uid)?.is_none() {
                continue;
            }
            let mut index = match persisted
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
            index.fold();
            // The node was checked above: the record alone is read here.
            if let Some(record) = view.document_record(document.uid)? {
                described_as.insert(document.uid, record.input());
            }
            documents.push((document, index));
        }
        documents.sort_unstable_by(|(a, _), (b, _)| a.key.cmp(&b.key));
        // A document whose "supersedes" field names another takes its place. In a copy of a
        // layer the key is preceded by the layer, so the end of the key is enough.
        let mut superseded = BTreeMap::new();
        for (document, _) in &documents {
            let Some(FieldValue::Text(old)) = described_as
                .get(&document.uid)
                .and_then(|d: &DocumentFields| d.fields.get("supersedes"))
            else {
                continue;
            };
            let copied = format!("documento/{old}");
            for (target, _) in &documents {
                if target.uid != document.uid
                    && (&target.key == old || target.key.ends_with(&copied))
                {
                    superseded.insert(target.uid, document.key.clone());
                }
            }
        }
        Ok(Self {
            documents,
            described: described_as,
            superseded,
        })
    }

    /// Passages holding at least one word of the query, without regard to case or accents:
    /// first those holding the whole query, then those of the documents with more of the
    /// words, then those with more of them. Text between quotes must be there as it is.
    pub fn search(&self, needle: &str, limit: usize) -> Vec<SearchHit> {
        let query = Query::parse(needle);
        if (query.words.is_empty() && query.phrases.is_empty()) || limit == 0 {
            return Vec::new();
        }
        // What a passage is looked for by: a phrase it must hold, or else any of the words.
        let sought: Vec<&str> = match query.phrases.first() {
            Some(phrase) => vec![phrase],
            None => query.words.iter().map(String::as_str).collect(),
        };
        let mut found = Vec::new();
        for (at, (_, index)) in self.documents.iter().enumerate() {
            let mut offsets = BTreeSet::new();
            for word in &sought {
                let grams: Vec<_> = word
                    .as_bytes()
                    .windows(3)
                    .map(|g| [g[0], g[1], g[2]])
                    .collect();
                offsets.extend(index.candidates(&grams));
            }
            let mut in_document = 0_u32;
            let mut matches = Vec::new();
            for offset in offsets {
                let Some(passage) = index.passages.get(offset) else {
                    continue;
                };
                let text = passage.text.as_str();
                if !query.phrases.iter().all(|p| text.contains(p.as_str())) {
                    continue;
                }
                let words = query
                    .words
                    .iter()
                    .enumerate()
                    .filter(|(_, word)| holds(text, word))
                    .fold(0_u32, |mask, (bit, _)| mask | (1 << bit));
                if words == 0 && query.phrases.is_empty() {
                    continue;
                }
                in_document |= words;
                let whole = !query.whole.is_empty() && text.contains(&query.whole);
                matches.push((offset, whole, words.count_ones()));
            }
            found.extend(matches.into_iter().map(|(offset, whole, words)| {
                let rank = (
                    Reverse(whole),
                    Reverse(in_document.count_ones()),
                    Reverse(words),
                );
                (rank, at, offset)
            }));
        }
        // Stable: equal ranks keep the order of the keys.
        found.sort_by_key(|(rank, ..)| *rank);
        found
            .into_iter()
            .take(limit)
            .map(|(_, at, offset)| hit(&self.documents[at].0, offset))
            .collect()
    }

    /// One row for each document, with what the ranking knows about it. Two orders are put
    /// together: the documents with more of the words of the query, then more in one passage;
    /// and those whose best passage shares more pieces of four letters with it, which finds
    /// "compilata" from "compilazione". Superseded documents come last. A quoted phrase must
    /// be there as it is, and then the words alone decide.
    pub fn ranked(&self, needle: &str, limit: usize) -> Ranked {
        let query = Query::parse(needle);
        if (query.words.is_empty() && query.phrases.is_empty()) || limit == 0 {
            return Ranked::default();
        }
        // What a passage is looked for by: a phrase it must hold, or else any of the words.
        let sought: Vec<&str> = match query.phrases.first() {
            Some(phrase) => vec![phrase],
            None => query.words.iter().map(String::as_str).collect(),
        };
        // What weighs: the words, and those of the phrases.
        let mut weighed = query.words.clone();
        for phrase in &query.phrases {
            weighed.extend(words(phrase));
        }
        weighed.truncate(WORDS);
        let mut in_documents = vec![0_u32; weighed.len()];
        let mut found = Vec::new();
        for (at, (_, index)) in self.documents.iter().enumerate() {
            let mut offsets = BTreeSet::new();
            for word in &sought {
                let grams: Vec<_> = word
                    .as_bytes()
                    .windows(3)
                    .map(|g| [g[0], g[1], g[2]])
                    .collect();
                offsets.extend(index.candidates(&grams));
            }
            let mut present = 0_u32;
            let mut matches = Vec::new();
            for offset in offsets {
                let Some(passage) = index.passages.get(offset) else {
                    continue;
                };
                let text = passage.text.as_str();
                if !query.phrases.iter().all(|p| text.contains(p.as_str())) {
                    continue;
                }
                let mut held = 0_u32;
                for (bit, word) in weighed.iter().enumerate() {
                    if holds(text, word) {
                        held |= 1 << bit;
                    }
                }
                if held == 0 && query.phrases.is_empty() {
                    continue;
                }
                let whole = !query.whole.is_empty() && text.contains(&query.whole);
                present |= held;
                matches.push((offset, whole, held));
            }
            if matches.is_empty() {
                continue;
            }
            for (bit, count) in in_documents.iter_mut().enumerate() {
                *count += u32::from(present & (1 << bit) != 0);
            }
            found.push((at, present, matches));
        }
        let important = weighed
            .iter()
            .enumerate()
            .filter(|(_, word)| COMMON.binary_search(&word.as_str()).is_err())
            .fold(0_u32, |mask, (bit, _)| mask | (1 << bit));
        let told = in_documents
            .iter()
            .enumerate()
            .any(|(bit, &n)| n > 0 && important & (1 << bit) != 0);
        if told && query.phrases.is_empty() {
            for (_, _, matches) in &mut found {
                matches.retain(|&(_, _, held)| held & important != 0);
            }
        }
        let documents = self.documents.len() as f64;
        // What the answer covers of the question. A quoted phrase that was found is enough.
        let rarity: Vec<f64> = in_documents
            .iter()
            .enumerate()
            .map(|(bit, &n)| {
                if important & (1 << bit) == 0 {
                    return 0.0;
                }
                let n = f64::from(n);
                (1.0 + (documents - n + 0.5) / (n + 0.5)).ln()
            })
            .collect();
        let covered = |mask: u32| -> f64 {
            rarity
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, weight)| weight)
                .sum()
        };
        let asked = covered(important);
        let best = found
            .iter()
            .map(|&(_, present, _)| covered(present))
            .fold(0.0, f64::max);
        let weak =
            asked > 0.0 && (query.phrases.is_empty() || found.is_empty()) && best < ENOUGH * asked;
        // The order of the words asked for, those of quoted phrases aside.
        let asked_for =
            (0..query.words.len().min(WORDS)).fold(0_u32, |mask, bit| mask | (1 << bit));
        let mut rows = Vec::new();
        for (at, present, matches) in found {
            let old = self.superseded.contains_key(&self.documents[at].0.uid);
            let in_document = (present & asked_for).count_ones();
            for (offset, whole, held) in matches {
                let rank = (whole, in_document, (held & asked_for).count_ones());
                rows.push((old, rank, at, offset, present & important));
            }
        }
        // Stable: equal ranks keep the order of the keys.
        rows.sort_by_key(|row| Reverse(row.1));
        // The place of each document in the two orders, and the passage that shows it.
        let mut placed: BTreeMap<usize, (f64, usize, u32, u32)> = BTreeMap::new();
        for (_, rank, at, offset, held) in rows {
            let place = 1.0 / (FUSION + placed.len() as f64);
            placed.entry(at).or_insert((place, offset, held, rank.1));
        }
        if query.phrases.is_empty() {
            for (place, (at, offset)) in self.by_pieces(&query.words).into_iter().enumerate() {
                let share = 1.0 / (FUSION + place as f64);
                placed
                    .entry(at)
                    .and_modify(|row| row.0 += share)
                    .or_insert((share, offset, 0, 0));
            }
        }
        let mut placed: Vec<_> = placed
            .into_iter()
            .map(|(at, row)| {
                let old = self.superseded.contains_key(&self.documents[at].0.uid);
                (old, at, row)
            })
            .collect();
        placed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.2.0.total_cmp(&a.2.0)));
        let hits = placed
            .into_iter()
            .take(limit)
            .map(|(old, at, (score, offset, held, _))| {
                let document = &self.documents[at].0;
                let described = self.described.get(&document.uid);
                RankedHit {
                    source: hit(document, offset),
                    score,
                    matched: among(&weighed, held),
                    superseded: old,
                    superseded_by: self.superseded.get(&document.uid).cloned(),
                    subject: described.map(|d| d.subject.clone()),
                    fields: described.map(|d| d.fields.clone()),
                }
            })
            .collect();
        Ranked {
            hits,
            words: among(&weighed, important),
            weak,
        }
    }

    /// Documents by the pieces of four letters their best passage shares with the words of a
    /// query, best first: (document, passage). A piece that few passages hold weighs more, a
    /// long passage a little less.
    fn by_pieces(&self, words: &[String]) -> Vec<(usize, usize)> {
        let (pieces, asked): (Vec<Piece>, Vec<u32>) = pieces(words).into_iter().unzip();
        // Every passage is read once: its first two bytes say which pieces can start there.
        let mut starting = vec![Vec::new(); 1 << 16];
        for (at, piece) in pieces.iter().enumerate() {
            starting[pair(piece.text.as_bytes())].push(at);
        }
        let (mut passages, mut bytes) = (0_usize, 0_usize);
        let mut holding = vec![0_u32; pieces.len()];
        let mut times = vec![0_u32; pieces.len()];
        let mut found = Vec::new();
        for (at, (_, index)) in self.documents.iter().enumerate() {
            for (offset, passage) in index.passages.iter().enumerate() {
                let text = passage.text.as_str();
                passages += 1;
                bytes += text.len();
                let mut held = Vec::new();
                for (from, two) in text.as_bytes().windows(2).enumerate() {
                    for &piece in &starting[pair(two)] {
                        if pieces[piece].is_at(text, from) {
                            if times[piece] == 0 {
                                held.push(piece);
                                holding[piece] += 1;
                            }
                            times[piece] += 1;
                        }
                    }
                }
                if !held.is_empty() {
                    let held: Vec<_> = held
                        .into_iter()
                        .map(|piece| (piece, std::mem::take(&mut times[piece])))
                        .collect();
                    found.push((at, offset, text.len(), held));
                }
            }
        }
        let weights: Vec<f64> = holding
            .iter()
            .zip(asked)
            .map(|(&n, asked)| {
                let rarity = (1.0 + passages as f64 / f64::from(n.max(1))).ln();
                (1.0 + f64::from(asked).ln()) * rarity * rarity
            })
            .collect();
        let average = bytes as f64 / passages.max(1) as f64;
        let mut best: BTreeMap<usize, (f64, usize)> = BTreeMap::new();
        for (at, offset, length, held) in found {
            let score: f64 = held
                .into_iter()
                .map(|(piece, n)| weights[piece] * (1.0 + f64::from(n).ln()))
                .sum();
            let score = score / (length as f64 / average).sqrt();
            let kept = best.entry(at).or_insert((score, offset));
            if score > kept.0 {
                *kept = (score, offset);
            }
        }
        let mut best: Vec<_> = best.into_iter().collect();
        best.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        best.into_iter()
            .map(|(at, (_, offset))| (at, offset))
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

fn among(words: &[String], mask: u32) -> Vec<String> {
    let mut listed: Vec<String> = Vec::new();
    for (bit, word) in words.iter().enumerate() {
        if mask & (1 << bit) != 0 && !listed.contains(word) {
            listed.push(word.clone());
        }
    }
    listed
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

#[cfg(test)]
mod word_search_tests {
    use crate::{
        AccessRing, CorpusInput, PersistMode, SearchIndex, Segment, SourceLocation, Vault,
    };

    fn index(notes: &[(&str, &str)]) -> (tempfile::TempDir, SearchIndex) {
        let directory = tempfile::tempdir().unwrap();
        let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
        for (key, text) in notes {
            vault
                .import_document(
                    0,
                    CorpusInput {
                        key: (*key).into(),
                        title: (*key).into(),
                        original: text.as_bytes().to_vec(),
                        ring: AccessRing::Public,
                        scope: 0,
                        segments: vec![Segment {
                            location: SourceLocation::Lines { first: 1, last: 1 },
                            text: (*text).into(),
                        }],
                        claims: Vec::new(),
                    },
                )
                .unwrap();
        }
        let index = SearchIndex::load(&vault.snapshot().unwrap()).unwrap();
        (directory, index)
    }

    fn keys(index: &SearchIndex, query: &str) -> Vec<String> {
        index.search(query, 20).into_iter().map(|h| h.key).collect()
    }

    /// The keys of the rows with one row for each document.
    fn distinct(index: &SearchIndex, query: &str) -> Vec<String> {
        let rows = index.ranked(query, 20).hits;
        rows.into_iter().map(|row| row.source.key).collect()
    }

    #[test]
    fn more_words_first_and_common_words_alone_never() {
        let (_directory, index) = index(&[
            ("a", "il router della rete"),
            ("b", "il modello della rete"),
            ("c", "la parità del modello"),
            ("d", "il modello della parola"),
        ]);
        assert_eq!(distinct(&index, "modello parità")[0], "c");
        // Common words neither select nor weigh next to a telling one...
        assert_eq!(distinct(&index, "il router della"), ["a"]);
        // ...and are looked for when there is nothing else.
        assert_eq!(distinct(&index, "della"), ["a", "b", "d"]);
        // The old form keeps them, as before 0.17.
        assert_eq!(keys(&index, "il router della"), ["a", "b", "d"]);
        let rows = index.ranked("router modello", 10).hits;
        assert!(rows[0].score >= rows[1].score && !rows[0].superseded);
        // One row for each document.
        let mut listed: Vec<_> = rows.iter().map(|row| &row.source.key).collect();
        listed.sort();
        listed.dedup();
        assert_eq!(listed.len(), rows.len());
    }

    #[test]
    fn an_answer_that_covers_little_of_the_question_says_so() {
        let (_directory, index) = index(&[
            ("a", "il router della rete"),
            ("b", "il modello della parola"),
        ]);
        let good = index.ranked("il router della rete", 10);
        assert!(!good.weak);
        assert_eq!(good.words, ["router", "rete"]);
        assert_eq!(good.hits[0].matched, ["router", "rete"]);
        let poor = index.ranked("ricetta carbonara guanciale pecorino uova modello", 10);
        assert!(poor.weak);
        assert_eq!(poor.hits[0].matched, ["modello"]);
        assert!(index.ranked("zzz", 10).weak);
        assert!(!index.ranked("della", 10).weak);
    }

    #[test]
    fn another_form_of_a_word_is_found_only_by_document() {
        let (_directory, index) = index(&[
            ("a", "la cartella compilata a parte"),
            ("b", "il modello della parola"),
        ]);
        assert!(keys(&index, "compilazione").is_empty());
        let rows = index.ranked("compilazione", 10).hits;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source.key, "a");
        assert!(rows[0].matched.is_empty());
        assert!(index.ranked("\"compilazione\"", 10).hits.is_empty());
    }

    #[test]
    fn apostrophes_compounds_and_punctuation() {
        let (_directory, index) = index(&[
            ("a", "Il conto dell’errore: 0,06 ms con qsa-selector-v4"),
            ("b", "Un errore qsa e basta -> fine"),
        ]);
        assert_eq!(keys(&index, "dell'errore"), ["a", "b"]);
        assert_eq!(keys(&index, "dell’errore"), ["a", "b"]);
        assert_eq!(keys(&index, "0,06"), ["a"]);
        assert_eq!(keys(&index, "qsa-selector-v4"), ["a", "b"]);
        assert_eq!(keys(&index, "->"), ["b"]);
    }

    #[test]
    fn words_in_any_order_more_words_first_and_the_whole_phrase_on_top() {
        let (_directory, index) = index(&[
            ("a", "Parità del router"),
            ("b", "Sampling MTP: una sola estrazione"),
            ("c", "Il router e basta"),
            ("d", "MTP sampling al contrario, sampling"),
        ]);
        assert_eq!(keys(&index, "sampling mtp"), ["b", "d"]);
        assert_eq!(keys(&index, "MTP sampling"), ["d", "b"]);
        assert_eq!(keys(&index, "router parita"), ["a", "c"]);
        assert_eq!(keys(&index, "PARITÀ ROUTER"), ["a", "c"]);
        assert_eq!(keys(&index, "\"sampling mtp\""), ["b"]);
        assert_eq!(keys(&index, "«MTP sampling» estrazione"), ["d"]);
        // Punctuation around words and a quote never closed do not lose the words.
        assert_eq!(keys(&index, "router, parità?"), ["a", "c"]);
        assert_eq!(keys(&index, "\"router"), ["a", "c"]);
        // Two letters count only as a whole word.
        assert_eq!(keys(&index, "al zzz"), ["d"]);
        for query in [
            "`router`",
            "**router**",
            "router/parità",
            "parità,router",
            "(router);",
            "‘router’",
            "l'router",
            "parita-router",
        ] {
            assert!(keys(&index, query).contains(&"c".to_owned()), "{query}");
        }
        assert!(keys(&index, "zzz yyy").is_empty());
        assert!(keys(&index, "   ").is_empty());
    }
}
