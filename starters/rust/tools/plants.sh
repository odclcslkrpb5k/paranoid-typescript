# shellcheck shell=bash
# The planted bugs that tools/plants.txt names. prove-checks runs each one in a copy of the tree.
# shellcheck disable=SC2329 # prove-checks calls each function by its name

frame=crates/frame/src/lib.rs
main=crates/app/src/main.rs

plant_unreviewed_tool() { sed -i -E 's/^(ARG PARANOID_TOOLS_REV=).*/\10000000000000000000000000000000000000000/' Dockerfile; }
plant_inexact_pin() { sed -i 's/^proptest = { version = "=/proptest = { version = "/' Cargo.toml; }
plant_uninherited_dependency() { sed -i 's/^proptest.workspace = true/proptest = "=1.12.0"/' crates/frame/Cargo.toml; }
plant_short_git_commit() { sed -i 's|^proptest = .*|proptest = { git = "https://example.invalid/proptest", rev = "0123456" }|' Cargo.toml; }
plant_forgotten_crate() { sed -i '/^frame$/d' tools/panic-crates.txt; }
plant_member_without_lints() { sed -i '/^\[lints\]/,$d' crates/app/Cargo.toml; }
plant_hidden_character() { printf '// \342\200\256\n' >> "$main"; }
plant_unexplained_constant() { sed -i '/^\/\/\/ The longest message/,/^\/\/\/ say/d' "$frame"; }
plant_secret() { printf '// %s%s\n' AKIA ABCDEFGHIJKLMNOP >> "$main"; }
# shellcheck disable=SC2016 # the variable is for the planted script
plant_unquoted_variable() { sed -i 's|^copy=.*|copy=$PWD/.cache/deny; ls $copy|' tools/deny; }
plant_script_not_executable() { chmod -x tools/deny; }
plant_stale_plant() { sed -i 's/use std::fmt;\$/use std::absent;$/' tools/plants.sh; }
plant_unformatted() { sed -i 's/^use std::fmt;$/use   std::fmt;/' "$frame"; }
plant_unwrap() { sed -i 's/bytes.split_first_chunk().ok_or(Error::Short)?/bytes.split_first_chunk().unwrap()/' "$frame"; }
plant_unsafe_block() { printf '\npub fn planted() {\n    unsafe { std::hint::unreachable_unchecked() }\n}\n' >> "$frame"; }
plant_unchecked_sum() { sed -i 's/usize::from(u16::from_be_bytes(\*header));/usize::from(u16::from_be_bytes(*header)) + rest.len();/' "$frame"; }
plant_manifest_warning() { sed -i 's/^publish.workspace = true/&\nplanted = true/' crates/app/Cargo.toml; }
plant_refused_licence() { sed -i 's/^allow = \["MIT", /allow = [/' deny.toml; }
plant_dev_dependencies_unseen() { sed -i '/dev-dependencies\\\]/d' tools/deny; }
plant_debug_only() { printf '\n#[cfg(not(debug_assertions))]\ncompile_error!("planted: not in release");\n' >> "$frame"; }
# In the release build alone, which is the one panic-sites reads: the tests would catch it first.
plant_new_panic() { sed -i 's/^    let (text, rest) = rest.split_at_checked(len)/    #[cfg(not(debug_assertions))]\n    let _ = rest.split_at(len);\n&/' "$frame"; }
plant_limit_off_by_one() { sed -i 's/if len > MAX_LEN {/if len >= MAX_LEN {/' "$frame"; }
plant_trailing_bytes_lost() { sed -i 's/Ok((text, rest))/Ok((text, rest.get(1..).unwrap_or(rest)))/' "$frame"; }
plant_endless_loop() { sed -i 's/^    let mut bytes = len.to_be_bytes().to_vec();/    while std::hint::black_box(!text.is_empty()) {\n        std::hint::spin_loop();\n    }\n&/' "$frame"; }
plant_wrong_status() { sed -i 's/ExitCode::FAILURE/ExitCode::from(3)/' "$main"; }
plant_lost_test() { sed -i '/^fn text_that_is_not_utf8_is_refused/,/^}/d' crates/frame/tests/decode.rs; sed -i 'N;/^#\[test\]\n$/d;P;D' crates/frame/tests/decode.rs; }
