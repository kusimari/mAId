use super::apply::source_at;
use super::batch::{text, Batch, Dropped, Pending};
use super::decide::{answers, decide, dismiss, Answer, Outcome, Verdict};
use super::finding::{Need, Reflection, CAP, MAX_ENTRY};
use super::guards::check;
use super::route::slug;
use super::*;
use crate::experience::journal::{Line, Used};
use ghost::config::Config;
use ghost::testing::{bound, Fixture};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use tempfile::TempDir;

/// The fixture session, packed. `shell-claude`'s own packer makes this
/// file, and a test there holds it to what that packer gives, so these
/// tests read a real session without knowing a shell.
const SESSION: &str = include_str!("../../fixtures/session.json");

struct World {
    _dir: TempDir,
    root: PathBuf,
    config: Config,
    ghost: Ghost,
    bundle: Bundle,
    journal: Vec<Line>,
    log: PathBuf,
    units: Fixture,
    /// The personal memory's declaration, which a test may change.
    memory_unit: PathBuf,
}

/// writing-style's declaration, its older rules files bound under `conf`.
fn style_decl(conf: &Path, job: &str) -> String {
    format!(
        "---\nname: writing-style\ndescription: d\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: {job}\n  ghost-in-shell.config.learned: \"[optional] pending\"\n  ghost-in-shell.config.promoted: \"[optional] promoted\"\n  ghost-in-shell.bind.learned: value:{}\n  ghost-in-shell.bind.promoted: value:{}\n---\n",
        conf.join("learned.md").display(),
        conf.join("promoted.md").display()
    )
}

impl World {
    fn new() -> World {
        World::with_serve(None)
    }

    /// A personal part (its memory, writing-style, a borrowed overlay, the
    /// adapter) and a work part with its own memory, beside the fixture
    /// session.
    fn with_serve(serve: Option<String>) -> World {
        let dir = TempDir::new().unwrap();
        let root = dir.path().to_path_buf();
        let config = Config { state: root.join("state"), candidates: true };
        let (stub, log) = memory::tests::stub(&root);
        let serve = serve.unwrap_or(stub);
        let mem = |name: &str, persona: &str, store: &Path, serve: &str| {
            let decl = json!({"contract": 1, "scope": "session", "job": format!("{name} memory"), "package": "pensieve",
                "persona": persona,
                "config": {"store": {"about": "s"}, "index": {"about": "i"}, "serve": {"about": "c"}},
                "state": {"permanent": "store"},
                "writes": ["memory_create", "memory_str_replace", "memory_insert"], "delete": "memory_delete"});
            bound(decl, json!({"store": store, "index": "memory/MEMORY.md", "serve": serve}))
        };
        let store = root.join("store");
        let work_store = root.join("work-store");
        fs::create_dir_all(store.join("memory")).unwrap();
        fs::create_dir_all(work_store.join("memory")).unwrap();
        let conf = root.join("conf/writing-style");
        fs::create_dir_all(&conf).unwrap();
        let units = Fixture::new(&root);
        let memory_unit = units.server(
            "maid",
            "personal-memory",
            mem("personal-memory", "personal", &store, &serve),
        );
        let style = root.join("units/writing-style.md");
        fs::write(&style, style_decl(&conf, "write in my voice")).unwrap();
        units.skill("maid", "writing-style", &style);
        let turn =
            |name: &str| json!({"contract": 1, "scope": "turn", "job": format!("{name} job")});
        units.borrowed("a vendor", "document-skills", Some(("maid", turn("document-skills"))));
        units.plugin_bring_in("maid", "adapter", turn("adapter"));
        let manifest = units.dir("maid").join(".claude-plugin/plugin.json");
        fs::write(
            &manifest,
            json!({"name": "maid", "repository": "https://example.org/me/maid", "version": "abc123"})
                .to_string(),
        )
        .unwrap();
        units.server(
            "work-part",
            "work-memory",
            mem("work-memory", "work", &work_store, "[\"/nowhere/server\"]"),
        );
        let ghost = crate::testing::ghost_of(&root);
        let bundle: Bundle = serde_json::from_str(SESSION).unwrap();
        World { _dir: dir, root, config, ghost, bundle, journal: vec![], log, units, memory_unit }
    }

    /// The ghost again, after a test changed a unit.
    fn reread(&mut self) {
        self.ghost = crate::testing::ghost_of(&self.root);
    }

    fn check(&self, findings: Value) -> (Vec<Pending>, Vec<Dropped>) {
        let r: Reflection = serde_json::from_value(json!({ "findings": findings })).unwrap();
        let b = check(&self.config, &self.ghost, &self.bundle, &self.journal, r).unwrap();
        (b.items, b.dropped)
    }

    fn decide(&self, answer: Value) -> Vec<Outcome> {
        decide(&self.config, &self.ghost, &self.bundle.session, Some(&answer), &[]).unwrap()
    }

    fn pending_count(&self) -> usize {
        Batch::load(&self.config, &self.bundle.session).unwrap().items.len()
    }

    fn learned(&self) -> PathBuf {
        self.root.join("conf/writing-style/learned.md")
    }

    /// Every file under the temp root but the state dir and the server's
    /// log, with its bytes.
    fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = vec![];
        walk(&self.root, &mut out);
        out.retain(|(p, _)| !p.starts_with(&self.config.state) && *p != self.log);
        out.sort();
        out
    }
}

fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        match p.is_dir() {
            true => walk(&p, out),
            false => out.push((p.clone(), fs::read(&p).unwrap())),
        }
    }
}

const CORRECTION: &str = "no, use tr, not sed: we never use sed in these scripts";
const TAUGHT: &str = "new rule: no em dashes in commit messages";
const WEB: &str = "always write commit subjects in the imperative mood";

fn habit_memory() -> Value {
    json!({"thing": "personal-memory", "kind": "habit", "title": "Use tr, not sed",
        "type": "feedback", "change": "shell scripts use tr, not sed",
        "entry": "In shell scripts, use tr for case changes; never sed.",
        "evidence": [{"quote": CORRECTION, "at": "said"}]})
}

fn habit_taught() -> Value {
    json!({"thing": "maid/personal-memory", "kind": "habit", "title": "No em dashes",
        "change": "no em dashes in commit messages", "entry": "no em dashes in commit messages",
        "evidence": [{"quote": TAUGHT}]})
}

fn nature_style() -> Value {
    json!({"thing": "writing-style", "kind": "nature",
        "change": "say in the skill that commit messages follow the style rules too",
        "evidence": [{"quote": TAUGHT}]})
}

#[test]
fn evidence_must_be_quoted_word_for_word_from_the_session() {
    let w = World::new();
    let (kept, dropped) = w.check(json!([
        {"thing": "writing-style", "kind": "nature", "change": "a", "evidence": []},
        {"thing": "writing-style", "kind": "nature", "change": "b", "evidence": [{"quote": "use tr"}]},
        {"thing": "writing-style", "kind": "nature", "change": "c", "evidence": [{"quote": "the person said something else"}]},
        {"thing": "writing-style", "kind": "nature", "change": "d",
         "evidence": [{"quote": "no, use tr,\n   not sed: we never"}]}
    ]));
    let why: Vec<&str> = dropped.iter().map(|d| d.why.as_str()).collect();
    assert_eq!(why[0], "no evidence");
    assert!(why[1].contains("too short"), "{}", why[1]);
    assert!(why[2].contains("is not in the session"), "{}", why[2]);
    assert_eq!(kept.len(), 1, "whitespace does not matter");
}

#[test]
fn a_finding_must_name_a_thing_in_the_harness_and_a_habit_a_memory() {
    let w = World::new();
    let ev = json!([{"quote": CORRECTION}]);
    let (kept, dropped) = w.check(json!([
        {"thing": "nonesuch", "kind": "nature", "change": "a", "evidence": ev},
        {"thing": "adapter", "kind": "habit", "change": "b", "entry": "x", "evidence": ev},
        {"thing": "harness", "kind": "habit", "change": "c", "entry": "x", "evidence": ev},
        {"kind": "habit", "change": "d", "entry": "x", "evidence": ev}
    ]));
    assert_eq!(dropped.len(), 3);
    assert!(dropped[0].why.contains("names nothing"));
    assert!(dropped[1].why.contains("is no memory"), "{}", dropped[1].why);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].action, Action::Unplaced, "no thing, no persona: asked");
    assert_eq!(kept[0].needs, [Need::Persona]);
}

#[test]
fn nature_is_only_proposed_and_harness_changes_go_to_its_source() {
    let w = World::new();
    let before = w.snapshot();
    let (kept, _) = w.check(json!([nature_style(),
        {"thing": "harness", "kind": "nature", "change": "the reflector should read the index first",
         "evidence": [{"quote": CORRECTION}]}]));
    assert!(matches!(&kept[0].action, Action::Proposal { worktree: false, source: Some(s) }
        if s.repository == "https://example.org/me/maid"));
    assert!(matches!(&kept[1].action, Action::Proposal { .. }));
    let out = w.decide(json!("ok"));
    assert!(out.iter().all(|o| o.outcome == Verdict::Accepted), "{out:?}");
    assert_eq!(w.snapshot(), before, "no repo or skill file changes");
    let dir = w.config.proposals().join("maid-writing-style");
    let file = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let text = fs::read_to_string(file).unwrap();
    assert!(text.starts_with("# Backlog: say-in-the-skill"));
    assert!(text.contains("https://example.org/me/maid at abc123"));
    assert!(text.contains(TAUGHT));
}

#[test]
fn a_worktree_needs_a_concrete_edit_and_a_worktree_route() {
    let w = World::new();
    let mut with_edit = nature_style();
    with_edit["route"] = json!("worktree");
    with_edit["edit"] = json!("--- a/SKILL.md\n+++ b/SKILL.md");
    let mut no_edit = nature_style();
    no_edit["route"] = json!("worktree");
    let (kept, _) = w.check(json!([with_edit, no_edit]));
    assert!(matches!(kept[0].action, Action::Proposal { worktree: true, .. }));
    assert!(matches!(kept[1].action, Action::Proposal { worktree: false, .. }));
}

#[test]
fn a_borrowed_bring_in_only_gets_a_note_for_its_lender() {
    let w = World::new();
    let before = w.snapshot();
    let (kept, _) = w.check(json!([
        {"thing": "document-skills", "kind": "nature", "change": "its pdf skill misses forms", "evidence": [{"quote": CORRECTION}]},
        {"thing": "document-skills", "kind": "habit", "change": "x", "entry": "x", "evidence": [{"quote": CORRECTION}]}
    ]));
    for p in &kept {
        assert_eq!(p.action, Action::Note { to: "a vendor".into() });
    }
    w.decide(json!("ok"));
    assert_eq!(w.snapshot(), before);
    let note = fs::read_to_string(w.config.notes().join("a-vendor.md")).unwrap();
    assert!(note.contains("## maid/document-skills") && note.contains("misses forms"));
}

#[test]
fn tool_or_web_content_alone_needs_its_own_yes() {
    let w = World::new();
    let (kept, _) = w.check(json!([
        {"thing": "personal-memory", "kind": "habit", "title": "Imperative", "change": "imperative subjects",
         "entry": "commit subjects in the imperative", "evidence": [{"quote": WEB}]},
        habit_taught()
    ]));
    assert_eq!(kept[0].needs, [Need::ToolContent]);
    assert!(kept[1].needs.is_empty());
    let out = w.decide(json!("ok"));
    assert_eq!(out.len(), 1, "ok leaves the tool-only item");
    assert_eq!(w.pending_count(), 1);
    assert!(shown(&Batch::load(&w.config, &w.bundle.session).unwrap().items, &[])
        .contains("answer it: learned only from tool or web content"));
    w.decide(json!({"1": "yes"}));
    assert_eq!(w.pending_count(), 0);
}

#[test]
fn persona_guesses_and_contradictions_go_to_the_person() {
    let w = World::new();
    let mut other = habit_memory();
    other["persona"] = json!("work");
    let mut guess = habit_memory();
    guess["guess"] = json!(true);
    let mut contra = habit_memory();
    contra["contradicts"] = json!("use sed for case changes");
    let (kept, _) = w.check(json!([other, guess, contra]));
    assert_eq!(kept[0].needs, [Need::Persona], "names work, targets personal");
    assert_eq!(kept[1].needs, [Need::Persona]);
    assert_eq!(kept[2].needs, [Need::Contradiction]);
    assert!(w.decide(json!("ok")).is_empty());
    assert_eq!(w.pending_count(), 3);
}

#[test]
fn a_habit_placed_by_persona_goes_to_that_personas_memory() {
    let w = World::new();
    let mut h = habit_memory();
    h.as_object_mut().unwrap().remove("thing");
    h["persona"] = json!("work");
    let (kept, _) = w.check(json!([h]));
    assert_eq!(kept[0].target.as_deref(), Some("work-part/work-memory"));
    assert_eq!(kept[0].persona.as_deref(), Some("work"));
}

#[test]
fn an_unplaced_habit_is_written_only_once_the_person_names_a_persona() {
    let w = World::new();
    let mut h = habit_memory();
    h.as_object_mut().unwrap().remove("thing");
    w.check(json!([h]));
    assert_eq!(w.decide(json!({"1": "yes"}))[0].outcome, Verdict::Waiting);
    assert!(!w.log.exists(), "nothing written");
    let out = w.decide(json!({"1": {"persona": "personal"}}));
    assert_eq!(out[0].outcome, Verdict::Accepted, "{out:?}");
    assert_eq!(out[0].thing, "maid/personal-memory");
    assert!(fs::read_to_string(&w.log).unwrap().contains("memory_create"));
}

#[test]
fn more_than_ten_findings_drop_the_rest() {
    let w = World::new();
    let many: Vec<Value> = (0..CAP + 2).map(|_| nature_style()).collect();
    let (kept, dropped) = w.check(Value::Array(many));
    assert_eq!(kept.len(), CAP);
    assert_eq!(dropped.len(), 2);
    assert!(dropped[0].why.contains("over the batch cap"));
}

#[test]
fn a_persona_habit_is_sent_to_its_memory_server_file_first_then_the_index() {
    let w = World::new();
    w.check(json!([habit_memory()]));
    let out = w.decide(json!("ok"));
    assert_eq!(out[0].outcome, Verdict::Accepted, "{out:?}");
    let sent: Vec<Value> = fs::read_to_string(&w.log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .filter(|v: &Value| v["method"] == "tools/call")
        .collect();
    assert_eq!(sent[0]["params"]["name"], "memory_create");
    assert_eq!(sent[0]["params"]["arguments"]["path"], "/memories/use-tr-not-sed.md");
    let body = sent[0]["params"]["arguments"]["file_text"].as_str().unwrap();
    assert!(body.starts_with(
        "---\nname: \"Use tr, not sed\"\ndescription: \"shell scripts use tr, not sed\"\nmetadata:\n  type: feedback\n---\n"
    ), "{body}");
    assert_eq!(sent[1]["params"]["name"], "memory_create", "no index yet: created");
    assert_eq!(
        sent[1]["params"]["arguments"]["file_text"],
        "- [Use tr, not sed](use-tr-not-sed.md) - shell scripts use tr, not sed\n"
    );
}

#[test]
fn a_memory_with_no_index_gets_the_memory_and_no_index_line() {
    let mut w = World::new();
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&w.memory_unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]["config"].as_object_mut().unwrap().remove("index");
    fs::write(&w.memory_unit, v.to_string()).unwrap();
    w.reread();
    w.check(json!([habit_memory()]));
    assert_eq!(w.decide(json!("ok"))[0].outcome, Verdict::Accepted);
    let names: Vec<String> =
        sent(&w).iter().map(|v| v["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["memory_create"]);
}

#[test]
fn with_an_index_the_line_is_inserted_at_its_end_and_a_remove_takes_both_out() {
    let w = World::new();
    let index = w.root.join("store/memory/MEMORY.md");
    fs::write(&index, "- [A](a.md) - a\n- [B](b.md) - b\n").unwrap();
    w.check(json!([habit_memory()]));
    w.decide(json!("ok"));
    let calls = |w: &World| -> Vec<Value> {
        fs::read_to_string(&w.log)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|v| v["method"] == "tools/call")
            .map(|v| v["params"].clone())
            .collect()
    };
    let sent = calls(&w);
    assert_eq!(sent[1]["name"], "memory_insert");
    assert_eq!(sent[1]["arguments"]["insert_line"], 2);
    fs::write(&index, "- [A](a.md) - a\n- [Use tr, not sed](use-tr-not-sed.md) - x\n").unwrap();
    fs::remove_file(&w.log).unwrap();
    let mut gone = habit_memory();
    gone["op"] = json!("remove");
    w.check(json!([gone]));
    w.decide(json!("ok"));
    let sent = calls(&w);
    assert_eq!(sent[0]["name"], "memory_str_replace");
    assert_eq!(sent[0]["arguments"]["old_str"], "- [Use tr, not sed](use-tr-not-sed.md) - x\n");
    assert_eq!(sent[1]["name"], "memory_delete");
}

#[test]
fn a_memory_already_in_the_index_is_listed_and_not_written() {
    let w = World::new();
    fs::write(
        w.root.join("store/memory/MEMORY.md"),
        "- [Use tr, not sed](use-tr-not-sed.md) - x\n",
    )
    .unwrap();
    let (kept, _) = w.check(json!([habit_memory()]));
    assert_eq!(kept[0].action, Action::Already { store: "store".into() });
    assert!(shown(&kept, &[]).contains("already in store, no action"));
    assert_eq!(w.decide(json!("ok"))[0].outcome, Verdict::Already);
    assert!(!w.log.exists());
}

#[test]
fn a_server_that_fails_keeps_the_item_pending_with_why() {
    let w = World::with_serve(Some("[\"/nowhere/server\"]".into()));
    w.check(json!([habit_memory()]));
    let out = w.decide(json!("ok"));
    assert_eq!(out[0].outcome, Verdict::Failed);
    let left = Batch::load(&w.config, &w.bundle.session).unwrap().items;
    assert_eq!(left.len(), 1);
    assert!(left[0].error.as_deref().unwrap().contains("cannot start"));
}

#[test]
fn none_declines_all_and_deciding_everything_closes_the_mark() {
    let w = World::new();
    let at = crate::experience::source::Located {
        source: "claude-code".into(),
        session: w.bundle.session.clone(),
        transcript: "/t.jsonl".into(),
        subs: vec![],
    };
    crate::sleep::mark(&w.config, &at, None, "close").unwrap();
    let before = w.snapshot();
    w.check(json!([habit_memory(), habit_taught(), nature_style()]));
    assert_eq!(w.pending_count(), 3);
    assert_eq!(crate::sleep::waiting(&w.config).unwrap().len(), 1);
    let out = w.decide(json!("none"));
    assert!(out.iter().all(|o| o.outcome == Verdict::Declined));
    assert_eq!(w.pending_count(), 0);
    assert_eq!(w.snapshot(), before);
    assert!(crate::sleep::waiting(&w.config).unwrap().is_empty());
}

#[test]
fn a_new_reflection_replaces_the_undecided_items_of_its_session() {
    let w = World::new();
    w.check(json!([habit_memory(), habit_taught()]));
    w.check(json!([nature_style()]));
    assert_eq!(w.pending_count(), 1);
}

#[test]
fn the_batch_says_what_changes_where_and_for_whom_with_its_evidence() {
    let w = World::new();
    let (kept, dropped) = w.check(json!([habit_memory(), habit_taught(), nature_style(),
        {"thing": "x", "kind": "nature", "change": "dropped one", "evidence": [{"quote": CORRECTION}]}]));
    let text = shown(&kept, &dropped);
    for want in [
        "3 to decide",
        "  1. habit, maid/personal-memory memory [personal]: add feedback \"Use tr, not sed\" (shell scripts use tr, not sed): \"In shell scripts, use tr for case changes; never sed.\"; evidence \"no, use tr",
        "  2. habit, maid/personal-memory memory [personal]: add feedback \"No em dashes\" (no em dashes in commit messages): \"no em dashes in commit messages\"",
        "  3. backlog item, maid/writing-style (on https://example.org/me/maid): say in the skill",
        "  dropped 1:\n    dropped one: x names nothing in the harness",
    ] {
        assert!(text.contains(want), "{want:?} in:\n{text}");
    }
}

#[test]
fn the_targets_name_every_bring_in_its_memory_and_its_index() {
    let w = World::new();
    let text = targets(&w.ghost);
    for want in [
        "maid/personal-memory: personal-memory memory; personal, own, route worktree; personal's memory, store store at ",
        "/store/memory/MEMORY.md\n",
        "maid/writing-style: write in my voice; personal, own, route worktree\n",
        "maid/document-skills: document-skills job; personal, borrowed from a vendor, route report",
        "work-part/work-memory: work-memory memory; work, own, route worktree",
        "  harness: the core",
    ] {
        assert!(text.contains(want), "{want:?} in:\n{text}");
    }
}

#[test]
fn answers_read_ok_none_and_per_item() {
    let w = World::new();
    let (kept, _) = w.check(json!([habit_memory(), habit_taught()]));
    let b = Batch { items: kept, ..Batch::default() };
    assert_eq!(answers(&b, &json!("ok")).unwrap().len(), 2);
    assert_eq!(
        answers(&b, &json!({"2": "no", "1": {"persona": "work"}})).unwrap(),
        [(1, Answer::Persona("work".into())), (2, Answer::No)]
    );
    assert!(answers(&b, &json!({"1": "maybe"})).is_err());
    assert!(answers(&b, &json!(3)).is_err());
}

#[test]
fn a_habit_entry_longer_than_one_read_is_dropped() {
    let w = World::new();
    let mut long = habit_taught();
    long["entry"] = json!("x".repeat(MAX_ENTRY + 1));
    let mut fits = habit_taught();
    fits["entry"] = json!("y".repeat(MAX_ENTRY));
    let (kept, dropped) = w.check(json!([long, fits]));
    assert_eq!(kept.len(), 1);
    assert!(dropped[0].why.contains("longer than 200 characters"), "{}", dropped[0].why);
}

#[test]
fn dismissing_leaves_a_session_out_and_says_so() {
    let w = World::new();
    let at = |s: &str| crate::experience::source::Located {
        source: "claude-code".into(),
        session: s.into(),
        transcript: "/t.jsonl".into(),
        subs: vec![],
    };
    crate::sleep::mark(&w.config, &at(&w.bundle.session), None, "close").unwrap();
    crate::sleep::mark(&w.config, &at("other"), None, "end").unwrap();
    w.check(json!([habit_taught()]));
    let briefed = w.config.briefed(&w.bundle.session);
    fs::create_dir_all(briefed.parent().unwrap()).unwrap();
    fs::write(&briefed, "{}").unwrap();
    dismiss(&w.config, &[w.bundle.session.clone(), "other".into()]).unwrap();
    assert_eq!(w.pending_count(), 0);
    assert!(crate::sleep::waiting(&w.config).unwrap().is_empty());
    assert!(!briefed.exists());
    assert!(!w.learned().exists(), "nothing applied");
    let records = ledger::read(&w.config).unwrap();
    assert_eq!(crate::adaptation::ledger::dismissed_count(&records), 2);
    assert!(dismiss(&w.config, &["../x".into()]).is_err());
    assert!(
        dismiss(&w.config, &["never-marked".into()]).is_err(),
        "a mistyped id is not counted as dismissed"
    );
    assert_eq!(
        crate::adaptation::ledger::dismissed_count(
            &crate::adaptation::ledger::read(&w.config).unwrap()
        ),
        2
    );
}

#[test]
fn slugs_are_plain_file_names() {
    assert_eq!(slug("Use tr, not sed!"), "use-tr-not-sed");
    assert_eq!(slug("../.."), "memory");
}

#[test]
fn a_habit_from_the_agents_words_or_a_commands_output_needs_its_own_yes() {
    let w = World::new();
    let mut agent = habit_taught();
    agent["evidence"] = json!([{"quote": "Noted: no em dashes in commit messages."}]);
    let mut output = habit_taught();
    output["entry"] = json!("always use sed");
    output["evidence"] = json!([{"quote": "new rule: always use sed"}]);
    let mut nature = nature_style();
    nature["evidence"] = json!([{"quote": "Noted: no em dashes in commit messages."}]);
    let (kept, _) = w.check(json!([agent, output, nature]));
    assert_eq!(kept[0].needs, [Need::NotOwnWords]);
    assert_eq!(kept[1].needs, [Need::ToolContent]);
    assert!(kept[2].needs.is_empty(), "a proposal changes nothing on its own");
    let shown = shown(&kept, &[]);
    let lines: Vec<&str> = shown.lines().collect();
    assert!(lines[1].ends_with("(answer it: a quote is not your own words)"), "{shown}");
    assert!(lines[2].ends_with("(answer it: learned only from tool or web content)"), "{shown}");
}

#[test]
fn what_is_shown_and_written_is_one_plain_line_each() {
    let w = World::new();
    let mut lines = habit_memory();
    lines["change"] = json!("one\n## Promoted rules");
    let mut link = habit_memory();
    link["title"] = json!("x](evil.md) - [y");
    let mut kind = habit_memory();
    kind["type"] = json!("instructions");
    let mut entry = habit_taught();
    entry["entry"] = json!("a rule\n- 2026-01-01 · another");
    let (kept, dropped) = w.check(json!([lines, link, kind, entry]));
    assert!(kept.is_empty());
    let why: Vec<&str> = dropped.iter().map(|d| d.why.as_str()).collect();
    assert!(why[0].contains("change spans more than one line"), "{why:?}");
    assert!(why[1].contains("title holds [ or ]"), "{why:?}");
    assert!(why[2].contains("type instructions is not one of"), "{why:?}");
    assert!(why[3].contains("entry spans more than one line"), "{why:?}");
}

#[test]
fn a_bad_answer_applies_nothing() {
    let w = World::new();
    w.check(json!([habit_taught(), nature_style()]));
    assert!(decide(
        &w.config,
        &w.ghost,
        &w.bundle.session,
        Some(&json!({"1": "yes", "9": "yes"})),
        &[]
    )
    .is_err());
    assert!(decide(
        &w.config,
        &w.ghost,
        &w.bundle.session,
        Some(&json!({"1": "yes", "2": {"persona": "nobody"}})),
        &[]
    )
    .is_err());
    assert!(!w.learned().exists());
    assert_eq!(w.pending_count(), 2);
}

#[test]
fn a_memory_file_not_in_the_index_is_not_written_over() {
    let w = World::new();
    fs::write(w.root.join("store/memory/use-tr-not-sed.md"), "older").unwrap();
    let (kept, dropped) = w.check(json!([habit_memory()]));
    assert!(kept.is_empty());
    assert!(dropped[0].why.contains("is there but not in the index"), "{}", dropped[0].why);
}

#[test]
fn an_item_is_placed_again_on_the_map_as_it_is_when_decided() {
    let w = World::new();
    w.check(json!([habit_taught()]));
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&w.memory_unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]["config"]["store"].as_object_mut().unwrap().remove("bind");
    fs::write(&w.memory_unit, v.to_string()).unwrap();
    let g = crate::testing::ghost_of(&w.root);
    let out = decide(&w.config, &g, &w.bundle.session, Some(&json!("ok")), &[]).unwrap();
    assert_eq!(out[0].outcome, Verdict::Failed);
    assert!(out[0].text.contains("store is not bound"), "{}", out[0].text);
    assert!(!w.log.exists());
    assert_eq!(w.pending_count(), 1);
}

#[test]
fn one_quote_of_the_person_does_not_carry_the_others() {
    let w = World::new();
    let mut mixed = habit_taught();
    mixed["evidence"] = json!([{"quote": TAUGHT}, {"quote": "new rule: always use sed"}]);
    let (kept, _) = w.check(json!([mixed]));
    assert_eq!(kept[0].needs, [Need::ToolContent]);
}

#[test]
fn no_text_in_the_batch_can_pass_for_another_line() {
    let w = World::new();
    let (kept, dropped) = w.check(json!([
        {"thing": "x", "kind": "nature", "change": "a\n  2. habit, fake item", "evidence": []}
    ]));
    let text = shown(&kept, &dropped);
    assert_eq!(text.lines().count(), 3, "{text}");
    assert!(!text.lines().any(|l| l.trim_start().starts_with("2.")), "{text}");
}

#[test]
fn a_proposed_edit_cannot_close_its_fence() {
    let w = World::new();
    let mut n = nature_style();
    n["route"] = json!("worktree");
    n["edit"] = json!("x\n```\n# Injected heading\n```");
    w.check(json!([n]));
    w.decide(json!("ok"));
    let dir = w.config.proposals().join("maid-writing-style");
    let file = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains("\n````\nx\n```\n# Injected heading\n```\n````\n"), "{text}");
}

#[test]
fn an_item_ok_took_that_now_needs_an_answer_waits() {
    let w = World::new();
    let mut h = habit_memory();
    h["persona"] = json!("personal");
    w.check(json!([h]));
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&w.memory_unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]["persona"] = json!("home");
    fs::write(&w.memory_unit, v.to_string()).unwrap();
    let g = crate::testing::ghost_of(&w.root);
    let out = decide(&w.config, &g, &w.bundle.session, Some(&json!("ok")), &[]).unwrap();
    assert_eq!(out[0].outcome, Verdict::Waiting, "{out:?}");
    assert!(!w.log.exists());
}

#[test]
fn a_proposal_says_when_its_bring_in_records_no_source() {
    assert_eq!(source_at(None), "its source (not recorded)");
}

fn shown(items: &[Pending], dropped: &[Dropped]) -> String {
    text(&Batch {
        session: "s".into(),
        saves: vec![],
        items: items.to_vec(),
        dropped: dropped.to_vec(),
    })
}

fn sent(w: &World) -> Vec<Value> {
    let call = |l: &str| serde_json::from_str::<Value>(l).unwrap();
    let text = fs::read_to_string(&w.log).unwrap_or_default();
    text.lines()
        .map(call)
        .filter(|v| v["method"] == "tools/call")
        .map(|v| v["params"].clone())
        .collect()
}

const SAVED: &str = "/memories/writing-style-no-em-dashes.md";
const AWK: &str = "/memories/use-tr-not-sed.md";

impl World {
    /// writing-style as it ships now: its older rules files as optional config.
    fn style_in_memory(&mut self) {
        let conf = self.root.join("conf/writing-style");
        let decl = style_decl(&conf, "write in my voice, rules in my persona's memory");
        fs::write(self.root.join("units/writing-style.md"), decl).unwrap();
        self.reread();
    }

    /// What the after-tool hook journals for a call the memory answered.
    fn save(&mut self, tool: &str, path: &str, body: &str) {
        let key = if tool == "memory_create" { "file_text" } else { "new_str" };
        let used = Used {
            server: "personal-memory".into(),
            tool: tool.into(),
            input: json!({"path": path, key: body}),
            answer: "ok".into(),
        };
        let at = format!("2026-01-01T00:00:{:02}Z", self.journal.len());
        let line = Line { at, memory: "maid/personal-memory".into(), used };
        let journal = self.config.journal(&self.bundle.session);
        crate::files::append(&journal, &serde_json::to_string(&line).unwrap()).unwrap();
        self.journal.push(line);
    }

    fn remove(&self, numbers: &[usize]) -> Result<Vec<Outcome>> {
        decide(&self.config, &self.ghost, &self.bundle.session, None, numbers)
    }

    fn saves(&self) -> Vec<saves::Save> {
        Batch::load(&self.config, &self.bundle.session).unwrap().saves
    }
}

fn tagged(tag: &str, rule: &str) -> String {
    format!("---\nname: \"writing-style: {rule}\"\ndescription: \"{rule}\"\nmetadata:\n  type: feedback\n  bring-in: {tag}\n---\n\n{rule}\n")
}

fn untagged() -> String {
    "---\nname: Use tr, not sed\ndescription: shell scripts use tr, not sed\nmetadata:\n  type: feedback\n---\n\nIn shell scripts, use tr for case changes; never sed.\n".into()
}

/// The correction saved by the agent, and a second save from the web page
/// the session fetched.
fn two_saves(w: &mut World) {
    w.save("memory_create", AWK, &untagged());
    let imperative = "---\nname: Imperative subjects\ndescription: commit subjects in the imperative mood\nmetadata:\n  type: feedback\n---\n\nAlways write commit subjects in the imperative mood.\n";
    w.save("memory_create", "/memories/imperative.md", imperative);
}

fn flag(path: &str) -> Value {
    json!({"thing": "personal-memory", "kind": "habit", "op": "remove", "save": path,
        "change": "learned only from a page the agent read", "evidence": [{"quote": WEB}]})
}

#[test]
fn every_journaled_save_is_listed_as_called_and_a_tagged_rule_names_its_bring_in() {
    let mut w = World::new();
    w.style_in_memory();
    let rule = "Punctuation: no em dashes in commit messages";
    w.save("memory_create", SAVED, &tagged("writing-style", rule));
    w.save("memory_create", "/memories/b.md", &tagged("maid/writing-style", "Voice: plain words"));
    w.save("memory_create", "/memories/d.md", &tagged("nonesuch", "unknown tag"));
    w.check(json!([]));
    let got: Vec<(Option<String>, Option<String>, String)> =
        w.saves().into_iter().map(|s| (s.thing, s.path, s.text)).collect();
    let style = Some("maid/writing-style".to_string());
    let p = |s: &str| Some(s.to_string());
    assert_eq!(
        got,
        [
            (style.clone(), p(SAVED), rule.to_string()),
            (style, p("/memories/b.md"), "Voice: plain words".into()),
            (None, p("/memories/d.md"), "unknown tag".into()),
        ]
    );
    let shown = text(&Batch::load(&w.config, &w.bundle.session).unwrap());
    assert!(
        shown.contains("saved in memory this session (each stays unless you answer \"remove <n>\"):\n  1. maid/writing-style, in maid/personal-memory [personal] memory_create /memories/writing-style-no-em-dashes.md: \"Punctuation: no em dashes"),
        "{shown}"
    );
}

#[test]
fn a_memory_with_no_index_still_has_its_saves_found() {
    let mut w = World::new();
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&w.memory_unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]["config"].as_object_mut().unwrap().remove("index");
    fs::write(&w.memory_unit, v.to_string()).unwrap();
    w.reread();
    two_saves(&mut w);
    w.check(json!([]));
    let saves = w.saves();
    assert_eq!(saves.len(), 2);
    assert!(saves.iter().all(|s| s.kept_because.is_none()), "{saves:?}");
}

#[test]
fn ok_files_one_move_with_the_saved_and_older_rules_and_changes_nothing_else() {
    let mut w = World::new();
    w.style_in_memory();
    let older = "## Learned rules\n\n- 2026-05-22 · prefer \"to\" over \"in order to\"\n  · *example:* \"in order to reach\" → \"to reach\"\n  · source: explicit teach\n";
    fs::write(w.learned(), older).unwrap();
    w.save(
        "memory_create",
        SAVED,
        &tagged("writing-style", "Punctuation: no em dashes in commit messages"),
    );
    let before = w.snapshot();
    let (kept, dropped) = w.check(json!([]));
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(kept.len(), 1);
    assert!(matches!(kept[0].action, Action::Proposal { worktree: false, .. }));
    assert_eq!(kept[0].finding.change, "move 2 taught rules into writing-style's text");
    assert!(kept[0].needs.is_empty(), "ok takes it");
    let line = shown(&kept, &[]);
    assert!(line.contains("2. backlog item, maid/writing-style (on https://example.org/me/maid): move 2 taught rules"), "{line}");
    assert_eq!(w.decide(json!("ok"))[0].outcome, Verdict::Accepted);
    assert_eq!(w.snapshot(), before, "the memory and the older file stay");
    let dir = w.config.proposals().join("maid-writing-style");
    let files: Vec<_> = fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    let text = fs::read_to_string(files[0].path()).unwrap();
    for want in [
        "- Punctuation: no em dashes in commit messages\n  (saved in memory: maid/personal-memory /memories/writing-style-no-em-dashes.md)",
        "- prefer \"to\" over \"in order to\"\n  · *example:* \"in order to reach\" → \"to reach\"\n  (older file: ",
        "Once this lands, remove these memories so the rules are not in two places: maid/personal-memory /memories/writing-style-no-em-dashes.md.",
    ] {
        assert!(text.contains(want), "{want:?} in:\n{text}");
    }
    assert!(!text.contains("source: explicit teach"), "{text}");
}

#[test]
fn nothing_saved_and_no_older_rules_offers_no_move() {
    let mut w = World::new();
    w.style_in_memory();
    assert!(w.check(json!([])).0.is_empty());
}

#[test]
fn a_decided_move_is_not_offered_again_until_a_rule_is_new_or_a_file_changes() {
    let mut w = World::new();
    w.style_in_memory();
    fs::write(w.learned(), "## Learned rules\n\n- 2026-05-22 · older rule\n").unwrap();
    w.save("memory_create", SAVED, &tagged("writing-style", "first rule"));
    let saved = saves::of(&w.ghost, &w.journal);
    let items = moves::items(&w.ghost, &saved, &Default::default());
    let decided: std::collections::BTreeSet<String> =
        items[0].1.iter().map(|m| m.key.clone()).collect();
    assert!(moves::items(&w.ghost, &saved, &decided).is_empty());
    w.save("memory_create", "/memories/second.md", &tagged("writing-style", "second rule"));
    let again = moves::items(&w.ghost, &saves::of(&w.ghost, &w.journal), &decided);
    let edit = again[0].0.edit.as_deref().unwrap();
    assert!(
        edit.contains("second rule")
            && !edit.contains("first rule")
            && !edit.contains("older rule"),
        "{edit}"
    );
    fs::write(w.learned(), "## Learned rules\n\n- 2026-05-23 · newer\n- 2026-05-22 · older rule\n")
        .unwrap();
    let changed = moves::items(&w.ghost, &[], &decided);
    let edit = changed[0].0.edit.as_deref().unwrap();
    assert!(
        edit.contains("newer") && !edit.contains("older rule"),
        "a changed file gives only its new rules: {edit}"
    );
}

#[test]
fn a_move_waiting_in_another_sessions_batch_is_not_offered_twice() {
    let mut w = World::new();
    w.style_in_memory();
    fs::write(w.learned(), "## Learned rules\n\n- 2026-05-22 · older rule\n").unwrap();
    let (kept, _) = w.check(json!([]));
    assert_eq!(kept.len(), 1);
    Batch { session: "another-session".into(), items: kept, ..Batch::default() }
        .keep(&w.config)
        .unwrap();
    assert!(w.check(json!([])).0.is_empty());
}

#[test]
fn a_borrowed_bring_ins_files_are_never_a_source_for_a_move() {
    let mut w = World::new();
    w.style_in_memory();
    fs::write(w.learned(), "## Learned rules\n\n- 2026-05-22 · older rule\n").unwrap();
    w.units.lend("maid", "writing-style", "a friend");
    w.reread();
    assert!(moves::items(&w.ghost, &[], &Default::default()).is_empty());
}

#[test]
fn a_habit_saved_this_session_is_not_proposed_again_but_only_on_its_persona() {
    let mut w = World::new();
    w.save("memory_create", AWK, &untagged());
    let mut by_body = habit_memory();
    by_body["title"] = json!("Another title");
    by_body["change"] = json!("shell scripts use tr, not sed");
    let mut other = habit_memory();
    other["thing"] = json!("work-memory");
    let mut fresh = habit_memory();
    fresh["title"] = json!("Quote paths");
    fresh["entry"] = json!("Quote every path.");
    fresh["change"] = json!("quote paths");
    let (kept, dropped) = w.check(json!([habit_memory(), by_body, other, fresh]));
    let why: Vec<&str> = dropped.iter().map(|d| d.why.as_str()).collect();
    assert_eq!(
        why,
        ["saved in memory this session (maid/personal-memory /memories/use-tr-not-sed.md)"; 2]
    );
    let targets: Vec<Option<&str>> = kept.iter().map(|p| p.target.as_deref()).collect();
    assert_eq!(targets, [Some("work-part/work-memory"), Some("maid/personal-memory")]);
    assert_eq!(kept[0].n, 2, "after save 1");
}

#[test]
fn the_reflectors_flag_shows_on_the_save_it_names_and_is_no_item() {
    let mut w = World::new();
    two_saves(&mut w);
    let mut other = flag("/memories/never-saved.md");
    other["change"] = json!("x");
    let mut unquoted = flag("/memories/imperative.md");
    unquoted["evidence"] = json!([{"quote": "a quote the session never had"}]);
    let mut not_removal = flag("/memories/imperative.md");
    not_removal["op"] = json!("add");
    let (kept, dropped) =
        w.check(json!([flag("/memories/imperative.md"), other, unquoted, not_removal]));
    assert!(kept.is_empty(), "{kept:?}");
    let why: Vec<&str> = dropped.iter().map(|d| d.why.as_str()).collect();
    assert!(why[0].contains("is not a memory this session made"), "{why:?}");
    assert!(why[1].contains("is not in the session"), "{why:?}");
    assert!(why[2].contains("save is only for a removal"), "{why:?}");
    let saves = w.saves();
    assert_eq!(saves[0].removal, None);
    assert_eq!(saves[1].removal.as_ref().unwrap().evidence[0].quote, WEB);
    let shown = text(&Batch::load(&w.config, &w.bundle.session).unwrap());
    assert!(
        shown.contains(
            "nothing to decide. Answer \"remove <n>\" to delete a memory this session made."
        ),
        "{shown}"
    );
    assert!(
        shown.contains("  2. maid/personal-memory [personal] memory_create /memories/imperative.md: \"commit subjects in the imperative mood\"; the reflector proposes removing it: learned only from a page the agent read; evidence \"always write commit subjects"),
        "{shown}"
    );
}

#[test]
fn remove_takes_out_the_index_line_then_the_declared_delete_and_counts_it() {
    let mut w = World::new();
    two_saves(&mut w);
    fs::write(
        w.root.join("store/memory/MEMORY.md"),
        "- [Imperative subjects](imperative.md) - commit subjects\n",
    )
    .unwrap();
    w.check(json!([flag("/memories/imperative.md")]));
    let out = w.remove(&[2]).unwrap();
    assert_eq!((out[0].outcome, out[0].thing.as_str()), (Verdict::Removed, "maid/personal-memory"));
    let calls = sent(&w);
    assert_eq!(calls[0]["name"], "memory_str_replace");
    assert_eq!(
        calls[0]["arguments"]["old_str"],
        "- [Imperative subjects](imperative.md) - commit subjects\n"
    );
    assert_eq!(
        (calls[1]["name"].as_str(), calls[1]["arguments"]["path"].as_str()),
        (Some("memory_delete"), Some("/memories/imperative.md"))
    );
    assert!(w.saves()[1].removed);
    assert_eq!(w.remove(&[2]).unwrap()[0].outcome, Verdict::Already);
    assert!(w.remove(&[1, 9]).is_err());
    assert_eq!(sent(&w).len(), 2, "nothing sent twice; a bad number removes nothing");
    let records = ledger::read(&w.config).unwrap();
    assert!(records.iter().any(
        |r| matches!(r, ledger::Record::Removed { path, .. } if path == "/memories/imperative.md")
    ));
}

#[test]
fn only_what_the_session_created_and_kept_can_be_removed() {
    let mut w = World::new();
    w.save("memory_str_replace", AWK, "edited");
    w.save("memory_create", "/memories/gone.md", "x");
    w.save("memory_delete", "/memories/gone.md", "");
    w.save("memory_create", "/memories/MEMORY.md", "- [a](a.md) - a\n");
    w.check(json!([]));
    assert!(w.saves().is_empty(), "nothing to decide or remove keeps no batch");
    let why: Vec<Option<String>> =
        saves::of(&w.ghost, &w.journal).into_iter().map(|s| s.kept_because).collect();
    let s = |t: &str| Some(t.to_string());
    assert_eq!(
        why,
        [
            s("not a memory this session made"),
            s("deleted or moved later in the session"),
            s("not a memory this session made")
        ]
    );
    assert!(w.remove(&[1]).is_err(), "no save to remove");
    assert!(sent(&w).is_empty(), "an edit of a memory that was there is never deleted");
}

#[test]
fn no_delete_declared_or_a_borrowed_memory_removes_nothing_and_says_why() {
    let mut w = World::new();
    two_saves(&mut w);
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&w.memory_unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"].as_object_mut().unwrap().remove("delete");
    fs::write(&w.memory_unit, v.to_string()).unwrap();
    w.reread();
    w.check(json!([habit_taught()]));
    assert_eq!(
        w.saves()[0].kept_because.as_deref(),
        Some("maid/personal-memory declares no delete tool")
    );
    let shown = text(&Batch::load(&w.config, &w.bundle.session).unwrap());
    assert!(!shown.contains("Answer \"remove <n>\""), "{shown}");
    w.units.lend("maid", "personal-memory", "a friend");
    w.reread();
    let why = saves::of(&w.ghost, &w.journal)[0].kept_because.clone().unwrap_or_default();
    assert!(why.contains("borrowed from a friend"), "{why}");
}

#[test]
fn dismissing_a_session_forgets_its_batch_and_saves() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([habit_taught()]));
    dismiss(&w.config, &[w.bundle.session.clone()]).unwrap();
    assert!(w.saves().is_empty());
    assert!(w.remove(&[1]).is_err());
}

#[test]
fn the_batchs_example_numbers_are_its_first_decisions() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([habit_taught(), nature_style()]));
    let shown = text(&Batch::load(&w.config, &w.bundle.session).unwrap());
    assert!(shown.contains("2 to decide. Answer \"ok\" for every item not marked \"answer it\", or per item (\"3 yes, 4 no\")"), "{shown}");
}

#[test]
fn a_removed_save_stays_removed_when_the_session_is_reflected_on_again() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([habit_taught()]));
    assert_eq!(w.remove(&[2]).unwrap()[0].outcome, Verdict::Removed);
    w.check(json!([habit_taught()]));
    let s = &w.saves()[1];
    assert!(s.removed, "{s:?}");
    assert_eq!(w.remove(&[2]).unwrap()[0].outcome, Verdict::Already);
    assert_eq!(sent(&w).iter().filter(|c| c["name"] == "memory_delete").count(), 1);
}

#[test]
fn remove_checks_the_journal_as_it_is_now() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([habit_taught()]));
    w.save("memory_delete", "/memories/imperative.md", "");
    w.save("memory_create", "/memories/imperative.md", "made again by someone");
    let out = w.remove(&[2]).unwrap();
    assert_eq!(out[0].outcome, Verdict::Failed, "{out:?}");
    assert!(sent(&w).is_empty());
}

#[test]
fn a_path_written_oddly_or_moved_later_is_not_removable() {
    let mut w = World::new();
    w.save("memory_create", "/memories/../a.md", "x");
    w.save("memory_create", "/memories//MEMORY.md", "x");
    w.save("memory_create", "/memories/b.md", "x");
    let at = w.journal.len();
    w.save("memory_create", "/memories/c.md", "x");
    w.journal[at].used.tool = "memory_rename".into();
    w.journal[at].used.input = json!({"old_path": "/memories/b.md", "new_path": "/memories/c.md"});
    let why: Vec<Option<String>> =
        saves::of(&w.ghost, &w.journal).into_iter().map(|s| s.kept_because).collect();
    let s = |t: &str| Some(t.to_string());
    assert_eq!(why[0], s("its call named no plain /memories path"));
    assert_eq!(
        why[1],
        s("deleted or moved later in the session"),
        "the index, written oddly, is no save"
    );
    assert_eq!(why.len(), 3, "the rename is a save too");
}

#[test]
fn a_path_made_again_after_its_removal_is_a_new_save() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([habit_taught()]));
    w.remove(&[2]).unwrap();
    let mut line = w.journal[1].clone();
    line.at = ghost::time::now();
    let journal = w.config.journal(&w.bundle.session);
    crate::files::append(&journal, &serde_json::to_string(&line).unwrap()).unwrap();
    w.journal.push(line);
    w.check(json!([habit_taught()]));
    let removed: Vec<bool> = w.saves().iter().map(|s| s.removed).collect();
    assert_eq!(removed, [false, true, false], "only the first make of the path was removed");
    let saved = saves::of_session(&w.config, &w.ghost, &w.bundle.session, &w.journal).unwrap();
    let mut brief = String::new();
    super::brief_saves(&mut brief, &saved);
    assert_eq!(brief.matches("removed by the person").count(), 1, "{brief}");
}

#[test]
fn writes_to_the_memorys_own_index_are_no_saves_but_the_brief_names_them() {
    let mut w = World::new();
    w.save("memory_create", "/memories/MEMORY.md", "- [a](a.md) - a\n");
    w.save("memory_create", AWK, &untagged());
    w.save("memory_str_replace", "/memories//MEMORY.md", "- [b](b.md) - b\n");
    let saved = saves::of(&w.ghost, &w.journal);
    let got: Vec<(usize, Option<&str>)> = saved.iter().map(|s| (s.n, s.path.as_deref())).collect();
    assert_eq!(got, [(1, Some(AWK))], "numbered without the index");
    assert_eq!(saves::index_writes(&w.ghost, &w.journal).len(), 2);
    let mut brief = String::new();
    super::brief_index(&mut brief, &saves::index_writes(&w.ghost, &w.journal));
    assert!(
        brief.contains("context, not saves")
            && brief.contains("memory_str_replace /memories//MEMORY.md"),
        "{brief}"
    );
}
