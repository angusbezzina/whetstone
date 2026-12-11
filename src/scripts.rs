//! Script enforcers: the scaffold `wh init --action wire` writes under
//! `whetstone/checks/`, and the contract it states. A script is how a team
//! (or its agent) checks what no lint code or AST query can express.

use std::path::Path;

use sha2::{Digest, Sha256};

/// The directory scripts live in, relative to the repository root.
pub const DIRECTORY: &str = "whetstone/checks";
pub const README: &str = "whetstone/checks/README.md";
pub const EXAMPLE: &str = "whetstone/checks/no-conflict-markers.sh";
/// The validator command of the starter rule that runs the example.
pub const EXAMPLE_COMMAND: &str = "sh whetstone/checks/no-conflict-markers.sh";

/// The contract, as the scaffold's README states it.
pub const README_TEXT: &str = r#"# Script enforcers

When no lint code or AST query can express a rule, write a script here and
point a validator rule at it. Whetstone runs it the same way for every agent
and person: at pre-commit, at pre-push, in CI, in a scan and in the probe
that runs before a rule is written.

## What the script is given

It runs from the repository root without a shell, with a cleared environment
(only `PATH`, `HOME`, `USER`, `TMPDIR`, `LANG`, the Rust, Node, Python, Java
and Go toolchain variables, `SSL_CERT_FILE`, `XDG_CACHE_HOME` and the
graphical session's `DISPLAY`, `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`,
`DBUS_SESSION_BUS_ADDRESS` and `XAUTHORITY` are kept, when the caller has
them) plus:

| Variable | Meaning |
| --- | --- |
| `WH_MODE` | `staged` (pre-commit), `base` (changed since `WH_BASE`: pre-push and CI), `changed` (working-tree changes), `sweep` (a scan of the whole repository for findings) or `all` (the whole repository: a plain `wh check` or a probe) |
| `WH_RULE` | the rule's id |
| `WH_PATHS` | a file listing the files in scope, one repository path per line, after the rule's `paths` and `exclude` filters; read only these |
| `WH_BASE` | the base revision in `base` mode, empty otherwise |
| `WH_EVIDENCE_DIR` | a directory kept with the run, for any extra evidence |

In `staged` mode a file on disk can differ from what is staged; read the
staged content with `git show ":$path"` when that matters.

A script that judges only a change needs no `WH_MODE` guard: give its rule
`"mode": "change"`, and only a check against a base runs it (a scan runs
it in `sweep` mode to count its flags, and files no finding).

## What the script reports

- Exit 0 passes. Exit 69 means the script could not reach a verdict (a tool,
  permission or service it needs is unavailable): the rule is unknown, which
  is never a pass, and no finding is read. Any other exit fails the rule.
- A line `path:line[:col] message` is a finding at that line.
- A line `path: message` is a finding about the whole file.
- Paths are relative to the repository root and must name a file that exists.
- Anything else is kept in the evidence log only. Standard output and
  standard error are both read.
- Limits: 900 seconds (300 in a probe) and 2 MiB of output (a run that
  exceeds it is unknown, never a pass). A scan keeps every finding; any
  other check lists the first 20 of each rule and says how many it left out.

## Adding one

1. Write `whetstone/checks/<name>.sh` (POSIX `sh` runs anywhere; any program
   on `PATH` or inside the repository works).
2. Preview the rule with a flag and a pass example. Every rule `wh change`
   writes is probed and its examples run first: for a script, each example's
   text is written at its path in a scratch directory and the script runs
   over it. `--preview` shows both and writes nothing:

   ```sh
   wh change --kind rule --record-id rule.<name> --content "<the rule>" \
     --rationale "<why>" --strength should --path 'src/**' \
     --validator "sh whetstone/checks/<name>.sh" \
     --flag-example '<a line it must flag>' --flag-path src/example.txt \
     --pass-example '<a line it must pass>' --pass-path src/example.txt \
     --preview --json
   ```

3. Read `data.loop`: the rule's proof, each example that does not hold and
   why, and what the script matches in the repository (`matched`,
   `samples`). Fix the script until both examples hold and it flags what it
   should and nothing else. (`wh change --template script` writes a script
   that flags lines matching a pattern, with its examples.)
4. Repeat the command without `--preview` to write the draft into
   `whetstone/rulebook.json`, then stop: a person accepts it with
   `wh change --accept` or in `wh dash`. `wh check --fixtures --rule
   rule.<name>` runs its examples again.

## Safety

Commands run without a shell: no pipes, redirection, `;` or `$( )` in the
command itself (chain steps with `&&`, or put the logic in the script). The
program must be on `PATH` or a script inside the repository; a path outside
it is refused. Scripts in this directory also run at pre-commit on the staged
files, so keep them fast.

`no-conflict-markers.sh` is a working example: it reads `WH_PATHS` and
reports any line that starts a merge conflict marker.
"#;

/// The example script: leftover merge conflict markers, found by line.
pub const EXAMPLE_TEXT: &str = r#"#!/bin/sh
# A Whetstone script enforcer (contract: whetstone/checks/README.md).
# Reports every line that starts a merge conflict marker in the files in
# scope, as `path:line message`, and fails when there is any.
set -u
found=0
while IFS= read -r path; do
  [ -f "$path" ] || continue
  lines=$(grep -nIE '^(<{7}|>{7})( |$)' "$path" | cut -d: -f1) || continue
  for line in $lines; do
    echo "$path:$line leftover merge conflict marker"
    found=1
  done
done < "$WH_PATHS"
exit $found
"#;

/// The sha256 of every text an earlier release wrote for each scaffold file,
/// so wiring can tell a copy no one edited from one a person changed. Add the
/// current text's digest here whenever that text changes.
const EARLIER: &[(&str, &[&str])] = &[
    (
        README,
        &[
            "e754aa97e1fd1ab4c583c2d39c52c60d10f894a144ea2142e39513c7c81ee599",
            "ec0d0b36c102c427ce8ac2dd681c961abaf4e32c983102193742a4cd41a22619",
            "e9545e6dafcb916261665770e753919b7a03df324cea98293d3e8bc525d985b6",
            "3bb7e65bddb08038d3a6784c92c444a0f5a6ae1802039601defa0db51aaa7f7c",
            "5ceccbb6f032dd5e3dd3e1f7b7477598a80dc33914c88c82cf5056111f2646ef",
            "0796990e621efa6f6baf9dcdd18b2600f6eaccc257048fcf212bac2623a51e06",
        ],
    ),
    (EXAMPLE, &[]),
];

/// What wiring does with each scaffold file: write a missing one, refresh one
/// that still holds a text an earlier release wrote, and leave one a person
/// edited, reporting that it is out of date.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Scaffold {
    pub missing: Vec<(&'static str, &'static str)>,
    pub refreshed: Vec<(&'static str, &'static str)>,
    pub edited: Vec<&'static str>,
}

impl Scaffold {
    /// Every file wiring writes, with its contents.
    pub fn writes(&self) -> impl Iterator<Item = &(&'static str, &'static str)> {
        self.missing.iter().chain(&self.refreshed)
    }
}

pub fn scaffold(root: &Path) -> Scaffold {
    let mut plan = Scaffold::default();
    for (path, text) in [(README, README_TEXT), (EXAMPLE, EXAMPLE_TEXT)] {
        let Ok(existing) = std::fs::read(root.join(path)) else {
            if !root.join(path).exists() {
                plan.missing.push((path, text));
            }
            continue;
        };
        if existing == text.as_bytes() {
            continue;
        }
        let digest = format!("{:x}", Sha256::digest(&existing));
        let earlier = EARLIER
            .iter()
            .find(|(earlier, _)| *earlier == path)
            .is_some_and(|(_, digests)| digests.contains(&digest.as_str()));
        if earlier {
            plan.refreshed.push((path, text));
        } else {
            plan.edited.push(path);
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_flags_markers_and_nothing_in_the_scaffold_itself() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path();
        std::fs::create_dir_all(root.join(DIRECTORY)).expect("dir");
        for (path, text) in scaffold(root).missing {
            std::fs::write(root.join(path), text).expect("write");
        }
        std::fs::write(
            root.join("merged.txt"),
            "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> topic\n",
        )
        .expect("merged");
        let list = root.join("paths");
        std::fs::write(&list, format!("{README}\n{EXAMPLE}\nmerged.txt\n")).expect("list");
        let output = std::process::Command::new("sh")
            .arg(EXAMPLE)
            .current_dir(root)
            .env("WH_PATHS", &list)
            .output()
            .expect("run example");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(1), "{stdout}");
        assert_eq!(
            stdout,
            "merged.txt:2 leftover merge conflict marker\nmerged.txt:6 leftover merge conflict marker\n"
        );
        assert_eq!(scaffold(root), Scaffold::default());
    }

    #[test]
    fn wiring_refreshes_an_earlier_text_and_leaves_an_edited_one() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path();
        std::fs::create_dir_all(root.join(DIRECTORY)).expect("dir");
        // The text releases wrote before a sweep was called a scan.
        let swept = README_TEXT
            .replace("in a scan and", "in a sweep and")
            .replace("(a scan of the whole", "(a sweep of the whole")
            .replace("(a scan runs", "(a sweep runs")
            .replace("A scan keeps", "A sweep keeps");
        assert!(
            EARLIER[0]
                .1
                .contains(&format!("{:x}", Sha256::digest(swept.as_bytes())).as_str()),
            "the text the release before scans wrote"
        );
        // The text releases wrote before examples, exit 69 and the graphical
        // session.
        let earlier = swept
            .replace(
                "2. Preview the rule with a flag and a pass example. Every rule `wh change`\n   writes is probed and its examples run first: for a script, each example's\n   text is written at its path in a scratch directory and the script runs\n   over it. `--preview` shows both and writes nothing:\n\n   ```sh\n   wh change --kind rule --record-id rule.<name> --content \"<the rule>\" \\\n     --rationale \"<why>\" --strength should --path 'src/**' \\\n     --validator \"sh whetstone/checks/<name>.sh\" \\\n     --flag-example '<a line it must flag>' --flag-path src/example.txt \\\n     --pass-example '<a line it must pass>' --pass-path src/example.txt \\\n     --preview --json\n   ```\n\n3. Read `data.loop`: the rule's proof, each example that does not hold and\n   why, and what the script matches in the repository (`matched`,\n   `samples`). Fix the script until both examples hold and it flags what it\n   should and nothing else. (`wh change --template script` writes a script\n   that flags lines matching a pattern, with its examples.)\n4. Repeat the command without `--preview` to write the draft into\n   `whetstone/rulebook.json`, then stop: a person accepts it with\n   `wh change --accept` or in `wh dash`. `wh check --fixtures --rule\n   rule.<name>` runs its examples again.\n\n",
                "2. Preview the rule: every rule `wh change` writes is probed first, and\n   `--preview` shows the probe without writing anything:\n\n   ```sh\n   wh change --kind rule --record-id rule.<name> --content \"<the rule>\" \\\n     --rationale \"<why>\" --preview --json \\\n     --definition '{\"type\":\"rule\",\"strength\":\"must\",\"enforcer\":{\"kind\":\"validator\",\"command\":\"sh whetstone/checks/<name>.sh\"},\"paths\":[\"src/**\"]}'\n   ```\n\n3. Read the probe's `matched` count and `samples` in `data.probes`. Fix the\n   script until it flags what it should and nothing else.\n4. Repeat the command without `--preview` to write the draft into\n   `whetstone/rulebook.json`, then stop: a person accepts it with\n   `wh change --accept` or in `wh dash`.\n\n",
            )
            .replace(
                "- Exit 0 passes. Exit 69 means the script could not reach a verdict (a tool,\n  permission or service it needs is unavailable): the rule is unknown, which\n  is never a pass, and no finding is read. Any other exit fails the rule.\n",
                "- Exit 0 passes. Any other exit fails the rule.\n",
            )
            .replace(
                "and Go toolchain variables, `SSL_CERT_FILE`, `XDG_CACHE_HOME` and the\ngraphical session's `DISPLAY`, `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`,\n`DBUS_SESSION_BUS_ADDRESS` and `XAUTHORITY` are kept, when the caller has\nthem) plus:",
                "and Go toolchain variables, `SSL_CERT_FILE` and `XDG_CACHE_HOME` are kept) plus:",
            );
        assert!(
            EARLIER[0]
                .1
                .contains(&format!("{:x}", Sha256::digest(earlier.as_bytes())).as_str()),
            "the fixture is a text an earlier release wrote"
        );
        std::fs::write(root.join(README), &earlier).expect("earlier");
        std::fs::write(root.join(EXAMPLE), "#!/bin/sh\n# ours now\nexit 0\n").expect("edited");
        assert_eq!(
            scaffold(root),
            Scaffold {
                missing: Vec::new(),
                refreshed: vec![(README, README_TEXT)],
                edited: vec![EXAMPLE],
            }
        );
        std::fs::write(root.join(README), README_TEXT).expect("current");
        std::fs::remove_file(root.join(EXAMPLE)).expect("remove");
        assert_eq!(
            scaffold(root),
            Scaffold {
                missing: vec![(EXAMPLE, EXAMPLE_TEXT)],
                ..Scaffold::default()
            }
        );
    }

    #[test]
    fn no_earlier_digest_is_the_current_text() {
        for (path, text) in [(README, README_TEXT), (EXAMPLE, EXAMPLE_TEXT)] {
            let current = format!("{:x}", Sha256::digest(text.as_bytes()));
            let (_, earlier) = EARLIER
                .iter()
                .find(|(earlier, _)| *earlier == path)
                .expect("listed");
            assert!(!earlier.contains(&current.as_str()), "{path}");
        }
    }
}
