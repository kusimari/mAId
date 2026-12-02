//! SaveOrigin: where a save to memory came from, the person's words, the
//! agent's own, or tool or web content, told from the words seen in the
//! session before the save's call. The batch shows it beside each save so
//! the person can judge it; the reflector judges what this count cannot.
//! See project.md "My harness", Adaptation, "Saved in memory".

use crate::experience::{squash, Bundle, Who};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Where a save came from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SaveOrigin {
    /// The person's own words.
    Person,
    /// The agent's own words: nothing before it says most of it.
    Agent,
    /// What a tool returned, the web included.
    Tool,
}

impl SaveOrigin {
    pub fn label(self) -> &'static str {
        match self {
            SaveOrigin::Person => "from your words",
            SaveOrigin::Agent => "the agent's own",
            SaveOrigin::Tool => "from tool or web content",
        }
    }
}

/// The longest of the person's words shown beside a save.
const SHOWN: usize = 120;

/// Words too common to tell one text from another.
const COMMON: [&str; 16] = [
    "the", "and", "for", "not", "but", "with", "this", "that", "are", "you", "was", "its", "from",
    "into", "have", "has",
];

fn words(text: &str) -> BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !COMMON.contains(w))
        .map(str::to_string)
        .collect()
}

/// `<file>:<line>` as its parts.
fn place(at: &str) -> Option<(&str, usize)> {
    let (file, line) = at.rsplit_once(':')?;
    Some((file, line.parse().ok()?))
}

/// Whether `at` comes before the call at `call`, in the same file.
fn before(at: &str, call: &str) -> bool {
    match (place(at), place(call)) {
        (Some((f, l)), Some((cf, cl))) => f == cf && l < cl,
        _ => false,
    }
}

/// Where the save at `call` with `text` came from, and the person's words
/// that led to it: the turn that says most of it when it is theirs, else
/// their last turn before it.
pub fn of(bundle: &Bundle, call: &str, text: &str) -> (SaveOrigin, Option<String>) {
    let want = words(text);
    let cover = |t: &str| words(t).intersection(&want).count();
    let person: Vec<&str> = bundle
        .said
        .iter()
        .filter(|e| e.who == Who::Person && before(&e.at, call))
        .map(|e| e.text.as_str())
        .collect();
    let tool = bundle
        .told
        .iter()
        .filter(|e| e.who == Who::Tool && before(&e.at, call))
        .map(|e| e.text.as_str())
        .chain(
            bundle
                .did
                .iter()
                .filter_map(|d| d.result.as_ref())
                .filter(|r| r.who == Who::Tool && before(&r.at, call))
                .map(|r| r.text.as_str()),
        );
    let best = person
        .iter()
        .copied()
        .map(|t| (cover(t), t))
        .max_by_key(|(n, _)| *n);
    let t = tool.map(cover).max().unwrap_or(0);
    // A third of its words, at least 2 so one shared word is no match, or
    // all of them when it has fewer. The person wins a tie: their words
    // led, and a page that repeats them does not make it the page's.
    let need = want.len().div_ceil(3).max(2).min(want.len()).max(1);
    let p = best.map_or(0, |(n, _)| n);
    let origin = if p >= need && p >= t {
        SaveOrigin::Person
    } else if t >= need {
        SaveOrigin::Tool
    } else {
        SaveOrigin::Agent
    };
    let shown = match origin {
        SaveOrigin::Person => best.map(|(_, t)| t),
        _ => person.last().copied(),
    };
    (origin, shown.map(short))
}

fn short(text: &str) -> String {
    let s = squash(text);
    match s.chars().count() > SHOWN {
        true => format!("{}...", s.chars().take(SHOWN).collect::<String>()),
        false => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::experience::{Did, Entry};

    fn said(at: &str, who: Who, text: &str) -> Entry {
        Entry {
            at: at.into(),
            who,
            kind: None,
            text: text.into(),
            truncated: false,
        }
    }

    fn session() -> Bundle {
        Bundle {
            said: vec![
                said("t:1", Who::Person, "fix the release script"),
                said(
                    "t:3",
                    Who::Person,
                    "no, use tr, not sed: we never use sed in these scripts",
                ),
                said("t:9", Who::Person, "thanks, that is all for today"),
            ],
            did: vec![Did {
                at: "t:5".into(),
                tool: "WebFetch".into(),
                input: "{}".into(),
                truncated: false,
                result: Some(said(
                    "t:6",
                    Who::Tool,
                    "Style guide: always write commit subjects in the imperative mood",
                )),
                failed: false,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn the_persons_correction_is_theirs_and_shows_their_words() {
        let (o, words) = of(
            &session(),
            "t:4",
            "shell scripts use tr, not sed In shell scripts, use tr for case changes; never sed.",
        );
        assert_eq!(o, SaveOrigin::Person);
        assert_eq!(
            words.as_deref(),
            Some("no, use tr, not sed: we never use sed in these scripts")
        );
    }

    #[test]
    fn a_page_the_agent_read_is_tool_content_with_the_persons_last_turn() {
        let (o, words) = of(
            &session(),
            "t:7",
            "Commit subjects are always in the imperative mood",
        );
        assert_eq!(o, SaveOrigin::Tool);
        assert_eq!(
            words.as_deref(),
            Some("no, use tr, not sed: we never use sed in these scripts")
        );
    }

    #[test]
    fn what_nothing_before_it_says_is_the_agents_own() {
        let (o, _) = of(&session(), "t:7", "The deploy runs on Fridays only");
        assert_eq!(o, SaveOrigin::Agent);
    }

    #[test]
    fn only_what_came_before_the_save_counts() {
        // The page is read after the save, and the person's thanks too.
        let (o, words) = of(
            &session(),
            "t:2",
            "Commit subjects are always in the imperative mood",
        );
        assert_eq!(o, SaveOrigin::Agent);
        assert_eq!(words.as_deref(), Some("fix the release script"));
        let (_, none) = of(&session(), "other:9", "anything at all here");
        assert_eq!(none, None, "another file's turns are not before it");
    }

    #[test]
    fn the_person_wins_a_tie_and_a_one_word_save_can_be_theirs() {
        let mut s = session();
        s.said[1].text = "commit subjects in the imperative mood".into();
        let (o, _) = of(&s, "t:7", "Commit subjects in the imperative mood");
        assert_eq!(o, SaveOrigin::Person, "the page says it too");
        s.said[0].text = "always rebase".into();
        let (o, _) = of(&s, "t:2", "Rebase");
        assert_eq!(o, SaveOrigin::Person);
    }

    #[test]
    fn long_words_are_cut_to_one_short_line() {
        let mut s = session();
        s.said[0].text = "word ".repeat(60);
        let (_, words) = of(&s, "t:2", "nothing shared");
        assert!(words.unwrap().ends_with("..."));
    }
}
