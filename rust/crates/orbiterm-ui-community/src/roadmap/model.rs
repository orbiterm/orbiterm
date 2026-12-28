//! What the API says about the roadmap (`v1/roadmap`) and the Build board (`v1/build`), as typed values.

use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub name: String,
    pub tag: i64,
    pub avatar: Option<String>,
    /// Merged tasks.
    pub merges: i64,
}

impl Person {
    pub fn handle(&self) -> String {
        crate::common::handle(&self.name, self.tag)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Round {
    pub n: i64,
    pub ends_at: Option<String>,
    pub top: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Option_ {
    pub id: i64,
    pub title: String,
    pub why: String,
    pub by: Option<Person>,
    pub votes: i64,
    pub mine: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Moved {
    pub id: i64,
    pub title: String,
    pub status: String,
    pub version: Option<String>,
    pub votes: i64,
    pub mine: bool,
}

/// `GET v1/roadmap`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Poll {
    pub round: Round,
    /// How many votes each person has.
    pub votes: i64,
    pub revealed: bool,
    pub voters: i64,
    pub ballot: Vec<Option_>,
    pub moved: Vec<Moved>,
}

impl Poll {
    /// How many votes there are to cast in this round: the votes, or the rows if fewer.
    pub fn need(&self) -> i64 {
        self.votes.min(self.ballot.len() as i64)
    }

    pub fn used(&self) -> i64 {
        self.ballot.iter().filter(|i| i.mine).count() as i64
    }

    pub fn left(&self) -> i64 {
        (self.need() - self.used()).max(0)
    }

    /// Equal votes, equal place (1, 2, 2, 4).
    pub fn rank(&self, votes: i64) -> usize {
        1 + self.ballot.iter().filter(|o| o.votes > votes).count()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LastUpdate {
    pub status: String,
    pub body: String,
    pub at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Idea {
    pub name: String,
    pub tag: i64,
}

/// One task of the board.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub why: String,
    pub size: i64,
    pub platform: String,
    pub votes: i64,
    pub asks: i64,
    pub asked: bool,
    pub locked: bool,
    pub barred: bool,
    pub first: bool,
    pub team: bool,
    pub mine: bool,
    pub following: bool,
    pub day: i64,
    pub days: i64,
    pub pr: Option<i64>,
    pub pr_url: Option<String>,
    pub pr_at: Option<String>,
    pub review_at: Option<String>,
    pub granted_at: Option<String>,
    pub due_at: Option<String>,
    pub version: Option<String>,
    pub by: Option<Person>,
    pub idea: Option<Idea>,
    pub done: Vec<String>,
    pub start: Option<String>,
    pub last_update: Option<LastUpdate>,
    pub updates: i64,
}

impl Task {
    pub fn has_pr(&self) -> bool {
        self.pr.is_some() || self.pr_url.as_deref().is_some_and(|u| !u.is_empty())
    }

    pub fn pr_link(&self) -> String {
        match (&self.pr_url, self.pr) {
            (Some(u), _) if !u.is_empty() => u.clone(),
            (_, Some(n)) => format!("{REPO}/pull/{n}"),
            _ => REPO.to_owned(),
        }
    }

    /// The builder's picture, only when it is a web address.
    pub fn picture(&self) -> Option<&str> {
        if self.team {
            return None;
        }
        self.by.as_ref().and_then(|b| b.avatar.as_deref()).filter(|a| a.starts_with("http://") || a.starts_with("https://"))
    }

    pub fn who_name(&self) -> String {
        if self.team {
            "Atalay".to_owned()
        } else {
            self.by.as_ref().map(|b| b.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| orbiterm_base::t("build.someone"))
        }
    }
}

pub const REPO: &str = "https://github.com/orbiterm/orbiterm";

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MyTask {
    pub id: i64,
    pub day: i64,
    pub days: i64,
    pub due_at: Option<String>,
    pub extended: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Me {
    pub task: Option<MyTask>,
    /// The task asked for and waiting.
    pub request: Option<i64>,
    /// Tasks of yours that were merged.
    pub merges: i64,
    pub github: bool,
}

/// `GET v1/build`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Board {
    pub me: Me,
    pub open: Vec<Task>,
    pub building: Vec<Task>,
    pub review: Vec<Task>,
    pub shipped: Vec<Task>,
    pub shipped_total: Option<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Col {
    Open,
    Build,
    Review,
    Shipped,
}

impl Board {
    pub fn find(&self, id: i64) -> Option<(&Task, Col)> {
        let all = [(&self.open, Col::Open), (&self.building, Col::Build), (&self.review, Col::Review), (&self.shipped, Col::Shipped)];
        all.into_iter().find_map(|(l, k)| l.iter().find(|t| t.id == id).map(|t| (t, k)))
    }

    /// Someone who has a task or a request and has not merged one yet: one at a time.
    pub fn limited(&self) -> bool {
        self.me.merges == 0 && (self.me.task.is_some() || self.me.request.is_some())
    }

    pub fn shipped_count(&self) -> i64 {
        self.shipped_total.unwrap_or(self.shipped.len() as i64)
    }
}

/// An update on a task (`v1/build/<id>/updates`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Update {
    pub id: i64,
    pub status: String,
    pub body: String,
    pub at: String,
    pub by: Option<Person>,
    pub mine: bool,
}

/// One of the three health words; anything else counts as "on_track".
pub fn health(k: &str) -> &'static str {
    orbiterm_cloud::roadmap::STATUSES.iter().copied().find(|s| *s == k).unwrap_or("on_track")
}
