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
    #[arg(long, default_value = "200")]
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

    let graph = build_reverse_graph(&edges_raw);
    let heights = compute_trophic_heights(&graph);
    let incoherence = compute_incoherence(&graph, &heights);
    let isolated_count = count_isolated(&graph);
    let max_height = heights.iter().cloned().fold(0.0f64, f64::max);

    let mut ranked: Vec<(&str, usize)> = graph
        .node_ids
        .iter()
        .map(|(name, &id)| (name.as_str(), id))
        .collect();
    ranked.sort_by(|a, b| {
        heights[b.1]
            .partial_cmp(&heights[a.1])
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let truncated = ranked.len() > args.limit;
    let count = ranked.len().min(args.limit);
    for (name, id) in ranked.iter().take(args.limit) {
        emit::emit(
            "trophic.node",
            json!({
                "path":           name,
                "trophic_height": heights[*id],
                "in_degree":      graph.in_degree[*id],
                "out_degree":     graph.out_degree[*id],
            }),
        );
    }

    emit::emit(
        "trophic.summary",
        json!({
            "incoherence":    incoherence,
            "node_count":     graph.node_ids.len(),
            "edge_count":     graph.edges.len(),
            "max_height":     max_height,
            "isolated_count": isolated_count,
        }),
    );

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
    edges: Vec<(usize, usize)>,
    adj_in: Vec<Vec<usize>>,
    in_degree: Vec<usize>,
    out_degree: Vec<usize>,
}

/// Assign integer IDs to edge endpoints and build reverse adjacency (incoming edges)
/// plus in/out degree vectors.
fn build_reverse_graph(edges_raw: &[(String, String)]) -> Graph {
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
    let mut adj_in: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(from, to) in &edges {
        adj_in[to].push(from);
        out_degree[from] += 1;
        in_degree[to] += 1;
    }
    Graph {
        node_ids,
        edges,
        adj_in,
        in_degree,
        out_degree,
    }
}

/// Iteratively compute trophic heights:
///   h_i = 1 + (1/k_in) Σ_{j→i} h_j   for in_degree > 0
///   h_i = 1.0                          for root nodes (in_degree == 0)
fn compute_trophic_heights(graph: &Graph) -> Vec<f64> {
    let n = graph.node_ids.len();
    let mut heights: Vec<f64> = vec![1.0; n];
    for _ in 0..200 {
        let mut next = vec![1.0f64; n];
        let mut max_delta = 0.0f64;
        for i in 0..n {
            if graph.in_degree[i] == 0 {
                continue;
            }
            let sum: f64 = graph.adj_in[i].iter().map(|&j| heights[j]).sum();
            next[i] = 1.0 + sum / graph.in_degree[i] as f64;
            max_delta = max_delta.max((next[i] - heights[i]).abs());
        }
        heights = next;
        if max_delta < 1e-6 {
            break;
        }
    }
    heights
}

/// Incoherence ν = (1/M) Σ A_ij · (h_j − h_i − 1)² over all edges.
fn compute_incoherence(graph: &Graph, heights: &[f64]) -> f64 {
    let m = graph.edges.len();
    if m == 0 {
        return 0.0;
    }
    graph
        .edges
        .iter()
        .map(|&(from, to)| {
            let d = heights[to] - heights[from] - 1.0;
            d * d
        })
        .sum::<f64>()
        / m as f64
}

fn count_isolated(graph: &Graph) -> usize {
    (0..graph.node_ids.len())
        .filter(|&i| graph.in_degree[i] == 0 && graph.out_degree[i] == 0)
        .count()
}
