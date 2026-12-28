//! What the ship sheets decide for themselves (worktree-ship.js): the suggested title, the steps each sheet lists, what the
//! Delete sheet says about the chats, and the words a conflict hands to an AI. The screens draw; this decides.

use orbiterm_base::{t, tp};
use serde::Serialize;

use crate::ship::*;
use crate::ship_ops::{CreatePage, DeletePage};
use crate::text::{and_list, pl, trash_name};

/// A suggested title and where it came from (the key of its hint under `ship.hint`).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Title {
    pub text: String,
    pub hint: String,
}

/// The chat's own title is the PR's; else the one commit's subject; else the branch in words (fix-login becomes Fix login).
/// In streamer mode nothing is made up: the user types it.
pub fn suggest_title(chat_title: &str, create: Option<&CreatePage>, branch: &str, streamer: bool) -> Title {
    if streamer {
        return Title { text: String::new(), hint: t("ship.hint.type") };
    }
    if !chat_title.is_empty() {
        return Title { text: chat_title.into(), hint: t("ship.hint.chat") };
    }
    if let Some(one) = create.map(|c| c.single_commit.as_str()).filter(|s| !s.is_empty()) {
        return Title { text: one.into(), hint: t("ship.hint.commit") };
    }
    let rest = branch.split_once('/').map_or(branch, |(_, r)| r);
    // A run of "-" and "_" is one space; other spacing stays as it is.
    let words = rest.split(['-', '_']).enumerate().filter(|(i, p)| *i == 0 || !p.is_empty()).map(|(_, p)| p).collect::<Vec<_>>().join(" ");
    let words = words.trim();
    let mut cs = words.chars();
    let text = match cs.next() {
        Some(f) => f.to_uppercase().chain(cs).collect(),
        None => branch.to_string(),
    };
    Title { text, hint: t("ship.hint.branch") }
}

/// How a pull request is made from this status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Via {
    /// gh is signed in on a GitHub host.
    Gh,
    /// The host's form in the browser.
    Browser,
    /// Only the push.
    Push,
}

pub fn via(s: &WorktreeStatus) -> Via {
    let kind = s.remote.as_ref().map(|r| r.kind);
    let gh = s.gh_signed_in && matches!(kind, Some(RemoteKind::Github | RemoteKind::Ghe));
    if gh {
        Via::Gh
    } else if matches!(kind, Some(RemoteKind::Github | RemoteKind::Ghe | RemoteKind::Gitlab | RemoteKind::Bitbucket | RemoteKind::Azure | RemoteKind::Gitea)) {
        Via::Browser
    } else {
        Via::Push
    }
}

fn host_name(s: &WorktreeStatus) -> String {
    s.remote.as_ref().map_or_else(|| t("ship.theHost"), |r| r.label())
}

/// The step names the work reports, in order ("commit", "push", "pr"), with the ones that don't apply left out.
pub fn create_step_names(s: &WorktreeStatus) -> Vec<&'static str> {
    let mut v = vec![];
    if s.dirty > 0 {
        v.push("commit");
    }
    v.push("push");
    if via(s) != Via::Push {
        v.push("pr");
    }
    v
}

/// The steps the Create sheet lists, in the same order as `create_step_names`.
pub fn create_steps(s: &WorktreeStatus) -> Vec<String> {
    let mut v = vec![];
    if s.dirty > 0 {
        v.push(tp("ship.step.committing", &[("files", &pl(s.dirty as usize, "file"))]));
    }
    v.push(tp("ship.step.pushing", &[("branch", &s.branch), ("remote", s.remote.as_ref().map_or("origin", |r| r.name.as_str()))]));
    match via(s) {
        Via::Gh => v.push(t("ship.step.creatingPr")),
        Via::Browser => v.push(tp("ship.step.opening", &[("host", &host_name(s))])),
        Via::Push => {}
    }
    v
}

pub fn merge_step_names(s: &WorktreeStatus) -> Vec<&'static str> {
    if s.dirty > 0 { vec!["commit", "merge"] } else { vec!["merge"] }
}

pub fn merge_steps(s: &WorktreeStatus) -> Vec<String> {
    let mut v = vec![];
    if s.dirty > 0 {
        v.push(tp("ship.step.committing", &[("files", &pl(s.dirty as usize, "file"))]));
    }
    v.push(tp("ship.step.merging", &[("branch", &s.branch), ("base", &s.base)]));
    v
}

/// A chat or terminal open in the worktree.
#[derive(Debug, Clone, Serialize)]
pub struct Live {
    pub id: String,
    pub name: String,
    /// "chat" or "terminal".
    pub kind: String,
    pub in_app: bool,
    pub working: bool,
}

/// What the Delete sheet works out from the page and the chats.
#[derive(Debug, Clone, Serialize)]
pub struct DeleteState {
    pub working: Option<Live>,
    pub outside: Option<Live>,
    pub chats: Vec<Live>,
    pub terminals: usize,
    /// The branch would be lost: it isn't safe and the user ticked "also delete the branch".
    pub loses: bool,
    pub only_here: u32,
    /// Something stops the button.
    pub blocked: bool,
}

pub fn delete_state(page: &DeletePage, live: &[Live], delete_branch: bool, locked: bool) -> DeleteState {
    let working = live.iter().find(|x| x.in_app && x.working).cloned();
    let outside = live.iter().find(|x| !x.in_app).cloned();
    let chats: Vec<Live> = live.iter().filter(|x| x.kind == "chat" && x.in_app).cloned().collect();
    let terminals = live.iter().filter(|x| x.kind == "terminal").count();
    let blocked = working.is_some() || outside.is_some() || page.unknown || page.orphans > 0 || !page.nested.is_empty() || locked;
    DeleteState { working, outside, chats, terminals, loses: !page.safe && delete_branch, only_here: page.only_here, blocked }
}

/// What ends or goes, in the words the sheet lists: the chats and terminals, the folder, the branch.
pub fn delete_step_names(s: &WorktreeStatus, st: &DeleteState, page: &DeletePage, delete_branch: bool) -> Vec<&'static str> {
    let mut v = vec![];
    if !st.chats.is_empty() || st.terminals > 0 || st.working.is_some() {
        v.push("end");
    }
    if !s.gone {
        v.push("trash");
    }
    if delete_branch || (page.safe && !s.detached) {
        v.push("branch");
    }
    v
}

pub fn delete_steps(s: &WorktreeStatus, st: &DeleteState, page: &DeletePage, delete_branch: bool) -> Vec<String> {
    let mut v = vec![];
    if !st.chats.is_empty() || st.terminals > 0 {
        let mut parts: Vec<String> = vec![];
        if !st.chats.is_empty() {
            parts.push(if st.chats.len() == 1 { st.chats[0].name.clone() } else { pl(st.chats.len(), "chat") });
        }
        if st.terminals > 0 {
            parts.push(pl(st.terminals, "terminal"));
        }
        v.push(tp("ship.step.ending", &[("what", &and_list(&parts))]));
    }
    if !s.gone {
        v.push(tp("ship.step.trashing", &[("trash", &trash_name())]));
    }
    if delete_branch || (page.safe && !s.detached) {
        v.push(tp("ship.step.deletingBranch", &[("branch", &s.branch)]));
    }
    v
}

/// Why the branch is safe to go (the sheet's sub line).
pub fn delete_why(s: &WorktreeStatus, page: &DeletePage) -> String {
    if let Some(pr) = s.pr.as_ref().filter(|p| p.state == "MERGED") {
        tp("ship.del.whyPr", &[("number", &pr.number.to_string())])
    } else if page.safe_reason == "base" {
        tp("ship.del.whyBase", &[("base", &s.base)])
    } else if page.safe {
        t("ship.del.whyOrigin")
    } else {
        t("ship.del.whyNot")
    }
}

/// The words a conflict hands to the AI (kept English: an AI's instructions are never translated). `scope`: "merge" or "prmerge".
pub fn conflict_prompt(files: &[String], into: &str, remote_name: &str, scope: &str) -> String {
    let fl6 = format!("{}{}", files.iter().take(6).cloned().collect::<Vec<_>>().join(", "), if files.len() > 6 { format!(" and {} more", files.len() - 6) } else { String::new() });
    let wher = if files.is_empty() { " and fix the conflicts".to_string() } else { format!(" and fix the conflicts in {fl6}") };
    if scope == "prmerge" {
        format!("Bring this branch up to date with {into} on {remote_name} (git fetch {remote_name} {into}, then git merge {remote_name}/{into}){wher}. Keep what both sides meant, commit the merge and push.")
    } else {
        format!("Merge {into} into this branch (git merge {into}){wher}. Keep what both sides meant, then commit the merge.")
    }
}

/// What to type to an AI when a check failed on the PR.
pub fn failed_check_prompt(name: Option<&str>, number: u64) -> String {
    let name = name.unwrap_or("failing");
    format!("The {name} check failed on PR #{number}. Read its log (gh pr checks {number}, then gh run view <id> --log-failed), fix the cause, commit and push.")
}
