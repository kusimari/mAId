use super::*;
use std::collections::BTreeSet;
use std::path::Path;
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
    log: PathBuf,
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
        let config = Config {
            state: root.join("state"),
            candidates: true,
            old_names: vec![],
        };
        let parts = root.join("parts");
        let (stub, log) = memory::tests::stub(&root);
        let serve = serve.unwrap_or(stub);
        let units = root.join("units");
        fs::create_dir_all(&units).unwrap();
        let mem = |name: &str| {
            let p = units.join(format!("{name}.json"));
            let decl = json!({"contract": 1, "scope": "session", "job": format!("{name} memory"), "package": "pensieve",
                "config": {"store": {"about": "s"}, "index": {"about": "i"}, "serve": {"about": "c"}},
                "state": {"permanent": "store", "promote": "off"},
                "writes": ["memory_create", "memory_str_replace", "memory_insert"], "delete": "memory_delete"});
            fs::write(
                &p,
                json!({"name": name, "_meta": {"ghost-in-shell": decl}}).to_string(),
            )
            .unwrap();
            p
        };
        let style = units.join("writing-style.md");
        fs::write(
            &style,
            "---\nname: writing-style\ndescription: d\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: write in my voice\n  ghost-in-shell.config.learned: \"[optional] pending\"\n  ghost-in-shell.config.promoted: \"[optional] promoted\"\n  ghost-in-shell.state.local: learned\n  ghost-in-shell.state.permanent: promoted\n  ghost-in-shell.state.promote: propose\n---\n",
        )
        .unwrap();
        let plugin = |name: &str| {
            let p = units.join(format!("{name}.plugin.json"));
            fs::write(
                &p,
                json!({"name": name, "extensions": {"ghost-in-shell": {"contract": 1, "scope": "turn", "job": format!("{name} job")}}})
                    .to_string(),
            )
            .unwrap();
            p
        };
        let store = root.join("store");
        let work_store = root.join("work-store");
        fs::create_dir_all(store.join("memory")).unwrap();
        fs::create_dir_all(work_store.join("memory")).unwrap();
        let conf = root.join("conf/writing-style");
        fs::create_dir_all(&conf).unwrap();
        let project =
            json!({"kind": "project", "at": "https://example.org/me/maid", "rev": "abc123"});
        let personal = json!({"format": 1, "part": "maid-harness", "persona": "personal", "harnesses": {},
        "bring_ins": [
            {"name": "personal-memory", "unit": {"standard": "mcp", "path": mem("personal-memory")},
             "source": {"kind": "project", "at": "https://example.org/me/pensieve", "rev": "p1"},
             "values": {"store": store, "index": "memory/MEMORY.md", "serve": serve}},
            {"name": "writing-style", "unit": {"standard": "skill", "path": style}, "source": project,
             "values": {"learned": conf.join("learned.md"), "promoted": conf.join("promoted.md")}},
            {"name": "document-skills", "unit": {"standard": "plugin", "path": plugin("document-skills")},
             "source": {"kind": "vendor", "at": "https://example.org/vendor/skills", "rev": "v1"},
             "tenure": {"kind": "borrowed", "from": "a vendor", "since": "2026-10-01"}},
            {"name": "claude-adapter", "unit": {"standard": "plugin", "path": plugin("claude-adapter")}, "source": project}
        ]});
        let work = json!({"format": 1, "part": "work-part", "persona": "work", "harnesses": {},
            "bring_ins": [{"name": "work-memory", "unit": {"standard": "mcp", "path": mem("work-memory")},
                "values": {"store": work_store, "index": "memory/MEMORY.md", "serve": "[\"/nowhere/server\"]"}}]});
        fs::create_dir_all(&parts).unwrap();
        fs::write(parts.join("maid-harness.json"), personal.to_string()).unwrap();
        fs::write(parts.join("work-part.json"), work.to_string()).unwrap();
        let ghost = crate::testing::ghost_of(&parts);
        let bundle: Bundle = serde_json::from_str(SESSION).unwrap();
        World {
            _dir: dir,
            root,
            config,
            ghost,
            bundle,
            log,
        }
    }

    fn check(&self, findings: Value) -> (Vec<Pending>, Vec<Dropped>) {
        let r: Reflection = serde_json::from_value(json!({ "findings": findings })).unwrap();
        let c = check(&self.config, &self.ghost, &self.bundle, r).unwrap();
        (c.kept, c.dropped)
    }

    fn decide(&self, answer: Value) -> Vec<Outcome> {
        decide(&self.config, &self.ghost, &self.bundle.session, &answer).unwrap()
    }

    fn pending_count(&self) -> usize {
        fs::read_dir(self.config.pending())
            .map(|rd| rd.count())
            .unwrap_or(0)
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

fn habit_style() -> Value {
    json!({"thing": "maid-harness/writing-style", "kind": "habit", "tier": "local",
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
fn a_finding_must_name_a_thing_in_the_harness_with_a_tier_for_a_habit() {
    let w = World::new();
    let ev = json!([{"quote": CORRECTION}]);
    let (kept, dropped) = w.check(json!([
        {"thing": "nonesuch", "kind": "nature", "change": "a", "evidence": ev},
        {"thing": "claude-adapter", "kind": "habit", "change": "b", "entry": "x", "evidence": ev},
        {"thing": "harness", "kind": "habit", "change": "c", "entry": "x", "evidence": ev},
        {"kind": "habit", "change": "d", "entry": "x", "evidence": ev}
    ]));
    assert_eq!(dropped.len(), 3);
    assert!(dropped[0].why.contains("names nothing"));
    assert!(
        dropped[1].why.contains("has no local tier"),
        "{}",
        dropped[1].why
    );
    assert_eq!(kept.len(), 1);
    assert_eq!(
        kept[0].action,
        Action::Unplaced,
        "no thing, no persona: asked"
    );
    assert_eq!(kept[0].needs, [Need::Persona]);
}

#[test]
fn nature_is_only_proposed_and_harness_changes_go_to_its_source() {
    let w = World::new();
    let before = w.snapshot();
    let (kept, _) = w.check(json!([nature_style(),
        {"thing": "harness", "kind": "nature", "change": "the reflector should read tiers first",
         "evidence": [{"quote": CORRECTION}]}]));
    assert!(
        matches!(&kept[0].action, Action::Proposal { worktree: false, source: Some(s) }
        if s.at.as_deref() == Some("https://example.org/me/maid"))
    );
    assert!(matches!(&kept[1].action, Action::Proposal { .. }));
    let out = w.decide(json!("ok"));
    assert!(out.iter().all(|o| o.outcome == "accepted"), "{out:?}");
    assert_eq!(w.snapshot(), before, "no repo or skill file changes");
    let dir = w.config.proposals().join("maid-harness-writing-style");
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
    assert!(matches!(
        kept[0].action,
        Action::Proposal { worktree: true, .. }
    ));
    assert!(matches!(
        kept[1].action,
        Action::Proposal {
            worktree: false,
            ..
        }
    ));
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
        assert_eq!(
            p.action,
            Action::Note {
                to: "a vendor".into()
            }
        );
    }
    w.decide(json!("ok"));
    assert_eq!(w.snapshot(), before);
    let note = fs::read_to_string(w.config.notes().join("a-vendor.md")).unwrap();
    assert!(note.contains("## maid-harness/document-skills") && note.contains("misses forms"));
}

#[test]
fn tool_or_web_content_alone_needs_its_own_yes() {
    let w = World::new();
    let (kept, _) = w.check(json!([
        {"thing": "writing-style", "kind": "habit", "tier": "local", "change": "imperative subjects",
         "entry": "commit subjects in the imperative", "evidence": [{"quote": WEB}]},
        habit_style()
    ]));
    assert_eq!(kept[0].needs, [Need::ToolContent]);
    assert!(kept[1].needs.is_empty());
    let out = w.decide(json!("ok"));
    assert_eq!(out.len(), 1, "ok leaves the tool-only item");
    assert_eq!(w.pending_count(), 1);
    assert!(batch(
        "s",
        &[],
        &pending(&w.config, &w.bundle.session).unwrap(),
        &[]
    )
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
    assert_eq!(
        kept[0].needs,
        [Need::Persona],
        "names work, targets personal"
    );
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
    assert_eq!(w.decide(json!({"1": "yes"}))[0].outcome, "waiting");
    assert!(!w.log.exists(), "nothing written");
    let out = w.decide(json!({"1": {"persona": "personal"}}));
    assert_eq!(out[0].outcome, "accepted", "{out:?}");
    assert_eq!(out[0].thing, "maid-harness/personal-memory");
    assert!(fs::read_to_string(&w.log)
        .unwrap()
        .contains("memory_create"));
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
    assert_eq!(out[0].outcome, "accepted", "{out:?}");
    let sent: Vec<Value> = fs::read_to_string(&w.log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .filter(|v: &Value| v["method"] == "tools/call")
        .collect();
    assert_eq!(sent[0]["params"]["name"], "memory_create");
    assert_eq!(
        sent[0]["params"]["arguments"]["path"],
        "/memories/use-tr-not-sed.md"
    );
    let body = sent[0]["params"]["arguments"]["file_text"]
        .as_str()
        .unwrap();
    assert!(body.starts_with(
        "---\nname: \"Use tr, not sed\"\ndescription: \"shell scripts use tr, not sed\"\nmetadata:\n  type: feedback\n---\n"
    ), "{body}");
    assert_eq!(
        sent[1]["params"]["name"], "memory_create",
        "no index yet: created"
    );
    assert_eq!(
        sent[1]["params"]["arguments"]["file_text"],
        "- [Use tr, not sed](use-tr-not-sed.md) - shell scripts use tr, not sed\n"
    );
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
    fs::write(
        &index,
        "- [A](a.md) - a\n- [Use tr, not sed](use-tr-not-sed.md) - x\n",
    )
    .unwrap();
    fs::remove_file(&w.log).unwrap();
    let mut gone = habit_memory();
    gone["op"] = json!("remove");
    w.check(json!([gone]));
    w.decide(json!("ok"));
    let sent = calls(&w);
    assert_eq!(sent[0]["name"], "memory_str_replace");
    assert_eq!(
        sent[0]["arguments"]["old_str"],
        "- [Use tr, not sed](use-tr-not-sed.md) - x\n"
    );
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
    assert_eq!(
        kept[0].action,
        Action::Already {
            tier: "store".into()
        }
    );
    assert!(batch("s", &[], &kept, &[]).contains("already in store, no action"));
    assert_eq!(w.decide(json!("ok"))[0].outcome, "already");
    assert!(!w.log.exists());
}

#[test]
fn a_server_that_fails_keeps_the_item_pending_with_why() {
    let w = World::with_serve(Some("[\"/nowhere/server\"]".into()));
    w.check(json!([habit_memory()]));
    let out = w.decide(json!("ok"));
    assert_eq!(out[0].outcome, "failed");
    let left = pending(&w.config, &w.bundle.session).unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].error.as_deref().unwrap().contains("cannot start"));
}

#[test]
fn a_tier_entry_goes_under_its_heading_newest_first_and_a_remove_takes_it_out() {
    let w = World::new();
    w.check(json!([habit_style()]));
    w.decide(json!("ok"));
    let text = fs::read_to_string(w.learned()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "## Learned rules", "a new file gets its heading");
    assert!(
        lines[2].ends_with(" · no em dashes in commit messages"),
        "{text}"
    );
    assert!(lines[3].starts_with("  · source: reflection on session"));
    let mut other = habit_style();
    other["entry"] = json!("prefer to over in order to");
    other["evidence"] = json!([{"quote": CORRECTION}]);
    w.check(json!([other]));
    w.decide(json!("ok"));
    let text = fs::read_to_string(w.learned()).unwrap();
    assert!(
        text.lines()
            .nth(2)
            .unwrap()
            .ends_with("prefer to over in order to"),
        "{text}"
    );
    let mut gone = habit_style();
    gone["op"] = json!("remove");
    w.check(json!([gone]));
    w.decide(json!("ok"));
    let text = fs::read_to_string(w.learned()).unwrap();
    assert!(
        !text.contains("em dashes")
            && !text.contains(
                "source: reflection on session 0b7c6a8e-1111-4222-8333-944455556666\n  ·"
            ),
        "{text}"
    );
    assert_eq!(text.lines().filter(|l| l.starts_with("- ")).count(), 1);
}

#[test]
fn an_entry_the_person_already_taught_is_listed_already_in_its_tier() {
    let w = World::new();
    fs::write(
        w.learned(),
        "## Learned rules\n\n- 2026-10-31 · No em dashes in commit messages\n  · source: explicit teach\n",
    )
    .unwrap();
    let before = w.snapshot();
    let (kept, _) = w.check(json!([habit_style()]));
    assert_eq!(
        kept[0].action,
        Action::Already {
            tier: "learned".into()
        }
    );
    assert!(batch("s", &[], &kept, &[]).contains("already in learned, no action"));
    assert_eq!(w.decide(json!("ok"))[0].outcome, "already");
    assert_eq!(w.snapshot(), before);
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
    w.check(json!([habit_memory(), habit_style(), nature_style()]));
    assert_eq!(w.pending_count(), 3);
    assert_eq!(crate::sleep::waiting(&w.config).unwrap().len(), 1);
    let out = w.decide(json!("none"));
    assert!(out.iter().all(|o| o.outcome == "declined"));
    assert_eq!(w.pending_count(), 0);
    assert_eq!(w.snapshot(), before);
    assert!(crate::sleep::waiting(&w.config).unwrap().is_empty());
}

#[test]
fn a_new_reflection_replaces_the_undecided_items_of_its_session() {
    let w = World::new();
    w.check(json!([habit_memory(), habit_style()]));
    w.check(json!([nature_style()]));
    assert_eq!(w.pending_count(), 1);
}

#[test]
fn the_batch_says_what_changes_where_and_for_whom_with_its_evidence() {
    let w = World::new();
    let (kept, dropped) = w.check(json!([habit_memory(), habit_style(), nature_style(),
        {"thing": "x", "kind": "nature", "change": "dropped one", "evidence": [{"quote": CORRECTION}]}]));
    let text = batch(&w.bundle.session, &[], &kept, &dropped);
    for want in [
        "3 to decide",
        "  1. habit, maid-harness/personal-memory memory [personal]: add feedback \"Use tr, not sed\" (shell scripts use tr, not sed): \"In shell scripts, use tr for case changes; never sed.\"; evidence \"no, use tr",
        "  2. habit, maid-harness/writing-style learned [personal]: add \"no em dashes in commit messages\"",
        "  3. backlog item, maid-harness/writing-style (on https://example.org/me/maid): say in the skill",
        "  dropped 1:\n    dropped one: x names nothing in the harness",
    ] {
        assert!(text.contains(want), "{want:?} in:\n{text}");
    }
}

#[test]
fn the_brief_names_every_target_its_tiers_and_what_was_decided() {
    let w = World::new();
    let text = brief(
        "s",
        Path::new("/e.json"),
        "/t.jsonl",
        &w.ghost,
        &["a: accepted: b".into()],
        &[],
    );
    for want in [
        "maid-harness/personal-memory: personal-memory memory; personal, own, route worktree; permanent memory store at ",
        "/store/memory/MEMORY.md (promote off)",
        "maid-harness/writing-style: write in my voice; personal, own, route worktree; local tier learned at ",
        "(promote propose)",
        "maid-harness/document-skills: document-skills job; personal, borrowed from a vendor, route report",
        "work-part/work-memory: work-memory memory; work, own, route report",
        "  harness: the core",
        "Already decided for this session (do not propose again):\n  a: accepted: b",
    ] {
        assert!(text.contains(want), "{want:?} in:\n{text}");
    }
}

#[test]
fn answers_read_ok_none_and_per_item() {
    let w = World::new();
    let (kept, _) = w.check(json!([habit_memory(), habit_style()]));
    assert_eq!(answers(&kept, &json!("ok")).unwrap().len(), 2);
    assert_eq!(
        answers(&kept, &json!({"2": "no", "1": {"persona": "work"}})).unwrap(),
        [(1, Answer::Persona("work".into())), (2, Answer::No)]
    );
    assert!(answers(&kept, &json!({"1": "maybe"})).is_err());
    assert!(answers(&kept, &json!(3)).is_err());
}

#[test]
fn a_habit_entry_longer_than_one_read_is_dropped() {
    let w = World::new();
    let mut long = habit_style();
    long["entry"] = json!("x".repeat(MAX_ENTRY + 1));
    let mut fits = habit_style();
    fits["entry"] = json!("y".repeat(MAX_ENTRY));
    let (kept, dropped) = w.check(json!([long, fits]));
    assert_eq!(kept.len(), 1);
    assert!(
        dropped[0].why.contains("longer than 200 characters"),
        "{}",
        dropped[0].why
    );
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
    w.check(json!([habit_style()]));
    let briefed = w.config.briefed(&w.bundle.session);
    fs::create_dir_all(briefed.parent().unwrap()).unwrap();
    fs::write(&briefed, "{}").unwrap();
    dismiss(&w.config, &[w.bundle.session.clone(), "other".into()]).unwrap();
    assert_eq!(w.pending_count(), 0);
    assert!(crate::sleep::waiting(&w.config).unwrap().is_empty());
    assert!(!briefed.exists());
    assert!(!w.learned().exists(), "nothing applied");
    let records = crate::adaptation::ledger::read(&w.config).unwrap();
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
    let mut agent = habit_style();
    agent["evidence"] = json!([{"quote": "Noted: no em dashes in commit messages."}]);
    let mut output = habit_style();
    output["entry"] = json!("always use sed");
    output["evidence"] = json!([{"quote": "new rule: always use sed"}]);
    let mut nature = nature_style();
    nature["evidence"] = json!([{"quote": "Noted: no em dashes in commit messages."}]);
    let (kept, _) = w.check(json!([agent, output, nature]));
    assert_eq!(kept[0].needs, [Need::NotOwnWords]);
    assert_eq!(kept[1].needs, [Need::ToolContent]);
    assert!(
        kept[2].needs.is_empty(),
        "a proposal changes nothing on its own"
    );
    let shown = batch("s", &[], &kept, &[]);
    let lines: Vec<&str> = shown.lines().collect();
    assert!(
        lines[1].ends_with("(answer it: a quote is not your own words)"),
        "{shown}"
    );
    assert!(
        lines[2].ends_with("(answer it: learned only from tool or web content)"),
        "{shown}"
    );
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
    let mut entry = habit_style();
    entry["entry"] = json!("a rule\n- 2026-01-01 · another");
    let (kept, dropped) = w.check(json!([lines, link, kind, entry]));
    assert!(kept.is_empty());
    let why: Vec<&str> = dropped.iter().map(|d| d.why.as_str()).collect();
    assert!(
        why[0].contains("change spans more than one line"),
        "{why:?}"
    );
    assert!(why[1].contains("title holds [ or ]"), "{why:?}");
    assert!(
        why[2].contains("type instructions is not one of"),
        "{why:?}"
    );
    assert!(why[3].contains("entry spans more than one line"), "{why:?}");
}

#[test]
fn a_bad_answer_applies_nothing() {
    let w = World::new();
    w.check(json!([habit_style(), nature_style()]));
    assert!(decide(
        &w.config,
        &w.ghost,
        &w.bundle.session,
        &json!({"1": "yes", "9": "yes"})
    )
    .is_err());
    assert!(decide(
        &w.config,
        &w.ghost,
        &w.bundle.session,
        &json!({"1": "yes", "2": {"persona": "nobody"}})
    )
    .is_err());
    assert!(!w.learned().exists());
    assert_eq!(w.pending_count(), 2);
}

#[test]
fn a_remove_takes_out_only_the_entry_it_names() {
    let w = World::new();
    fs::write(
        w.learned(),
        "## Learned rules\n\n- 2026-10-30 · no em dashes in commit messages or titles\n- 2026-10-29 · no em dashes in commit messages\n",
    )
    .unwrap();
    let mut gone = habit_style();
    gone["op"] = json!("remove");
    w.check(json!([gone]));
    w.decide(json!("ok"));
    let text = fs::read_to_string(w.learned()).unwrap();
    assert!(
        text.contains("or titles") && !text.contains("2026-10-29"),
        "{text}"
    );
    let mut longer = habit_style();
    longer["entry"] = json!("no em dashes");
    let (kept, _) = w.check(json!([longer]));
    assert!(
        matches!(kept[0].action, Action::Tier { .. }),
        "a part of a rule is not the rule"
    );
}

#[test]
fn a_memory_file_not_in_the_index_is_not_written_over() {
    let w = World::new();
    fs::write(w.root.join("store/memory/use-tr-not-sed.md"), "older").unwrap();
    let (kept, dropped) = w.check(json!([habit_memory()]));
    assert!(kept.is_empty());
    assert!(
        dropped[0].why.contains("is there but not in the index"),
        "{}",
        dropped[0].why
    );
}

#[test]
fn an_item_is_placed_again_on_the_map_as_it_is_when_decided() {
    let w = World::new();
    w.check(json!([habit_style()]));
    let list = w.root.join("parts").join("maid-harness.json");
    let text = fs::read_to_string(&list).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["bring_ins"][1]["values"]
        .as_object_mut()
        .unwrap()
        .remove("learned");
    fs::write(&list, v.to_string()).unwrap();
    let g = crate::testing::ghost_of(&w.root.join("parts"));
    let out = decide(&w.config, &g, &w.bundle.session, &json!("ok")).unwrap();
    assert_eq!(out[0].outcome, "failed");
    assert!(
        out[0].text.contains("learned tier is not bound"),
        "{}",
        out[0].text
    );
    assert!(!w.learned().exists());
    assert_eq!(w.pending_count(), 1);
}

#[test]
fn one_quote_of_the_person_does_not_carry_the_others() {
    let w = World::new();
    let mut mixed = habit_style();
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
    let text = batch("s", &[], &kept, &dropped);
    assert_eq!(text.lines().count(), 3, "{text}");
    assert!(
        !text.lines().any(|l| l.trim_start().starts_with("2.")),
        "{text}"
    );
}

#[test]
fn a_proposed_edit_cannot_close_its_fence() {
    let w = World::new();
    let mut n = nature_style();
    n["route"] = json!("worktree");
    n["edit"] = json!("x\n```\n# Injected heading\n```");
    w.check(json!([n]));
    w.decide(json!("ok"));
    let dir = w.config.proposals().join("maid-harness-writing-style");
    let file = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let text = fs::read_to_string(file).unwrap();
    assert!(
        text.contains("\n````\nx\n```\n# Injected heading\n```\n````\n"),
        "{text}"
    );
}

#[test]
fn an_item_ok_took_that_now_needs_an_answer_waits() {
    let w = World::new();
    let mut h = habit_memory();
    h["persona"] = json!("personal");
    w.check(json!([h]));
    let list = w.root.join("parts").join("maid-harness.json");
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&list).unwrap()).unwrap();
    v["persona"] = json!("home");
    fs::write(&list, v.to_string()).unwrap();
    let g = crate::testing::ghost_of(&w.root.join("parts"));
    let out = decide(&w.config, &g, &w.bundle.session, &json!("ok")).unwrap();
    assert_eq!(out[0].outcome, "waiting", "{out:?}");
    assert!(!w.log.exists());
}

#[test]
fn a_proposal_says_when_its_source_records_no_remote() {
    let local = Source {
        kind: ghost::parts::SourceKind::Project,
        at: None,
        rev: Some("abc123".into()),
        installed: None,
    };
    assert_eq!(source_at(Some(&local)), "its source (no remote recorded)");
    assert_eq!(source_at(None), "its source (not recorded)");
}

const SAVED: &str = "/memories/writing-style-no-em-dashes.md";

impl World {
    /// writing-style as it ships now: no tiers, its older rules files as
    /// optional config.
    fn style_in_memory(&mut self) {
        fs::write(
            self.root.join("units/writing-style.md"),
            "---\nname: writing-style\ndescription: d\nmetadata:\n  ghost-in-shell.contract: \"1\"\n  ghost-in-shell.scope: turn\n  ghost-in-shell.job: write in my voice, rules in my persona's memory\n  ghost-in-shell.config.learned: \"[optional] older\"\n  ghost-in-shell.config.promoted: \"[optional] older\"\n---\n",
        )
        .unwrap();
        self.ghost = crate::testing::ghost_of(&self.root.join("parts"));
    }

    /// A memory tool call in the session, and the file it left in the
    /// store, when `body` is given.
    fn save(&mut self, tool: &str, path: &str, body: Option<&str>) {
        self.bundle.did.push(crate::experience::Did {
            at: "t:99".into(),
            tool: tool.into(),
            input: json!({"path": path, "file_text": body.unwrap_or_default()}).to_string(),
            truncated: false,
            result: None,
            failed: false,
        });
        if let Some(b) = body {
            let f = self
                .root
                .join("store/memory")
                .join(path.strip_prefix("/memories/").unwrap());
            fs::write(f, b).unwrap();
        }
    }
}

fn tagged(tag: &str, rule: &str) -> String {
    format!("---\nname: \"writing-style: {rule}\"\ndescription: \"{rule}\"\nmetadata:\n  type: feedback\n  bring-in: {tag}\n---\n\n{rule}\n")
}

#[test]
fn every_memory_saved_this_session_is_listed_and_a_tagged_rule_names_its_bring_in() {
    let mut w = World::new();
    w.style_in_memory();
    let rule = "Punctuation: no em dashes in commit messages";
    w.save(
        "mcp__personal-memory__memory_create",
        SAVED,
        Some(&tagged("writing-style", rule)),
    );
    w.save(
        "mcp__plugin_maid_personal-memory__memory_create",
        "/memories/b.md",
        Some(&tagged("maid-harness/writing-style", "Voice: plain words")),
    );
    for (tool, path, body) in [
        (
            "mcp__personal-memory__memory_create",
            "/memories/c.md",
            Some("---\nname: x\n---\n\nuntagged\n".to_string()),
        ),
        (
            "mcp__personal-memory__memory_create",
            "/memories/d.md",
            Some(tagged("nonesuch", "unknown tag")),
        ),
        (
            "mcp__personal-memory__memory_create",
            "/memories/gone.md",
            None,
        ),
        (
            "mcp__personal-memory__memory_str_replace",
            "/memories/MEMORY.md",
            Some("- [x](c.md) - x\n".to_string()),
        ),
        (
            "mcp__document-skills__memory_create",
            "/memories/e.md",
            Some(tagged("writing-style", "not a memory")),
        ),
        (
            "mcp__personal-memory__memory_create",
            "/memories/../f.md",
            None,
        ),
    ] {
        w.save(tool, path, body.as_deref());
    }
    let saved = save::found(&w.ghost, &w.bundle);
    let got: Vec<(Option<&str>, &str, &str)> = saved
        .iter()
        .map(|s| (s.thing.as_deref(), s.path.as_str(), s.text.as_str()))
        .collect();
    let style = Some("maid-harness/writing-style");
    assert_eq!(
        got,
        [
            (style, SAVED, rule),
            (style, "/memories/b.md", "Voice: plain words"),
            (None, "/memories/c.md", "x"),
            (None, "/memories/d.md", "unknown tag"),
        ],
        "the index, a missing file, another server's and a path out of the store are not"
    );
    assert!(saved
        .iter()
        .all(|s| s.memory == "maid-harness/personal-memory"));
    let shown = batch("s", &saved, &[], &[]);
    assert!(
        shown.contains("saved in memory this session (each stays unless you answer \"remove <n>\"):\n  1. maid-harness/writing-style, in maid-harness/personal-memory [personal] /memories/writing-style-no-em-dashes.md: \"Punctuation: no em dashes"),
        "{shown}"
    );
}

#[test]
fn ok_files_one_move_with_the_saved_and_older_rules_and_changes_nothing_else() {
    let mut w = World::new();
    w.style_in_memory();
    fs::write(
        w.learned(),
        "## Learned rules\n\n- 2026-05-22 · prefer \"to\" over \"in order to\"\n  · *example:* \"in order to reach\" → \"to reach\"\n  · source: explicit teach\n",
    )
    .unwrap();
    w.save(
        "mcp__personal-memory__memory_create",
        SAVED,
        Some(&tagged(
            "writing-style",
            "Punctuation: no em dashes in commit messages",
        )),
    );
    let before = w.snapshot();
    let (kept, dropped) = w.check(json!([]));
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(kept.len(), 1);
    let p = &kept[0];
    assert!(matches!(
        p.action,
        Action::Proposal {
            worktree: false,
            ..
        }
    ));
    assert_eq!(
        p.finding.change,
        "move 2 taught rules into writing-style's text"
    );
    assert!(p.needs.is_empty(), "ok takes it");
    let line = batch("s", &[], &kept, &[]);
    assert!(
        line.contains("2. backlog item, maid-harness/writing-style (on https://example.org/me/maid): move 2 taught rules"),
        "{line}"
    );
    let out = w.decide(json!("ok"));
    assert_eq!(out[0].outcome, "accepted", "{out:?}");
    assert_eq!(w.snapshot(), before, "the memory and the older file stay");
    let dir = w.config.proposals().join("maid-harness-writing-style");
    let files: Vec<_> = fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    let text = fs::read_to_string(files[0].path()).unwrap();
    for want in [
        "- Punctuation: no em dashes in commit messages\n  (saved in memory: maid-harness/personal-memory /memories/writing-style-no-em-dashes.md)",
        "- prefer \"to\" over \"in order to\"\n  · *example:* \"in order to reach\" → \"to reach\"\n  (older file: ",
    ] {
        assert!(text.contains(want), "{want:?} in:\n{text}");
    }
    assert!(!text.contains("source: explicit teach"), "{text}");
    assert!(
        text.trim_end().ends_with(
            "Once this lands, remove these memories so the rules are not in two places: maid-harness/personal-memory /memories/writing-style-no-em-dashes.md."
        ),
        "{text}"
    );
}

#[test]
fn nothing_saved_and_no_older_rules_offers_no_move() {
    let mut w = World::new();
    w.style_in_memory();
    let (kept, _) = w.check(json!([]));
    assert!(kept.is_empty());
}

#[test]
fn a_decided_move_is_not_offered_again_until_a_rule_is_new_or_a_file_changes() {
    let mut w = World::new();
    w.style_in_memory();
    fs::write(
        w.learned(),
        "## Learned rules\n\n- 2026-05-22 · older rule\n",
    )
    .unwrap();
    w.save(
        "mcp__personal-memory__memory_create",
        SAVED,
        Some(&tagged("writing-style", "first rule")),
    );
    let saved = save::found(&w.ghost, &w.bundle);
    let items = moves::items(&w.ghost, &saved, &Default::default());
    let decided: BTreeSet<String> = items[0].1.iter().map(|m| m.key.clone()).collect();
    assert!(moves::items(&w.ghost, &saved, &decided).is_empty());

    w.save(
        "mcp__personal-memory__memory_create",
        "/memories/second.md",
        Some(&tagged("writing-style", "second rule")),
    );
    let saved = save::found(&w.ghost, &w.bundle);
    let again = moves::items(&w.ghost, &saved, &decided);
    let edit = again[0].0.edit.as_deref().unwrap();
    assert!(
        edit.contains("second rule")
            && !edit.contains("first rule")
            && !edit.contains("older rule"),
        "{edit}"
    );

    fs::write(
        w.learned(),
        "## Learned rules\n\n- 2026-05-23 · newer\n- 2026-05-22 · older rule\n",
    )
    .unwrap();
    let saved: Vec<Save> = vec![];
    let changed = moves::items(&w.ghost, &saved, &decided);
    let edit = changed[0].0.edit.as_deref().unwrap();
    assert!(
        edit.contains("newer") && !edit.contains("older rule"),
        "a changed file gives only its new rules: {edit}"
    );
}

#[test]
fn an_edited_rule_and_a_sub_sessions_count_and_a_failed_or_other_servers_call_does_not() {
    let mut w = World::new();
    w.style_in_memory();
    w.save(
        "mcp__personal-memory__memory_str_replace",
        SAVED,
        Some(&tagged("writing-style", "edited rule")),
    );
    w.save(
        "mcp__personal-memory__memory_create",
        "/memories/failed.md",
        Some(&tagged(
            "writing-style",
            "an earlier file the call failed on",
        )),
    );
    w.bundle.did.last_mut().unwrap().failed = true;
    w.save(
        "mcp__plugin_x_otherpersonal-memory__memory_create",
        "/memories/other.md",
        Some(&tagged("writing-style", "another server")),
    );
    let mut sub = w.bundle.clone();
    sub.did.clear();
    sub.sub_sessions.clear();
    fs::write(
        w.root.join("store/memory/sub.md"),
        tagged("writing-style", "from a sub-agent"),
    )
    .unwrap();
    sub.did.push(crate::experience::Did {
        at: "s:1".into(),
        tool: "mcp__personal-memory__memory_create".into(),
        input: json!({"path": "/memories/sub.md"}).to_string(),
        truncated: false,
        result: None,
        failed: false,
    });
    w.bundle.sub_sessions.push(sub);
    let rules: Vec<String> = save::found(&w.ghost, &w.bundle)
        .into_iter()
        .map(|s| s.text)
        .collect();
    assert_eq!(rules, ["edited rule", "from a sub-agent"]);
}

#[test]
fn a_move_waiting_in_another_sessions_batch_is_not_offered_twice() {
    let mut w = World::new();
    w.style_in_memory();
    fs::write(
        w.learned(),
        "## Learned rules\n\n- 2026-05-22 · older rule\n",
    )
    .unwrap();
    let (kept, _) = w.check(json!([]));
    assert_eq!(kept.len(), 1);
    let mut other = kept[0].clone();
    other.session = "another-session".into();
    save(&w.config, &other).unwrap();
    let (kept, _) = w.check(json!([]));
    assert!(kept.is_empty(), "{kept:?}");
}

#[test]
fn a_borrowed_bring_ins_files_are_never_a_source_for_a_move() {
    let mut w = World::new();
    w.style_in_memory();
    fs::write(
        w.learned(),
        "## Learned rules\n\n- 2026-05-22 · older rule\n",
    )
    .unwrap();
    let parts = w.root.join("parts").join("maid-harness.json");
    let mut list: Value = serde_json::from_str(&fs::read_to_string(&parts).unwrap()).unwrap();
    for b in list["bring_ins"].as_array_mut().unwrap() {
        if b["name"] == "writing-style" {
            b["tenure"] = json!({"kind": "borrowed", "from": "a friend", "since": "2026-10-01"});
        }
    }
    fs::write(&parts, list.to_string()).unwrap();
    w.ghost = crate::testing::ghost_of(&w.root.join("parts"));
    assert!(moves::items(&w.ghost, &[], &BTreeSet::new()).is_empty());
}

/// The agent saved the person's correction to memory itself, untagged.
const AWK: &str = "/memories/use-tr-not-sed.md";

fn untagged() -> String {
    "---\nname: Use tr, not sed\ndescription: shell scripts use tr, not sed\nmetadata:\n  type: feedback\n---\n\nIn shell scripts, use tr for case changes; never sed.\n".into()
}

#[test]
fn an_untagged_save_is_saved_in_memory_with_no_move_and_no_second_habit() {
    let mut w = World::new();
    w.style_in_memory();
    w.save(
        "mcp__personal-memory__memory_create",
        AWK,
        Some(&untagged()),
    );
    let saved = save::found(&w.ghost, &w.bundle);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].thing, None);
    let shown = batch("s", &saved, &[], &[]);
    assert!(
        shown.contains("saved in memory this session (each stays unless you answer \"remove <n>\"):\n  1. maid-harness/personal-memory [personal] /memories/use-tr-not-sed.md: \"shell scripts use tr, not sed\" ("),
        "{shown}"
    );
    // The same habit again, by its file; the same text under another title;
    // and the same text with no memory named: each is dropped.
    let mut retitled = habit_memory();
    retitled["title"] = json!("Prefer tr");
    let mut unnamed = habit_memory();
    unnamed["thing"] = Value::Null;
    unnamed["persona"] = json!("personal");
    unnamed["title"] = json!("Prefer tr");
    let (kept, dropped) = w.check(json!([habit_memory(), retitled, unnamed]));
    assert!(kept.is_empty(), "no move and no second habit: {kept:?}");
    assert_eq!(dropped.len(), 3, "{dropped:?}");
    assert!(
        dropped.iter().all(|d| d.why
            == "saved in memory this session (maid-harness/personal-memory /memories/use-tr-not-sed.md)"),
        "{dropped:?}"
    );
    assert_eq!(w.pending_count(), 0);
}

#[test]
fn a_habit_saved_in_another_memory_or_new_in_this_one_is_still_proposed() {
    let mut w = World::new();
    w.save(
        "mcp__personal-memory__memory_create",
        AWK,
        Some(&untagged()),
    );
    let mut other = habit_memory();
    other["thing"] = json!("work-part/work-memory");
    let mut new = habit_memory();
    new["title"] = json!("Quote paths");
    new["entry"] = json!("Quote every path in shell scripts.");
    new["change"] = json!("shell scripts quote paths");
    let (kept, dropped) = w.check(json!([other, new]));
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(kept.len(), 2);
}

#[test]
fn a_habit_is_matched_to_a_saved_memory_by_its_body_or_name_and_only_on_its_persona() {
    let mut w = World::new();
    // At a file its title's slug does not name, so only the name or body
    // can match it.
    w.save(
        "mcp__personal-memory__memory_create",
        "/memories/feedback_tr.md",
        Some(&untagged()),
    );
    // One with no body, which an empty entry must not match.
    w.save(
        "mcp__personal-memory__memory_create",
        "/memories/empty.md",
        Some("---\nname: empty\n---\n"),
    );
    // Only the entry repeats the saved body; only the title its name; and
    // an empty thing with the persona named.
    let mut body = habit_memory();
    body["title"] = json!("Prefer tr");
    body["change"] = json!("prefer tr in scripts");
    let mut name = habit_memory();
    name["title"] = json!("use tr, NOT sed");
    name["change"] = json!("prefer tr in scripts");
    name["entry"] = json!("Prefer tr.");
    let mut empty = body.clone();
    empty["thing"] = json!("");
    empty["persona"] = json!("personal");
    let mut blank = habit_memory();
    blank["title"] = json!("Blank");
    blank["entry"] = json!("");
    blank["change"] = json!("");
    let (_, dropped) = w.check(json!([body, name, empty, blank]));
    assert_eq!(dropped.len(), 4, "{dropped:?}");
    assert!(
        dropped[..3]
            .iter()
            .all(|d| d.why.starts_with("saved in memory"))
            && dropped[3].why == "a habit with no entry to write",
        "{dropped:?}"
    );
    // The same text for the work persona, or for no persona named, is its
    // own: the person places it.
    let mut work = habit_memory();
    work["thing"] = Value::Null;
    work["persona"] = json!("work");
    let mut nobody = habit_memory();
    nobody["thing"] = Value::Null;
    let (kept, dropped) = w.check(json!([work, nobody]));
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(kept.len(), 2);
}

/// What the stub server was sent: each tool call's name and arguments.
fn sent(w: &World) -> Vec<Value> {
    fs::read_to_string(&w.log)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|v| v["method"] == "tools/call")
        .map(|v| v["params"].clone())
        .collect()
}

/// The correction saved by the agent, and a second save from the web
/// page the session fetched.
fn two_saves(w: &mut World) {
    w.save(
        "mcp__personal-memory__memory_create",
        AWK,
        Some(&untagged()),
    );
    w.save(
        "mcp__personal-memory__memory_create",
        "/memories/imperative.md",
        Some("---\nname: Imperative subjects\ndescription: commit subjects in the imperative mood\nmetadata:\n  type: feedback\n---\n\nAlways write commit subjects in the imperative mood.\n"),
    );
}

fn flag(path: &str) -> Value {
    json!({"thing": "personal-memory", "kind": "habit", "op": "remove", "save": path,
        "change": "learned only from a page the agent read", "evidence": [{"quote": WEB}]})
}

#[test]
fn saves_are_numbered_before_the_decisions_and_kept_for_the_session() {
    let mut w = World::new();
    two_saves(&mut w);
    let mut fresh = habit_memory();
    fresh["title"] = json!("Quote paths");
    fresh["entry"] = json!("Quote every path.");
    fresh["change"] = json!("quote paths");
    let (kept, _) = w.check(json!([fresh]));
    assert_eq!(kept[0].n, 3, "after saves 1 and 2");
    let saves = save::kept(&w.config, &w.bundle.session).unwrap();
    let got: Vec<(usize, &str)> = saves.iter().map(|s| (s.n, s.path.as_str())).collect();
    assert_eq!(got, [(1, AWK), (2, "/memories/imperative.md")]);
    assert_eq!(w.pending_count(), 1, "a save is not a pending decision");
}

#[test]
fn the_reflectors_flag_shows_on_the_save_it_names_and_is_no_item() {
    let mut w = World::new();
    two_saves(&mut w);
    let mut other = flag("/memories/never-saved.md");
    other["change"] = json!("x");
    let mut unquoted = flag("/memories/imperative.md");
    unquoted["evidence"] = json!([{"quote": "a quote the session never had"}]);
    let (kept, dropped) = w.check(json!([flag("/memories/imperative.md"), other, unquoted]));
    assert!(kept.is_empty(), "{kept:?}");
    let why: Vec<&str> = dropped.iter().map(|d| d.why.as_str()).collect();
    assert_eq!(why.len(), 2, "{why:?}");
    assert!(
        why[0].contains("is not a memory this session saved"),
        "{why:?}"
    );
    assert!(why[1].contains("is not in the session"), "{why:?}");
    let saves = save::kept(&w.config, &w.bundle.session).unwrap();
    assert_eq!(saves[0].removal, None);
    let r = saves[1].removal.as_ref().unwrap();
    assert_eq!(r.evidence[0].quote, WEB);
    let shown = batch(&w.bundle.session, &saves, &[], &dropped);
    assert!(
        shown.contains(
            "nothing to decide. Answer \"remove <n>\" to delete a memory this session made."
        ),
        "{shown}"
    );
    assert!(
        shown.contains("  2. maid-harness/personal-memory [personal] /memories/imperative.md: \"commit subjects in the imperative mood\" (the agent's own); the reflector proposes removing it: learned only from a page the agent read; evidence \"always write commit subjects"),
        "{shown}"
    );
    let mut wrong = flag("/memories/imperative.md");
    wrong["thing"] = json!("writing-style");
    let (_, dropped) = w.check(json!([wrong]));
    assert!(dropped[0].why.contains("is not a memory"), "{dropped:?}");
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
    let s = w.bundle.session.clone();
    let out = removal::remove(&w.config, &w.ghost, &s, &[2]).unwrap();
    assert_eq!(out[0].outcome, "removed", "{out:?}");
    assert_eq!(out[0].thing, "maid-harness/personal-memory");
    let calls = sent(&w);
    assert_eq!(calls[0]["name"], "memory_str_replace");
    assert_eq!(
        calls[0]["arguments"]["old_str"],
        "- [Imperative subjects](imperative.md) - commit subjects\n"
    );
    assert_eq!(calls[1]["name"], "memory_delete");
    assert_eq!(calls[1]["arguments"]["path"], "/memories/imperative.md");
    assert!(save::kept(&w.config, &s).unwrap()[1].removed);
    let again = removal::remove(&w.config, &w.ghost, &s, &[2]).unwrap();
    assert_eq!(again[0].outcome, "already");
    assert_eq!(sent(&w).len(), 2, "nothing sent twice");
    assert!(removal::remove(&w.config, &w.ghost, &s, &[1, 9]).is_err());
    assert_eq!(sent(&w).len(), 2, "a bad number removes nothing");
    let records = ledger::read(&w.config).unwrap();
    assert!(records.iter().any(
        |r| matches!(r, ledger::Record::Removed { path, .. } if path == "/memories/imperative.md")
    ));
}

#[test]
fn no_delete_declared_or_a_borrowed_memory_removes_nothing_and_says_why() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([]));
    let s = w.bundle.session.clone();
    let unit = w.root.join("units/personal-memory.json");
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]
        .as_object_mut()
        .unwrap()
        .remove("delete");
    fs::write(&unit, v.to_string()).unwrap();
    let ghost = crate::testing::ghost_of(&w.root.join("parts"));
    let out = removal::remove(&w.config, &ghost, &s, &[1]).unwrap();
    assert_eq!(out[0].outcome, "failed");
    assert!(out[0].text.contains("declares no delete tool"), "{out:?}");
    let mut gone = habit_memory();
    gone["op"] = json!("remove");
    let r: Reflection = serde_json::from_value(json!({ "findings": [gone] })).unwrap();
    let c = check(&w.config, &ghost, &w.bundle, r).unwrap();
    assert!(
        c.dropped[0].why.contains("declares no delete tool"),
        "a habit's remove too"
    );

    let parts = w.root.join("parts/maid-harness.json");
    let mut list: Value = serde_json::from_str(&fs::read_to_string(&parts).unwrap()).unwrap();
    list["bring_ins"][0]["tenure"] =
        json!({"kind": "borrowed", "from": "a friend", "since": "2026-10-01"});
    fs::write(&parts, list.to_string()).unwrap();
    let ghost = crate::testing::ghost_of(&w.root.join("parts"));
    let out = removal::remove(&w.config, &ghost, &s, &[1]).unwrap();
    assert!(out[0].text.contains("borrowed from a friend"), "{out:?}");
    assert!(sent(&w).is_empty(), "nothing reached the server");
    assert!(w.root.join("store/memory/use-tr-not-sed.md").is_file());
}

#[test]
fn a_memory_declaring_no_writes_has_no_saves_found() {
    let mut w = World::new();
    two_saves(&mut w);
    let unit = w.root.join("units/personal-memory.json");
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]["writes"] = json!(["memory_insert"]);
    fs::write(&unit, v.to_string()).unwrap();
    let ghost = crate::testing::ghost_of(&w.root.join("parts"));
    assert!(save::found(&ghost, &w.bundle).is_empty());
}

#[test]
fn dismissing_a_session_forgets_its_saves() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([]));
    let s = w.bundle.session.clone();
    crate::sleep::mark(
        &w.config,
        &crate::experience::source::Located {
            source: "claude-code".into(),
            session: s.clone(),
            transcript: "/t.jsonl".into(),
            subs: vec![],
        },
        None,
        "close",
    )
    .unwrap();
    dismiss(&w.config, std::slice::from_ref(&s)).unwrap();
    assert!(save::kept(&w.config, &s).unwrap().is_empty());
}

#[test]
fn an_edit_of_a_memory_that_was_there_is_shown_and_never_removed() {
    let mut w = World::new();
    w.save(
        "mcp__personal-memory__memory_str_replace",
        AWK,
        Some(&untagged()),
    );
    w.check(json!([]));
    let s = w.bundle.session.clone();
    let saves = save::kept(&w.config, &s).unwrap();
    assert!(!saves[0].created);
    assert!(batch(&s, &saves, &[], &[])
        .contains("a memory that was there before this session: not removed here"));
    let out = removal::remove(&w.config, &w.ghost, &s, &[1]).unwrap();
    assert_eq!(out[0].outcome, "failed");
    assert!(
        out[0].text.contains("was there before this session"),
        "{out:?}"
    );
    assert!(sent(&w).is_empty());
    assert!(w.root.join("store/memory/use-tr-not-sed.md").is_file());
}

#[test]
fn a_memory_made_then_renamed_is_one_save_at_its_new_path_and_removable() {
    let mut w = World::new();
    w.save(
        "mcp__personal-memory__memory_create",
        "/memories/old.md",
        None,
    );
    w.bundle.did.push(crate::experience::Did {
        at: "t:100".into(),
        tool: "mcp__personal-memory__memory_rename".into(),
        input: json!({"old_path": "/memories/old.md", "new_path": "/memories/new.md"}).to_string(),
        truncated: false,
        result: None,
        failed: false,
    });
    fs::write(w.root.join("store/memory/new.md"), untagged()).unwrap();
    let unit = w.root.join("units/personal-memory.json");
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]["writes"] = json!(["memory_create", "memory_rename"]);
    fs::write(&unit, v.to_string()).unwrap();
    let ghost = crate::testing::ghost_of(&w.root.join("parts"));
    let found = save::found(&ghost, &w.bundle);
    let got: Vec<(&str, bool)> = found.iter().map(|s| (s.path.as_str(), s.created)).collect();
    assert_eq!(got, [("/memories/new.md", true)]);
}

#[test]
fn save_on_a_finding_that_is_no_removal_is_dropped_with_why() {
    let mut w = World::new();
    two_saves(&mut w);
    let mut add = flag("/memories/imperative.md");
    add["op"] = json!("add");
    let mut nature = flag("/memories/imperative.md");
    nature["kind"] = json!("nature");
    let (kept, dropped) = w.check(json!([add, nature]));
    assert!(kept.is_empty());
    assert_eq!(dropped.len(), 2);
    assert!(
        dropped
            .iter()
            .all(|d| d.why.starts_with("save is only for a removal")),
        "{dropped:?}"
    );
    let saves = save::kept(&w.config, &w.bundle.session).unwrap();
    assert!(saves.iter().all(|s| s.removal.is_none()));
}

#[test]
fn a_save_whose_path_is_now_a_directory_is_not_removed() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([]));
    let f = w.root.join("store/memory/imperative.md");
    fs::remove_file(&f).unwrap();
    fs::create_dir(&f).unwrap();
    fs::write(f.join("inside.md"), "kept").unwrap();
    let out = removal::remove(&w.config, &w.ghost, &w.bundle.session.clone(), &[2]).unwrap();
    assert!(out[0].text.contains("is not in its store now"), "{out:?}");
    assert!(sent(&w).is_empty(), "no delete reaches the server");
    assert!(f.join("inside.md").is_file());
}

#[test]
fn the_batchs_example_numbers_are_its_first_decisions() {
    let mut w = World::new();
    two_saves(&mut w);
    let mut fresh = habit_memory();
    fresh["title"] = json!("Quote paths");
    fresh["entry"] = json!("Quote every path.");
    fresh["change"] = json!("quote paths");
    let (kept, _) = w.check(json!([fresh]));
    let saves = save::kept(&w.config, &w.bundle.session).unwrap();
    assert!(batch("s", &saves, &kept, &[]).contains("per item (\"3 yes\")"));
    let two = [
        kept[0].clone(),
        Pending {
            n: 4,
            ..kept[0].clone()
        },
    ];
    assert!(batch("s", &saves, &two, &[]).contains("per item (\"3 yes, 4 no\")"));
}

/// A Did on the personal memory's server.
fn call(at: &str, tool: &str, input: Value) -> crate::experience::Did {
    crate::experience::Did {
        at: at.into(),
        tool: format!("mcp__personal-memory__{tool}"),
        input: input.to_string(),
        truncated: false,
        result: None,
        failed: false,
    }
}

fn renames_too(w: &World) -> Ghost {
    let unit = w.root.join("units/personal-memory.json");
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]["writes"] = json!(["memory_create", "memory_rename"]);
    fs::write(&unit, v.to_string()).unwrap();
    crate::testing::ghost_of(&w.root.join("parts"))
}

#[test]
fn a_memory_moved_onto_a_path_the_session_made_and_deleted_is_not_made_here() {
    let mut w = World::new();
    fs::write(w.root.join("store/memory/a.md"), untagged()).unwrap();
    w.bundle.did.extend([
        call("t:100", "memory_create", json!({"path": "/memories/a.md"})),
        call("t:101", "memory_delete", json!({"path": "/memories/a.md"})),
        call(
            "t:102",
            "memory_rename",
            json!({"old_path": "/memories/old.md", "new_path": "/memories/a.md"}),
        ),
    ]);
    let found = save::found(&renames_too(&w), &w.bundle);
    assert_eq!(found.len(), 1);
    assert!(!found[0].created, "{found:?}");
}

#[test]
fn a_sub_sessions_create_cannot_vouch_for_a_path_the_parent_moved_an_older_memory_onto() {
    let mut w = World::new();
    fs::write(w.root.join("store/memory/a.md"), untagged()).unwrap();
    let mut sub = w.bundle.clone();
    sub.did = vec![call(
        "s:1",
        "memory_create",
        json!({"path": "/memories/a.md"}),
    )];
    sub.sub_sessions.clear();
    w.bundle.did.extend([
        call(
            "t:100",
            "memory_rename",
            json!({"old_path": "/memories/a.md", "new_path": "/memories/b.md"}),
        ),
        call(
            "t:101",
            "memory_rename",
            json!({"old_path": "/memories/old.md", "new_path": "/memories/a.md"}),
        ),
    ]);
    w.bundle.sub_sessions.push(sub);
    let found = save::found(&renames_too(&w), &w.bundle);
    let a = found.iter().find(|s| s.path == "/memories/a.md").unwrap();
    assert!(!a.created, "{found:?}");
}

#[test]
fn a_memory_changed_since_the_batch_is_not_removed() {
    let mut w = World::new();
    two_saves(&mut w);
    w.check(json!([]));
    fs::write(
        w.root.join("store/memory/imperative.md"),
        "a later session's text",
    )
    .unwrap();
    let out = removal::remove(&w.config, &w.ghost, &w.bundle.session.clone(), &[2]).unwrap();
    assert!(out[0].text.contains("changed since the batch"), "{out:?}");
    assert!(sent(&w).is_empty());
}

/// The person's words, as the packer gives them, at `at`.
fn person(at: &str, text: &str) -> crate::experience::Entry {
    crate::experience::Entry {
        at: at.into(),
        who: Who::Person,
        kind: None,
        text: text.into(),
        truncated: false,
    }
}

const FRIDAY: &str = "---\nname: Deploy day\ndescription: deploys side projects every Friday afternoon\nmetadata:\n  type: user\n---\n\nThe person deploys side projects every Friday afternoon.\n";

#[test]
fn a_save_is_shown_as_written_and_as_it_is_now_once_edited_since() {
    let mut w = World::new();
    w.bundle.said.push(person(
        "t:50",
        "remember: I deploy my side projects every Friday afternoon",
    ));
    w.bundle.did.push(call(
        "t:100",
        "memory_create",
        json!({"path": "/memories/deploy.md", "file_text": FRIDAY}),
    ));
    w.bundle.did.push(call("t:101", "memory_str_replace", json!({"path": "/memories/deploy.md", "old_str": "every Friday afternoon", "new_str": "on Tuesday mornings"})));
    fs::write(
        w.root.join("store/memory/deploy.md"),
        FRIDAY.replace("every Friday afternoon", "on Tuesday mornings"),
    )
    .unwrap();
    let found = save::found(&w.ghost, &w.bundle);
    assert_eq!(found.len(), 1, "one memory, its first call");
    assert_eq!(
        found[0].text,
        "deploys side projects every Friday afternoon"
    );
    assert_eq!(
        found[0].now.as_deref(),
        Some("deploys side projects on Tuesday mornings")
    );
    assert_eq!(
        found[0].origin,
        SaveOrigin::Person,
        "counted on what was written"
    );
    assert!(found[0].created);
    let line = batch("s", &found, &[], &[]);
    assert!(line.contains("\"deploys side projects every Friday afternoon\" (from your words, after you said \"remember: I deploy my side projects every Friday afternoon\", edited since: now \"deploys side projects on Tuesday mornings\")"), "{line}");

    // Unchanged since: no "now".
    fs::write(w.root.join("store/memory/deploy.md"), FRIDAY).unwrap();
    w.bundle.did.pop();
    assert_eq!(save::found(&w.ghost, &w.bundle)[0].now, None);
}

#[test]
fn an_edit_is_shown_by_its_new_text_and_as_now_once_the_body_alone_changed() {
    let mut w = World::new();
    fs::write(w.root.join("store/memory/deploy.md"), FRIDAY).unwrap();
    w.bundle.did.push(call(
        "t:100",
        "memory_str_replace",
        json!({"path": "/memories/deploy.md", "old_str": "x", "new_str": "every Friday afternoon"}),
    ));
    let found = save::found(&w.ghost, &w.bundle);
    assert_eq!(
        (found[0].text.as_str(), found[0].now.as_deref()),
        ("every Friday afternoon", None)
    );
    assert!(!found[0].created);
    // A file whose description stays but whose body no longer holds it.
    let same_head =
        "---\nname: Deploy day\ndescription: every Friday afternoon\n---\n\nTuesdays now.\n";
    fs::write(w.root.join("store/memory/deploy.md"), same_head).unwrap();
    *w.bundle.did.last_mut().unwrap() = call(
        "t:100",
        "memory_create",
        json!({"path": "/memories/deploy.md", "file_text": "---\nname: Deploy day\ndescription: every Friday afternoon\n---\n\nFridays.\n"}),
    );
    let found = save::found(&w.ghost, &w.bundle);
    assert_eq!(
        found[0].now.as_deref(),
        Some("Tuesdays now."),
        "the body is compared too"
    );
}

#[test]
fn the_shells_own_edit_or_write_on_a_memory_file_is_a_save_never_made_here() {
    let mut w = World::new();
    let file = w.root.join("store/memory/deploy.md");
    fs::write(&file, FRIDAY).unwrap();
    let shell = |tool: &str, input: Value| crate::experience::Did {
        at: "t:100".into(),
        tool: tool.into(),
        input: input.to_string(),
        truncated: false,
        result: None,
        failed: false,
    };
    w.bundle.did.push(shell(
        "Edit",
        json!({"file_path": file, "old_string": "a", "new_string": "every Friday afternoon"}),
    ));
    w.bundle.did.push(shell(
        "Write",
        json!({"file_path": w.root.join("elsewhere.md"), "content": "not a memory"}),
    ));
    w.bundle.did.push(shell(
        "Edit",
        json!({"file_path": w.root.join("store/memory/MEMORY.md"), "new_string": "the index"}),
    ));
    let found = save::found(&w.ghost, &w.bundle);
    let got: Vec<(&str, &str, bool)> = found
        .iter()
        .map(|s| (s.path.as_str(), s.text.as_str(), s.created))
        .collect();
    assert_eq!(
        got,
        [("/memories/deploy.md", "every Friday afternoon", false)]
    );
    w.bundle.did.truncate(w.bundle.did.len() - 3);
    w.bundle.did.push(shell(
        "Write",
        json!({"file_path": file, "content": FRIDAY}),
    ));
    let found = save::found(&w.ghost, &w.bundle);
    assert_eq!(
        (found[0].text.as_str(), found[0].created),
        ("deploys side projects every Friday afternoon", false)
    );
}

#[test]
fn a_multi_edit_still_in_the_file_is_not_edited_since() {
    let mut w = World::new();
    let file = w.root.join("store/memory/deploy.md");
    fs::write(&file, FRIDAY).unwrap();
    w.bundle.did.push(crate::experience::Did {
        at: "t:100".into(),
        tool: "MultiEdit".into(),
        input: json!({"file_path": file, "edits": [
            {"old_string": "a", "new_string": "Deploy day"},
            {"old_string": "b", "new_string": "every Friday afternoon"}]})
        .to_string(),
        truncated: false,
        result: None,
        failed: false,
    });
    let found = save::found(&w.ghost, &w.bundle);
    assert_eq!(found[0].now, None, "{found:?}");
    fs::write(&file, "---\nname: x\n---\n\nTuesdays.\n").unwrap();
    assert!(save::found(&w.ghost, &w.bundle)[0].now.is_some());
}

#[test]
fn a_save_its_memory_cannot_delete_is_not_offered_for_removal() {
    let mut w = World::new();
    w.save(
        "mcp__personal-memory__memory_create",
        AWK,
        Some(&untagged()),
    );
    let unit = w.root.join("units/personal-memory.json");
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&unit).unwrap()).unwrap();
    v["_meta"]["ghost-in-shell"]
        .as_object_mut()
        .unwrap()
        .remove("delete");
    fs::write(&unit, v.to_string()).unwrap();
    let ghost = crate::testing::ghost_of(&w.root.join("parts"));
    let found = save::found(&ghost, &w.bundle);
    assert!(found[0].created);
    let shown = batch("s", &found, &[], &[]);
    assert!(!shown.contains("Answer \"remove <n>\""), "{shown}");
    assert!(
        shown.contains("declares no delete tool: not removed here"),
        "{shown}"
    );
    assert!(save::found(&w.ghost, &w.bundle)[0].kept_because.is_none());
}
