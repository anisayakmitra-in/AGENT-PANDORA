//! Semantic Memory & Hybrid RAG Engine.
//!
//! Provides zero-network, local, deterministic hybrid search:
//! - Pure-Rust in-memory Okapi BM25 sparse inverted index (k1 = 1.2, b = 0.75).
//! - Pure-Rust deterministic subword character n-gram / feature hashing dense vectorizer (d = 128).
//! - Hybrid Reciprocal Rank Fusion (RRF) combining sparse keyword ranking and dense similarity ranking.
//! - Search over `pandora://` ContextVfs mounted resources and session error pattern lesson retrieval (`eval-lesson-*`).
//!
//! All algorithms operate 100% locally and deterministically with zero remote network calls
//! under strict `#![forbid(unsafe_code)]`.

use pandora_types::{ContextUri, MemoryIntent, MemoryRecord, MemoryTier, Timestamp};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Dense vector dimension for feature hashing.
pub const DENSE_DIMENSION: usize = 128;

/// Okapi BM25 term frequency saturation parameter.
pub const BM25_K1: f32 = 1.2;

/// Okapi BM25 document length normalization parameter.
pub const BM25_B: f32 = 0.75;

/// Reciprocal Rank Fusion constant (Cormack et al., 2009).
pub const RRF_K: f32 = 60.0;

/// Standard non-informative English stop words.
/// Technical keywords, error codes, and compiler terms are explicitly excluded.
const STOP_WORDS: &[&str] = &[
    "a",
    "about",
    "above",
    "after",
    "again",
    "against",
    "all",
    "am",
    "an",
    "and",
    "any",
    "are",
    "aren't",
    "as",
    "at",
    "be",
    "because",
    "been",
    "before",
    "being",
    "below",
    "between",
    "both",
    "but",
    "by",
    "can",
    "cannot",
    "could",
    "couldn't",
    "did",
    "didn't",
    "do",
    "does",
    "doesn't",
    "doing",
    "don't",
    "down",
    "during",
    "each",
    "few",
    "for",
    "from",
    "further",
    "had",
    "hadn't",
    "has",
    "hasn't",
    "have",
    "haven't",
    "having",
    "he",
    "her",
    "here",
    "hers",
    "herself",
    "him",
    "himself",
    "his",
    "how",
    "i",
    "if",
    "in",
    "into",
    "is",
    "isn't",
    "it",
    "it's",
    "its",
    "itself",
    "me",
    "more",
    "most",
    "mustn't",
    "my",
    "myself",
    "no",
    "nor",
    "not",
    "of",
    "off",
    "on",
    "once",
    "only",
    "or",
    "other",
    "ought",
    "our",
    "ours",
    "ourselves",
    "out",
    "over",
    "own",
    "same",
    "she",
    "should",
    "shouldn't",
    "so",
    "some",
    "such",
    "than",
    "that",
    "the",
    "their",
    "theirs",
    "them",
    "themselves",
    "then",
    "there",
    "these",
    "they",
    "this",
    "those",
    "through",
    "to",
    "too",
    "under",
    "until",
    "up",
    "very",
    "was",
    "wasn't",
    "we",
    "were",
    "weren't",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "whom",
    "why",
    "with",
    "won't",
    "would",
    "wouldn't",
    "you",
    "your",
    "yours",
    "yourself",
    "yourselves",
];

/// Fused dual-seed 64-bit FNV-1a hash — reads each byte once for both bucket index and sign.
#[inline]
fn hash64_dual_seed(bytes: &[u8], seed1: u64, seed2: u64) -> (u64, u64) {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut h1 = OFFSET ^ seed1;
    let mut h2 = OFFSET ^ seed2;
    for &b in bytes {
        let bv = b as u64;
        h1 = (h1 ^ bv).wrapping_mul(PRIME);
        h2 = (h2 ^ bv).wrapping_mul(PRIME);
    }
    (h1, h2)
}

/// Streaming dual-seed 64-bit FNV-1a hash equivalent to hashing `^{s}$`.
#[inline]
fn hash64_dual_seed_bounded(bytes: &[u8], seed1: u64, seed2: u64) -> (u64, u64) {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut h1 = ((OFFSET ^ seed1) ^ (b'^' as u64)).wrapping_mul(PRIME);
    let mut h2 = ((OFFSET ^ seed2) ^ (b'^' as u64)).wrapping_mul(PRIME);
    for &b in bytes {
        let bv = b as u64;
        h1 = (h1 ^ bv).wrapping_mul(PRIME);
        h2 = (h2 ^ bv).wrapping_mul(PRIME);
    }
    h1 = (h1 ^ (b'$' as u64)).wrapping_mul(PRIME);
    h2 = (h2 ^ (b'$' as u64)).wrapping_mul(PRIME);
    (h1, h2)
}

/// Iterates over lowercase alphanumeric tokens (handling camelCase boundaries)
/// while filtering stop words, reusing a single scratch buffer to avoid heap
/// allocations for stop words and callers that only inspect token slices.
pub(crate) fn for_each_token(text: &str, mut visit: impl FnMut(&str)) {
    if text.is_ascii() {
        let mut stack_buf = [0u8; 64];
        let mut stack_len = 0usize;
        let mut overflow = String::new();
        let mut prev_lower = false;

        let flush_ascii = |stack_buf: &[u8; 64],
                           stack_len: &mut usize,
                           overflow: &mut String,
                           visit: &mut dyn FnMut(&str)| {
            if !overflow.is_empty() {
                if !is_stop_word(overflow) {
                    visit(overflow);
                }
                overflow.clear();
                *stack_len = 0;
                return;
            }
            if *stack_len == 0 {
                return;
            }
            if let Ok(word) = std::str::from_utf8(&stack_buf[..*stack_len])
                && !is_stop_word(word)
            {
                visit(word);
            }
            *stack_len = 0;
        };

        for &b in text.as_bytes() {
            if b.is_ascii_alphanumeric() {
                let is_upper = b.is_ascii_uppercase();
                if prev_lower && is_upper && (stack_len > 0 || !overflow.is_empty()) {
                    flush_ascii(&stack_buf, &mut stack_len, &mut overflow, &mut visit);
                }
                let lower = b.to_ascii_lowercase();
                if overflow.is_empty() && stack_len < stack_buf.len() {
                    stack_buf[stack_len] = lower;
                    stack_len += 1;
                } else {
                    if overflow.is_empty()
                        && let Ok(prefix) = std::str::from_utf8(&stack_buf[..stack_len])
                    {
                        overflow.push_str(prefix);
                        stack_len = 0;
                    }
                    overflow.push(lower as char);
                }
                prev_lower = b.is_ascii_lowercase();
            } else {
                flush_ascii(&stack_buf, &mut stack_len, &mut overflow, &mut visit);
                prev_lower = false;
            }
        }
        flush_ascii(&stack_buf, &mut stack_len, &mut overflow, &mut visit);
        return;
    }

    let mut current_word = String::new();
    let mut prev_char: Option<char> = None;

    let flush = |current_word: &mut String, visit: &mut dyn FnMut(&str)| {
        if current_word.is_empty() {
            return;
        }
        if current_word.is_ascii() {
            current_word.make_ascii_lowercase();
            if !is_stop_word(current_word) {
                visit(current_word);
            }
        } else {
            let word = current_word.to_lowercase();
            if !is_stop_word(&word) {
                visit(&word);
            }
        }
        current_word.clear();
    };

    for ch in text.chars() {
        if ch.is_alphanumeric() {
            // Check for camelCase boundary (e.g. "typeMismatch" -> "type", "Mismatch")
            if let Some(prev) = prev_char
                && prev.is_lowercase()
                && ch.is_uppercase()
                && !current_word.is_empty()
            {
                flush(&mut current_word, &mut visit);
            }
            current_word.push(ch);
            prev_char = Some(ch);
        } else {
            // Delimiter encountered (whitespace, punctuation, symbols)
            flush(&mut current_word, &mut visit);
            prev_char = None;
        }
    }

    flush(&mut current_word, &mut visit);
}

/// Tokenizes text into lowercase alphanumeric words and sub-tokens.
/// Handles camelCase, snake_case, kebab-case, dots, colons, and punctuation.
/// Filters common non-technical stop words.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for_each_token(text, |word| tokens.push(word.to_owned()));
    tokens
}

/// Extracts total token count and alphabetically-sorted term frequencies from pre-tokenized terms.
pub(crate) fn extract_term_frequencies_from_tokens(
    tokens: &[String],
) -> (usize, Vec<(String, u32)>) {
    let len = tokens.len();
    let mut counts: HashMap<&str, u32> = HashMap::new();
    for token in tokens {
        *counts.entry(token.as_str()).or_insert(0) += 1;
    }
    let mut sorted: Vec<(String, u32)> = counts
        .into_iter()
        .map(|(term, count)| (term.to_owned(), count))
        .collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    (len, sorted)
}

/// Extracts total token count and alphabetically-sorted term frequencies from input text.
pub fn extract_term_frequencies(text: &str) -> (usize, Vec<(String, u32)>) {
    let mut len = 0usize;
    let mut counts: HashMap<String, u32> = HashMap::new();
    for_each_token(text, |token| {
        len += 1;
        if let Some(count) = counts.get_mut(token) {
            *count += 1;
        } else {
            counts.insert(token.to_owned(), 1);
        }
    });
    let mut sorted: Vec<(String, u32)> = counts.into_iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    (len, sorted)
}

fn is_stop_word(word: &str) -> bool {
    // Preserve single/double character diagnostic terms like "e0", error codes, numbers
    if word.len() < 2 && !word.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    STOP_WORDS.binary_search(&word).is_ok()
}

const BM25_DENSE_MAX_DOC_ID: usize = 65_536;

/// In-memory Okapi BM25 sparse inverted index.
#[derive(Clone, Debug)]
pub struct SparseBm25Index {
    /// Postings: term -> Vec<(doc_id, term_frequency)>
    postings: HashMap<String, Vec<(usize, u32)>>,
    /// Document lengths (total token count per doc_id)
    doc_lengths: HashMap<usize, usize>,
    /// Dense mirror of `doc_lengths` for `doc_id < BM25_DENSE_MAX_DOC_ID` (eliminates SipHash per posting)
    doc_lengths_dense: Vec<u32>,
    /// Largest indexed `doc_id` (used to decide flat-array vs HashMap accumulation in `score`)
    max_doc_id: usize,
    /// Number of indexed documents
    doc_count: usize,
    /// Total token count across all documents
    total_tokens: usize,
}

impl Default for SparseBm25Index {
    fn default() -> Self {
        Self::new()
    }
}

impl SparseBm25Index {
    pub fn new() -> Self {
        Self {
            postings: HashMap::new(),
            doc_lengths: HashMap::new(),
            doc_lengths_dense: Vec::new(),
            max_doc_id: 0,
            doc_count: 0,
            total_tokens: 0,
        }
    }

    /// Number of documents indexed.
    pub fn doc_count(&self) -> usize {
        self.doc_count
    }

    /// Access the inverted postings map: term -> Vec<(doc_id, tf)>.
    pub fn postings(&self) -> &HashMap<String, Vec<(usize, u32)>> {
        &self.postings
    }

    /// Access document token lengths: doc_id -> token_count.
    pub fn doc_lengths(&self) -> &HashMap<usize, usize> {
        &self.doc_lengths
    }

    /// Total number of tokens indexed across all documents.
    pub fn total_tokens(&self) -> usize {
        self.total_tokens
    }

    /// Restores a `SparseBm25Index` from state components.
    pub fn from_parts(
        postings: HashMap<String, Vec<(usize, u32)>>,
        doc_lengths: HashMap<usize, usize>,
        doc_count: usize,
        total_tokens: usize,
    ) -> Self {
        let mut max_doc_id = 0usize;
        for &id in doc_lengths.keys() {
            if id > max_doc_id {
                max_doc_id = id;
            }
        }
        let mut doc_lengths_dense = Vec::new();
        if !doc_lengths.is_empty() && max_doc_id < BM25_DENSE_MAX_DOC_ID {
            doc_lengths_dense.resize(max_doc_id + 1, 0);
            for (&id, &len) in &doc_lengths {
                doc_lengths_dense[id] = len.min(u32::MAX as usize) as u32;
            }
        }
        Self {
            postings,
            doc_lengths,
            doc_lengths_dense,
            max_doc_id,
            doc_count,
            total_tokens,
        }
    }

    /// Alias for `from_parts` for compatibility with raw state restoration.
    pub fn from_raw_parts(
        postings: HashMap<String, Vec<(usize, u32)>>,
        doc_lengths: HashMap<usize, usize>,
        doc_count: usize,
        total_tokens: usize,
    ) -> Self {
        Self::from_parts(postings, doc_lengths, doc_count, total_tokens)
    }

    /// Adds a document to the index.
    pub fn add_document(&mut self, doc_id: usize, text: &str) {
        let (len, term_freqs) = extract_term_frequencies(text);
        self.add_document_terms(doc_id, len, &term_freqs);
    }

    /// Adds pre-extracted document token length and term frequencies directly to the index.
    pub fn add_document_terms(
        &mut self,
        doc_id: usize,
        doc_length: usize,
        term_freqs: &[(String, u32)],
    ) {
        self.doc_lengths.insert(doc_id, doc_length);
        if doc_id > self.max_doc_id {
            self.max_doc_id = doc_id;
        }
        if doc_id < BM25_DENSE_MAX_DOC_ID {
            if self.doc_lengths_dense.len() <= doc_id {
                self.doc_lengths_dense.resize(doc_id + 1, 0);
            }
            self.doc_lengths_dense[doc_id] = doc_length.min(u32::MAX as usize) as u32;
        }
        self.total_tokens += doc_length;
        self.doc_count += 1;

        for (term, tf) in term_freqs {
            if let Some(list) = self.postings.get_mut(term) {
                list.push((doc_id, *tf));
            } else {
                self.postings.insert(term.clone(), vec![(doc_id, *tf)]);
            }
        }
    }

    /// Computes the average document length across the corpus.
    pub fn avg_doc_length(&self) -> f32 {
        if self.doc_count == 0 {
            1.0
        } else {
            self.total_tokens as f32 / self.doc_count as f32
        }
    }

    /// Scores all documents against a query string.
    /// Returns a list of `(doc_id, bm25_score)` sorted in descending score order.
    pub fn score(&self, query: &str) -> Vec<(usize, f32)> {
        if self.doc_count == 0 {
            return Vec::new();
        }
        let mut unique_query_tokens = tokenize(query);
        if unique_query_tokens.is_empty() {
            return Vec::new();
        }
        unique_query_tokens.sort_unstable();
        unique_query_tokens.dedup();

        let avgdl = self.avg_doc_length();
        let k1_one_minus_b = BM25_K1 * (1.0 - BM25_B);
        let k1_b_over_avgdl = BM25_K1 * BM25_B / avgdl;
        let n_docs = self.doc_count as f32;

        let mut scored_docs: Vec<(usize, f32)> = if self.max_doc_id < BM25_DENSE_MAX_DOC_ID
            && self.doc_lengths_dense.len() > self.max_doc_id
        {
            let mut scores = vec![0.0f32; self.max_doc_id + 1];
            let mut touched = Vec::with_capacity(self.doc_count.min(256));
            let dense_lens = self.doc_lengths_dense.as_slice();

            for q in &unique_query_tokens {
                if let Some(postings_list) = self.postings.get(q) {
                    let n_q = postings_list.len() as f32;
                    let idf = ((n_docs - n_q + 0.5) / (n_q + 0.5) + 1.0).ln().max(0.1);
                    let idf_k1_plus_1 = idf * (BM25_K1 + 1.0);

                    for &(doc_id, tf) in postings_list {
                        let dl = dense_lens[doc_id];
                        let doc_len = if dl > 0 { dl as f32 } else { 1.0 };
                        let tf_f = tf as f32;
                        let denom = tf_f + k1_one_minus_b + k1_b_over_avgdl * doc_len;
                        let term_score = (idf_k1_plus_1 * tf_f) / denom;

                        let prev = scores[doc_id];
                        if prev == 0.0 {
                            touched.push(doc_id);
                        }
                        scores[doc_id] = prev + term_score;
                    }
                }
            }

            touched.into_iter().map(|id| (id, scores[id])).collect()
        } else {
            let mut scores: HashMap<usize, f32> = HashMap::new();

            for q in &unique_query_tokens {
                if let Some(postings_list) = self.postings.get(q) {
                    let n_q = postings_list.len() as f32;
                    // Robertson-Spärck Jones IDF formula with +1.0 floor smoothing
                    let idf = ((n_docs - n_q + 0.5) / (n_q + 0.5) + 1.0).ln().max(0.1);
                    let idf_k1_plus_1 = idf * (BM25_K1 + 1.0);

                    for &(doc_id, tf) in postings_list {
                        let doc_len = *self.doc_lengths.get(&doc_id).unwrap_or(&1) as f32;
                        let tf_f = tf as f32;
                        let denom = tf_f + k1_one_minus_b + k1_b_over_avgdl * doc_len;
                        let term_score = (idf_k1_plus_1 * tf_f) / denom;

                        *scores.entry(doc_id).or_insert(0.0) += term_score;
                    }
                }
            }

            scores.into_iter().collect()
        };

        scored_docs.sort_unstable_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        scored_docs
    }
}

/// Zero-network deterministic dense vectorizer via subword character n-grams and feature hashing.
#[derive(Clone, Debug, Default)]
pub struct DenseFeatureHasher {
    dimension: usize,
}

impl DenseFeatureHasher {
    pub fn new() -> Self {
        Self {
            dimension: DENSE_DIMENSION,
        }
    }

    pub fn dimension(&self) -> usize {
        self.dimension
    }

    /// Projects arbitrary text into a normalized dense vector of dimension `DENSE_DIMENSION` ($d = 128$).
    pub fn vectorize(&self, text: &str) -> [f32; DENSE_DIMENSION] {
        let mut vector = [0.0f32; DENSE_DIMENSION];
        let mut saw_token = false;
        for_each_token(text, |token| {
            saw_token = true;
            self.project_token(token, &mut vector);
        });
        if !saw_token {
            return vector;
        }
        Self::normalize_l2(&mut vector);
        vector
    }

    /// Projects pre-tokenized terms into a normalized dense vector of dimension `DENSE_DIMENSION`.
    pub fn vectorize_tokens<S: AsRef<str>>(&self, tokens: &[S]) -> [f32; DENSE_DIMENSION] {
        let mut vector = [0.0f32; DENSE_DIMENSION];
        if tokens.is_empty() {
            return vector;
        }
        for token in tokens {
            self.project_token(token.as_ref(), &mut vector);
        }
        Self::normalize_l2(&mut vector);
        vector
    }

    #[inline]
    fn normalize_l2(vector: &mut [f32; DENSE_DIMENSION]) {
        let norm_sq: f32 = crate::arch_simd::simd_norm_sq_128(vector);
        if norm_sq > 1e-9 {
            let inv_norm = 1.0 / norm_sq.sqrt();
            for val in vector.iter_mut() {
                *val *= inv_norm;
            }
        }
    }

    #[inline]
    fn project_token(&self, token: &str, vector: &mut [f32; DENSE_DIMENSION]) {
        // Apply domain diagnostic weight multiplier for error / recovery concepts
        let token_weight = match token {
            "error" | "fail" | "failed" | "failure" | "panic" | "mismatch" | "diagnostic"
            | "diagnostics" | "syntax" | "assert" | "type" | "null" | "overflow" | "timeout"
            | "abort" | "verifier" | "sop" | "rule" | "lesson" => 2.5,
            _ => 1.5,
        };

        // Full token projection with word-boundary markers (zero heap allocation)
        let token_bytes = token.as_bytes();
        self.project_bounded_bytes(token_bytes, token_weight, vector);

        // Character 3-grams and 4-grams for subword / typo robustness (zero heap allocation)
        if token.is_ascii() {
            for window in token_bytes.windows(3) {
                self.project_feature_bytes(window, 0.8, vector);
            }
            for window in token_bytes.windows(4) {
                self.project_feature_bytes(window, 0.8, vector);
            }
        } else {
            let mut stack_offsets = [0usize; 65];
            let mut count = 0usize;
            let mut heap_offsets: Option<Vec<usize>> = None;
            for (byte_idx, _) in token.char_indices() {
                if let Some(vec) = heap_offsets.as_mut() {
                    vec.push(byte_idx);
                } else if count < 64 {
                    stack_offsets[count] = byte_idx;
                    count += 1;
                } else {
                    let mut vec = Vec::with_capacity(128);
                    vec.extend_from_slice(&stack_offsets[..count]);
                    vec.push(byte_idx);
                    heap_offsets = Some(vec);
                }
            }
            let offsets: &[usize] = if let Some(vec) = heap_offsets.as_mut() {
                vec.push(token_bytes.len());
                vec.as_slice()
            } else {
                stack_offsets[count] = token_bytes.len();
                &stack_offsets[..=count]
            };
            let char_count = offsets.len() - 1;
            if char_count >= 3 {
                for i in 0..=char_count - 3 {
                    self.project_feature_bytes(
                        &token_bytes[offsets[i]..offsets[i + 3]],
                        0.8,
                        vector,
                    );
                }
            }
            if char_count >= 4 {
                for i in 0..=char_count - 4 {
                    self.project_feature_bytes(
                        &token_bytes[offsets[i]..offsets[i + 4]],
                        0.8,
                        vector,
                    );
                }
            }
        }
    }

    #[inline]
    fn project_bounded_bytes(
        &self,
        bytes: &[u8],
        weight: f32,
        vector: &mut [f32; DENSE_DIMENSION],
    ) {
        let (h1, h2) = hash64_dual_seed_bounded(bytes, 0xcbf29ce484222325, 0x9e3779b97f4a7c15);
        let index = if self.dimension == DENSE_DIMENSION {
            (h1 as usize) & (DENSE_DIMENSION - 1)
        } else {
            (h1 % (self.dimension as u64)) as usize
        };
        let sign = if (h2 & 1) == 0 { 1.0f32 } else { -1.0f32 };
        vector[index] += weight * sign;
    }

    /// Projects a single feature byte slice into the vector with signed dual-hash bucketing.
    #[inline]
    fn project_feature_bytes(
        &self,
        bytes: &[u8],
        weight: f32,
        vector: &mut [f32; DENSE_DIMENSION],
    ) {
        let (h1, h2) = hash64_dual_seed(bytes, 0xcbf29ce484222325, 0x9e3779b97f4a7c15);

        let index = if self.dimension == DENSE_DIMENSION {
            (h1 as usize) & (DENSE_DIMENSION - 1)
        } else {
            (h1 % (self.dimension as u64)) as usize
        };
        let sign = if (h2 & 1) == 0 { 1.0f32 } else { -1.0f32 };

        vector[index] += weight * sign;
    }

    /// Computes cosine similarity between two dense vectors.
    /// Since vectors are L2-normalized, this is the dot product clamped to `[0.0, 1.0]`.
    pub fn cosine_similarity(&self, a: &[f32; DENSE_DIMENSION], b: &[f32; DENSE_DIMENSION]) -> f32 {
        let norm_a_sq: f32 = crate::arch_simd::simd_norm_sq_128(a);
        let norm_b_sq: f32 = crate::arch_simd::simd_norm_sq_128(b);
        if norm_a_sq < 1e-9 || norm_b_sq < 1e-9 {
            return 0.0;
        }

        let dot: f32 = crate::arch_simd::simd_dot_product_128(a, b);
        dot.clamp(0.0, 1.0)
    }

    /// Scores a list of indexed document vectors against a query vector.
    /// Returns `(doc_id, similarity)` sorted in descending order.
    pub fn score(
        &self,
        query_vec: &[f32; DENSE_DIMENSION],
        doc_vecs: &[(usize, [f32; DENSE_DIMENSION])],
    ) -> Vec<(usize, f32)> {
        let norm_q_sq: f32 = crate::arch_simd::simd_norm_sq_128(query_vec);
        let mut scores: Vec<(usize, f32)> = if norm_q_sq < 1e-9 {
            doc_vecs.iter().map(|(doc_id, _)| (*doc_id, 0.0)).collect()
        } else {
            doc_vecs
                .iter()
                .map(|(doc_id, doc_vec)| {
                    let norm_d_sq = crate::arch_simd::simd_norm_sq_128(doc_vec);
                    let sim = if norm_d_sq < 1e-9 {
                        0.0
                    } else {
                        crate::arch_simd::simd_dot_product_128(query_vec, doc_vec).clamp(0.0, 1.0)
                    };
                    (*doc_id, sim)
                })
                .collect()
        };
        scores.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        scores
    }

    /// Computes similarity score between an f32 query vector and a QuantizedVector document.
    pub fn score_quantized(
        &self,
        query_dense: &[f32; DENSE_DIMENSION],
        doc_quantized: &QuantizedVector,
    ) -> f32 {
        if doc_quantized.scale < 1e-9 {
            return 0.0;
        }
        let norm_q_sq: f32 = crate::arch_simd::simd_norm_sq_128(query_dense);
        if norm_q_sq < 1e-9 {
            return 0.0;
        }
        doc_quantized.dot_f32(query_dense)
    }

    /// Scores a list of indexed QuantizedVectors against an f32 query vector.
    /// Returns `(doc_id, similarity)` sorted in descending order.
    pub fn score_quantized_docs(
        &self,
        query_dense: &[f32; DENSE_DIMENSION],
        doc_vecs: &[(usize, QuantizedVector)],
    ) -> Vec<(usize, f32)> {
        let norm_q_sq: f32 = crate::arch_simd::simd_norm_sq_128(query_dense);
        let mut scores: Vec<(usize, f32)> = if norm_q_sq < 1e-9 {
            doc_vecs.iter().map(|(doc_id, _)| (*doc_id, 0.0)).collect()
        } else {
            doc_vecs
                .iter()
                .map(|(doc_id, doc_vec)| {
                    let sim = if doc_vec.scale < 1e-9 {
                        0.0
                    } else {
                        doc_vec.dot_f32(query_dense)
                    };
                    (*doc_id, sim)
                })
                .collect()
        };
        scores.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        scores
    }
}

/// Int8 scalar quantized representation of an L2-normalized 128-d dense embedding.
///
/// Encodes vector components into signed 8-bit integers $q_i \in [-127, 127]$
/// and a 32-bit floating point scale factor $s = \frac{\alpha}{127.0}$, where
/// $\alpha = \max_i |v_i|$. Achieves a 75% coordinate storage reduction (132 bytes vs 512 bytes)
/// while retaining >99% cosine similarity ranking precision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuantizedVector {
    pub scale: f32,
    pub data: [i8; DENSE_DIMENSION],
}

impl Default for QuantizedVector {
    fn default() -> Self {
        Self {
            scale: 0.0,
            data: [0i8; DENSE_DIMENSION],
        }
    }
}

impl QuantizedVector {
    /// Quantizes an f32 dense embedding of dimension 128 into an Int8 `QuantizedVector`.
    ///
    /// Let $\alpha = \max_i |v_i|$.
    /// If $\alpha < 1e-9$, the vector is treated as zero (scale = 0.0, data = [0; 128]).
    /// Otherwise, $s = \frac{\alpha}{127.0}$ and each component is rounded and clamped to $[-127, 127]$.
    pub fn quantize(vec: &[f32; DENSE_DIMENSION]) -> Self {
        let mut alpha = 0.0f32;
        for &v in vec {
            let abs_v = v.abs();
            if abs_v > alpha {
                alpha = abs_v;
            }
        }

        if alpha < 1e-9 {
            return Self {
                scale: 0.0,
                data: [0i8; DENSE_DIMENSION],
            };
        }

        let scale = alpha / 127.0;
        let inv_scale = 127.0 / alpha;
        let mut data = [0i8; DENSE_DIMENSION];

        for (i, &v) in vec.iter().enumerate() {
            let scaled = (v * inv_scale).round();
            data[i] = scaled.clamp(-127.0, 127.0) as i8;
        }

        Self { scale, data }
    }

    /// Dequantizes the Int8 representation back into a 128-d f32 vector: $\tilde{v}_i = s \cdot q_i$.
    pub fn dequantize(&self) -> [f32; DENSE_DIMENSION] {
        let mut out = [0.0f32; DENSE_DIMENSION];
        if self.scale < 1e-9 {
            return out;
        }
        for (i, &q) in self.data.iter().enumerate() {
            out[i] = self.scale * (q as f32);
        }
        out
    }

    /// Computes the asymmetric dot product between an f32 query vector and this quantized document vector.
    pub fn dot_f32(&self, query: &[f32; DENSE_DIMENSION]) -> f32 {
        crate::arch_simd::simd_dot_product_f32_i8(query, &self.data, self.scale)
    }

    /// Computes the symmetric integer dot product against another QuantizedVector:
    /// $\langle \tilde{\mathbf{u}}, \tilde{\mathbf{v}} \rangle = (s_u \cdot s_v) \sum_{i=0}^{127} q_i^{(u)} q_i^{(v)}$
    /// clamped to `[0.0, 1.0]`.
    pub fn dot_i8(&self, other: &QuantizedVector) -> f32 {
        if self.scale < 1e-9 || other.scale < 1e-9 {
            return 0.0;
        }
        let int_dot = crate::arch_simd::simd_dot_product_i8(&self.data, &other.data);
        let raw = (int_dot as f32) * self.scale * other.scale;
        raw.clamp(0.0, 1.0)
    }
}

/// Result of hybrid ranking fusion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HybridRankItem {
    pub doc_id: usize,
    pub sparse_score: f32,
    pub dense_score: f32,
    pub hybrid_score: f32,
}

/// Reciprocal Rank Fusion (RRF) combiner for sparse and dense retrieval streams.
#[derive(Clone, Debug)]
pub struct HybridRrfRanker {
    rrf_k: f32,
}

impl Default for HybridRrfRanker {
    fn default() -> Self {
        Self::new()
    }
}

impl HybridRrfRanker {
    pub fn new() -> Self {
        Self { rrf_k: RRF_K }
    }

    pub fn with_k(rrf_k: f32) -> Self {
        Self { rrf_k }
    }

    /// Combines sparse rankings and dense rankings into unified RRF rankings:
    ///
    /// RRF_score(d) = 1 / (k + rank_sparse(d)) + 1 / (k + rank_dense(d))
    ///
    /// Only non-zero scoring contributions are ranked.
    pub fn fuse(
        &self,
        sparse_scores: &[(usize, f32)],
        dense_scores: &[(usize, f32)],
    ) -> Vec<HybridRankItem> {
        // doc_id -> (Option<sparse_rank>, Option<dense_rank>, sparse_score, dense_score)
        let mut map: HashMap<usize, (Option<usize>, Option<usize>, f32, f32)> =
            HashMap::with_capacity(sparse_scores.len().max(dense_scores.len()));

        for (rank_0, &(doc_id, score)) in sparse_scores.iter().enumerate() {
            if score > 0.0 {
                let entry = map.entry(doc_id).or_insert((None, None, 0.0, 0.0));
                entry.0 = Some(rank_0 + 1);
                entry.2 = score;
            }
        }

        for (rank_0, &(doc_id, score)) in dense_scores.iter().enumerate() {
            if score > 0.0 {
                let entry = map.entry(doc_id).or_insert((None, None, 0.0, 0.0));
                entry.1 = Some(rank_0 + 1);
                entry.3 = score;
            }
        }

        let mut results = Vec::with_capacity(map.len());
        for (doc_id, (s_rank, d_rank, s_score, d_score)) in map {
            let mut rrf_score = 0.0f32;
            if let Some(r) = s_rank {
                rrf_score += 1.0 / (self.rrf_k + r as f32);
            }
            if let Some(r) = d_rank {
                rrf_score += 1.0 / (self.rrf_k + r as f32);
            }

            results.push(HybridRankItem {
                doc_id,
                sparse_score: s_score,
                dense_score: d_score,
                hybrid_score: rrf_score,
            });
        }

        results.sort_by(|a, b| {
            b.hybrid_score
                .partial_cmp(&a.hybrid_score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.doc_id.cmp(&b.doc_id))
        });
        results
    }
}

/// A search result item returned from `ContextVfs::search`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchResultItem {
    pub uri: ContextUri,
    pub title: String,
    pub snippet: String,
    pub sparse_score: f32,
    pub dense_score: f32,
    pub hybrid_score: f32,
    pub tier: Option<MemoryTier>,
    pub intent: Option<MemoryIntent>,
}

/// Alias for `SearchResultItem`.
pub type HybridSearchResult = SearchResultItem;

/// Resolved error pattern lesson retrieved from session memory (`eval-lesson-*`).
#[derive(Clone, Debug, PartialEq)]
pub struct LessonRecord {
    pub memory_id: String,
    pub execution_id: Option<String>,
    pub failed_kinds: Vec<String>,
    pub summary: String,
    pub relevance_score: f32,
    pub created_at: Timestamp,
    pub record: MemoryRecord,
}

impl LessonRecord {
    /// Formats the lesson record as a JSON value.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "memory_id": self.memory_id,
            "execution_id": self.execution_id,
            "failed_kinds": self.failed_kinds,
            "summary": self.summary,
            "relevance_score": self.relevance_score,
            "created_at": self.created_at.as_unix_seconds(),
            "tier": self.record.tier().as_str(),
            "kind": self.record.kind().as_str(),
            "classification": self.record.classification().as_str(),
            "provenance": self.record.provenance(),
        })
    }
}

/// Options to customize a `ContextVfs` search query.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextSearchOptions {
    pub tier: Option<MemoryTier>,
    pub intent: Option<MemoryIntent>,
    pub limit: usize,
    pub min_score: f32,
}

impl Default for ContextSearchOptions {
    fn default() -> Self {
        Self {
            tier: None,
            intent: None,
            limit: 10,
            min_score: 0.0,
        }
    }
}

impl ContextSearchOptions {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            ..Default::default()
        }
    }

    pub fn with_tier(mut self, tier: MemoryTier) -> Self {
        self.tier = Some(tier);
        self
    }

    pub fn with_intent(mut self, intent: MemoryIntent) -> Self {
        self.intent = Some(intent);
        self
    }

    pub fn with_min_score(mut self, min_score: f32) -> Self {
        self.min_score = min_score;
        self
    }
}

/// Generates a relevant text snippet centered around query token matches.
pub fn generate_snippet(content: &str, query: &str) -> String {
    let query_tokens = tokenize(query);
    let lower_content = content.to_lowercase();
    let mut match_pos = None;

    for token in query_tokens {
        if let Some(pos) = lower_content.find(&token) {
            match_pos = Some(pos);
            break;
        }
    }

    let clean_content: String = content
        .chars()
        .map(|c| {
            if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .collect();

    let len = clean_content.len();
    if len <= 160 {
        return clean_content.trim().to_string();
    }

    match match_pos {
        Some(pos) => {
            let raw_start = pos.saturating_sub(40);
            let raw_end = (pos + 120).min(len);

            let start = safe_boundary(&clean_content, raw_start, true);
            let end = safe_boundary(&clean_content, raw_end, false);

            let slice = clean_content[start..end].trim();
            if start > 0 && end < len {
                format!("...{slice}...")
            } else if start > 0 {
                format!("...{slice}")
            } else if end < len {
                format!("{slice}...")
            } else {
                slice.to_string()
            }
        }
        None => {
            let end = safe_boundary(&clean_content, 160.min(len), false);
            let slice = clean_content[..end].trim();
            if end < len {
                format!("{slice}...")
            } else {
                slice.to_string()
            }
        }
    }
}

fn safe_boundary(s: &str, mut idx: usize, floor: bool) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        if floor {
            idx -= 1;
        } else {
            idx += 1;
            if idx >= s.len() {
                return s.len();
            }
        }
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokenization_subwords_and_stop_words() {
        let text = "eval-lesson-101: failed evaluations: compiler diagnostics typeMismatch E0308";
        let tokens = tokenize(text);
        assert!(tokens.contains(&"eval".to_string()));
        assert!(tokens.contains(&"lesson".to_string()));
        assert!(tokens.contains(&"failed".to_string()));
        assert!(tokens.contains(&"evaluations".to_string()));
        assert!(tokens.contains(&"compiler".to_string()));
        assert!(tokens.contains(&"diagnostics".to_string()));
        assert!(tokens.contains(&"type".to_string()));
        assert!(tokens.contains(&"mismatch".to_string()));
        assert!(tokens.contains(&"e0308".to_string()));
    }

    #[test]
    fn test_sparse_bm25_index_exact_scoring() {
        let mut index = SparseBm25Index::new();
        index.add_document(0, "compiler diagnostics type mismatch error E0308 in rust");
        index.add_document(1, "runtime network timeout during fetch execution");
        index.add_document(2, "git worktree isolation squash merge procedure");

        let results = index.score("type mismatch E0308");
        assert!(!results.is_empty());
        assert_eq!(results[0].0, 0); // doc 0 must be top rank
        assert!(results[0].1 > 0.0);

        let net_results = index.score("timeout network");
        assert!(!net_results.is_empty());
        assert_eq!(net_results[0].0, 1);
    }

    #[test]
    fn test_dense_feature_hasher_deterministic_vector() {
        let hasher = DenseFeatureHasher::new();
        let vec1 = hasher.vectorize("compiler diagnostics type mismatch");
        let vec2 = hasher.vectorize("compiler diagnostics type mismatch");
        assert_eq!(vec1, vec2);

        // Vector must be normalized (norm ~ 1.0)
        let norm_sq: f32 = vec1.iter().map(|&x| x * x).sum();
        assert!((norm_sq - 1.0).abs() < 1e-4);

        // Cosine similarity with identical text is 1.0
        let sim = hasher.cosine_similarity(&vec1, &vec2);
        assert!((sim - 1.0).abs() < 1e-4);
    }

    #[test]
    fn test_dense_feature_hasher_subword_resilience() {
        let hasher = DenseFeatureHasher::new();
        // Typographical and stem variation: "mismatch" vs "mismatched", "diagnostics" vs "diagnostic"
        let vec_query = hasher.vectorize("compiler diagnostics type mismatch");
        let vec_doc_variant = hasher.vectorize("compiler diagnostic mismatched types");
        let vec_unrelated = hasher.vectorize("isolated ephemeral git branch squash merge");

        let sim_similar = hasher.cosine_similarity(&vec_query, &vec_doc_variant);
        let sim_unrelated = hasher.cosine_similarity(&vec_query, &vec_unrelated);

        assert!(
            sim_similar > sim_unrelated,
            "similar semantic variant ({sim_similar}) must score higher than unrelated ({sim_unrelated})"
        );
        assert!(sim_similar > 0.4);
    }

    #[test]
    fn test_rrf_hybrid_fusion() {
        let ranker = HybridRrfRanker::new();
        // Sparse: doc 0 is rank 1, doc 1 is rank 2
        let sparse = vec![(0, 2.5), (1, 1.2)];
        // Dense: doc 0 is rank 1, doc 2 is rank 2
        let dense = vec![(0, 0.9), (2, 0.7)];

        let fused = ranker.fuse(&sparse, &dense);
        assert_eq!(fused[0].doc_id, 0); // doc 0 ranked 1st in both -> highest RRF score
        let expected_doc0_rrf = (1.0 / (60.0 + 1.0)) + (1.0 / (60.0 + 1.0));
        assert!((fused[0].hybrid_score - expected_doc0_rrf).abs() < 1e-5);
    }

    #[test]
    fn test_generate_snippet() {
        let content = "The system constitutional rule requires architectural integrity. All code changes must be verified with tests and strict bounds.";
        let snippet = generate_snippet(content, "architectural integrity");
        assert!(snippet.contains("architectural integrity"));
    }

    #[test]
    fn test_sparse_bm25_export_restore_scoring_equivalence() {
        let mut original = SparseBm25Index::new();
        original.add_document(0, "compiler diagnostics type mismatch error");
        original.add_document(1, "system constitutional integrity and rules");
        original.add_document(2, "type mismatch in language server diagnostics");

        let original_scores = original.score("type mismatch");

        let restored = SparseBm25Index::from_parts(
            original.postings().clone(),
            original.doc_lengths().clone(),
            original.doc_count(),
            original.total_tokens(),
        );

        let restored_scores = restored.score("type mismatch");
        assert_eq!(original_scores, restored_scores);
        assert_eq!(original.doc_count(), restored.doc_count());
        assert_eq!(original.total_tokens(), restored.total_tokens());
    }

    #[test]
    fn test_extract_term_frequencies_and_add_document_terms() {
        let text = "compiler type mismatch error in type checking diagnostics";
        let (len, tfs) = extract_term_frequencies(text);
        assert_eq!(len, 7);
        // "type" occurs twice
        let type_tf = tfs.iter().find(|(term, _)| term == "type").unwrap();
        assert_eq!(type_tf.1, 2);

        let mut bm25 = SparseBm25Index::new();
        bm25.add_document_terms(0, len, &tfs);
        assert_eq!(bm25.doc_count(), 1);
        assert_eq!(bm25.total_tokens(), 7);
        let scores = bm25.score("type mismatch");
        assert!(!scores.is_empty());
        assert_eq!(scores[0].0, 0);
    }

    #[test]
    fn test_quantized_vector_roundtrip_and_dot_products() {
        // Zero vector handling
        let zeros = [0.0f32; DENSE_DIMENSION];
        let q_zero = QuantizedVector::quantize(&zeros);
        assert_eq!(q_zero.scale, 0.0);
        assert_eq!(q_zero.data, [0i8; DENSE_DIMENSION]);
        let deq_zero = q_zero.dequantize();
        assert_eq!(deq_zero, zeros);

        // Vector quantization and dequantization fidelity
        let mut sample = [0.0f32; DENSE_DIMENSION];
        sample[0] = 0.35;
        sample[1] = -0.20;
        sample[2] = 0.05;
        sample[127] = -0.35;

        let q = QuantizedVector::quantize(&sample);
        assert!((q.scale - (0.35 / 127.0)).abs() < 1e-6);
        assert_eq!(q.data[0], 127);
        assert_eq!(q.data[127], -127);

        let deq = q.dequantize();
        for i in 0..DENSE_DIMENSION {
            assert!(
                (deq[i] - sample[i]).abs() < 0.005,
                "dequantized component {i} ({}) diverges from sample ({})",
                deq[i],
                sample[i]
            );
        }

        // Asymmetric dot product
        let query = sample;
        let dot_asym = q.dot_f32(&query);
        let hasher = DenseFeatureHasher::new();
        let sim_quant = hasher.score_quantized(&query, &q);
        assert_eq!(dot_asym, sim_quant);
        assert!(dot_asym > 0.0);

        // Symmetric dot product
        let dot_sym = q.dot_i8(&q);
        assert!((dot_sym - dot_asym).abs() < 0.01);
    }

    #[test]
    fn test_quantization_error_bound_and_spearman_rank_correlation() {
        let hasher = DenseFeatureHasher::new();

        // Generate a diverse corpus of 100 documents across various technical domains
        let topics = [
            "Rust compiler borrow checker lifetime parameters and move semantics",
            "Context virtual filesystem persistent indexing and atomic commit safety",
            "ARM64 NEON vector instruction pipeline latency and cycle throughput",
            "Hardware autopilot power management and CPU frequency scaling",
            "Tripartite governance constitutional rules and security boundary verification",
            "Okapi BM25 sparse keyword saturation and document length normalization",
            "Subword character n-gram feature hashing with dual FNV-1a seeds",
            "Asymmetric dot product Int8 quantization noise variance and error bounds",
            "External gateway webhook HMAC-SHA256 signature and constant-time comparison",
            "Autonomous agent execution controller and worktree isolation sandboxing",
        ];

        let mut corpus_texts = Vec::with_capacity(100);
        for i in 0..100 {
            let topic = topics[i % topics.len()];
            let variant = format!("{topic} session record iteration {i} diagnostic verification");
            corpus_texts.push(variant);
        }

        let mut true_vectors = Vec::with_capacity(100);
        let mut quant_vectors = Vec::with_capacity(100);

        for text in &corpus_texts {
            let vec = hasher.vectorize(text);
            let qv = QuantizedVector::quantize(&vec);
            true_vectors.push(vec);
            quant_vectors.push(qv);
        }

        let query_text = "persistent indexing vector quantization and verification";
        let query_vec = hasher.vectorize(query_text);

        let mut true_scores = Vec::with_capacity(100);
        let mut quant_scores = Vec::with_capacity(100);

        for i in 0..100 {
            let true_sim = hasher.cosine_similarity(&query_vec, &true_vectors[i]);
            let quant_sim = hasher.score_quantized(&query_vec, &quant_vectors[i]);
            true_scores.push(true_sim);
            quant_scores.push(quant_sim);

            // Absolute error bound verification: |E| <= 0.0156
            let err = (true_sim - quant_sim).abs();
            assert!(
                err < 0.0156,
                "error {err} exceeded theoretical Cauchy-Schwarz bound 0.0156 at doc {i}"
            );
        }

        // Compute Spearman rank correlation rho
        let mut true_order: Vec<usize> = (0..100).collect();
        true_order.sort_by(|&a, &b| {
            true_scores[b]
                .partial_cmp(&true_scores[a])
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });

        let mut quant_order: Vec<usize> = (0..100).collect();
        quant_order.sort_by(|&a, &b| {
            quant_scores[b]
                .partial_cmp(&quant_scores[a])
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });

        let mut true_ranks = vec![0.0f64; 100];
        for (rank, &idx) in true_order.iter().enumerate() {
            true_ranks[idx] = rank as f64;
        }

        let mut quant_ranks = vec![0.0f64; 100];
        for (rank, &idx) in quant_order.iter().enumerate() {
            quant_ranks[idx] = rank as f64;
        }

        let mut sum_d_sq = 0.0f64;
        for i in 0..100 {
            let d = true_ranks[i] - quant_ranks[i];
            sum_d_sq += d * d;
        }

        let n = 100.0f64;
        let rho = 1.0 - (6.0 * sum_d_sq) / (n * (n * n - 1.0));

        assert!(
            rho > 0.99,
            "Spearman rank correlation {rho} must strictly exceed 0.99"
        );

        // Pairwise ranking precision for margin >= 0.005
        let mut total_pairs = 0;
        let mut correct_pairs = 0;
        for i in 0..100 {
            for j in (i + 1)..100 {
                let diff = true_scores[i] - true_scores[j];
                if diff.abs() >= 0.005 {
                    total_pairs += 1;
                    let q_diff = quant_scores[i] - quant_scores[j];
                    if (diff > 0.0 && q_diff > 0.0) || (diff < 0.0 && q_diff < 0.0) {
                        correct_pairs += 1;
                    }
                }
            }
        }

        assert!(total_pairs > 0);
        let precision = (correct_pairs as f64) / (total_pairs as f64);
        assert!(
            precision > 0.99,
            "Ranking precision {precision} must strictly exceed 0.99"
        );
    }

    #[test]
    fn stop_words_are_strictly_sorted() {
        assert!(STOP_WORDS.windows(2).all(|w| w[0] < w[1]));
    }
}
