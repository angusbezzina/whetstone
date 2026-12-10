//! The text of a rule's `whetstone/checks/` script, as the Script page shows
//! it: read once when the page opens (and again after an edit or a reload),
//! never on every frame, and bounded so a huge file cannot stall a frame.

use std::io::Read;
use std::path::{Component, Path};

/// Lines shown at most; the rest are counted, not kept.
pub const MAX_LINES: usize = 2_000;
/// Bytes read at most; the rest are counted, not kept.
pub const MAX_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptFile {
    /// The repository-relative path, as the projection names it.
    pub path: String,
    /// The lines read, with tabs as four spaces and other control
    /// characters dropped; empty when `problem` says why.
    pub lines: Vec<String>,
    /// Lines in the file past those in `lines`.
    pub more_lines: usize,
    /// Why there is nothing to show: a missing, unreadable or non-UTF-8
    /// file, or a path that would leave the repository.
    pub problem: Option<String>,
}

impl ScriptFile {
    /// Every line in the file, shown or not.
    pub fn total_lines(&self) -> usize {
        self.lines.len() + self.more_lines
    }
}

/// Read `rel` under `project_dir` for display.
pub fn read(project_dir: &Path, rel: &str) -> ScriptFile {
    let refused = |problem: String| ScriptFile {
        path: rel.to_string(),
        lines: Vec::new(),
        more_lines: 0,
        problem: Some(problem),
    };
    let relative = Path::new(rel);
    if relative.is_absolute()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return refused(format!("{rel} is outside the repository; it is not shown."));
    }
    let full = project_dir.join(relative);
    // A symlink may still point out of the repository.
    if let (Ok(resolved), Ok(root)) = (full.canonicalize(), project_dir.canonicalize()) {
        if !resolved.starts_with(&root) {
            return refused(format!("{rel} is outside the repository; it is not shown."));
        }
    }
    let mut file = match std::fs::File::open(&full) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return refused(format!("{rel} does not exist."));
        }
        Err(error) => return refused(format!("{rel} could not be read: {error}")),
    };
    let mut head = Vec::new();
    if let Err(error) = (&mut file).take(MAX_BYTES as u64).read_to_end(&mut head) {
        return refused(format!("{rel} could not be read: {error}"));
    }
    let mut rest_newlines = 0usize;
    let mut rest_bytes = 0usize;
    let mut last_rest_byte = None;
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                rest_bytes += count;
                rest_newlines += chunk[..count].iter().filter(|b| **b == b'\n').count();
                last_rest_byte = Some(chunk[count - 1]);
            }
            Err(error) => return refused(format!("{rel} could not be read: {error}")),
        }
    }
    let text = match std::str::from_utf8(&head) {
        Ok(text) => text,
        // The byte cap may split the last character; keep what is whole.
        Err(error) if rest_bytes > 0 && error.error_len().is_none() => {
            std::str::from_utf8(&head[..error.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return refused(format!("{rel} is not UTF-8 text; it is not shown.")),
    };

    let mut lines: Vec<String> = text.lines().map(display_line).collect();
    // A line cut by the byte cap continues past it: count it once.
    let cut_mid_line = rest_bytes > 0 && !text.ends_with('\n');
    let mut more_lines = rest_newlines;
    if rest_bytes > 0 && last_rest_byte != Some(b'\n') {
        more_lines += 1;
    }
    if cut_mid_line {
        more_lines = more_lines.saturating_sub(1);
    }
    if lines.len() > MAX_LINES {
        more_lines += lines.len() - MAX_LINES;
        lines.truncate(MAX_LINES);
    }
    ScriptFile {
        path: rel.to_string(),
        lines,
        more_lines,
        problem: None,
    }
}

/// A line as the terminal can draw it: a tab is four spaces and no other
/// control character reaches the screen.
fn display_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for character in line.chars() {
        if character == '\t' {
            out.push_str("    ");
        } else if !character.is_control() {
            out.push(character);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lines_and_refuses_paths_outside_the_repository() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path();
        std::fs::create_dir_all(root.join("whetstone/checks")).expect("dir");
        std::fs::write(
            root.join("whetstone/checks/a.sh"),
            "#!/bin/sh\n\techo \u{1b}[1mhi\nexit 0\n",
        )
        .expect("write");
        let file = read(root, "whetstone/checks/a.sh");
        assert_eq!(file.problem, None);
        assert_eq!(file.lines, vec!["#!/bin/sh", "    echo [1mhi", "exit 0"]);
        assert_eq!(file.total_lines(), 3);

        assert!(read(root, "../etc/passwd").problem.is_some());
        assert!(read(root, "/etc/passwd").problem.is_some());
        assert!(read(root, "whetstone/checks/missing.sh")
            .problem
            .is_some_and(|p| p.contains("does not exist")));

        std::fs::write(root.join("whetstone/checks/bin.sh"), [0xff, 0xfe, 0x00]).expect("write");
        assert!(read(root, "whetstone/checks/bin.sh")
            .problem
            .is_some_and(|p| p.contains("not UTF-8")));
    }

    #[test]
    fn caps_lines_and_bytes_and_counts_the_rest() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path();
        let many: String = (0..2_500).map(|n| format!("echo {n}\n")).collect();
        std::fs::write(root.join("many.sh"), &many).expect("write");
        let file = read(root, "many.sh");
        assert_eq!(file.lines.len(), MAX_LINES);
        assert_eq!(file.more_lines, 500);

        let long_line = "x".repeat(100);
        let big: String = (0..5_000).map(|_| format!("{long_line}\n")).collect();
        std::fs::write(root.join("big.sh"), &big).expect("write");
        let file = read(root, "big.sh");
        assert_eq!(file.total_lines(), 5_000);
        assert!(file.lines.len() <= MAX_LINES);
    }
}
