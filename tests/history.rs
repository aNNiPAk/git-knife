use git_knife::{Drafts, History, Repository};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};
use tempfile::{TempDir, tempdir};
struct Repo(TempDir);
impl Repo {
    fn path(&self) -> &str {
        self.0.path().to_str().unwrap()
    }
    fn git(&self, args: &[&str]) -> String {
        self.pipe(args, "")
    }
    fn pipe(&self, args: &[&str], data: &str) -> String {
        let mut p = Command::new("git")
            .current_dir(self.path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        p.stdin.take().unwrap().write_all(data.as_bytes()).unwrap();
        let out = p.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
    }
    fn new() -> Self {
        let r = Self(tempdir().unwrap());
        r.git(&["init", "-b", "main"]);
        r.git(&["config", "user.name", "Alice"]);
        r.git(&["config", "user.email", "old@example.org"]);
        r.git(&["config", "commit.gpgSign", "false"]);
        r.commit("start", "one");
        r
    }
    fn commit(&self, file: &str, msg: &str) {
        fs::write(self.0.path().join(file), msg).unwrap();
        self.git(&["add", file]);
        self.git(&["commit", "-m", msg]);
    }
    fn view(&self) -> History {
        Repository::open(self.path(), Some("main"))
            .unwrap()
            .history()
            .unwrap()
    }
}
fn change(h: &History, i: usize) -> Drafts {
    let c = &h.rows[i];
    let mut f = c.fields.clone();
    f[1] = "New Author".into();
    f[3] = "2020-03-05T05:30:00+05:30".into();
    Drafts::from([(c.hash.clone(), f)])
}
#[test]
fn exact_message_bytes_and_unusual_headers() {
    let r = Repo::new();
    let base = r.git(&["cat-file", "commit", "HEAD"]);
    let (header, _) = base.split_once("\n\n").unwrap();
    let message = "line\u{1e}\n\ncafé\u{1f} without LF  ";
    let raw = format!("{header}\nx-extra preserved\n\n{message}");
    let id = r.pipe(&["hash-object", "-t", "commit", "-w", "--stdin"], &raw);
    r.git(&["update-ref", "refs/heads/main", &id]);
    let h = r.view();
    assert_eq!(h.rows[0].fields[0], message);
}
#[test]
fn invalid_inputs_cannot_move_refs() {
    let r = Repo::new();
    let h = r.view();
    let mut d = change(&h, 0);
    for (i, s) in [(1, "a\nb"), (3, "bad"), (5, " ")] {
        let mut f = h.rows[0].fields.clone();
        f[i] = s.into();
        d.insert(h.repo.tip.clone(), f);
        assert!(h.preview(&d).is_err());
    }
    assert!(Repository::open(r.path(), Some("HEAD")).is_err());
    assert!(h.preview(&Drafts::new()).is_err());
    assert_eq!(r.view().repo.tip, h.repo.tip);
}
#[test]
fn history_beyond_200_and_large_duplex_batch() {
    let r = Repo::new();
    let mut stream = String::new();
    for i in 0..1501 {
        let msg = format!("{i} {}", "x".repeat(90));
        stream.push_str(&format!(
            "commit refs/heads/main\ncommitter A <a@b.c> 1700000000 +0300\ndata {}\n{msg}\n",
            msg.len()
        ));
        if i == 0 {
            stream.push_str("from refs/heads/main^0\n")
        }
        stream.push('\n');
    }
    r.pipe(&["fast-import", "--quiet"], &stream);
    let mut h = r.view();
    assert_eq!(h.rows.len(), 200);
    assert!(h.more);
    h.load_all().unwrap();
    assert_eq!(h.rows.len(), 1502);
    assert_eq!(h.preview(&change(&h, 1501)).unwrap().rewritten_count, 1502);
}
