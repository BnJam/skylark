use serde_json::json;
use skylark_core::emit;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Directory to analyse
    pub path: Option<PathBuf>,
    /// Restrict to one language (go, ts, rs, py …)
    #[arg(long = "type")]
    pub file_type: Option<String>,
    /// PageRank damping factor
    #[arg(long, default_value = "0.85")]
    pub damping: f64,
    #[arg(long, default_value = "100")]
    pub limit: usize,
    /// Use package-manifest graph (Cargo/go.mod/package.json) instead of import statements
    #[arg(long)]
    pub pkg_graph: bool,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let start = Instant::now();
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));

    let edges_raw = load_edges(&args, &target);
    if edges_raw.is_empty() {
        emit::warn("no import edges found — graph is empty");
        emit::meta(0, false, start);
        return Ok(());
    }

    let graph = build_graph(&edges_raw);
    let scores = compute_pagerank(&graph, args.damping);

    let mut ranked: Vec<(&str, usize)> = graph
        .node_ids
        .iter()
        .map(|(name, &id)| (name.as_str(), id))
        .collect();
    ranked.sort_by(|a, b| {
        scores[b.1]
            .partial_cmp(&scores[a.1])
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let truncated = ranked.len() > args.limit;
    let count = ranked.len().min(args.limit);
    for (name, id) in ranked.iter().take(args.limit) {
        emit::emit(
            "rank.file",
            json!({
                "path":       name,
                "score":      scores[*id],
                "in_degree":  graph.in_degree[*id],
                "out_degree": graph.out_degree[*id],
            }),
        );
    }

    emit::meta(count, truncated, start);
    Ok(())
}

/// Load directed edges from either the package-manifest graph or per-file imports.
fn load_edges(args: &Args, target: &std::path::Path) -> Vec<(String, String)> {
    if args.pkg_graph {
        pkg_graph::collect_edges(target, None, false)
            .into_iter()
            .filter(|e| e.kind == "workspace")
            .map(|e| (e.from, e.to))
            .collect()
    } else {
        imports::import_edges(target, args.file_type.as_deref())
    }
}

struct Graph {
    node_ids: HashMap<String, usize>,
    adj: Vec<Vec<usize>>,
    in_degree: Vec<usize>,
    out_degree: Vec<usize>,
}

/// Assign integer node IDs to edge endpoints and build the adjacency list plus
/// in/out degree vectors.
fn build_graph(edges_raw: &[(String, String)]) -> Graph {
    let mut node_ids: HashMap<String, usize> = HashMap::new();
    let mut next_id = 0usize;
    let mut id_of = |name: &str| -> usize {
        if let Some(&id) = node_ids.get(name) {
            return id;
        }
        let id = next_id;
        node_ids.insert(name.to_owned(), id);
        next_id += 1;
        id
    };

    let mut edges: Vec<(usize, usize)> = Vec::new();
    for (from_name, to_name) in edges_raw {
        let from = id_of(from_name);
        let to = id_of(to_name);
        if from != to {
            edges.push((from, to));
        }
    }

    let n = node_ids.len();
    let mut in_degree: Vec<usize> = vec![0; n];
    let mut out_degree: Vec<usize> = vec![0; n];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(from, to) in &edges {
        adj[from].push(to);
        out_degree[from] += 1;
        in_degree[to] += 1;
    }
    Graph {
        node_ids,
        adj,
        in_degree,
        out_degree,
    }
}

/// Power-iteration PageRank with damping for dangling nodes spread evenly.
fn compute_pagerank(graph: &Graph, damping: f64) -> Vec<f64> {
    let n = graph.node_ids.len();
    let base_score = (1.0 - damping) / n as f64;
    let mut scores: Vec<f64> = vec![1.0 / n as f64; n];

    for _ in 0..100 {
        let mut next = vec![base_score; n];
        for (from, neighbours) in graph.adj.iter().enumerate() {
            if neighbours.is_empty() {
                let share = damping * scores[from] / n as f64;
                for s in next.iter_mut() {
                    *s += share;
                }
            } else {
                let share = damping * scores[from] / neighbours.len() as f64;
                for &to in neighbours {
                    next[to] += share;
                }
            }
        }
        let delta: f64 = scores
            .iter()
            .zip(next.iter())
            .map(|(a, b)| (a - b).abs())
            .sum();
        scores = next;
        if delta < 1e-6 {
            break;
        }
    }

    let total: f64 = scores.iter().sum();
    if total > 0.0 {
        for s in scores.iter_mut() {
            *s /= total;
        }
    }
    scores
}
