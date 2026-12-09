use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use swp_knowledge::{Chunk, KnowledgeEdge};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalRoute {
    Structured,
    Hybrid,
    GraphAugmented,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankedChunk {
    pub chunk: Chunk,
    pub lexical_score: f32,
    pub semantic_score: f32,
    pub graph_score: f32,
    pub score: f32,
}

pub fn route_query(q: &str) -> RetrievalRoute {
    let lower = q.to_lowercase();
    let relation_markers = [
        "related",
        "connected",
        "depends",
        "dependency",
        "same subsystem",
        "impact",
        "why",
        "relation",
        "linked",
    ];
    if relation_markers.iter().any(|m| lower.contains(m)) {
        RetrievalRoute::GraphAugmented
    } else if lower.split_whitespace().count() <= 3 {
        RetrievalRoute::Structured
    } else {
        RetrievalRoute::Hybrid
    }
}

fn terms(q: &str) -> Vec<String> {
    q.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|x| x.len() > 1)
        .map(String::from)
        .collect()
}
pub fn lexical_score(q: &str, text: &str) -> f32 {
    let qt = terms(q);
    if qt.is_empty() {
        return 0.0;
    }
    let tt: HashSet<String> = terms(text).into_iter().collect();
    qt.iter().filter(|t| tt.contains(*t)).count() as f32 / qt.len() as f32
}

pub fn rank(
    q: &str,
    chunks: Vec<Chunk>,
    edges: &[KnowledgeEdge],
    semantic: &HashMap<uuid_like::Key, f32>,
    top_k: usize,
) -> Vec<RankedChunk> {
    let route = route_query(q);
    let qterms = terms(q);
    let graph_chunks: HashSet<String> = edges
        .iter()
        .filter(|e| {
            qterms.iter().any(|t| {
                e.subject.to_lowercase().contains(t) || e.object.to_lowercase().contains(t)
            })
        })
        .map(|e| e.chunk_id.to_string())
        .collect();
    let mut out: Vec<_> = chunks
        .into_iter()
        .map(|c| {
            let l = lexical_score(q, &c.text);
            let s = *semantic
                .get(&uuid_like::Key(c.chunk_id.to_string()))
                .unwrap_or(&0.0);
            let g = if graph_chunks.contains(&c.chunk_id.to_string()) {
                1.0
            } else {
                0.0
            };
            let score = match route {
                RetrievalRoute::Structured => l,
                RetrievalRoute::Hybrid => 0.65 * l + 0.35 * s,
                RetrievalRoute::GraphAugmented => 0.5 * l + 0.25 * s + 0.25 * g,
            };
            RankedChunk {
                chunk: c,
                lexical_score: l,
                semantic_score: s,
                graph_score: g,
                score,
            }
        })
        .collect();
    out.retain(|r| r.score.is_finite() && r.score > 0.0);
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.chunk.document_id.cmp(&b.chunk.document_id))
            .then_with(|| a.chunk.ordinal.cmp(&b.chunk.ordinal))
    });
    out.truncate(top_k);
    out
}

pub mod uuid_like {
    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub struct Key(pub String);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relationship_question_routes_to_graph() {
        assert_eq!(
            route_query("what is connected to pump P104?"),
            RetrievalRoute::GraphAugmented
        )
    }
    #[test]
    fn simple_lookup_avoids_graph() {
        assert_eq!(route_query("P104 manual"), RetrievalRoute::Structured)
    }
}
