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
plant_unformatted() { sed -i 's/^use std::fmt;$/use   std::fmt;/' support/src/lib.rs; }
plant_unwrap_outside_tests() {
  sed -i 's/one_line(&run(from_root().arg("write-tree"))?)/one_line(\&run(from_root().arg("write-tree")).unwrap())/' \
    prove-checks/src/copy.rs
}
plant_unsafe_block() {
  printf '\npub fn planted() {\n    unsafe { std::hint::unreachable_unchecked() }\n}\n' \
    >> support/src/lib.rs
}
plant_stale_plant() { sed -i 's/use std::fmt;\$/use std::absent;$/' tools/plants.sh; }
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
plant_printed_reasons_accepted() { sed -i 's/runner.baseline(&selected)?/runner.baseline(\&[])?/' "$main"; }
plant_red_tree_accepted() { sed -i 's/if !run.passed() {/if !run.passed() \&\& run.step.is_empty() {/' "$main"; }
plant_unchanged_accepted() { sed -i 's/^        Ok(now != self.tree)/        Ok(!now.is_empty())/' "$copy"; }
plant_failed_plant_accepted() {
  sed -i 's/if output.status.success() {/if output.status.code().is_some() {/' prove-checks/src/plants.rs
}
plant_quick_step_ignored() { sed -i 's/return self.stopped_early(plant);/return self.stopped_early(plant).map(|_| None);/' "$main"; }
plant_quick_baseline_ignored() { sed -i '/fn quick_baseline/,/^    }/s/^        Ok(wrong)$/        Ok(wrong.split_off(wrong.len()))/' "$main"; }
plant_lost_place_accepted() { sed -i 's/if places != wanted /if places == 0 /' "$main"; }
plant_places_counted_nested() { sed -i 's/ && !self.nested {/ \&\& (!self.nested || wanted > 0) {/' "$main"; }
plant_uncounted_counted() { sed -i 's/":(exclude){files}"/":(exclude)none\/{files}"/' "$copy"; }
plant_quick_files_ignored() { sed -i 's/if touched.is_empty() {/if touched.len() > 99 {/' "$main"; }
plant_quick_all_files_given() { sed -i 's/quick.words(&touched)/quick.words(\&self.copy.staged(\&quick.files)?)/' "$main"; }
plant_quick_deleted_file_given() { sed -i 's/touched.retain(|path| .*/touched.retain(|path| path.starts_with("."));/' "$main"; }
plant_quick_no_files_accepted() { sed -i '/fn quick_baseline/,/^    }/s/^                continue;$/                wrong.pop();\n                continue;/' "$main"; }
plant_lost_name_accepted() { sed -i 's/wrong.extend(runner.lost_names()?);/wrong.extend(runner.lost_names()?.into_iter().skip(99));/' "$main"; }
plant_quick_run_stops() { sed -i 's/ && !options.applies_only {/ \&\& asked > 0 {/' "$main"; }
plant_full_run_goes_on() { sed -i 's/ && !options.applies_only {/ \&\& !options.applies_only \&\& nested {/' "$main"; }
plant_table_failures_forgotten() { sed -i 's/Ok(missed == 0 && wrong.is_empty())/Ok(missed == 0)/' "$main"; }
plant_names_checked_nested() { sed -i 's/^    if !nested {/    if !nested || asked > 0 {/' "$main"; }
plant_quick_steps_nested() { sed -i 's/quick_steps = &\[\];/quick_steps = \&table.quick_steps;/' "$main"; }
plant_unpaired_accepted() { sed -i 's/plants.mismatches(&table, &root)?;/plants.mismatches(\&table, \&root)?;\n    wrong.clear();/' "$main"; }

# --- how it runs the gate --------------------------------------------------------------------
plant_no_ceiling() {
  sed -i 's/if started.elapsed() >= ceiling {/if started.elapsed() >= ceiling.saturating_mul(20) {/' \
    "$gate"
}
# The gate itself still ends, so only what it had started is left.
plant_children_survive() { sed -i 's|KILL -- \\"-|KILL -- \\"|' "$gate"; }
plant_killed_gate_judged() {
  sed -i 's/if status.code().is_none() => /if status.code() == Some(0) => /' "$gate"
}
plant_ended_gate_called_failed() { sed -i 's/nothing planted, {how} (log/nothing planted, but failed at {how:.0} (log/' "$main"; }
plant_near_ceiling_unmentioned() { sed -i 's/(took.saturating_mul(5) > /(took.saturating_mul(4) > /' "$gate"; }
plant_shard_skips_one() { sed -i 's/k.checked_sub(1))/Some(k))/' "$main"; }
plant_old_log_kept() { sed -i 's/for extension in \["log", "step"\]/for extension in ["old", "step"]/' "$main"; }
plant_target_dir_inherited() { sed -i '/\.env("CARGO_TARGET_DIR"/d' "$gate"; }
plant_strand_ignored() { sed -i 's/^        planted == name || .*/        planted == name \&\& !self.plants.is_empty()/' prove-checks/src/table.rs; }
plant_lock_ignored() { sed -i 's/match lock.try_lock() {/match lock.try_lock_shared() {/' "$main"; }
plant_findings_exit_as_crash() { sed -i 's/ExitCode::from(1)/ExitCode::from(2)/' support/src/lib.rs; }

# --- the copy --------------------------------------------------------------------------------
plant_copy_not_restored() { sed -i 's/"read-tree", "--reset", "-u"/"read-tree", "--reset"/' "$copy"; }
plant_build_cache_cleaned() { sed -i 's/, "--exclude=.*"\]/]/' "$copy"; }
plant_ignored_file_kept() { sed -i 's/"-ffdqx"/"-ffdq"/' "$copy"; }
plant_hook_variables_kept() { sed -i 's/command.env_remove(name);/command.env_remove(name.to_lowercase());/' "$copy"; }
plant_submodule_accepted() { sed -i 's/b"160000 "/b"160001 "/' "$copy"; }

# --- what the panic inventory lists ----------------------------------------------------------
ir=panic-sites/src/ir.rs
sites=panic-sites/src/main.rs
plant_declared_never_unseen() { sed -i 's/.any(|word| groups.contains(word))/.all(|word| groups.contains(word))/' "$ir"; }
plant_small_functions_unseen() { sed -i 's/flag("-Cincremental=", &incremental)/flag("-Cmetadata=", \&incremental)/' "$sites"; }
plant_unmangled_unseen() { sed -i 's/!name.contains("::") || own/name.contains("no::") || own/' "$ir"; }
plant_invoke_unseen() { sed -i 's/\["call ", "invoke "\]/["call ", "callbr "]/' "$ir"; }
plant_pointer_argument_called() { sed -i "s/(!before.contains('%')).then_some(name)/(!before.is_empty()).then_some(name)/" "$ir"; }
plant_crate_name_prefix_accepted() { sed -i 's/any(|segment| segment == ident)/any(|segment| segment.starts_with(ident))/' "$ir"; }
plant_fresh_crate_not_rebuilt() { sed -i 's/Command::new("cargo").arg("clean").args(package)/Command::new("cargo").arg("--version")/' "$sites"; }
plant_gone_site_accepted() { sed -i 's/gone.is_empty() \&\& unreviewed/unreviewed/' "$sites"; }
plant_lost_note_accepted() { sed -i 's/if !orphans\.is_empty()/if orphans.len() > 9/' "$sites"; }
plant_note_not_written() { sed -i 's/notes\.get(line)\.into_iter()/notes.get("").into_iter()/' "$sites"; }
plant_first_note_joins_top() { sed -i "s/text\.push('\\\\n');/text.push_str(\"\");/" "$sites"; }
plant_unreviewed_line_accepted() { sed -i 's/marked.intersection(&found)/marked.difference(\&marked)/' "$sites"; }
plant_new_line_recorded_unmarked() { sed -i 's/if !before.contains(line)/if before.is_empty()/' "$sites"; }
plant_second_record_takes_mark_away() { sed -i 's/|| marked.contains(line) {/\&\& !marked.contains(line) {/' "$sites"; }
plant_std_code_unlisted() { sed -i 's/any(|ident| mentions(&function.name, ident));/any(|ident| home(\&function.name) == ident);/' "$ir"; }
plant_calls_not_followed() { sed -i 's/} else if reached.insert(call.callee) {/} else if !reached.insert(call.callee) {/' "$ir"; }
plant_outermost_function_named() { sed -i 's/frames.iter().position(|name| is_own(name, own))/frames.iter().rposition(|name| is_own(name, own))/' "$ir"; }
plant_reached_code_listed_twice() { sed -i 's/if listed \&\& !reached.contains(symbol) {/if listed \&\& !reached.contains("a b") {/' "$ir"; }
plant_through_left_out() { sed -i 's/format!(" (through {name})")/name.repeat(0)/' "$sites"; }
plant_compiled_allocation_unlisted() { sed -i 's/^    "<alloc::raw_vec::RawVec>::grow_one",$/    "<alloc::raw_vec::RawVec>::grow_two",/' "$ir"; }
plant_called_function_unnamed() { sed -i 's/add(entry, Some(through.clone()));/add(entry, Some(through.clone()).filter(String::is_empty));/' "$ir"; }
plant_invoke_location_unread() { sed -i 's/frames(second.unwrap_or(line), /frames(second.map_or(line, |_| line), /' "$ir"; }
plant_generic_arguments_kept() { sed -i 's/^        if depth == 0 {$/        if depth < 99 {/' "$ir"; }
plant_llvm_number_kept() { sed -i 's/number.bytes().all(|b| b.is_ascii_digit())/number.bytes().all(|b| b.is_ascii_uppercase())/' "$ir"; }
plant_exported_number_dropped() { sed -i 's/let mangled = name.starts_with("_R") ||/let mangled = !name.is_empty() ||/' "$ir"; }
plant_missing_debug_accepted() { sed -i 's/^    if debug.is_empty() {$/    if debug.contains_key("") {/' "$ir"; }
plant_except_ignored() { sed -i 's/!build.except.contains(&entry)/!build.except.contains(\&label)/' "$sites"; }
plant_unlisted_ignored() { sed -i 's/if !unlisted.contains(entry.as_str())/if !unlisted.contains(label.as_str())/' "$sites"; }
plant_features_dropped() { sed -i 's/build.args(\["--features", features\]);/build.args(["--jobs", features.get(..0).map_or("1", |_| "2")]);/' "$sites"; }
plant_empty_build_accepted() { sed -i 's/if !module.has(&ident) {/if module.has("a b") {/' "$sites"; }
plant_failed_build_accepted() { sed -i 's/    if status.success() {/    if status.code().is_some() {/' "$sites"; }

# --- the small checks ------------------------------------------------------------------------
checks=rust-checks/src
plant_uncommented_constant_accepted() { sed -i 's/if item.has_literal && !covered && !beside {/if item.has_literal \&\& !covered \&\& !beside \&\& run.is_none() {/' "$checks/constants.rs"; }
plant_planted_test_code_read() { sed -i 's/sources.retain(|(path, _)| !tests.contains(path));/sources.retain(|(path, _)| !tests.contains(\&path.join("x")));/' "$checks/main.rs"; }
plant_hidden_character_accepted() { sed -i 's/(0xfe00, 0xfe0f)/(0xfe00, 0xfe0e)/' "$checks/hidden.rs"; }
plant_latin_text_accepted() { sed -i 's/^\(    let Ok(text) = .* else {\) return vec!\[Finding::NotUtf8\] };/\1\n        return if bytes.is_empty() { vec![Finding::NotUtf8] } else { vec![] };\n    };/' "$checks/hidden.rs"; }
plant_nul_hides_a_file() { sed -i 's/^    let mut findings = Vec::new();$/&\n    if bytes.contains(\&0) {\n        return findings;\n    }/' "$checks/hidden.rs"; }
plant_every_nul_listed() { sed -i 's/replace(&mut nul_seen, true)/replace(\&mut nul_seen, false)/' "$checks/hidden.rs"; }
plant_control_character_accepted() { sed -i 's/c.is_control()$/c == char::MAX/' "$checks/hidden.rs"; }
plant_lone_return_accepted() { sed -i "s/chars.peek() != Some(&'.n')/chars.peek().is_none()/" "$checks/hidden.rs"; }
plant_new_files_unread() { sed -i 's/"--cached", "--others", "--exclude-standard"/"--cached", "--exclude-standard"/' "$checks/tree.rs"; }
plant_links_followed() { sed -i 's/fs::symlink_metadata(path)/fs::metadata(path)/' "$checks/tree.rs"; }
plant_any_workspace_key_accepted() { sed -i 's/(table == "lints" \&\& line/(!table.is_empty() \&\& line/' "$checks/manifests.rs"; }
plant_member_profile_accepted() { sed -i 's/if has_profile \&\& !is_root {/if has_profile \&\& is_root {/' "$checks/manifests.rs"; }
plant_strict_ignored() { sed -i 's/(is_strict || !is_prose/(is_strict \&\& !is_prose/' "$checks/constants.rs"; }
plant_named_binary_unread() { sed -i 's/ && hidden::is_binary(&bytes) {/ \&\& (hidden::is_binary(\&bytes) || !bytes.is_empty()) {/' "$checks/main.rs"; }
plant_nul_makes_binary() { sed -i 's/bytes.contains(&0) && str::from_utf8(bytes).is_err()/bytes.contains(\&0) || str::from_utf8(bytes).is_err()/' "$checks/hidden.rs"; }
plant_empty_binary_accepted() { sed -i 's/filter(|line| !line.is_empty()).map/filter(|line| line.is_empty()).map/' "$checks/floor.rs"; }
plant_floor_not_enforced() { sed -i 's/Ok(floor) if count < floor =>/Ok(floor) if count == 0 \&\& floor > 0 =>/' "$checks/floor.rs"; }
plant_unfloored_binary_accepted() { sed -i 's/counts.keys().chain(floors.keys())/floors.keys().chain(floors.keys())/' "$checks/floor.rs"; }
plant_stale_floor_accepted() { sed -i 's/Ok(floor) if count > floor =>/Ok(floor) if floor > 9 =>/' "$checks/floor.rs"; }
plant_empty_test_list_accepted() { sed -i 's/if count == 0 {/if count == usize::MAX {/' "$checks/main.rs"; }
plant_short_pin_accepted() { sed -i 's/\[40, 64\].contains(&word.len()) \&\& //' "$checks/reviews.rs"; }
plant_empty_review_accepted() { sed -i 's/is_some_and(|said| !said.is_empty())/is_some_and(|said| said.len() < 99)/' "$checks/reviews.rs"; }
plant_absent_pin_accepted() { sed -i 's/if pins.is_empty() {/if pins.len() > 9 {/' "$checks/main.rs"; }
