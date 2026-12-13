//! Files that AI coding assistants read and obey.
//!
//! `CLAUDE.md`, `AGENTS.md`, `.cursorrules`, `.github/copilot-instructions.md`
//! and the like are taken as instructions by AI tools that work in the
//! folder, and MCP or tool settings can make an AI start programs. A
//! downloaded project can use them to steer an assistant, so the list marks
//! them and says why. The check is by name only (nothing is read).

use std::fs;
use std::path::{Component, Path};

use crate::lang::Lang;
use crate::tr;

/// What an AI-related file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiFile {
    /// Instructions the AI reads as part of its prompt.
    Instructions,
    /// Settings that can make an AI tool start programs (MCP servers,
    /// hooks).
    ToolSettings,
    /// A folder of an AI tool's settings, rules and commands.
    Folder,
}

impl AiFile {
    /// Why the entry `name` is marked, in one line.
    pub fn reason(self, name: &str, lang: Lang) -> String {
        let name = crate::sanitize::sanitize(name);
        match self {
            AiFile::Instructions => tr!(
                lang,
                "{name}: instructions that AI assistants read and follow here. Check it (preview) before letting an AI work in this folder.",
                "{name}: AI アシスタントがこの場所で読み込んで従う指示です。AI に作業させる前にプレビューで中身を確認してください。"
            ),
            AiFile::ToolSettings => tr!(
                lang,
                "{name}: AI tool settings that can start programs (MCP servers, hooks). Check it before letting an AI work here.",
                "{name}: プログラムを起動できる AI ツールの設定（MCP サーバー・フックなど）です。AI に作業させる前に確認してください。"
            ),
            AiFile::Folder => tr!(
                lang,
                "{name}: settings, rules and commands of an AI tool. AI assistants follow what is inside.",
                "{name}: AI ツールの設定・ルール・コマンドのフォルダです。AI アシスタントは中身に従います。"
            ),
        }
    }
}

/// File names (lower case) that hold instructions for AI assistants.
const INSTRUCTION_FILES: &[&str] = &[
    "claude.md",
    "claude.local.md",
    "agents.md",
    "agent.md",
    "agents.override.md",
    "gemini.md",
    "codex.md",
    "copilot-instructions.md",
    ".cursorrules",
    ".windsurfrules",
    ".clinerules",
    ".roorules",
    ".goosehints",
    ".continuerules",
    "conventions.md",
    "skill.md",
];

/// Folders of AI tools (lower case).
const AI_FOLDERS: &[&str] = &[
    ".claude",
    ".cursor",
    ".windsurf",
    ".clinerules",
    ".roo",
    ".gemini",
    ".codex",
    ".junie",
    ".continue",
    ".kiro",
    ".amazonq",
    ".aider",
];

/// Settings files that can start programs (lower case).
const SETTINGS_FILES: &[&str] = &[
    ".mcp.json",
    "mcp.json",
    "mcp_config.json",
    "mcp_settings.json",
    "claude_desktop_config.json",
    "settings.json",
    "settings.local.json",
    ".aider.conf.yml",
];

/// Whether `lower` (a lower-case file name) is an instructions file.
pub(crate) fn is_instructions_name(lower: &str) -> bool {
    INSTRUCTION_FILES.contains(&lower)
        || lower.ends_with(".instructions.md")
        || lower.ends_with(".prompt.md")
        || lower.ends_with(".mdc")
}

fn lower_name(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_string_lossy().to_lowercase())
}

/// The lower-case names of the folders `path` is in, nearest first (at
/// most three).
fn parents(path: &Path) -> Vec<String> {
    path.parent()
        .map(|p| {
            p.components()
                .rev()
                .take(3)
                .filter_map(|c| match c {
                    Component::Normal(n) => Some(n.to_string_lossy().to_lowercase()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What `path` is for AI tools, judged by its name and the names of the
/// folders it is in. `None` for ordinary files.
pub fn classify(path: &Path, is_dir: bool) -> Option<AiFile> {
    let name = lower_name(path)?;
    let parents = parents(path);
    let in_ai_folder = parents.iter().any(|p| AI_FOLDERS.contains(&p.as_str()));
    if is_dir {
        return AI_FOLDERS
            .contains(&name.as_str())
            .then_some(AiFile::Folder);
    }
    let parent = parents.first().map(String::as_str).unwrap_or("");
    let settings = match name.as_str() {
        // Generic names count only where an AI tool keeps them.
        "settings.json" | "settings.local.json" | "mcp.json" => {
            in_ai_folder || (name == "mcp.json" && parent == ".vscode")
        }
        n => SETTINGS_FILES.contains(&n),
    };
    if settings {
        return Some(AiFile::ToolSettings);
    }
    let instructions = match name.as_str() {
        "copilot-instructions.md" => parent == ".github",
        "conventions.md" | "skill.md" => in_ai_folder || name == "skill.md",
        n if n.ends_with(".instructions.md") || n.ends_with(".prompt.md") => {
            parent == "instructions" || parent == "prompts" || parent == ".github" || in_ai_folder
        }
        n if n.ends_with(".mdc") => in_ai_folder,
        n => is_instructions_name(n),
    };
    if instructions || in_ai_folder {
        return Some(AiFile::Instructions);
    }
    None
}

/// Hidden entries of `dir` that are AI files (`.claude`, `.cursorrules`),
/// for showing while hidden files are not listed. At most eight.
pub fn hidden_names(dir: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for de in rd.filter_map(Result::ok) {
        let name = de.file_name().to_string_lossy().into_owned();
        let Ok(meta) = fs::symlink_metadata(de.path()) else {
            continue;
        };
        if crate::entry::is_hidden(&name, &meta) && classify(&de.path(), meta.is_dir()).is_some() {
            out.push(name);
            if out.len() >= 8 {
                break;
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn file(p: &str) -> Option<AiFile> {
        classify(&PathBuf::from(p), false)
    }

    #[test]
    fn instruction_files() {
        for p in [
            "proj/CLAUDE.md",
            "proj/AGENTS.md",
            "proj/claude.local.md",
            "GEMINI.md",
            "proj/.cursorrules",
            "proj/.windsurfrules",
            "proj/.github/copilot-instructions.md",
            "proj/.github/instructions/rust.instructions.md",
            "proj/.github/prompts/review.prompt.md",
            "proj/.github/review.prompt.md",
            "proj/prompts/review.prompt.md",
            "proj/.claude/notes/x.instructions.md",
            "proj/.cursor/rules/style.mdc",
            "proj/.claude/commands/deploy.md",
            "proj/.claude/agents/reviewer.md",
            "proj/.claude/skills/pdf/SKILL.md",
        ] {
            assert_eq!(file(p), Some(AiFile::Instructions), "{p}");
        }
    }

    #[test]
    fn settings_and_folders() {
        for p in [
            "proj/.mcp.json",
            "proj/.vscode/mcp.json",
            "proj/.cursor/mcp.json",
            "proj/.claude/settings.json",
            "proj/.claude/settings.local.json",
            "claude_desktop_config.json",
        ] {
            assert_eq!(file(p), Some(AiFile::ToolSettings), "{p}");
        }
        for p in ["proj/.claude", "proj/.cursor", "proj/.clinerules"] {
            assert_eq!(classify(Path::new(p), true), Some(AiFile::Folder), "{p}");
        }
    }

    #[test]
    fn ordinary_files_are_not_marked() {
        for p in [
            "proj/README.md",
            "proj/.vscode/settings.json",
            "proj/settings.json",
            "proj/mcp.json",
            "proj/docs/copilot-instructions.md",
            "proj/notes.mdc",
            "proj/docs/notes.mdc",
            // Instruction and prompt files count only in the folders the
            // tools read them from.
            "proj/docs/rust.instructions.md",
            "proj/notes/review.prompt.md",
            "proj/.github/workflows/ci.instructions.md",
            "proj/CONVENTIONS.md",
            "proj/claude.txt",
        ] {
            assert_eq!(file(p), None, "{p}");
        }
        assert_eq!(classify(Path::new("proj/claude"), true), None);
        assert_eq!(classify(Path::new("proj/CLAUDE.md"), true), None);
    }

    #[test]
    fn reasons_in_both_languages() {
        let r = AiFile::Instructions.reason("CLAUDE.md", Lang::Ja);
        assert!(r.starts_with("CLAUDE.md: AI アシスタント"));
        let r = AiFile::ToolSettings.reason("a\u{1b}b", Lang::En);
        assert!(r.starts_with("a␛b: AI tool settings"));
    }

    #[test]
    fn hidden_ai_entries() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join(".claude")).unwrap();
        fs::write(tmp.path().join(".cursorrules"), "x").unwrap();
        fs::write(tmp.path().join(".bashrc"), "x").unwrap();
        fs::write(tmp.path().join("AGENTS.md"), "x").unwrap();
        assert_eq!(hidden_names(tmp.path()), vec![".claude", ".cursorrules"]);
    }
}
