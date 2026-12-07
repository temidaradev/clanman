use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitDiffSummary {
    pub is_git_repo: bool,
    pub branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<GitFileChange>,
    pub unified_diff: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitFileChange {
    pub path: String,
    pub status: String,
    pub insertions: u32,
    pub deletions: u32,
    #[serde(default)]
    pub staged: bool,
    #[serde(default)]
    pub untracked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitFilePatch {
    pub path: String,
    pub patch: String,
}

/// Stage or unstage specific relative paths (empty `paths` = all files).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitPathsRequest {
    #[serde(default)]
    pub paths: Vec<String>,
}

/// Discard uncommitted changes for a single relative path.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitDiscardRequest {
    pub path: String,
}

/// Commit staged changes with a message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitCommitRequest {
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitCommitResponse {
    pub commit_hash: String,
    pub summary: String,
}
