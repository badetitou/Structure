//! Git helpers: ref resolution, worktree fingerprint, diff impact analysis and display diffs.

pub mod diff;
pub mod impact;
pub mod patch;
mod refs;

pub use impact::{changes_from_diff, is_scip_index};
pub use refs::{resolve_base, resolve_commit, worktree_fingerprint};
