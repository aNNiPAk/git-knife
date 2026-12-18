use crate::{Drafts, History, Result};
use regex::RegexBuilder;

pub struct Search {
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub fields: [bool; 7],
}
pub struct Matches {
    pub drafts: Drafts,
    pub replacements: usize,
    pub commits: usize,
}

impl Search {
    pub fn run(&self, h: &History, mut drafts: Drafts) -> Result<Matches> {
        if self.find.is_empty() {
            return Err("Enter a search term".into());
        }
        let pattern = if self.regex {
            self.find.clone()
        } else {
            regex::escape(&self.find)
        };
        let re = RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .size_limit(2_000_000)
            .build()
            .map_err(|e| format!("Invalid regular expression: {e}"))?;
        let mut commits = 0;
        let mut replacements = 0;
        let mut budget = 64 * 1024 * 1024usize;
        for c in &h.rows {
            let mut next = drafts.get(&c.hash).unwrap_or(&c.fields).clone();
            let mut changed = false;
            for i in [0, 1, 2, 4, 5] {
                if !self.fields[i] {
                    continue;
                }
                let value = &next[i];
                let mut out = String::new();
                let mut last = 0;
                let mut n = 0;
                for hit in re.captures_iter(value) {
                    let m = hit.get(0).expect("full match");
                    out.push_str(&value[last..m.start()]);
                    if self.regex {
                        hit.expand(&self.replace, &mut out)
                    } else {
                        out.push_str(&self.replace)
                    }
                    if out.len() > budget {
                        return Err("The replacement exceeds 64 MiB".into());
                    }
                    last = m.end();
                    n += 1;
                }
                if n == 0 {
                    continue;
                }
                out.push_str(&value[last..]);
                if out != *value {
                    budget = budget
                        .checked_sub(out.len())
                        .ok_or("Replacement size limit exceeded")?;
                    replacements += n;
                    changed = true;
                    next[i] = out;
                }
            }
            if changed {
                c.validate(&next)?;
                commits += 1;
                if c.fields == next {
                    drafts.remove(&c.hash);
                } else {
                    drafts.insert(c.hash.clone(), next);
                }
            }
        }
        Ok(Matches {
            drafts,
            commits,
            replacements,
        })
    }
}
