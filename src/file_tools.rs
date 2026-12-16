//! Workspace file tools for the agent.
//!
//! Every tool resolves model-supplied paths through `workspace::resolve`, so it
//! can only touch files inside the selected workspace folder. The tools keep
//! output small on purpose: local models have tiny context windows, so we cap
//! line ranges, result counts, file sizes, and total output characters.

use std::fs;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use globset::{GlobBuilder, GlobMatcher};
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::agent::Tool;
use crate::workspace;

/// Largest file the text tools will open.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Largest text output a single file tool returns to the model.
const MAX_OUTPUT_CHARS: usize = 12_000;
/// Lines returned by `read_file` when no end line is given.
const DEFAULT_READ_LINES: usize = 400;
/// Limits for directory listings, glob results, and grep matches.
const MAX_LIST_ENTRIES: usize = 500;
const MAX_GLOB_RESULTS: usize = 200;
const MAX_GREP_RESULTS: usize = 200;
/// Safety limits for recursive directory walks.
const MAX_WALK_ENTRIES: usize = 20_000;
const MAX_WALK_DEPTH: usize = 32;

/// Build all file tools for a canonical workspace root.
pub fn tools(root: PathBuf) -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(ReadFileTool { root: root.clone() }),
        Box::new(ListDirTool { root: root.clone() }),
        Box::new(GlobTool { root: root.clone() }),
        Box::new(GrepTool { root: root.clone() }),
        Box::new(WriteFileTool { root: root.clone() }),
        Box::new(EditFileTool { root }),
    ]
}

// ---------------------------------------------------------------------------
// Argument helpers
// ---------------------------------------------------------------------------

fn args_object(arguments: &Value) -> Result<&Map<String, Value>, String> {
    arguments
        .as_object()
        .ok_or_else(|| "Tool arguments must be a JSON object.".to_string())
}

fn required_string(arguments: &Value, key: &str) -> Result<String, String> {
    match args_object(arguments)?.get(key) {
        None | Some(Value::Null) => Err(format!("Missing required argument '{key}'.")),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("Argument '{key}' must be a string.")),
    }
}

fn optional_string(arguments: &Value, key: &str) -> Result<Option<String>, String> {
    match args_object(arguments)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("Argument '{key}' must be a string.")),
    }
}

fn optional_u64(arguments: &Value, key: &str) -> Result<Option<u64>, String> {
    match args_object(arguments)?.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("Argument '{key}' must be a positive whole number.")),
    }
}

fn check_file_size(size: u64, label: &str) -> Result<(), String> {
    if size > MAX_FILE_BYTES {
        Err(format!(
            "'{label}' is larger than {} MB; use grep or read a smaller file.",
            MAX_FILE_BYTES / (1024 * 1024)
        ))
    } else {
        Ok(())
    }
}

fn compile_glob(pattern: &str) -> Result<GlobMatcher, String> {
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map(|glob| glob.compile_matcher())
        .map_err(|err| format!("Invalid glob pattern '{pattern}': {err}"))
}

// ---------------------------------------------------------------------------
// Recursive walk
// ---------------------------------------------------------------------------

enum WalkEnd {
    Completed,
    /// Hit the entry or depth limit before finishing the tree.
    Truncated,
    /// The visitor asked to stop (usually because it had enough results).
    VisitorStop,
}

/// Walk regular files under `start`, sorted by name for stable output.
/// `.git` folders and symlinks are skipped. The visitor gets the path relative
/// to the workspace root plus the absolute path; returning `false` stops early.
fn walk_files(
    root: &Path,
    start: &Path,
    visit: &mut impl FnMut(&str, &Path) -> bool,
) -> WalkEnd {
    let mut count = 0usize;
    let mut end = WalkEnd::Completed;
    walk_dir(root, start, 0, &mut count, &mut end, visit);
    end
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    count: &mut usize,
    end: &mut WalkEnd,
    visit: &mut impl FnMut(&str, &Path) -> bool,
) -> bool {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return true;
    };
    let mut entries: Vec<fs::DirEntry> = read_dir.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        if *count >= MAX_WALK_ENTRIES {
            *end = WalkEnd::Truncated;
            return false;
        }
        *count += 1;

        // `DirEntry::file_type` does not follow symlinks, which is what we want.
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            if entry.file_name() == ".git" {
                continue;
            }
            if depth >= MAX_WALK_DEPTH {
                *end = WalkEnd::Truncated;
                continue;
            }
            if !walk_dir(root, &entry.path(), depth + 1, count, end, visit) {
                return false;
            }
        } else if file_type.is_file() {
            let path = entry.path();
            let relative = workspace::display_path(root, &path);
            if !visit(&relative, &path) {
                *end = WalkEnd::VisitorStop;
                return false;
            }
        }
    }
    true
}

/// Read a file as text for grep. Returns `None` for large, binary, or
/// non-UTF-8 files so a search can simply skip them.
fn read_searchable(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

// ---------------------------------------------------------------------------
// read_file
// ---------------------------------------------------------------------------

struct ReadFileTool {
    root: PathBuf,
}

#[async_trait]
impl Tool for ReadFileTool {
    fn name(&self) -> &'static str {
        "read_file"
    }

    fn description(&self) -> &'static str {
        "Read a text file inside the workspace. Returns lines prefixed with their 1-based line numbers. Use start_line and end_line for large files."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path relative to the workspace root."
                },
                "start_line": {
                    "type": "integer",
                    "description": "First line to read (1-based). Defaults to 1."
                },
                "end_line": {
                    "type": "integer",
                    "description": "Last line to read, inclusive. Defaults to 400 lines after start_line."
                }
            },
            "required": ["path"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        let requested = required_string(&arguments, "path")?;
        let target = workspace::resolve(&self.root, &requested)?;
        let label = workspace::display_path(&self.root, &target);

        let metadata = fs::metadata(&target)
            .map_err(|err| format!("Cannot open '{label}': {err}"))?;
        if metadata.is_dir() {
            return Err(format!(
                "'{label}' is a directory. Use list_dir to list it."
            ));
        }
        check_file_size(metadata.len(), &label)?;
        let text = fs::read_to_string(&target)
            .map_err(|err| format!("Cannot read '{label}' as UTF-8 text: {err}"))?;

        let start_line = optional_u64(&arguments, "start_line")?.unwrap_or(1);
        if start_line == 0 {
            return Err("Line numbers start at 1.".to_string());
        }
        let end_line = match optional_u64(&arguments, "end_line")? {
            Some(end) => end,
            None => start_line.saturating_add(DEFAULT_READ_LINES as u64 - 1),
        };
        if end_line < start_line {
            return Err("end_line must be greater than or equal to start_line.".to_string());
        }

        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            return Ok(format!("File '{label}' is empty."));
        }
        if start_line > lines.len() as u64 {
            return Err(format!(
                "start_line {start_line} is past the end of '{label}' ({} lines).",
                lines.len()
            ));
        }
        let last_line = end_line.min(lines.len() as u64);

        let mut output = String::new();
        let mut used_chars = 0usize;
        let mut shown_until = start_line - 1;
        for number in start_line..=last_line {
            let entry = format!("{number}: {}", lines[(number - 1) as usize]);
            let entry_chars = entry.chars().count();
            let extra = entry_chars + usize::from(!output.is_empty());

            if used_chars + extra > MAX_OUTPUT_CHARS {
                if output.is_empty() {
                    // A single giant line still deserves a partial look.
                    let cut: String = entry.chars().take(MAX_OUTPUT_CHARS).collect();
                    output.push_str(&cut);
                    output.push_str("\n[line truncated]");
                    shown_until = number;
                }
                break;
            }

            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(&entry);
            used_chars += extra;
            shown_until = number;
        }

        let total_lines = lines.len() as u64;
        if shown_until < total_lines {
            output.push_str(&format!(
                "\n[Showing lines {start_line}-{shown_until} of {total_lines}. Call read_file with start_line={} to continue.]",
                shown_until + 1
            ));
        }
        Ok(output)
    }
}

// ---------------------------------------------------------------------------
// list_dir
// ---------------------------------------------------------------------------

struct ListDirTool {
    root: PathBuf,
}

#[async_trait]
impl Tool for ListDirTool {
    fn name(&self) -> &'static str {
        "list_dir"
    }

    fn description(&self) -> &'static str {
        "List the files and folders in a workspace directory. Folders end with '/' and symlinks with '@'."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Directory relative to the workspace root. Defaults to '.'."
                }
            }
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        let requested = optional_string(&arguments, "path")?.unwrap_or_else(|| ".".to_string());
        let target = workspace::resolve(&self.root, &requested)?;
        let metadata = fs::metadata(&target)
            .map_err(|err| format!("Cannot open '{requested}': {err}"))?;
        if !metadata.is_dir() {
            return Err(format!("'{requested}' is not a directory."));
        }

        let read_dir = fs::read_dir(&target)
            .map_err(|err| format!("Cannot list '{requested}': {err}"))?;
        let mut names: Vec<(String, char)> = Vec::new();
        for entry in read_dir.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let suffix = if file_type.is_symlink() {
                '@'
            } else if file_type.is_dir() {
                '/'
            } else {
                ' '
            };
            names.push((name, suffix));
        }
        names.sort_by(|a, b| a.0.cmp(&b.0));

        if names.is_empty() {
            return Ok("(empty directory)".to_string());
        }
        let total = names.len();
        let lines: Vec<String> = names
            .into_iter()
            .take(MAX_LIST_ENTRIES)
            .map(|(name, suffix)| {
                if suffix == ' ' {
                    name
                } else {
                    format!("{name}{suffix}")
                }
            })
            .collect();
        let mut output = lines.join("\n");
        if total > MAX_LIST_ENTRIES {
            output.push_str(&format!(
                "\n[{} more entries not shown]",
                total - MAX_LIST_ENTRIES
            ));
        }
        Ok(output)
    }
}

// ---------------------------------------------------------------------------
// glob
// ---------------------------------------------------------------------------

struct GlobTool {
    root: PathBuf,
}

#[async_trait]
impl Tool for GlobTool {
    fn name(&self) -> &'static str {
        "glob"
    }

    fn description(&self) -> &'static str {
        "Find files in the workspace whose path matches a glob pattern. Use '**/*.rs' to match files in subfolders."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "Glob pattern matched against workspace-relative paths, for example 'src/**/*.rs'."
                },
                "path": {
                    "type": "string",
                    "description": "Directory to search, relative to the workspace root. Defaults to the root."
                }
            },
            "required": ["pattern"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        let pattern = required_string(&arguments, "pattern")?;
        let matcher = compile_glob(&pattern)?;
        let requested = optional_string(&arguments, "path")?.unwrap_or_else(|| ".".to_string());
        let start = workspace::resolve(&self.root, &requested)?;
        let metadata = fs::metadata(&start)
            .map_err(|err| format!("Cannot open '{requested}': {err}"))?;
        if !metadata.is_dir() {
            return Err(format!("'{requested}' is not a directory."));
        }

        let mut matches: Vec<String> = Vec::new();
        let mut hit_limit = false;
        let end = walk_files(&self.root, &start, &mut |relative, _path| {
            if matcher.is_match(relative) {
                if matches.len() >= MAX_GLOB_RESULTS {
                    hit_limit = true;
                    return false;
                }
                matches.push(relative.to_string());
            }
            true
        });

        if matches.is_empty() {
            return Ok("No files matched.".to_string());
        }
        let mut output = matches.join("\n");
        if hit_limit {
            output.push_str(&format!(
                "\n[showing first {MAX_GLOB_RESULTS} matches; narrow the pattern or path]"
            ));
        } else if matches!(end, WalkEnd::Truncated) {
            output.push_str("\n[search stopped early after reaching the directory walk limit]");
        }
        Ok(output)
    }
}

// ---------------------------------------------------------------------------
// grep
// ---------------------------------------------------------------------------

struct GrepTool {
    root: PathBuf,
}

/// Optional glob filter for grep. Patterns without a slash match file names.
type GlobFilter = (GlobMatcher, bool);

fn matches_glob_filter(filter: &Option<GlobFilter>, relative: &str) -> bool {
    match filter {
        None => true,
        Some((matcher, filename_only)) => {
            if *filename_only {
                let name = Path::new(relative)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(relative);
                matcher.is_match(name)
            } else {
                matcher.is_match(relative)
            }
        }
    }
}

#[async_trait]
impl Tool for GrepTool {
    fn name(&self) -> &'static str {
        "grep"
    }

    fn description(&self) -> &'static str {
        "Search text files in the workspace with a regular expression. Returns matching lines as 'path:line: text'."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "Regular expression to search for."
                },
                "path": {
                    "type": "string",
                    "description": "File or directory to search, relative to the workspace root. Defaults to the root."
                },
                "glob": {
                    "type": "string",
                    "description": "Optional glob to limit which files are searched, for example '*.rs' or 'src/**/*.rs'."
                }
            },
            "required": ["pattern"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        let pattern = required_string(&arguments, "pattern")?;
        let regex = Regex::new(&pattern)
            .map_err(|err| format!("Invalid regular expression '{pattern}': {err}"))?;
        let requested = optional_string(&arguments, "path")?.unwrap_or_else(|| ".".to_string());
        let target = workspace::resolve(&self.root, &requested)?;
        let metadata = fs::metadata(&target)
            .map_err(|err| format!("Cannot open '{requested}': {err}"))?;
        let filter = match optional_string(&arguments, "glob")? {
            Some(glob) if !glob.trim().is_empty() => {
                let filename_only = !glob.contains('/');
                Some((compile_glob(&glob)?, filename_only))
            }
            _ => None,
        };

        let mut results: Vec<String> = Vec::new();
        let mut used_chars = 0usize;
        let mut hit_limit = false;

        let mut search_file = |relative: &str, path: &Path| -> bool {
            if !matches_glob_filter(&filter, relative) {
                return true;
            }
            let Some(text) = read_searchable(path) else {
                return true;
            };
            for (index, line) in text.lines().enumerate() {
                if !regex.is_match(line) {
                    continue;
                }
                if results.len() >= MAX_GREP_RESULTS {
                    hit_limit = true;
                    return false;
                }
                let entry = format!("{relative}:{}: {line}", index + 1);
                let entry_chars = entry.chars().count();
                let extra = entry_chars + usize::from(!results.is_empty());
                if used_chars + extra > MAX_OUTPUT_CHARS {
                    if results.is_empty() {
                        let cut: String = entry.chars().take(MAX_OUTPUT_CHARS).collect();
                        used_chars += cut.chars().count();
                        results.push(cut);
                    }
                    hit_limit = true;
                    return false;
                }
                used_chars += extra;
                results.push(entry);
            }
            true
        };

        let end = if metadata.is_dir() {
            walk_files(&self.root, &target, &mut search_file)
        } else {
            let relative = workspace::display_path(&self.root, &target);
            if !search_file(&relative, &target) {
                WalkEnd::VisitorStop
            } else {
                WalkEnd::Completed
            }
        };

        if results.is_empty() {
            return Ok("No matches found.".to_string());
        }
        let mut output = results.join("\n");
        if hit_limit {
            output.push_str("\n[results truncated; narrow the pattern or path]");
        } else if matches!(end, WalkEnd::Truncated) {
            output.push_str("\n[search stopped early after reaching the directory walk limit]");
        }
        Ok(output)
    }
}

// ---------------------------------------------------------------------------
// write_file
// ---------------------------------------------------------------------------

struct WriteFileTool {
    root: PathBuf,
}

#[async_trait]
impl Tool for WriteFileTool {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Create or overwrite a text file inside the workspace. Parent folders are created automatically."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "File path relative to the workspace root."
                },
                "content": {
                    "type": "string",
                    "description": "Full text content to write."
                }
            },
            "required": ["path", "content"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        let requested = required_string(&arguments, "path")?;
        let content = required_string(&arguments, "content")?;
        if content.len() as u64 > MAX_FILE_BYTES {
            return Err(format!(
                "Content is larger than {} MB.",
                MAX_FILE_BYTES / (1024 * 1024)
            ));
        }

        let target = workspace::resolve(&self.root, &requested)?;
        let label = workspace::display_path(&self.root, &target);
        match fs::metadata(&target) {
            Ok(metadata) if metadata.is_dir() => {
                return Err(format!("'{label}' is a directory."));
            }
            Ok(metadata) if !metadata.is_file() => {
                return Err(format!("'{label}' is not a regular file."));
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("Cannot check '{label}': {err}")),
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Cannot create folders for '{label}': {err}"))?;
        }
        fs::write(&target, &content)
            .map_err(|err| format!("Cannot write '{label}': {err}"))?;
        Ok(format!("Wrote {} bytes to '{label}'.", content.len()))
    }
}

// ---------------------------------------------------------------------------
// edit_file
// ---------------------------------------------------------------------------

struct EditFileTool {
    root: PathBuf,
}

#[async_trait]
impl Tool for EditFileTool {
    fn name(&self) -> &'static str {
        "edit_file"
    }

    fn description(&self) -> &'static str {
        "Replace one exact piece of text in a workspace file. old_string must match exactly once, so include enough surrounding text to make it unique."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "File path relative to the workspace root."
                },
                "old_string": {
                    "type": "string",
                    "description": "Exact existing text to replace. Must occur once."
                },
                "new_string": {
                    "type": "string",
                    "description": "Text to put in its place. Use an empty string to delete."
                }
            },
            "required": ["path", "old_string", "new_string"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        let requested = required_string(&arguments, "path")?;
        let old_string = required_string(&arguments, "old_string")?;
        let new_string = required_string(&arguments, "new_string")?;
        if old_string.is_empty() {
            return Err("old_string must not be empty.".to_string());
        }
        if old_string == new_string {
            return Err("old_string and new_string are identical; nothing to change.".to_string());
        }

        let target = workspace::resolve(&self.root, &requested)?;
        let label = workspace::display_path(&self.root, &target);
        let metadata = fs::metadata(&target)
            .map_err(|err| format!("Cannot open '{label}': {err}"))?;
        if metadata.is_dir() {
            return Err(format!("'{label}' is a directory."));
        }
        check_file_size(metadata.len(), &label)?;
        let text = fs::read_to_string(&target)
            .map_err(|err| format!("Cannot read '{label}' as UTF-8 text: {err}"))?;

        let count = text.matches(&old_string).count();
        if count == 0 {
            return Err(format!(
                "old_string was not found in '{label}'. Read the file again and copy the exact text."
            ));
        }
        if count > 1 {
            return Err(format!(
                "old_string matches {count} times in '{label}'. Include more surrounding text so it matches exactly once."
            ));
        }

        let updated = text.replacen(&old_string, &new_string, 1);
        if updated.len() as u64 > MAX_FILE_BYTES {
            return Err(format!(
                "The edited file would be larger than {} MB.",
                MAX_FILE_BYTES / (1024 * 1024)
            ));
        }
        fs::write(&target, updated)
            .map_err(|err| format!("Cannot write '{label}': {err}"))?;
        Ok(format!("Edited '{label}': replaced 1 occurrence."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = workspace::canonical_root(dir.path().to_str().unwrap()).unwrap();
        (dir, root)
    }

    fn tool<'a>(tools: &'a [Box<dyn Tool>], name: &str) -> &'a dyn Tool {
        tools
            .iter()
            .find(|tool| tool.name() == name)
            .unwrap()
            .as_ref()
    }

    #[tokio::test]
    async fn read_file_numbers_lines_and_honors_ranges() {
        let (_dir, root) = setup();
        fs::write(root.join("notes.txt"), "one\ntwo\nthree\nfour\n").unwrap();
        let all = tools(root);

        let read = tool(&all, "read_file");
        let output = read.execute(json!({ "path": "notes.txt" })).await.unwrap();
        assert_eq!(output, "1: one\n2: two\n3: three\n4: four");

        let part = read
            .execute(json!({ "path": "notes.txt", "start_line": 2, "end_line": 3 }))
            .await
            .unwrap();
        assert!(part.starts_with("2: two\n3: three"));
        assert!(!part.contains("4: four"));
        assert!(part.contains("Call read_file with start_line=4 to continue."));

        assert!(read.execute(json!({ "path": "notes.txt", "start_line": 9 })).await.is_err());
        let _ = &all;
    }

    #[tokio::test]
    async fn read_file_adds_continuation_note() {
        let (_dir, root) = setup();
        let content: String = (1..=5).map(|n| format!("line {n}\n")).collect();
        fs::write(root.join("many.txt"), content).unwrap();
        let all = tools(root);
        let read = tool(&all, "read_file");
        let output = read
            .execute(json!({ "path": "many.txt", "start_line": 1, "end_line": 2 }))
            .await
            .unwrap();
        assert!(output.contains("1: line 1"));
        assert!(output.contains("2: line 2"));
        assert!(!output.contains("3: line 3"));
        assert!(output.contains("Call read_file with start_line=3 to continue."));
    }

    #[tokio::test]
    async fn list_dir_marks_folders_and_files() {
        let (_dir, root) = setup();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("README.md"), "hi").unwrap();
        let all = tools(root);
        let listing = tool(&all, "list_dir")
            .execute(json!({}))
            .await
            .unwrap();
        assert_eq!(listing, "README.md\nsrc/");
    }

    #[tokio::test]
    async fn list_dir_marks_symlinks() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let (_dir, root) = setup();
            fs::write(root.join("real.txt"), "hi").unwrap();
            symlink(root.join("real.txt"), root.join("link.txt")).unwrap();
            let all = tools(root);
            let listing = tool(&all, "list_dir")
                .execute(json!({}))
                .await
                .unwrap();
            assert!(listing.contains("link.txt@"));
        }
        #[cfg(not(unix))]
        {
            let _ = setup();
        }
    }

    #[tokio::test]
    async fn glob_finds_nested_files_and_skips_git() {
        let (_dir, root) = setup();
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("src/main.rs"), "").unwrap();
        fs::write(root.join("src/deep/lib.rs"), "").unwrap();
        fs::write(root.join("src/notes.txt"), "").unwrap();
        fs::write(root.join(".git/config"), "").unwrap();

        let all = tools(root);
        let glob = tool(&all, "glob");
        let found = glob
            .execute(json!({ "pattern": "**/*.rs" }))
            .await
            .unwrap();
        assert!(found.contains("src/main.rs"));
        assert!(found.contains("src/deep/lib.rs"));
        assert!(!found.contains("notes.txt"));
        assert!(!found.contains(".git"));

        let in_src = glob
            .execute(json!({ "pattern": "src/*.rs", "path": "src" }))
            .await
            .unwrap();
        assert_eq!(in_src, "src/main.rs");
    }

    #[tokio::test]
    async fn grep_reports_path_line_and_respects_filters() {
        let (_dir, root) = setup();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {\n    let apple = 1;\n}\n").unwrap();
        fs::write(root.join("notes.txt"), "apple pie\n").unwrap();
        fs::write(root.join("binary.dat"), [0u8, b'a', b'p', b'p', b'l', b'e']).unwrap();

        let all = tools(root);
        let grep = tool(&all, "grep");
        let hits = grep
            .execute(json!({ "pattern": "apple" }))
            .await
            .unwrap();
        assert!(hits.contains("src/main.rs:2:     let apple = 1;"));
        assert!(hits.contains("notes.txt:1: apple pie"));
        assert!(!hits.contains("binary.dat"));

        let rust_only = grep
            .execute(json!({ "pattern": "apple", "glob": "*.rs" }))
            .await
            .unwrap();
        assert!(rust_only.contains("src/main.rs:2:"));
        assert!(!rust_only.contains("notes.txt"));

        let one_file = grep
            .execute(json!({ "pattern": "apple", "path": "notes.txt" }))
            .await
            .unwrap();
        assert_eq!(one_file, "notes.txt:1: apple pie");

        assert!(grep.execute(json!({ "pattern": "[" })).await.is_err());
    }

    #[tokio::test]
    async fn write_file_creates_folders_and_edit_file_requires_unique_match() {
        let (_dir, root) = setup();
        let all = tools(root.clone());
        let write = tool(&all, "write_file");
        let edit = tool(&all, "edit_file");

        write
            .execute(json!({ "path": "new/hello.txt", "content": "hi there\nhi again\n" }))
            .await
            .unwrap();
        assert_eq!(
            fs::read_to_string(root.join("new/hello.txt")).unwrap(),
            "hi there\nhi again\n"
        );

        // Ambiguous and missing matches are rejected without touching the file.
        let ambiguous = edit
            .execute(json!({ "path": "new/hello.txt", "old_string": "hi", "new_string": "yo" }))
            .await;
        assert!(ambiguous.unwrap_err().contains("matches 2 times"));
        let missing = edit
            .execute(json!({ "path": "new/hello.txt", "old_string": "bye", "new_string": "yo" }))
            .await;
        assert!(missing.unwrap_err().contains("was not found"));

        edit.execute(json!({
            "path": "new/hello.txt",
            "old_string": "hi there",
            "new_string": "hello world"
        }))
        .await
        .unwrap();
        assert_eq!(
            fs::read_to_string(root.join("new/hello.txt")).unwrap(),
            "hello world\nhi again\n"
        );
    }

    #[tokio::test]
    async fn file_tools_cannot_escape_the_workspace() {
        let (_dir, root) = setup();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.txt"), "secret").unwrap();
        let all = tools(root);

        let read = tool(&all, "read_file");
        assert!(read.execute(json!({ "path": "../secret.txt" })).await.is_err());
        assert!(read.execute(json!({ "path": "/etc/passwd" })).await.is_err());

        let write = tool(&all, "write_file");
        let escaped = outside.path().join("new.txt");
        let result = write
            .execute(json!({ "path": escaped.to_str().unwrap(), "content": "x" }))
            .await;
        assert!(result.is_err());
        assert!(!escaped.exists());
    }
}
