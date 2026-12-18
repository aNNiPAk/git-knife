//! A snapshot is tied to a local branch tip. Pages and previews use that object ID.
pub mod bulk;
mod commit;
mod git;
mod rewrite;
pub use commit::{Commit, Edit, Fields, LABELS};
pub use rewrite::{Change, Outcome, Plan};
use std::collections::BTreeMap;
use std::sync::Arc;
pub type Result<T> = std::result::Result<T, String>;
pub type Drafts = BTreeMap<String, Fields>;
pub const PAGE: usize = 200;

#[derive(Clone, Debug)]
pub struct Backup {
    pub name: String,
    pub target: String,
    pub time: String,
}
#[derive(Clone, Debug)]
pub struct Repository {
    pub path: String,
    pub branch: String,
    pub tip: String,
    pub branches: Vec<String>,
    pub upstream: Option<String>,
    pub backups: Vec<Backup>,
}
#[derive(Clone)]
pub struct History {
    pub repo: Repository,
    pub rows: Vec<Arc<Commit>>,
    pub more: bool,
}

impl Repository {
    pub fn open(path: &str, wanted: Option<&str>) -> Result<Self> {
        if path.is_empty() {
            return Err("Enter the repository path".into());
        }
        let path = git::read(path, &["rev-parse", "--show-toplevel"])?;
        let refs = git::read(
            &path,
            &[
                "for-each-ref",
                "--format=%(refname:strip=2)%09%(objectname)%09%(upstream)%09%(HEAD)%09%(symref)",
                "refs/heads",
            ],
        )?;
        let mut branches = vec![];
        let mut selected = None;
        for line in refs.lines() {
            let parts: Vec<_> = line.split('\t').collect();
            if let [name, tip, upstream, head, ""] = parts.as_slice() {
                branches.push(name.to_string());
                if wanted.map_or(*head == "*", |b| b == *name)
                    || (wanted.is_none() && selected.is_none())
                {
                    selected = Some((
                        name.to_string(),
                        tip.to_string(),
                        (!upstream.is_empty()).then(|| upstream.to_string()),
                    ));
                }
            }
        }
        let (branch, tip, upstream) = selected.ok_or_else(|| {
            wanted.map_or_else(
                || "No local branches with commits".to_owned(),
                |b| format!("Local branch {b} not found"),
            )
        })?;
        let prefix = format!("refs/knife-backup/{branch}/");
        let backups = git::read(
            &path,
            &[
                "for-each-ref",
                "--sort=-refname",
                "--format=%(refname)%09%(objectname)",
                &prefix,
            ],
        )?
        .lines()
        .filter_map(|line| {
            let (name, target) = line.split_once('\t')?;
            let key = name.strip_prefix(&prefix)?;
            if key.contains('/') {
                return None;
            }
            let seconds = key.split('-').next()?.parse().ok()?;
            let time = chrono::DateTime::from_timestamp(seconds, 0)?
                .format("%Y-%m-%d %H:%M:%S UTC")
                .to_string();
            Some(Backup {
                name: name.into(),
                target: target.into(),
                time,
            })
        })
        .collect();
        Ok(Self {
            path,
            branch,
            tip,
            branches,
            upstream,
            backups,
        })
    }
    pub fn page(&self, skip: usize, limit: usize) -> Result<(Vec<Arc<Commit>>, bool)> {
        let ids = git::read(
            &self.path,
            &[
                "rev-list",
                "--topo-order",
                &format!("--skip={skip}"),
                &format!("--max-count={}", limit + 1),
                &self.tip,
                "--",
            ],
        )?;
        let list: Vec<_> = ids.lines().collect();
        let data = commit::batch(&self.path, &list[..list.len().min(limit)])?;
        Ok((data.into_iter().map(Arc::new).collect(), list.len() > limit))
    }
    pub fn history(self) -> Result<History> {
        let (rows, more) = self.page(0, PAGE)?;
        Ok(History {
            repo: self,
            rows,
            more,
        })
    }
}
impl History {
    pub fn load_all(&mut self) -> Result<()> {
        while self.more {
            let (page, more) = self.repo.page(self.rows.len(), 2000)?;
            self.rows.extend(page);
            self.more = more;
        }
        Ok(())
    }
    pub fn drafts(&self, edits: Vec<Edit>) -> Result<Drafts> {
        let index: std::collections::HashMap<_, _> =
            self.rows.iter().map(|c| (&c.hash, &c.fields)).collect();
        let mut drafts = Drafts::new();
        for edit in edits {
            let original = index
                .get(&edit.hash)
                .ok_or_else(|| format!("Commit not found: {}", edit.hash))?;
            if drafts
                .insert(edit.hash.clone(), edit.overlay(original))
                .is_some()
            {
                return Err("Duplicate commit hash in the request".into());
            }
        }
        Ok(drafts)
    }
}
