use crate::{Commit, Drafts, Fields, History, LABELS, Repository, Result, git};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Debug)]
pub struct Change {
    pub hash: String,
    pub field: &'static str,
    pub before: String,
    pub after: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub changes: Vec<Change>,
    pub signed: usize,
    pub published: Option<usize>,
    pub rewritten_count: usize,
    #[serde(skip)]
    repo: Repository,
    #[serde(skip)]
    steps: Vec<(Arc<Commit>, Fields)>,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub new_head: String,
    pub backup_ref: String,
    pub rewritten_count: usize,
    pub warning: Option<String>,
}

impl History {
    pub fn preview(&self, drafts: &Drafts) -> Result<Plan> {
        self.repo.check_tip()?;
        let mut steps = vec![];
        let mut changes = vec![];
        let mut affected = HashSet::new();
        let mut seen = 0;
        let mut signed = 0;
        // A topological prefix contains every descendant of each loaded commit.
        for c in self.rows.iter().rev() {
            let f = drafts.get(&c.hash);
            seen += usize::from(f.is_some());
            let fields = f.unwrap_or(&c.fields);
            if *fields == c.fields && !c.parents.iter().any(|id| affected.contains(id)) {
                continue;
            }
            c.validate(fields)?;
            for (i, (a, b)) in c.fields.iter().zip(fields).enumerate() {
                if a != b {
                    changes.push(Change {
                        hash: c.hash.clone(),
                        field: LABELS[i],
                        before: a.clone(),
                        after: b.clone(),
                    });
                }
            }
            signed += usize::from(c.signed);
            affected.insert(c.hash.clone());
            steps.push((c.clone(), fields.clone()));
        }
        if seen != drafts.len() {
            return Err("A selected commit is missing from the history".into());
        }
        if !affected.contains(&self.repo.tip) {
            return Err("No changes to apply".into());
        }
        let published = self.repo.published(&affected);
        Ok(Plan {
            changes,
            signed,
            published,
            rewritten_count: steps.len(),
            repo: self.repo.clone(),
            steps,
        })
    }
}
impl Repository {
    fn branch_ref(&self) -> String {
        format!("refs/heads/{}", self.branch)
    }
    fn check_tip(&self) -> Result<()> {
        if git::read(&self.path, &["rev-parse", "--verify", &self.branch_ref()])? != self.tip {
            return Err(
                "The branch changed. Refresh the history and review your edits again.".into(),
            );
        }
        Ok(())
    }
    fn published(&self, changed: &HashSet<String>) -> Option<usize> {
        let remote = git::read(
            &self.path,
            &[
                "for-each-ref",
                "--count=1",
                "--format=%(refname)",
                "refs/remotes",
            ],
        )
        .ok()?;
        if remote.is_empty() && self.upstream.is_none() {
            return None;
        }
        let mut args = vec!["rev-list", self.tip.as_str(), "--not", "--remotes"];
        if let Some(upstream) = &self.upstream {
            args.push(upstream)
        }
        args.push("--");
        let private = git::read(&self.path, &args).ok()?;
        Some(changed.len() - private.lines().filter(|id| changed.contains(*id)).count())
    }

    fn move_tip(&self, new: &str, count: usize, verify: Option<(&str, &str)>) -> Result<Outcome> {
        if self.tip == new {
            return Err("The branch tip is unchanged".into());
        }
        let tree = |id: &str| {
            git::read(
                &self.path,
                &["rev-parse", "--verify", &format!("{id}^{{tree}}")],
            )
        };
        if tree(&self.tip)? != tree(new)? {
            return Err("File contents differ. The branch has not changed.".into());
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?;
        let backup_ref = format!(
            "refs/knife-backup/{}/{}-{:09}",
            self.branch,
            now.as_secs(),
            now.subsec_nanos()
        );
        let mut tx = format!("start\ncreate {backup_ref} {}\n", self.tip);
        if let Some((name, id)) = verify {
            tx.push_str(&format!("verify {name} {id}\n"));
        }
        tx.push_str(&format!(
            "update {} {new} {}\nprepare\ncommit\n",
            self.branch_ref(),
            self.tip
        ));
        git::run(
            &self.path,
            &[
                "update-ref",
                "--no-deref",
                "-m",
                "git-knife: metadata",
                "--stdin",
            ],
            &[],
            Some(&tx),
        )?;
        Ok(Outcome {
            new_head: new.to_owned(),
            backup_ref,
            rewritten_count: count,
            warning: None,
        })
    }
    pub fn restore(&self, index: usize) -> Result<Outcome> {
        let b = self.backups.get(index).ok_or("Backup not found")?;
        self.check_tip()?;
        self.move_tip(&b.target, 0, Some((&b.name, &b.target)))
    }
}
impl Plan {
    pub fn apply(&self, note: bool, resign: bool) -> Result<Outcome> {
        self.repo.check_tip()?;
        let mut map = HashMap::<String, String>::new();
        let mut new_ids = HashSet::new();
        for (c, fields) in &self.steps {
            let parents: Vec<_> = c
                .parents
                .iter()
                .map(|id| map.get(id).unwrap_or(id).clone())
                .collect();
            let id = c.rebuild(&self.repo.path, fields, &parents, resign && c.signed)?;
            if !new_ids.insert(id.clone())
                || parents.iter().collect::<HashSet<_>>().len() != parents.len()
            {
                return Err(
                    "These edits would combine distinct commits. The branch has not changed."
                        .into(),
                );
            }
            map.insert(c.hash.clone(), id);
        }
        let new = map.get(&self.repo.tip).ok_or("Branch tip not found")?;
        let mut outcome = self.repo.move_tip(new, self.steps.len(), None)?;
        if note
            && let Err(e) = git::read(
                &self.repo.path,
                &[
                    "notes",
                    "--ref=refs/notes/git-knife",
                    "add",
                    "-m",
                    &format!("git-knife · {} commits", self.steps.len()),
                    new,
                ],
            )
        {
            outcome.warning = Some(format!(
                "Git updated the branch but could not add the note: {e}"
            ));
        }
        Ok(outcome)
    }
}
