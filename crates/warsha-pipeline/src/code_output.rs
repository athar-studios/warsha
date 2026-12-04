//! Provider coder output normalization and confined checkout writes.
use std::path::{Component, Path};

pub(crate) const CONTRACT: &str = r#"
## Output Format (mandatory, including one-file projects)
Return complete file contents, not a description. Use JSON with a non-empty files array:
{"files":[{"path":"index.html","content":"<!doctype html><html><body>25:00<button>Start</button></body></html>"}]}
Alternatively use blocks: --- FILE: index.html --- followed by the complete file contents.
Paths must be relative to the project checkout; never use absolute paths or .. segments.
For a one-file HTML project put all HTML, CSS and JavaScript in index.html.
"#;

#[derive(Debug, PartialEq)]
pub(crate) struct GeneratedFile {
    pub path: String,
    pub content: String,
}

const INVALID: &str = "Code stage output does not satisfy the coder contract (expected JSON with 'files' array or structured file blocks)";

fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':'])
        && !path
            .split('/')
            .any(|p| matches!(p, ".." | ".git" | ".warsha" | ""))
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

fn file(path: &str, content: &str) -> Result<GeneratedFile, &'static str> {
    if !safe_path(path) {
        return Err("Code stage output contains an unsafe file path");
    }
    if content.trim().is_empty() {
        return Err("Code stage output contains an empty file");
    }
    Ok(GeneratedFile {
        path: path.to_owned(),
        content: content.to_owned(),
    })
}

fn json_files(value: &serde_json::Value) -> Result<Vec<GeneratedFile>, &'static str> {
    let files = value
        .get("files")
        .and_then(|v| v.as_array())
        .filter(|v| !v.is_empty())
        .ok_or(INVALID)?;
    files
        .iter()
        .map(|v| {
            let path = ["path", "filename", "name"]
                .iter()
                .find_map(|k| v.get(k).and_then(|v| v.as_str()))
                .ok_or(INVALID)?;
            let content = ["content", "code", "contents"]
                .iter()
                .find_map(|k| v.get(k).and_then(|v| v.as_str()))
                .ok_or(INVALID)?;
            file(path, content)
        })
        .collect()
}

// Recognize a standalone filename in headings, bold lines, fence info, or comments.
fn hint(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|word| {
        let word = word
            .trim_matches(|c: char| matches!(c, '`' | '*' | '#' | '"' | '\'' | '<' | '>' | '!'));
        if word.contains('.') && !word.ends_with('.') && !word.contains(['=', '(', ')']) {
            Some(word.to_owned())
        } else {
            None
        }
    })
}

pub(crate) fn parse(content: &str) -> Result<Vec<GeneratedFile>, &'static str> {
    let files = parse_inner(content)?;
    let mut paths = std::collections::HashSet::new();
    for f in &files {
        if !safe_path(&f.path) {
            return Err("Code stage output contains an unsafe file path");
        }
        if !paths.insert(Path::new(&f.path).to_path_buf()) {
            return Err("Code stage output contains duplicate or ambiguous file paths");
        }
    }
    Ok(files)
}

fn parse_inner(content: &str) -> Result<Vec<GeneratedFile>, &'static str> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err("Code stage output is empty or whitespace-only");
    }
    if ["DSML", "<|", "|>", "<｜", "｜>"]
        .iter()
        .any(|s| content.contains(s))
    {
        return Err("Code stage output contains tool-tag leakage markers (DSML / special tokens)");
    }
    // Compatibility with the explicitly scripted MockProvider wiring harness.
    if trimmed == "Mock response" {
        return Ok(Vec::new());
    }
    if content.chars().filter(|c| !c.is_whitespace()).count() < 50 {
        return Err("Code stage output is below minimum length (< 50 non-whitespace characters)");
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return json_files(&value);
    }
    // Also allow prose surrounding a JSON object, without guessing inside source fences.
    if !trimmed.contains("```") {
        if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&trimmed[start..=end]) {
                if value.get("files").is_some() {
                    return json_files(&value);
                }
            }
        }
    }
    let lines: Vec<_> = content.lines().collect();
    let mut files = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        if let Some(path) = line
            .strip_prefix("--- FILE:")
            .and_then(|s| s.strip_suffix("---"))
        {
            let start = i + 1;
            i = start;
            while i < lines.len() && !lines[i].trim().starts_with("--- FILE:") {
                i += 1;
            }
            let body = lines[start..i].join("\n");
            // Explicit FILE blocks can wrap their body in a source fence.
            let body = body.trim();
            let body = if body.starts_with("```") && body.ends_with("```") {
                body.split_once('\n')
                    .map(|(_, b)| b.trim_end_matches('`').trim_end())
                    .ok_or(INVALID)?
            } else {
                body
            };
            files.push(file(path.trim(), body)?);
            continue;
        }
        if let Some(info) = line.strip_prefix("```") {
            let start = i + 1;
            i = start;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                i += 1;
            }
            if i == lines.len() {
                return Err("Code stage output has an unclosed fence");
            }
            let body = lines[start..i].join("\n");
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) {
                if value.get("files").is_some() {
                    files.extend(json_files(&value)?);
                    i += 1;
                    continue;
                }
            }
            let before = lines[..start - 1]
                .iter()
                .rev()
                .find(|l| !l.trim().is_empty())
                .copied()
                .unwrap_or("");
            let comment = lines.get(start).copied().unwrap_or("").trim();
            let path = hint(info)
                .or_else(|| {
                    if comment.starts_with("//") || comment.starts_with("<!--") {
                        hint(comment)
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    if before.starts_with('#')
                        || before.starts_with("**")
                        || before.starts_with('`')
                    {
                        hint(before)
                    } else {
                        None
                    }
                });
            if let Some(path) = path {
                files.push(file(&path, &body)?);
            } else {
                let default = match info.trim() {
                    "html" => "index.html",
                    "css" => "style.css",
                    "js" | "javascript" => "script.js",
                    _ => return Err(INVALID),
                };
                files.push(file(default, &body)?);
            }
        }
        i += 1;
    }
    if files.is_empty() {
        return Err(INVALID);
    }
    Ok(files)
}

pub(crate) fn apply(root: &Path, files: &[GeneratedFile]) -> std::io::Result<()> {
    let metadata = std::fs::symlink_metadata(root)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(std::io::Error::other(
            "Generated checkout root must be a real directory",
        ));
    }
    // Validate the entire batch before writing; never follow model-selected symlinks.
    for file in files {
        if !safe_path(&file.path) {
            return Err(std::io::Error::other("Unsafe generated path"));
        }
        let mut path = root.to_path_buf();
        for part in Path::new(&file.path).components() {
            path.push(part);
            match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(std::io::Error::other("Generated path traverses a symlink"))
                }
                Ok(_) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
        }
    }
    for file in files {
        let path = root.join(&file.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, &file.content)?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    const HTML: &str = "<!doctype html><html><body>25:00<button>Start</button><button>Pause</button><button>Reset</button></body></html>";

    #[test]
    fn duplicates_rejected_in_every_format() {
        let json = serde_json::json!({"files":[{"path":"index.html","content":HTML},{"filename":"index.html","code":HTML}]}).to_string();
        for shape in [
            json.clone(),
            format!("before {json} after"),
            format!("```json\n{json}\n```"),
            format!("```html index.html\n{HTML}\n```\n```html index.html\n{HTML}\n```"),
            format!("--- FILE: index.html ---\n{HTML}\n--- FILE: index.html ---\n{HTML}"),
        ] {
            assert!(parse(&shape)
                .expect_err("duplicate rejected")
                .contains("duplicate"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_checkout_root() {
        let dir = tempfile::tempdir().expect("dir");
        let outside = tempfile::tempdir().expect("outside");
        let root = dir.path().join("root");
        std::os::unix::fs::symlink(outside.path(), &root).expect("link");
        assert!(apply(&root, &[file("index.html", HTML).expect("file")]).is_err());
        assert!(!outside.path().join("index.html").exists());
    }

    #[test]
    fn realistic_contracts() {
        for shape in [
            format!("```html\n{HTML}\n```"),
            format!("Here it is\n```html index.html\n{HTML}\n```\nEnjoy!"),
            format!("## index.html\n```html\n{HTML}\n```"),
            format!("**index.html**\n```html\n{HTML}\n```"),
            format!("```html\n<!-- index.html -->\n{HTML}\n```"),
            format!("```html\n// index.html\n{HTML}\n```"),
            format!("--- FILE: index.html ---\n{HTML}"),
        ] {
            let files = parse(&shape).expect("accepted shape");
            assert_eq!(files[0].path, "index.html");
            assert!(files[0].content.contains(HTML));
        }
        for path_key in ["path", "filename", "name"] {
            for content_key in ["content", "code", "contents"] {
                let value = serde_json::json!({"files":[{path_key:"index.html",content_key:HTML}]});
                for shape in [
                    value.to_string(),
                    format!("prose\n```json\n{value}\n```\nafter"),
                    format!("prose {value} after"),
                ] {
                    assert_eq!(parse(&shape).expect("json")[0].path, "index.html");
                }
            }
        }
        let multi = format!("```html index.html\n{HTML}\n```\n```css style.css\nbody {{ color: red; }}\n```\n```js script.js\nconsole.log('timer');\n```");
        assert_eq!(parse(&multi).expect("multiple").len(), 3);
        assert_eq!(
            parse(&multi.replace(" style.css", "").replace(" script.js", ""))
                .expect("unambiguous defaults")
                .len(),
            3
        );
    }

    #[test]
    fn rejects_bad_contracts() {
        for shape in [
            String::new(),
            "garbage".repeat(30),
            "DSML".repeat(30),
            format!("```html\n{HTML}"),
            format!("```html\n{HTML}\n```\n```html\n{HTML}\n```"),
            r#"{"files":[{"path":"index.html"}],"notes":"no complete content here at all"}"#.into(),
            format!("--- FILE: index.html ---\n{}", " ".repeat(80)),
        ] {
            assert!(parse(&shape).is_err(), "{shape}");
        }
        for path in [
            "/tmp/index.html",
            "../index.html",
            "x/../index.html",
            "C:\\index.html",
            ".git/config",
            ".warsha/config",
            "x\\index.html",
        ] {
            assert!(
                parse(&serde_json::json!({"files":[{"path":path,"content":HTML}]}).to_string())
                    .is_err(),
                "{path}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escape_before_any_write() {
        let root = tempfile::tempdir().expect("root");
        let outside = tempfile::tempdir().expect("outside");
        std::os::unix::fs::symlink(outside.path(), root.path().join("escape")).expect("link");
        let files = vec![
            file("index.html", HTML).expect("file"),
            file("escape/evil.html", HTML).expect("file"),
        ];
        assert!(apply(root.path(), &files).is_err());
        assert!(!root.path().join("index.html").exists());
        assert!(!outside.path().join("evil.html").exists());
    }
}

pub(crate) fn rejection_excerpt(content: &str) -> String {
    crate::guardrails::mask_secrets(content)
        .chars()
        .take(8000)
        .collect()
}

#[cfg(test)]
#[test]
fn rejection_excerpt_is_bounded_and_masked() {
    let raw = format!("sk-{} {}", "a".repeat(48), "é".repeat(9000));
    let excerpt = rejection_excerpt(&raw);
    assert_eq!(excerpt.chars().count(), 8000);
    assert!(!excerpt.contains(&"a".repeat(48)));
}
