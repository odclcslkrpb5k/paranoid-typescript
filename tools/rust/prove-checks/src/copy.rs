//! The copy of the tree the plants go into: a git repository of its own under `.cache/plants`.
//!
//! git does the copying and the restoring, so modes, links and deletions need no code here, and a
//! file that did not change keeps its time: the gate rebuilds only what a plant touched.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use support::{Stop, remove_file};

/// Variables that point git at another repository. A hook sets some of them, and a runner started
/// from one would otherwise plant its bugs in the real tree's index.
const GIT_LOCATION: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_PREFIX",
];

/// A command that inherits nothing tying it to the tree outside the copy.
pub(crate) fn command(program: impl AsRef<OsStr>, dir: &Path) -> Command {
    let mut command = Command::new(program);
    command.current_dir(dir).stdin(Stdio::null());
    for name in GIT_LOCATION {
        command.env_remove(name);
    }
    command
}

fn run(command: &mut Command) -> Result<Vec<u8>, Stop> {
    let output =
        command.output().map_err(|error| Stop::new(format!("could not run git: {error}")))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let message = String::from_utf8_lossy(&output.stderr);
    Err(Stop::new(format!("{command:?}: {}: {}", output.status, message.trim())))
}

#[derive(Debug)]
pub(crate) struct Copy {
    dir: PathBuf,
    /// The git tree holding the real tree's tracked files as they were when the run began.
    tree: String,
}

impl Copy {
    /// Records the tracked files of `root` as they are now, uncommitted edits included, in the
    /// repository at `dir`, which is made if it is not there.
    pub(crate) fn record(root: &Path, dir: PathBuf) -> Result<Self, Stop> {
        let git_dir = dir.join(".git");
        if !git_dir.exists() {
            fs::create_dir_all(&dir).map_err(Stop::io("making", &dir))?;
            run(command("git", &dir).args(["init", "--quiet", "--initial-branch=plants"]))?;
        }
        // Our own lock is held, so these are leavings of a run that was killed.
        for stale in ["index.lock", "tree-index", "tree-index.lock"] {
            remove_file(&git_dir.join(stale))?;
        }
        // The copy's build cache is never part of the tree, whatever a plant does to .gitignore.
        let exclude = git_dir.join("info/exclude");
        fs::create_dir_all(git_dir.join("info")).map_err(Stop::io("making", &git_dir))?;
        fs::write(&exclude, "/.cache/\n").map_err(Stop::io("writing", &exclude))?;

        let mut paths = Vec::new();
        for path in tracked(root)? {
            match fs::symlink_metadata(root.join(OsStr::from_bytes(&path))) {
                Ok(_) => {
                    paths.extend_from_slice(&path);
                    paths.push(0);
                }
                // Deleted but not yet committed: the copy lacks it too.
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => {
                    let path = String::from_utf8_lossy(&path).into_owned();
                    return Err(Stop::io("reading", Path::new(&path))(error));
                }
            }
        }
        let index = git_dir.join("tree-index");
        let from_root = || {
            let mut git = command("git", root);
            git.arg("--git-dir").arg(&git_dir).arg("--work-tree").arg(root);
            git.env("GIT_INDEX_FILE", &index);
            git
        };
        let mut add = from_root();
        add.args(["update-index", "--add", "-z", "--stdin"]).stdin(Stdio::piped());
        let failed = |error| Stop::new(format!("could not record the tree: {error}"));
        let mut child = add.spawn().map_err(failed)?;
        let fed = child.stdin.take().map(|mut stdin| stdin.write_all(&paths));
        // Its exit first: when git stops early, its own message says why and the pipe's does not.
        if !child.wait().map_err(failed)?.success() {
            return Err(Stop::new("git update-index could not record the tree (above)"));
        }
        fed.transpose().map_err(failed)?;
        let tree = one_line(&run(from_root().arg("write-tree"))?);
        remove_file(&index)?;
        Ok(Self { dir, tree })
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn tree(&self) -> &str {
        &self.tree
    }

    /// Puts back every file as recorded, all staged. Only `.cache`, the build cache, stays: a file
    /// that a plant made goes even where git ignores it, or the next plant would run with it.
    pub(crate) fn restore(&self) -> Result<(), Stop> {
        run(command("git", &self.dir).args(["clean", "-ffdqx", "--exclude=/.cache/"]))?;
        run(command("git", &self.dir).args(["read-tree", "--reset", "-u", &self.tree]))?;
        Ok(())
    }

    /// Stages whatever changed, and says whether anything did.
    pub(crate) fn changed(&self) -> Result<bool, Stop> {
        run(command("git", &self.dir).args(["add", "--all"]))?;
        let now = one_line(&run(command("git", &self.dir).arg("write-tree"))?);
        Ok(now != self.tree)
    }

    /// How many separate places the staged change touches: runs of changed lines, and one for a
    /// file that changed with no line to show, such as its mode. Files that `uncounted` (git
    /// pathspecs) selects are left out.
    pub(crate) fn places(&self, uncounted: &[String]) -> Result<usize, Stop> {
        let diff = run(command("git", &self.dir)
            // Each option that shapes the output is given, so that no one's settings move the count.
            .args(["diff", "--cached", "--unified=0", "--inter-hunk-context=0", "--no-renames"])
            .args(["--no-color", "--no-ext-diff", "--no-textconv", "--diff-algorithm=myers"])
            .args([&self.tree, "--", "."])
            .args(uncounted.iter().map(|files| format!(":(exclude){files}"))))?;
        let (mut places, mut in_file) = (0_usize, 0_usize);
        for line in diff.split(|&byte| byte == b'\n') {
            // A line of a file's own starts with `+`, `-` or a space, so these are git's.
            if line.starts_with(b"diff --git ") {
                places = places.saturating_add(1);
                in_file = 0;
            } else if line.starts_with(b"@@ ") {
                in_file = in_file.saturating_add(1);
                if in_file > 1 {
                    places = places.saturating_add(1);
                }
            }
        }
        Ok(places)
    }

    /// The files that `files` (git pathspecs) selects and the staged change touches, deleted ones
    /// included.
    pub(crate) fn touched(&self, files: &[String]) -> Result<Vec<PathBuf>, Stop> {
        let names = run(command("git", &self.dir)
            .args(["diff", "--cached", "--name-only", "-z", "--no-renames", &self.tree, "--"])
            .args(files))?;
        Ok(paths(&names))
    }

    /// Every staged file that `files` (git pathspecs) selects.
    pub(crate) fn staged(&self, files: &[String]) -> Result<Vec<PathBuf>, Stop> {
        Ok(paths(&run(command("git", &self.dir).args(["ls-files", "-z", "--"]).args(files))?))
    }

    /// Whether a recorded file that `files` (git pathspecs) selects holds `word`.
    pub(crate) fn holds(&self, word: &str, files: &[String]) -> Result<bool, Stop> {
        let mut git = command("git", &self.dir);
        git.args(["grep", "--quiet", "--text", "--fixed-strings", "-e", word, &self.tree, "--"]);
        let output = git
            .args(files)
            .output()
            .map_err(|error| Stop::new(format!("could not run git: {error}")))?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(Stop::new(format!(
                "git grep {word}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))),
        }
    }
}

/// The paths in a listing of git's that ends each with a NUL. The `./` keeps a name that starts
/// with a dash from being read as an option.
fn paths(listing: &[u8]) -> Vec<PathBuf> {
    listing
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| Path::new(".").join(OsStr::from_bytes(path)))
        .collect()
}

/// The paths git tracks at or below `root`, relative to it.
fn tracked(root: &Path) -> Result<BTreeSet<Vec<u8>>, Stop> {
    let listing = run(command("git", root).args(["ls-files", "--stage", "-z"]))?;
    let mut paths = BTreeSet::new();
    for entry in listing.split(|&byte| byte == 0).filter(|entry| !entry.is_empty()) {
        let mut parts = entry.splitn(2, |&byte| byte == b'\t');
        let (Some(info), Some(path)) = (parts.next(), parts.next()) else {
            return Err(Stop::new("git ls-files printed an entry with no path"));
        };
        // 160000 is git's mode for a submodule, whose files this listing does not hold.
        if info.starts_with(b"160000 ") {
            let path = String::from_utf8_lossy(path);
            return Err(Stop::new(format!("{path} is a submodule, which the copy would lack")));
        }
        paths.insert(path.to_vec());
    }
    if paths.is_empty() {
        return Err(Stop::new("git tracks no files here"));
    }
    Ok(paths)
}

fn one_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_owned()
}
