//! JS glue. `files` is a JSON string `[{"path": "...", "content": "..."}]`.
//!
//! ```js
//! // Why the base cannot be rebuilt from the diff, else undefined: then fetch
//! // the base sources and pass them (same JSON shape) as the last argument.
//! const problem = base_problem(filesJson, diff);
//! const a = new PrAnalysis(filesJson, diff, project, base, head, baseJson); // throws on error
//! const impact = a.impact();                     // Impact JSON string, with `matrix`
//! const syms = a.cell_symbols(cellsJson, 0, 50); // CellSymbols JSON string;
//!                                                // cellsJson = '["entry:order", ...]'
//! const graph = a.symbol_graph(5000);            // SymbolGraph JSON string
//! ```

use crate::{Analysis, BaseInput, analyze_pr, base_from_diff};
use serde::Deserialize;
use wasm_bindgen::prelude::*;

#[derive(Deserialize)]
struct FileIn {
    path: String,
    content: String,
}

fn err<E: std::fmt::Display>(e: E) -> JsError {
    JsError::new(&format!("{e:#}"))
}

fn parse_files(json: &str) -> Result<Vec<(String, String)>, JsError> {
    let files: Vec<FileIn> = serde_json::from_str(json).map_err(err)?;
    Ok(files.into_iter().map(|f| (f.path, f.content)).collect())
}

/// Why the base side of the PR cannot be rebuilt from `diff` and the head
/// `files` (JSON), or `undefined` when it can.
#[wasm_bindgen]
pub fn base_problem(files: &str, diff: &str) -> Result<Option<String>, JsError> {
    let files = parse_files(files)?;
    Ok(base_from_diff(&files, diff).err().map(|e| e.to_string()))
}

/// A finished analysis kept in memory.
#[wasm_bindgen]
pub struct PrAnalysis {
    analysis: Analysis,
}

#[wasm_bindgen]
impl PrAnalysis {
    #[wasm_bindgen(constructor)]
    pub fn new(
        files: &str,
        diff: &str,
        project: &str,
        base: &str,
        head: &str,
        base_files: Option<String>,
    ) -> Result<PrAnalysis, JsError> {
        let files = parse_files(files)?;
        let base_files = base_files.as_deref().map(parse_files).transpose()?;
        let base_input = match &base_files {
            Some(f) => BaseInput::Files(f),
            None => BaseInput::FromDiff,
        };
        let analysis = analyze_pr(&files, diff, project, base, head, base_input).map_err(err)?;
        Ok(PrAnalysis { analysis })
    }

    /// `Impact` JSON (with `matrix`, and `refactorings` when detected).
    pub fn impact(&self) -> Result<String, JsError> {
        serde_json::to_string(&self.analysis.impact).map_err(err)
    }

    /// `CellSymbols` JSON for the cell ids in the JSON array `cells`.
    pub fn cell_symbols(
        &self,
        cells: &str,
        offset: usize,
        limit: usize,
    ) -> Result<String, JsError> {
        let cells: Vec<String> = serde_json::from_str(cells).map_err(err)?;
        serde_json::to_string(&self.analysis.cell_symbols(&cells, offset, limit)).map_err(err)
    }

    /// `SymbolGraph` JSON; `limit` bounds the symbols, absent keeps them all.
    pub fn symbol_graph(&self, limit: Option<usize>) -> Result<String, JsError> {
        serde_json::to_string(&self.analysis.symbol_graph(limit)).map_err(err)
    }
}
