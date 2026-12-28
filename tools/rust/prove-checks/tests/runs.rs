//! Runs the real program on small projects, each a git repository with a gate of a few lines.

// A module of tests, so that clippy.toml's exemptions reach its helpers too.
#[cfg(test)]
mod runs {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::time::{Duration, Instant};

    /// Fails at "first" when a.txt says bad and at "second" when b.txt does.
    const GATE: &str = r#"#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
printf '== first\n'
printf 'PASS [ 0.1s] checks_a\nreading a.txt\n'
if grep -q bad a.txt; then printf 'a is wrong\n'; exit 1; fi
printf '== second\n'
if grep -q bad b.txt; then printf 'b is wrong\n' >&2; exit 1; fi
printf '== all checks passed\n'
"#;

    struct Project(PathBuf);

    impl Project {
        fn new(name: &str, table: &str, plants: &str) -> Self {
            let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
            if dir.exists() {
                fs::remove_dir_all(&dir).unwrap();
            }
            fs::create_dir_all(dir.join("tools")).unwrap();
            let project = Self(dir);
            project.write("a.txt", "good\n");
            project.write("b.txt", "good\n");
            project.write(".gitignore", ".cache/\n");
            project.write("tools/plants.txt", table);
            project.write("tools/plants.sh", plants);
            project.gate(GATE);
            project.git(&["init", "--quiet"]);
            project.git(&["add", "--all"]);
            project
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.0.join(name), text).unwrap();
        }

        fn gate(&self, text: &str) {
            self.write("check", text);
            fs::set_permissions(self.0.join("check"), fs::Permissions::from_mode(0o755)).unwrap();
        }

        fn git(&self, args: &[&str]) {
            assert!(
                Command::new("git").current_dir(&self.0).args(args).status().unwrap().success()
            );
        }

        fn command(&self, args: &[&str]) -> Command {
            let mut command = Command::new(env!("CARGO_BIN_EXE_prove-checks"));
            command.current_dir(&self.0).args(args).env_remove("PROVE_CHECKS_PLANTED");
            command
        }

        fn run(&self, args: &[&str]) -> (Option<i32>, String) {
            said(&self.command(args).output().unwrap())
        }

        fn copy(&self, name: &str) -> PathBuf {
            self.0.join(".cache/plants/full/tree").join(name)
        }
    }

    fn said(output: &Output) -> (Option<i32>, String) {
        let text = [&output.stdout[..], &output.stderr[..]].concat();
        (output.status.code(), String::from_utf8(text).unwrap())
    }

    /// Asserts the exit status and that every one of `texts` was printed.
    #[track_caller]
    fn expect((code, text): &(Option<i32>, String), wanted: i32, texts: &[&str]) {
        assert_eq!(*code, Some(wanted), "{text}");
        for wanted in texts {
            assert!(text.contains(wanted), "no {wanted:?} in: {text}");
        }
    }

    const TWO: &str = "a|first|a is wrong\nb|second|b is wrong\n";
    const TWO_SH: &str = "plant_a() { echo bad > a.txt; }\nplant_b() { echo bad > b.txt; }\n";

    #[test]
    fn caught_plants_pass_and_the_tree_is_untouched() {
        let project = Project::new("caught", TWO, TWO_SH);
        let result = project.run(&[]);
        expect(&result, 0, &["ok    a ", "ok    b ", "finished: 2 of 2 plants were caught"]);
        assert_eq!(fs::read_to_string(project.0.join("a.txt")).unwrap(), "good\n");
        assert_eq!(fs::read_to_string(project.copy("a.txt")).unwrap(), "good\n");
    }

    #[test]
    fn a_gate_that_passes_the_bug_fails_the_run() {
        let project = Project::new("missed", "c|first|c is", "plant_c() { echo bad > c.txt; }\n");
        expect(&project.run(&[]), 1, &["FAIL  c ", "the gate passed", "0 of 1 plants"]);
    }

    #[test]
    fn the_wrong_step_or_the_wrong_reason_is_not_a_catch() {
        let table = "a|second|a is wrong\nb|second|b was odd\n";
        let result = Project::new("wrong", table, TWO_SH).run(&[]);
        expect(&result, 1, &["failed at \"first\", wanted \"second\"", "no line there matches"]);
        expect(&result, 1, &["\n      b is wrong", "0 of 2"]);
    }

    #[test]
    fn a_reason_met_only_by_an_earlier_step_or_a_passing_test_is_not_a_catch() {
        let table = "a|first|checks_a\nb|second|reading a\n";
        let result = Project::new("earlier", table, TWO_SH).run(&[]);
        expect(
            &result,
            1,
            &["matches /checks_a/", "matches /reading a/", "0 of 2 plants were caught"],
        );
    }

    #[test]
    fn a_reason_any_failure_meets_is_refused() {
        for reason in ["", ".", "x?", "error", "FAILED", "panicked at", "test run failed"] {
            let project =
                Project::new("vacuous", &format!("a|first|{reason}\nb|second|b is"), TWO_SH);
            let result = project.run(&["--applies-only"]);
            expect(&result, 1, &["would match any failure", "2 of 2 plants still apply, and 1 "]);
        }
        expect(&Project::new("vacuous", "a|first|(", TWO_SH).run(&[]), 2, &["grep"]);
    }

    #[test]
    fn a_reason_the_passing_gate_prints_is_refused() {
        let gate = GATE.replace("PASS [ 0.1s] checks_a", "checking a");
        let project = Project::new("printed", "a|first|checking a\nb|third|b is\n", TWO_SH);
        project.gate(&gate);
        let result = project.run(&[]);
        expect(
            &result,
            1,
            &["matches when nothing is planted: \"checking a\"", "no step \"third\""],
        );

        let table = "passing: ^checking\na|first|checking a|a is\n";
        let project = Project::new("printed", table, "plant_a() { echo bad > a.txt; }");
        project.gate(&gate);
        expect(&project.run(&[]), 0, &["1 of 1"]);
    }

    #[test]
    fn a_tree_whose_own_gate_fails_proves_nothing() {
        let project = Project::new("red", TWO, TWO_SH);
        project.write("b.txt", "bad\n");
        let result = project.run(&["a"]);
        expect(&result, 1, &["must pass with nothing planted", "\"second\"", "b is wrong"]);
        assert!(!result.1.contains("ok "), "{}", result.1);
        // Mended, it is judged afresh.
        project.write("b.txt", "fine\n");
        expect(&project.run(&["a"]), 0, &["it passes", "1 of 1"]);
        // And once it has passed, the same tree is not run again.
        let again = project.run(&["b"]);
        expect(&again, 0, &["1 of 1"]);
        assert!(!again.1.contains("it passes"), "{}", again.1);
    }

    #[test]
    fn a_plant_that_changes_nothing_or_fails_is_reported() {
        let plants = "plant_a() { sed -i s/absent/bad/ a.txt; }\n\
                      plant_b() { false; echo bad > b.txt; }\n";
        let project = Project::new("stale", TWO, plants);
        for args in [&["--applies-only"][..], &[]] {
            let result = project.run(args);
            expect(&result, 1, &["changed nothing", "the plant itself failed (exit status: 1)"]);
        }
    }

    #[test]
    fn a_plant_that_a_quick_step_stops_is_reported_without_a_gate() {
        let table = "quick-step: first > ./quick\nplaces: b > 2\n\
                     a|first|a is wrong\nb|second|b is wrong\n";
        let plants = "plant_a() { echo bad > a.txt; }\n\
                      plant_b() { echo bad > a.txt; echo bad > b.txt; }\n";
        let project = Project::new("quick", table, plants);
        project.write("quick", "#!/bin/sh\necho looked at a.txt\n! grep bad a.txt\n");
        fs::set_permissions(project.0.join("quick"), fs::Permissions::from_mode(0o755)).unwrap();
        project.git(&["add", "--all"]);
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["FAIL  b ", "fails at \"first\", wanted \"second\"", "looked at"]);
        expect(&result, 1, &["1 of 2 plants still apply"]);
        assert!(!result.1.contains("FAIL  a "), "a is for that step: {}", result.1);

        // The gate of a planted copy leaves them out.
        let planted =
            project.command(&["--applies-only"]).env("PROVE_CHECKS_PLANTED", "a").output().unwrap();
        expect(&said(&planted), 0, &["1 of 1 plants still apply"]);

        // One that fails with nothing planted says nothing about any plant.
        project.write("a.txt", "bad\n");
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["\"first\" must pass with nothing planted", "no plant was run"]);
    }

    #[test]
    fn a_quick_step_is_given_the_files_a_plant_changed() {
        let quick = "quick-step: other > ?.txt > ./quick {changed} end\n";
        let table = format!("{quick}places: a > 2\n{TWO}");
        let plants = "plant_a() { echo bad > a.txt; rm c.txt; }\nplant_b() { rm b.txt; }\n";
        let project = Project::new("changed", &table, plants);
        project.write("c.txt", "good\n");
        // Passes only when it is given all three, as it is with nothing planted.
        project.write("quick", "#!/bin/sh\necho \"given: $*\"\n[ $# = 4 ]\n");
        fs::set_permissions(project.0.join("quick"), fs::Permissions::from_mode(0o755)).unwrap();
        project.git(&["add", "--all"]);
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["FAIL  a ", "given: ./a.txt end\n", "1 of 2 plants still apply"]);
        assert!(!result.1.contains("FAIL  b "), "b leaves no file to look at: {}", result.1);

        project.write("tools/plants.txt", &table.replace("?.txt", "?.text"));
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["nothing matches ?.text", "no plant was run"]);
    }

    #[test]
    fn a_plant_that_loses_one_of_its_places_is_reported() {
        let plants = "plant_a() { sed -i 's/^x$/bad/' a.txt; }\n\
                      plant_b() { echo bad > b.txt; chmod +x a.txt; }\n";
        let project = Project::new("places", TWO, plants);
        project.write("a.txt", "x\n1\nx\n");
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["changed 2 place(s), wanted 1", "`places: a > 2`"]);
        expect(&result, 1, &["`places: b > 2`"]);

        project.write("tools/plants.txt", &format!("places: a > 2\nplaces: b > 2\n{TWO}"));
        expect(&project.run(&["--applies-only"]), 0, &["2 of 2 plants still apply"]);
        project.write("a.txt", "x\n1\nreworded\n");
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["FAIL  a ", "changed 1 place(s), wanted 2"]);

        // In a planted copy the plant in place may have added to what another matches.
        let planted =
            project.command(&["--applies-only"]).env("PROVE_CHECKS_PLANTED", "b").output().unwrap();
        expect(&said(&planted), 0, &["1 of 1 plants still apply"]);
    }

    #[test]
    fn places_in_files_a_tool_writes_are_not_counted() {
        let table = format!("uncounted: made.lock seeds/*\nplaces: b > 0\n{TWO}");
        let plants = "plant_a() { echo bad > a.txt; sed -i 's/^x$/y/' made.lock; }\n\
                      plant_b() { rm seeds/*; }\n";
        let project = Project::new("uncounted", &table, plants);
        project.write("made.lock", "x\n1\nx\n");
        fs::create_dir(project.0.join("seeds")).unwrap();
        for seed in ["seeds/1", "seeds/2", "seeds/3"] {
            project.write(seed, "s");
        }
        project.git(&["add", "--all"]);
        expect(&project.run(&["--applies-only"]), 0, &["2 of 2 plants still apply"]);
        project.write("tools/plants.txt", &format!("places: a > 0\n{table}"));
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["changed 1 place(s), wanted 0", "0 is only for a plant that"]);
        project.write("tools/plants.txt", &table);

        // The hand-made edit is lost, and the file the tool writes still changes.
        project.write("a.txt", "bad\n");
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["FAIL  a ", "changed 0 place(s), wanted 1"]);
    }

    #[test]
    fn a_quick_step_passes_over_a_plant_that_changes_none_of_its_files() {
        let plants = "plant_a() { echo bad > a.txt; }\nplant_b() { echo bad > b.txt; }\n";
        let table = |files: &str| format!("quick-step: third > {files}./quick\n{TWO}");
        let project = Project::new("quick_files", &table("b.* > "), plants);
        // Fails on any plant, so that a plant it was tried on shows.
        project.write("quick", "#!/bin/sh\n! grep bad a.txt b.txt\n");
        fs::set_permissions(project.0.join("quick"), fs::Permissions::from_mode(0o755)).unwrap();
        project.git(&["add", "--all"]);
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["FAIL  b ", "fails at \"third\"", "1 of 2 plants still apply"]);
        assert!(!result.1.contains("FAIL  a "), "a changes none of them: {}", result.1);
        project.write("tools/plants.txt", &table(""));
        expect(&project.run(&["--applies-only"]), 1, &["FAIL  a ", "0 of 2 plants"]);
    }

    #[test]
    fn a_reason_that_names_a_lost_test_is_refused() {
        let table = "named-in: first > *.rs\n\
                     a|first|TIMEOUT .*an_old_name\nb|second|b is wrong_here\n";
        let project = Project::new("names", table, TWO_SH);
        project.write("t.rs", "fn an_old_name() {}\n");
        project.git(&["add", "--all"]);
        expect(&project.run(&["--applies-only"]), 0, &["2 of 2 plants still apply"]);
        project.write("t.rs", "fn a_new_name() {}\n");
        let lost = "a: its reason names an_old_name, which is nowhere in *.rs";
        expect(&project.run(&[]), 1, &[lost, "no plant was run"]);
        // The quick run shows everything there is to mend.
        expect(&project.run(&["--applies-only"]), 1, &[lost, "2 of 2 plants still apply, and 1 "]);
        project.write("b.txt", "bad\n");
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &[lost, "FAIL  b ", "changed nothing", "1 of 2 plants still apply"]);
        let planted =
            project.command(&["--applies-only"]).env("PROVE_CHECKS_PLANTED", "b").output().unwrap();
        expect(&said(&planted), 0, &["1 of 1 plants still apply"]);
    }

    #[test]
    fn plants_and_functions_must_pair_up() {
        let project = Project::new("pairs", "a|first|a is\nc|first|c is\n", TWO_SH);
        let result = project.run(&["--applies-only"]);
        expect(&result, 1, &["no function plant_c", "b: planted by no line"]);
        project.write("tools/plants.sh", "plant_a() {\n");
        expect(&project.run(&[]), 2, &["tools/plants.sh does not load"]);
    }

    #[test]
    fn a_gate_that_hangs_is_ended_with_everything_it_started() {
        let table = format!("ceiling-seconds: 2\n{TWO}");
        let plants = "plant_a() { echo hang > a.txt; }\nplant_b() { echo bad > b.txt; }\n";
        let project = Project::new("hang", &table, plants);
        let marker = project.0.join("survived");
        project.gate(&GATE.replace(
            "== first\\n'\n",
            &format!(
                "== first\\n'\nif grep -q hang a.txt; then \
                 (sleep 5; touch {}) & sleep 60; fi\n",
                marker.display()
            ),
        ));
        let started = Instant::now();
        let result = project.run(&[]);
        expect(
            &result,
            1,
            &["inconclusive: the gate ran past its ceiling, still in \"first\"", "ok    b "],
        );
        assert!(started.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_secs(6).saturating_sub(started.elapsed()));
        assert!(!marker.exists(), "a process the gate started outlived it");
    }

    #[test]
    fn an_unplanted_gate_that_is_ended_is_not_called_a_failure() {
        for (name, ceiling, ending, wanted) in [
            ("slow", 1, "sleep 60", "still in \"first\" after 1 s (ceiling-seconds)"),
            ("shot", 60, "kill -KILL $$", "the gate was killed in \"first\" (signal: 9"),
        ] {
            let project = Project::new(name, &format!("ceiling-seconds: {ceiling}\n{TWO}"), TWO_SH);
            project.gate(&GATE.replace("== first\\n'\n", &format!("== first\\n'\n{ending}\n")));
            let result = project.run(&[]);
            expect(
                &result,
                1,
                &["with nothing planted, inconclusive: ", wanted, "no plant was run"],
            );
            assert!(!result.1.contains("failed at"), "{}", result.1);
        }
    }

    #[test]
    fn a_gate_close_to_its_ceiling_is_mentioned() {
        // Two seconds for a busy machine to start the gate in; the planted run does not wait.
        let project = Project::new("close", &format!("ceiling-seconds: 10\n{TWO}"), TWO_SH);
        project.gate(&GATE.replace(
            "== first\\n'\n",
            "== first\\n'\nif [ -z \"${PROVE_CHECKS_PLANTED:-}\" ]; then sleep 8.1; fi\n",
        ));
        let result = project.run(&["a"]);
        expect(&result, 0, &["it passes", "close to its ceiling of 10 s", "1 of 1"]);
    }

    #[test]
    fn a_killed_gate_is_inconclusive() {
        let table = "a|first|a is wrong\n";
        let project = Project::new("killed", table, "plant_a() { echo bad > a.txt; }");
        project.gate(&GATE.replace("exit 1", "kill -KILL $$"));
        expect(
            &project.run(&[]),
            1,
            &["inconclusive: the gate was killed in \"first\" (signal: 9"],
        );
    }

    #[test]
    fn shards_cover_every_plant_once() {
        let project = Project::new("shards", TWO, TWO_SH);
        let first = project.run(&["--shard", "1/2"]);
        expect(&first, 0, &["ok    a ", "1 of 1"]);
        let second = project.run(&["--shard", "2/2"]);
        expect(&second, 0, &["ok    b ", "1 of 1"]);
        expect(&project.run(&["--shard", "3/3"]), 2, &["no plants to run"]);
    }

    #[test]
    fn what_was_asked_wrongly_is_no_verdict() {
        let project = Project::new("usage", TWO, TWO_SH);
        for shard in ["0/2", "3/2", "1", "a/b", ""] {
            expect(&project.run(&["--shard", shard]), 2, &["bad shard"]);
        }
        expect(&project.run(&["zz"]), 2, &["unknown plant: zz"]);
        expect(&project.run(&["--fast"]), 2, &["no such option: --fast"]);
        fs::remove_file(project.0.join("tools/plants.txt")).unwrap();
        expect(&project.run(&[]), 2, &["tools/plants.txt"]);
    }

    #[test]
    fn a_run_that_cannot_finish_leaves_no_old_log() {
        let project = Project::new("logs", TWO, TWO_SH);
        expect(&project.run(&[]), 0, &[]);
        let log = project.0.join(".cache/plants/full/a.log");
        assert!(log.exists());
        project.write("tools/plants.sh", "exit 3");
        expect(&project.run(&[]), 2, &[]);
        assert!(!log.exists());
    }

    #[test]
    fn modes_links_edits_and_deletions_reach_the_copy_and_return_to_it() {
        let table = "places: a > 5\na|first|a is wrong\n";
        let plants = "plant_a() { echo bad > a.txt; rm link; chmod -x run.sh; mkdir -p new/deep; \
                      echo > new/deep/f; echo ignored > .gitignore; \
                      echo > ignored; }";
        let project = Project::new("files", table, plants);
        project.write(".gitignore", ".cache/\nignored\n");
        project.write("run.sh", "");
        fs::set_permissions(project.0.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        symlink("a.txt", project.0.join("link")).unwrap();
        project.write("gone.txt", "");
        project.git(&["add", "--all"]);
        fs::remove_file(project.0.join("gone.txt")).unwrap();
        project.write("untracked.txt", "");
        project.write("b.txt", "edited\n");
        expect(&project.run(&[]), 0, &["1 of 1"]);
        assert_eq!(fs::read_link(project.copy("link")).unwrap(), Path::new("a.txt"));
        let mode = fs::metadata(project.copy("run.sh")).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111);
        assert_eq!(fs::read_to_string(project.copy("b.txt")).unwrap(), "edited\n");
        assert_eq!(fs::read_to_string(project.copy(".gitignore")).unwrap(), ".cache/\nignored\n");
        for absent in ["gone.txt", "untracked.txt", "new", "ignored"] {
            assert!(!project.copy(absent).exists(), "{absent}");
        }
    }

    #[test]
    fn an_unchanged_file_keeps_its_time_and_the_build_cache_stays() {
        let project = Project::new("cache", TWO, TWO_SH);
        // The gate leaves a build product, and a plant must find the one before it still there.
        let build = "== first\\n'\n[[ \"$CARGO_TARGET_DIR\" == \"$PWD/.cache/target\" ]]\n\
                     mkdir -p .cache/target; echo x >> .cache/target/built\n";
        project.gate(&GATE.replace("== first\\n'\n", build));
        expect(&project.run(&["a"]), 0, &[]);
        let time = |name| fs::metadata(project.copy(name)).unwrap().modified().unwrap();
        let before = time("b.txt");
        std::thread::sleep(Duration::from_millis(20));
        let inherited = said(
            &project.command(&["a"]).env("CARGO_TARGET_DIR", "/nonexistent").output().unwrap(),
        );
        expect(&inherited, 0, &[]);
        assert_eq!(time("b.txt"), before);
        // Once unplanted, and once for each plant.
        assert_eq!(fs::read_to_string(project.copy(".cache/target/built")).unwrap(), "x\nx\nx\n");
    }

    #[test]
    fn the_gates_own_step_passes_over_the_plant_in_place_and_what_it_strands() {
        let table = "strand: a > c\na|first|a is wrong\nc|second|c is\n";
        let plants =
            "plant_a() { sed -i s/good/bad/ a.txt; }\nplant_c() { sed -i s/good/odd/ a.txt; }";
        let project = Project::new("strand", table, plants);
        let runner = env!("CARGO_BIN_EXE_prove-checks");
        project.gate(&GATE.replace(
            "== first\\n'\n",
            &format!("== applies\\n'\n{runner} --applies-only\nprintf '== first\\n'\n"),
        ));
        expect(&project.run(&["a"]), 0, &["1 of 1"]);

        let planted = |name| {
            said(
                &project
                    .command(&["--applies-only"])
                    .env("PROVE_CHECKS_PLANTED", name)
                    .output()
                    .unwrap(),
            )
        };
        // Both are passed over, which is no reason for the gate to fail.
        expect(&planted("a"), 0, &["0 of 0 plants still apply"]);
        expect(&planted("c"), 0, &["1 of 1 plants still apply"]);
    }

    #[test]
    fn a_git_location_inherited_from_a_hook_is_not_used() {
        let project = Project::new("hook", TWO, TWO_SH);
        let index = project.0.join(".git/index");
        let before = fs::read(&index).unwrap();
        let output = project
            .command(&[])
            .env("GIT_DIR", project.0.join(".git"))
            .env("GIT_INDEX_FILE", &index)
            .output()
            .unwrap();
        expect(&said(&output), 0, &["2 of 2"]);
        assert_eq!(fs::read(&index).unwrap(), before);
    }

    #[test]
    fn two_runs_do_not_share_a_copy() {
        let project = Project::new("lock", TWO, TWO_SH);
        project.gate(&GATE.replace("== first\\n'\n", "== first\\n'\nsleep 3\n"));
        let mut first = project.command(&["a"]).spawn().unwrap();
        let log = project.0.join(".cache/plants/full/unplanted.log");
        while !log.exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        expect(&project.run(&["b"]), 2, &["another run"]);
        expect(&project.run(&["--applies-only"]), 0, &["2 of 2 plants still apply"]);
        assert!(first.wait().unwrap().success());
    }

    #[test]
    fn a_submodule_is_refused() {
        let project = Project::new("submodule", TWO, TWO_SH);
        let id = "1111111111111111111111111111111111111111";
        project.git(&["update-index", "--add", "--cacheinfo", &format!("160000,{id},sub")]);
        expect(&project.run(&[]), 2, &["sub is a submodule"]);
    }
}
