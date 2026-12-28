//! Proves that a gate's controls still bite (TS-5, CP-3): plants one bug per control in a copy of
//! the tree and requires the gate to fail, at that control's step, for that control's reason.
//! README.md says how a project uses it.

mod copy;
mod gate;
mod grep;
mod plants;
mod table;

use std::env;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use copy::Copy;
use plants::Plants;
use support::{Stop, remove_file, say};
use table::{Plant, QuickStep, Table};

const USAGE: &str = "\
usage: prove-checks [--applies-only] [--shard K/N] [plant...]
  Run it where tools/plants.txt and tools/plants.sh are. With no plant named, every one runs.
  --applies-only  only check that each plant still changes the code (seconds, for the gate),
                  and passes the table's quick steps
  --shard K/N     run every Nth plant, starting with the Kth
exit status: 0 every plant was caught, 1 one was not, 2 the run could not finish";

/// Everything the runner writes is in here, which the project's .gitignore must cover.
const WORK: &str = ".cache/plants";

#[derive(Debug, Default)]
struct Options {
    applies_only: bool,
    /// (K, N), with 1 <= K <= N
    shard: Option<(usize, usize)>,
    names: Vec<String>,
}

impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self, Stop> {
        let mut options = Self::default();
        let mut args = args;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--applies-only" => options.applies_only = true,
                "--shard" => {
                    let value = args.next().unwrap_or_default();
                    let shard = value
                        .split_once('/')
                        .and_then(|(k, n)| Some((k.parse().ok()?, n.parse().ok()?)))
                        .filter(|&(k, n)| 1 <= k && k <= n);
                    if shard.is_none() {
                        return Err(Stop::new(format!("bad shard: \"{value}\"\n{USAGE}")));
                    }
                    options.shard = shard;
                }
                flag if flag.starts_with('-') => {
                    return Err(Stop::new(format!("no such option: {flag}\n{USAGE}")));
                }
                name => options.names.push(name.to_owned()),
            }
        }
        Ok(options)
    }

    fn select<'t>(&self, table: &'t Table) -> Result<Vec<&'t Plant>, Stop> {
        for name in &self.names {
            if !table.plants.iter().any(|plant| plant.name == *name) {
                return Err(Stop::new(format!("unknown plant: {name}")));
            }
        }
        // Counted over the whole table, so that shards 1/N to N/N together miss nothing.
        let in_shard =
            |index: usize| self.shard.is_none_or(|(k, n)| index.checked_rem(n) == k.checked_sub(1));
        let named = |plant: &Plant| self.names.is_empty() || self.names.contains(&plant.name);
        Ok(table
            .plants
            .iter()
            .enumerate()
            .filter(|&(index, plant)| in_shard(index) && named(plant))
            .map(|(_, plant)| plant)
            .collect())
    }
}

/// Everything one run holds.
struct Runner<'t> {
    table: &'t Table,
    plants: Plants,
    copy: Copy,
    work: PathBuf,
    applies_only: bool,
    /// Tried on each planted tree when no gate is run.
    quick_steps: &'t [QuickStep],
    /// The gate of a planted copy started this run.
    nested: bool,
}

impl Runner<'_> {
    /// Runs the gate on the copy with nothing planted, unless it has passed on this very tree.
    /// Returns what is wrong with it, or with a reason it already meets.
    fn baseline(&self, selected: &[&Plant]) -> Result<Vec<String>, Stop> {
        let log = self.work.join("unplanted.log");
        let stamp = self.work.join("unplanted.tree");
        let key = format!("{} {}\n", self.copy.tree(), self.table.gate.join(" "));
        let known = fs::read_to_string(&stamp).is_ok_and(|stamped| stamped == key);
        if !known || !log.exists() {
            remove_file(&stamp)?;
            say("running the gate with nothing planted")?;
            let started = Instant::now();
            let run = gate::run(self.table, self.copy.dir(), None, &log)?;
            let took = started.elapsed();
            if !run.passed() {
                let how =
                    run.inconclusive().unwrap_or_else(|| format!("but failed at \"{}\"", run.step));
                let mut wrong = vec![format!(
                    "the gate must pass with nothing planted, {how} (log: {})",
                    log.display()
                )];
                wrong.extend(run.excerpt()?.into_iter().map(|line| format!("  {line}")));
                return Ok(wrong);
            }
            fs::write(&stamp, key).map_err(Stop::io("writing", &stamp))?;
            say(&format!("ok    it passes ({} s)", took.as_secs()))?;
            if let Some(warning) = gate::near_ceiling(took, self.table.ceiling) {
                say(&format!("note  {warning}"))?;
            }
        }
        gate::refuse_passing_reasons(self.table, selected, &log, &self.work.join("sample"))
    }

    /// The reasons that name what the project no longer has, such as a test since renamed: each
    /// word with an underscore must be in the files the table gives for that step.
    fn lost_names(&self) -> Result<Vec<String>, Stop> {
        let mut wrong = Vec::new();
        for named in &self.table.named_in {
            for plant in self.table.plants.iter().filter(|plant| plant.step == named.step) {
                let words = plant.reason.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
                for word in words.filter(|word| word.trim_matches('_').contains('_')) {
                    if !self.copy.holds(word, &named.files)? {
                        wrong.push(format!(
                            "{}: its reason names {word}, which is nowhere in {}",
                            plant.name,
                            named.files.join(" ")
                        ));
                    }
                }
            }
        }
        Ok(wrong)
    }

    /// Tries the quick steps on the tree with nothing planted. Returns those that fail there.
    fn quick_baseline(&self) -> Result<Vec<String>, Stop> {
        let mut wrong = Vec::new();
        for quick in self.quick_steps {
            let Some(words) = quick.words(&self.copy.staged(&quick.files)?) else {
                wrong.push(format!(
                    "the quick step \"{}\" has no file to look at: nothing matches {}",
                    quick.step,
                    quick.files.join(" ")
                ));
                continue;
            };
            if let Some(printed) = gate::try_quick_step(&words, self.copy.dir())? {
                wrong.push(format!(
                    "the quick step \"{}\" must pass with nothing planted\n      {printed}",
                    quick.step
                ));
            }
        }
        Ok(wrong)
    }

    /// Why the planted tree would stop at a quick step instead of the plant's own, if it would.
    fn stopped_early(&self, plant: &Plant) -> Result<Option<String>, Stop> {
        for quick in self.quick_steps.iter().filter(|quick| quick.step != plant.step) {
            let mut touched = self.copy.touched(&quick.files)?;
            if touched.is_empty() {
                continue;
            }
            // A file the plant deleted can be the reason to look, and cannot be looked at.
            touched.retain(|path| self.copy.dir().join(path).symlink_metadata().is_ok());
            let Some(words) = quick.words(&touched) else { continue };
            if let Some(printed) = gate::try_quick_step(&words, self.copy.dir())? {
                return Ok(Some(format!(
                    "fails at \"{}\", wanted \"{}\"\n      {printed}",
                    quick.step, plant.step
                )));
            }
        }
        Ok(None)
    }

    /// Plants one bug. Returns why its control is not proved, or nothing if it is.
    fn prove(&self, plant: &Plant) -> Result<Option<String>, Stop> {
        self.copy.restore()?;
        if let Some(message) = self.plants.plant(&plant.name, self.copy.dir())? {
            return Ok(Some(message));
        }
        if !self.copy.changed()? {
            let message = "the plant changed nothing: its pattern no longer matches the code";
            return Ok(Some(message.to_owned()));
        }
        // Another plant already in place may add to what this one matches.
        let (places, wanted) =
            (self.copy.places(&self.table.uncounted)?, self.table.places(&plant.name));
        if places != wanted && !self.nested {
            let zero = if wanted == 0 {
                " (0 is only for a plant that changes nothing but files named in `uncounted:`)"
            } else {
                ""
            };
            return Ok(Some(format!(
                "the plant changed {places} place(s), wanted {wanted}: a pattern of it matches \
                 more or less than it did, or tools/plants.txt needs `places: {} > {places}`{zero}",
                plant.name
            )));
        }
        if self.applies_only {
            return self.stopped_early(plant);
        }
        let log = self.work.join(format!("{}.log", plant.name));
        let run = gate::run(self.table, self.copy.dir(), Some(&plant.name), &log)?;
        let Some(objection) = run.objection(plant)? else {
            return Ok(None);
        };
        let mut lines = vec![format!("{objection} (log: {})", log.display())];
        lines.extend(run.excerpt()?);
        Ok(Some(lines.join("\n      ")))
    }
}

/// Runs what was asked. Returns whether every plant was caught.
fn run(options: &Options) -> Result<bool, Stop> {
    let root = env::current_dir().map_err(Stop::io("finding", Path::new(".")))?;
    let read = |name: &str| {
        let path = root.join(name);
        fs::read_to_string(&path).map_err(Stop::io("reading", &path))
    };
    let table = Table::parse(&read("tools/plants.txt")?)?;
    let script = read("tools/plants.sh")?;
    let mut selected = options.select(&table)?;

    // The two modes keep separate copies, so a gate's --applies-only step can run while a full run
    // is under way. Two runs of one mode would plant over each other.
    let work = root.join(WORK).join(if options.applies_only { "applies" } else { "full" });
    fs::create_dir_all(&work).map_err(Stop::io("making", &work))?;
    let lock_path = work.join("lock");
    let lock = File::create(&lock_path).map_err(Stop::io("creating", &lock_path))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err(Stop::new("another run is using .cache/plants"));
        }
        Err(TryLockError::Error(error)) => return Err(Stop::io("locking", &lock_path)(error)),
    }
    // Before anything can stop this run: a log left from the last one would read as its result.
    for plant in &selected {
        for extension in ["log", "step"] {
            remove_file(&work.join(&plant.name).with_extension(extension))?;
        }
    }

    // The gate of a planted copy runs this too, on a tree where that plant cannot apply again.
    // Nor are the quick steps tried there: the unplanted tree's gate has, and every plant of a full
    // run would pay for every other.
    let asked = selected.len();
    let mut quick_steps: &[QuickStep] = &table.quick_steps;
    let mut nested = false;
    if options.applies_only
        && let Ok(planted) = env::var(gate::PLANTED)
    {
        selected.retain(|plant| !table.displaced(&planted, &plant.name));
        quick_steps = &[];
        nested = true;
    }
    if asked == 0 {
        return Err(Stop::new("no plants to run"));
    }

    let script_path = work.join("plants.sh");
    fs::write(&script_path, script).map_err(Stop::io("writing", &script_path))?;
    let plants = Plants::new(script_path);
    let mut wrong = plants.mismatches(&table, &root)?;
    wrong.extend(gate::refuse_empty_reasons(&table.plants, &work.join("sample"))?);

    let copy = Copy::record(&root, work.join("tree"))?;
    let runner = Runner {
        table: &table,
        plants,
        copy,
        work,
        applies_only: options.applies_only,
        quick_steps,
        nested,
    };
    if !nested {
        wrong.extend(runner.lost_names()?);
    }
    // A full run takes hours, so it stops here. The quick one goes on, to show in one run
    // everything there is to mend.
    if !wrong.is_empty() && !options.applies_only {
        return report(&wrong);
    }
    for line in &wrong {
        say(&format!("FAIL  {line}"))?;
    }
    runner.copy.restore()?;
    let unready =
        if options.applies_only { runner.quick_baseline()? } else { runner.baseline(&selected)? };
    if !unready.is_empty() {
        return report(&unready);
    }

    let mut missed = 0_usize;
    for plant in &selected {
        let started = Instant::now();
        let seconds = || started.elapsed().as_secs();
        match runner.prove(plant)? {
            Some(objection) => {
                missed = missed.saturating_add(1);
                say(&format!("FAIL  {:<38} {objection}", plant.name))?;
            }
            None if options.applies_only => {}
            None => say(&format!("ok    {:<38} {} ({} s)", plant.name, plant.step, seconds()))?,
        }
    }
    runner.copy.restore()?;
    let done = if options.applies_only { "still apply" } else { "were caught" };
    let caught = selected.len().saturating_sub(missed);
    let table_wrong = match wrong.len() {
        0 => String::new(),
        lines => format!(", and {lines} failure(s) in the table (above)"),
    };
    say(&format!(
        "prove-checks finished: {caught} of {} plants {done}{table_wrong}",
        selected.len()
    ))?;
    Ok(missed == 0 && wrong.is_empty())
}

fn report(wrong: &[String]) -> Result<bool, Stop> {
    for line in wrong {
        say(&format!("FAIL  {line}"))?;
    }
    say("prove-checks finished: no plant was run")?;
    Ok(false)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let outcome = if args.iter().any(|arg| arg == "--help") {
        say(USAGE).map(|()| true)
    } else {
        Options::parse(args.into_iter()).and_then(|options| run(&options))
    };
    support::exit("prove-checks", outcome)
}
