# shellcheck shell=bash
# The planted bugs that tools/plants.txt names. prove-checks runs each one in a copy of this
# directory.
# shellcheck disable=SC2329 # prove-checks calls each function by its name

# --- the gate's own steps --------------------------------------------------------------------
plant_unquoted_variable() {
  # shellcheck disable=SC2016 # the variable is for the planted script
  sed -i 's|^exec .*|target=$1; ls $target|' tools/prove-checks
}
plant_script_not_executable() { chmod -x tools/prove-checks; }
plant_unformatted() { sed -i 's/^use std::io;$/use   std::io;/' prove-checks/src/stop.rs; }
plant_unwrap_outside_tests() {
  sed -i 's/one_line(&run(from_root().arg("write-tree"))?)/one_line(\&run(from_root().arg("write-tree")).unwrap())/' \
    prove-checks/src/copy.rs
}
plant_unsafe_block() {
  printf '\npub(crate) fn planted() {\n    unsafe { std::hint::unreachable_unchecked() }\n}\n' \
    >> prove-checks/src/stop.rs
}
plant_stale_plant() { sed -i 's/use std::io;\$/use std::absent;$/' tools/plants.sh; }
plant_lockfile_drift() { sed -i 's/^version = "0.1.0"/version = "0.1.1"/' prove-checks/Cargo.toml; }

# --- what the runner accepts as a catch ------------------------------------------------------
gate=prove-checks/src/gate.rs
main=prove-checks/src/main.rs
copy=prove-checks/src/copy.rs
plant_passing_gate_accepted() {
  sed -i 's/return Ok(Some("the gate passed".into()));/return Ok(None);/' "$gate"
}
plant_any_step_accepted() { sed -i 's/if self.step != plant.step {/if self.step.is_empty() {/' "$gate"; }
plant_any_reason_accepted() {
  sed -i 's/if grep::first_match(&plant.reason, &self.output)?.is_none() {/if grep::first_match("", \&self.output)?.is_none() {/' \
    "$gate"
}
plant_whole_log_searched() { sed -i 's/^            body = rest;/            body = log;/' "$gate"; }
plant_passing_tests_searched() { sed -i 's/(PASS|FLAKY|/(FLAKY|/' "$gate"; }
plant_vacuous_reasons_accepted() {
  sed -i 's/^    sample.push_str(BOILERPLATE);/    sample.truncate(BOILERPLATE.len().min(1));/' "$gate"
}
plant_printed_reasons_accepted() {
  sed -i 's/^        let wrong = runner.baseline(&selected)?;/        let wrong = runner.baseline(\&[])?;/' \
    "$main"
}
plant_red_tree_accepted() { sed -i 's/if !run.passed() {/if !run.passed() \&\& run.step.is_empty() {/' "$main"; }
plant_unchanged_accepted() { sed -i 's/^        Ok(now != self.tree)/        Ok(!now.is_empty())/' "$copy"; }
plant_failed_plant_accepted() {
  sed -i 's/if output.status.success() {/if output.status.code().is_some() {/' prove-checks/src/plants.rs
}
plant_unpaired_accepted() { sed -i 's/^    if !wrong.is_empty() {/    if wrong.len() > 9 {/' "$main"; }

# --- how it runs the gate --------------------------------------------------------------------
plant_no_ceiling() {
  sed -i 's/if started.elapsed() >= ceiling {/if started.elapsed() >= ceiling.saturating_mul(20) {/' \
    "$gate"
}
# The gate itself still ends, so only what it had started is left.
plant_children_survive() { sed -i 's|KILL -- \\"-|KILL -- \\"|' "$gate"; }
plant_killed_gate_judged() {
  sed -i 's/if status.code().is_none() {/if status.code() == Some(0) {/' "$gate"
}
plant_shard_skips_one() { sed -i 's/k.checked_sub(1))/Some(k))/' "$main"; }
plant_old_log_kept() { sed -i 's/for extension in \["log", "step"\]/for extension in ["old", "step"]/' "$main"; }
plant_target_dir_inherited() { sed -i '/\.env("CARGO_TARGET_DIR"/d' "$gate"; }
plant_strand_ignored() { sed -i 's/^        planted == name || .*/        planted == name \&\& !self.plants.is_empty()/' prove-checks/src/table.rs; }
plant_lock_ignored() { sed -i 's/match lock.try_lock() {/match lock.try_lock_shared() {/' "$main"; }
plant_findings_exit_as_crash() { sed -i 's/ExitCode::from(1)/ExitCode::from(2)/' "$main"; }

# --- the copy --------------------------------------------------------------------------------
plant_copy_not_restored() { sed -i 's/"read-tree", "--reset", "-u"/"read-tree", "--reset"/' "$copy"; }
plant_build_cache_cleaned() { sed -i 's/"-ffdq"/"-ffdqx"/' "$copy"; }
plant_hook_variables_kept() { sed -i 's/command.env_remove(name);/command.env_remove(name.to_lowercase());/' "$copy"; }
plant_submodule_accepted() { sed -i 's/b"160000 "/b"160001 "/' "$copy"; }
