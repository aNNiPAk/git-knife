use crate::{Drafts, History, LABELS, Repository, Result, git};
use serde::Serialize;
use std::collections::HashSet;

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
}

impl History {
    pub fn preview(&self, drafts: &Drafts) -> Result<Plan> {
        self.repo.check_tip()?;
        let mut steps = 0;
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
            steps += 1;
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
            rewritten_count: steps,
        })
    }
}
impl Repository {
    fn branch_ref(&self) -> String {
        format!("refs/heads/{}", self.branch)
    }
    fn check_tip(&self) -> Result<()> {
        if git::read(&self.path, &["rev-parse", "--verify", &self.branch_ref()])? != self.tip {
            return Err("The branch changed. Refresh the history and review your edits again.".into());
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
}
