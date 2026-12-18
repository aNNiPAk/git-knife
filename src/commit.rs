use crate::{Result, git};
use chrono::{DateTime, FixedOffset, SecondsFormat};
use serde::Deserialize;

pub const LABELS: [&str; 7] = [
    "Message",
    "Author name",
    "Author email",
    "Author date",
    "Committer name",
    "Committer email",
    "Committer date",
];
pub type Fields = [String; 7];

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    pub hash: String,
    pub message: Option<String>,
    pub author_name: Option<String>,
    pub author_email: Option<String>,
    pub author_date: Option<String>,
    pub committer_name: Option<String>,
    pub committer_email: Option<String>,
    pub committer_date: Option<String>,
}
impl Edit {
    pub fn overlay(self, original: &Fields) -> Fields {
        let mut next = original.clone();
        let fields = [
            self.message,
            self.author_name,
            self.author_email,
            self.author_date,
            self.committer_name,
            self.committer_email,
            self.committer_date,
        ];
        for (slot, value) in next.iter_mut().zip(fields) {
            if let Some(value) = value {
                *slot = value
            }
        }
        next
    }
}

#[derive(Debug)]
pub struct Commit {
    pub hash: String,
    pub tree: String,
    pub parents: Vec<String>,
    pub fields: Fields,
    pub signed: bool,
    headers: Vec<String>,
}
fn identity(line: &str) -> Result<[String; 3]> {
    let (name, tail) = line.rsplit_once(" <").ok_or("Invalid name")?;
    let (email, stamp) = tail.split_once("> ").ok_or("Invalid email address")?;
    let (seconds, offset) = stamp.split_once(' ').ok_or("Invalid date")?;
    let zone: FixedOffset = offset
        .parse()
        .map_err(|_| format!("Invalid time zone {offset}"))?;
    let when = DateTime::from_timestamp(seconds.parse().map_err(|_| "Invalid date")?, 0)
        .ok_or("Date out of range")?
        .with_timezone(&zone);
    Ok([
        name.into(),
        email.into(),
        when.to_rfc3339_opts(SecondsFormat::Secs, false),
    ])
}
fn stamp(value: &str) -> Result<String> {
    let d = DateTime::parse_from_rfc3339(value)
        .map_err(|_| "Enter a date with a time zone, for example 2026-03-01T10:00:00+03:00")?;
    if d.timestamp_subsec_nanos() != 0 || d.timestamp() < 0 {
        return Err("Use whole seconds and a date in 1970 or later".into());
    }
    Ok(format!("{} {}", d.timestamp(), d.format("%z")))
}

impl Commit {
    pub fn short(&self) -> &str {
        &self.hash[..8]
    }
    fn parse(hash: &str, raw: &str) -> Result<Self> {
        let (header, message) = raw.split_once("\n\n").ok_or("Missing commit header")?;
        let mut headers: Vec<String> = vec![];
        for line in header.split('\n') {
            if line.starts_with(' ') {
                let last = headers.last_mut().ok_or("Unexpected header continuation")?;
                last.push('\n');
                last.push_str(line);
            } else {
                headers.push(line.into())
            }
        }
        let mut signed = false;
        headers.retain(|h| {
            let sig = h.starts_with("gpgsig ") || h.starts_with("gpgsig-sha256 ");
            signed |= sig;
            !sig
        });
        let value = |prefix: &str| {
            headers
                .iter()
                .find_map(|h| h.strip_prefix(prefix))
                .ok_or_else(|| format!("{hash}: missing {prefix}"))
        };
        let tree = value("tree ")?.to_owned();
        let parents = headers
            .iter()
            .filter_map(|h| h.strip_prefix("parent ").map(String::from))
            .collect();
        let [an, ae, ad] = identity(value("author ")?)?;
        let [cn, ce, cd] = identity(value("committer ")?)?;
        Ok(Self {
            hash: hash.to_owned(),
            tree,
            parents,
            fields: [message.into(), an, ae, ad, cn, ce, cd],
            signed,
            headers,
        })
    }
    pub fn validate(&self, f: &Fields) -> Result<()> {
        for (i, s) in f.iter().enumerate() {
            if *s == self.fields[i] {
                continue;
            }
            if s.contains('\0') {
                return Err("NUL is not allowed".into());
            }
            if i == 3 || i == 6 {
                stamp(s)?;
            } else if i != 0
                && (s.trim().is_empty() || s.trim() != s || s.contains(['<', '>', '\n', '\r']))
            {
                return Err(format!("Check the {} field", LABELS[i]));
            }
        }
        if self.headers.iter().any(|h| {
            h.starts_with("mergetag ")
                || (h.starts_with("encoding ") && !h.eq_ignore_ascii_case("encoding UTF-8"))
        }) {
            return Err(format!(
                "{}: cannot rewrite commits with mergetag headers or other encodings",
                self.short()
            ));
        }
        Ok(())
    }
    fn person(&self, f: &Fields, i: usize, old: &str) -> Result<String> {
        let time = if f[i + 2] == self.fields[i + 2] {
            old.rsplit_once("> ").ok_or("Invalid date")?.1.to_owned()
        } else {
            stamp(&f[i + 2])?
        };
        Ok(format!("{} <{}> {}", f[i], f[i + 1], time))
    }
    pub(crate) fn rebuild(
        &self,
        path: &str,
        f: &Fields,
        parents: &[String],
        sign: bool,
    ) -> Result<String> {
        let mut iter = parents.iter();
        let mut header = Vec::new();
        for line in &self.headers {
            header.push(match line.split_once(' ') {
                Some(("parent", _)) => {
                    format!("parent {}", iter.next().ok_or("Parent not found")?)
                }
                Some(("author", _)) => format!("author {}", self.person(f, 1, line)?),
                Some(("committer", _)) => format!("committer {}", self.person(f, 4, line)?),
                _ => line.clone(),
            });
        }
        let expected = format!("{}\n\n{}", header.join("\n"), f[0]);
        if !sign {
            // Preserve uncommon headers and the exact message, including absence of a final LF.
            return Ok(git::run(
                path,
                &["hash-object", "-t", "commit", "-w", "--stdin"],
                &[],
                Some(&expected),
            )?
            .trim()
            .to_owned());
        }
        let mut args = vec!["commit-tree", "-S", &self.tree];
        for parent in parents {
            args.extend(["-p", parent.as_str()]);
        }
        let env = [
            ("GIT_AUTHOR_NAME", f[1].as_str()),
            ("GIT_AUTHOR_EMAIL", &f[2]),
            ("GIT_AUTHOR_DATE", &f[3]),
            ("GIT_COMMITTER_NAME", &f[4]),
            ("GIT_COMMITTER_EMAIL", &f[5]),
            ("GIT_COMMITTER_DATE", &f[6]),
        ];
        let id = git::run(path, &args, &env, Some(&f[0]))?.trim().to_owned();
        let raw = git::run(path, &["cat-file", "commit", &id], &[], None)?;
        let signed = Self::parse(&id, &raw)?;
        if !signed.signed || signed.headers != header || signed.fields[0] != f[0] {
            return Err(
                "Git changed the metadata during signing. The branch has not changed.".into(),
            );
        }
        Ok(id)
    }
}

/// Parse by byte length. Separators such as 0x1e and 0x1f can occur in real messages.
pub(crate) fn batch(path: &str, ids: &[&str]) -> Result<Vec<Commit>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let output = git::run(
        path,
        &["cat-file", "--batch"],
        &[],
        Some(&(ids.join("\n") + "\n")),
    )?;
    let mut rest = output.as_str();
    let mut rows = Vec::with_capacity(ids.len());
    for id in ids {
        let (header, data) = rest
            .split_once('\n')
            .ok_or("Incomplete response from Git")?;
        let len = header
            .strip_prefix(&format!("{id} commit "))
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or("Unknown Git object")?;
        let (raw, tail) = data.split_at_checked(len).ok_or("Incomplete Git object")?;
        rest = tail.strip_prefix('\n').ok_or("Invalid response from Git")?;
        rows.push(Commit::parse(id, raw)?);
    }
    Ok(rows)
}
