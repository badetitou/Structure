//! What highlighting needs from a graph, independent of any request.

use std::collections::HashMap;
use structure_ir::ir::Graph;

/// Built once per graph and reused by every highlight on it. Symbols are
/// indices into `Graph::symbols`; on duplicate ids the last symbol stands for
/// the id.
#[derive(Debug, Clone, Default)]
pub struct HighlightIndex {
    /// Top-level ancestor of each symbol's id; `None` on a container cycle.
    pub(crate) top: Vec<Option<u32>>,
    /// Symbol standing for each id.
    pub(crate) by_id: HashMap<String, u32>,
    /// Symbols of each file, in graph order.
    pub(crate) by_file: HashMap<String, Vec<u32>>,
}

impl HighlightIndex {
    pub fn new(graph: &Graph) -> HighlightIndex {
        let n = graph.symbols.len();
        let by_id: HashMap<&str, u32> = graph
            .symbols
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.as_str(), i as u32))
            .collect();
        let lift = |id: &str| -> Option<u32> {
            let mut cur = *by_id.get(id)?;
            for _ in 0..=n {
                match graph.symbols[cur as usize]
                    .container
                    .as_deref()
                    .and_then(|c| by_id.get(c))
                {
                    Some(&p) => cur = p,
                    None => return Some(cur),
                }
            }
            None
        };
        let top: Vec<Option<u32>> = graph.symbols.iter().map(|s| lift(&s.id)).collect();

        let mut by_file: HashMap<String, Vec<u32>> = HashMap::new();
        for (i, s) in graph.symbols.iter().enumerate() {
            match by_file.get_mut(s.file.as_str()) {
                Some(v) => v.push(i as u32),
                None => {
                    by_file.insert(s.file.clone(), vec![i as u32]);
                }
            }
        }
        HighlightIndex {
            top,
            by_id: by_id.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            by_file,
        }
    }
}
