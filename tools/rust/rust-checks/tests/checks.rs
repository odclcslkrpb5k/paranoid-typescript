//! Runs the real program on small projects, with the real git and cargo.

// A module of tests, so that clippy.toml's exemptions reach its helpers too.
#[cfg(test)]
mod checks {
    use std::env;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    struct Project(PathBuf);

    impl Project {
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("checks").join(name);
            if dir.exists() {
                fs::remove_dir_all(&dir).unwrap();
            }
            fs::create_dir_all(&dir).unwrap();
            let project = Self(dir);
            let mut init = Command::new("git");
            init.args(["init", "--quiet"]).current_dir(&project.0);
            assert!(init.status().unwrap().success());
            for (file, text) in files {
                project.write(file, text);
            }
            project
        }

        fn write(&self, name: &str, text: impl AsRef<[u8]>) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        fn run(&self, args: &[&str], status: i32) -> String {
            let mut command = Command::new(env!("CARGO_BIN_EXE_rust-checks"));
            // `bin` is where a test puts a stand-in for a program.
            let path = format!("{}:{}", self.0.join("bin").display(), env::var("PATH").unwrap());
            let Output { status: ended, stdout, stderr } =
                command.args(args).env("PATH", path).current_dir(&self.0).output().unwrap();
            let text = String::from_utf8(stdout).unwrap() + &String::from_utf8(stderr).unwrap();
            assert_eq!(ended.code(), Some(status), "{text}");
            text
        }
    }

    #[test]
    fn constants_reads_the_products_code_alone() {
        let project = Project::new(
            "constants",
            &[
                ("src/lib.rs", "#[cfg(test)]\nmod helpers;\nmod real;\nconst A: u8 = 5;\n"),
                ("src/helpers.rs", "const B: u8 = 5;"),
                ("src/real.rs", "#[cfg(test)]\nmod inner;"),
                ("src/real/inner/mod.rs", "const C: u8 = 5;"),
                ("src/whole.rs", "#![cfg(test)]\nconst D: u8 = 5;"),
                ("tests/it.rs", "const E: u8 = 5;"),
                ("generated/table.rs", "const F: u8 = 5;"),
                ("target/out.rs", "const G: u8 = 5;"),
                (".gitignore", "target"),
            ],
        );
        let text = project.run(&["constants"], 1);
        let lines: Vec<&str> =
            text.lines().map(|line| line.split(" has ").next().unwrap()).collect();
        assert_eq!(lines, ["generated/table.rs:1: F", "src/lib.rs:4: A"]);
        assert!(!project.run(&["constants", ":!generated"], 1).contains("table.rs"));
        project.run(&["constants", "src/nothing"], 2);
        project.write("src/lib.rs", "// Why five.\nconst A: u8 = 5;\n");
        let text = project.run(&["constants", ":!generated", ":!src/helpers.rs"], 0);
        assert!(text.contains("constants finished: 2 files read"), "{text}");
        project.write("src/lib.rs", "const PROSE: &str = \"three whole words\";\n");
        project.run(&["constants", "src/lib.rs"], 0);
        assert!(project.run(&["constants", "--strict", "src/lib.rs"], 1).contains("PROSE"));
    }

    #[test]
    fn hidden_characters_are_found_in_any_text_file() {
        let project = Project::new("hidden", &[("dev", "a\nb\u{202e}c\n"), ("ok", "\\u{202e}")]);
        project.write("image", b"\xff\0");
        project.write("latin", b"\xe9");
        symlink("dev", project.0.join("link")).unwrap();
        let text = project.run(&["hidden-chars"], 1);
        let all = "dev:2: a literal U+202E; write it as an escape\n\
                   image: not UTF-8, so it cannot be judged\n\
                   latin: not UTF-8, so it cannot be judged\n";
        assert_eq!(text, all);
        project.run(&["hidden-chars", "ok", "image", ":!image"], 0);
        assert!(project.run(&["hidden-chars", "ok"], 0).contains("hidden-chars finished: 1 files"));
        project.run(&["hidden-chars", "none"], 2);
    }

    #[test]
    fn a_file_named_as_binary_is_passed_over_only_if_it_is() {
        let project = Project::new("binary", &[("ok", "ok"), ("a/text.png", "\0\u{202e}")]);
        project.write("a/image.png", b"\x89PNG\0");
        project.write("a/latin.png", b"\xe9");
        project.write("font", b"\xff\0");
        let both = ["hidden-chars", "--binary", "*.png", "--binary", "font"];
        let all = "a/latin.png: not UTF-8, so it cannot be judged\n\
                   a/text.png:1: a literal U+0000; write it as an escape\n\
                   a/text.png:1: a literal U+202E; write it as an escape\n";
        assert_eq!(project.run(&both, 1), all);
        let text = project.run(&[&both[..], &["ok", "font", "a/image.png"]].concat(), 0);
        assert!(text.contains("hidden-chars finished: 1 files read"), "{text}");
        assert!(project.run(&both[..3], 1).contains("font: not UTF-8"));
        project.run(&["hidden-chars", "--binary", "font", "font"], 2);
        assert!(project.run(&["hidden-chars", "--binary"], 2).contains("needs a pathspec"));
    }

    #[test]
    fn a_member_that_does_not_inherit_the_lints_is_found() {
        let member = "[package]\nname = \"a\"\nedition = \"2024\"\n";
        let project = Project::new(
            "lints",
            &[
                (
                    "Cargo.toml",
                    "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n[workspace.lints]\n",
                ),
                ("crates/a/Cargo.toml", member),
                ("crates/a/src/lib.rs", ""),
                ("crates/b/Cargo.toml", "[package]\nname = \"b\"\n[lints]\nworkspace = true\n"),
                ("crates/b/src/lib.rs", ""),
            ],
        );
        let text = project.run(&["workspace-lints"], 1);
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(
            text.contains("crates/a/Cargo.toml: has no \"[lints] workspace = true\""),
            "{text}"
        );
        project.write("crates/a/Cargo.toml", format!("{member}lints.workspace = true\n"));
        project.run(&["workspace-lints"], 1);
        project.write("crates/a/Cargo.toml", format!("lints.workspace = true\n{member}"));
        assert!(project.run(&["workspace-lints"], 0).contains("finished: 2 members"));
        project.write("Cargo.toml", "[workspace");
        project.run(&["workspace-lints"], 2);
    }

    #[test]
    fn a_test_binary_below_its_floor_is_found() {
        let project = Project::new(
            "floor",
            &[("full", "a tests::one\na tests::two\n"), ("binaries-only", "a\n")],
        );
        // Prints what nextest would, once it has seen that it was asked as nextest is.
        project.write(
            "bin/cargo",
            "#!/bin/sh\n\
             asked='nextest list --locked --message-format oneline --list-type'\n\
             [ \"$*\" = \"$asked $7 -p a\" ] && cat \"$7\"\n",
        );
        let cargo = project.0.join("bin/cargo");
        fs::set_permissions(cargo, PermissionsExt::from_mode(0o755)).unwrap();
        let check = ["test-floor", "-p", "a"];
        assert!(project.run(&check, 2).contains("tools/test-floor.txt"));
        project.write("tools/test-floor.txt", "# why\na 3\n");
        assert!(project.run(&check, 1).contains("a has 2 tests and a floor of 3"));
        project.run(&["test-floor", "--record", "-p", "a"], 0);
        let floor = fs::read_to_string(project.0.join("tools/test-floor.txt")).unwrap();
        assert_eq!(floor, "# why\na 2\n");
        assert!(project.run(&check, 0).contains("test-floor finished: 2 tests"));
        project.write("binaries-only", "a\na::none\n");
        assert!(project.run(&check, 1).contains("a::none has 0 tests and no floor"));
        project.write("tools/test-floor.txt", "a 2\na::none 0\n");
        project.run(&check, 0);
        project.write("full", "");
        assert!(project.run(&check, 2).contains("listed no test"));
        assert!(project.run(&["test-floor"], 2).contains("failed"));
    }

    #[test]
    fn a_moved_pin_needs_a_review_of_its_own() {
        const OLD: &str = "0123456789abcdef0123456789abcdef01234567";
        const NEW: &str = "76543210fedcba9876543210fedcba9876543210";
        let review = format!("## {OLD}\n\nFrom: none\nRan: every plant\nFound: nothing\n");
        let project = Project::new(
            "reviews",
            &[("Dockerfile", &format!("ARG REV={OLD}\n")), ("docs/tool-reviews.md", &review)],
        );
        let check = ["tool-reviews", "Dockerfile", "REV="];
        assert!(project.run(&check, 0).contains("tool-reviews finished: 1 pins"));
        project.write("Dockerfile", format!("ARG REV={NEW}\n"));
        assert!(project.run(&check, 1).contains(&format!("has no \"## {NEW}\"")));
        project.write("Dockerfile", "ARG REV=main\n");
        assert!(project.run(&check, 1).contains("\"REV=main\" is not a full commit hash"));
        project.run(&["tool-reviews", "Dockerfile", "COMMIT="], 2);
        assert!(project.run(&["tool-reviews", "Dockerfile"], 2).contains("usage: rust-checks"));
    }
}
