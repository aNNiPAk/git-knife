use git_knife::{Drafts, History, Repository, bulk::Search};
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
fn dirty_tree_and_index_survive_rewrite_and_restore() {
    let r = Repo::new();
    r.commit("next", "two");
    let h = r.view();
    fs::write(r.0.path().join("start"), "staged").unwrap();
    r.git(&["add", "start"]);
    fs::write(r.0.path().join("start"), "dirty").unwrap();
    let before = r.git(&["status", "--porcelain"]);
    let p = h.preview(&change(&h, 1)).unwrap();
    assert_eq!(p.rewritten_count, 2);
    assert_eq!(p.changes.len(), 2);
    let result = p.apply(true, false).unwrap();
    assert!(result.warning.is_none());
    assert_eq!(r.git(&["rev-parse", &result.backup_ref]), h.repo.tip);
    assert_eq!(
        r.git(&["log", "-1", "--format=%an %aI", "HEAD^"]),
        "New Author 2020-03-05T05:30:00+05:30"
    );
    assert_eq!(r.git(&["diff", "--stat", &h.repo.tip, "HEAD"]), "");
    let restore = r.view().repo.restore(0).unwrap();
    assert_eq!(restore.new_head, h.repo.tip);
    assert_eq!(r.git(&["status", "--porcelain"]), before);
    assert_eq!(r.git(&["show", ":start"]), "staged");
    assert_eq!(
        fs::read_to_string(r.0.path().join("start")).unwrap(),
        "dirty"
    );
    assert_eq!(r.view().repo.backups.len(), 2);
}
#[test]
fn merge_keeps_parent_order_side_branch_and_unaffected_commits() {
    let r = Repo::new();
    r.git(&["checkout", "-b", "topic/nested"]);
    r.commit("feature", "two");
    let side = r.git(&["rev-parse", "HEAD"]);
    r.git(&["checkout", "main"]);
    r.commit("mainfile", "three");
    let left = r.git(&["rev-parse", "HEAD"]);
    r.git(&["merge", "--no-ff", "topic/nested", "-m", "merge"]);
    r.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    r.git(&["checkout", "topic/nested"]);
    let h = r.view();
    let i = h.rows.iter().position(|c| c.hash == side).unwrap();
    let p = h.preview(&change(&h, i)).unwrap();
    assert_eq!(p.rewritten_count, 2);
    assert_eq!(p.published, Some(2));
    p.apply(false, false).unwrap();
    assert_eq!(r.git(&["rev-parse", "HEAD"]), side);
    assert_eq!(r.git(&["rev-parse", "main^1"]), left);
    assert_ne!(r.git(&["rev-parse", "main^2"]), side);
    assert_eq!(r.git(&["diff", "--stat", "origin/main", "main"]), "");
}
#[test]
fn stale_preview_and_changed_tree_restore_are_rejected() {
    let r = Repo::new();
    let h = r.view();
    let p = h.preview(&change(&h, 0)).unwrap();
    p.apply(false, false).unwrap();
    assert!(p.apply(false, false).is_err());
    r.commit("file", "new");
    let current = r.view();
    assert!(current.repo.restore(0).is_err());
    assert_eq!(r.view().repo.tip, current.repo.tip);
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
    h.preview(&change(&h, 0))
        .unwrap()
        .apply(false, false)
        .unwrap();
    assert_eq!(r.view().rows[0].fields[0], message);
    assert!(
        r.git(&["cat-file", "commit", "HEAD"])
            .contains("x-extra preserved")
    );
}
#[test]
fn bulk_composes_and_reverts_literal_dollar_and_groups() {
    let r = Repo::new();
    let h = r.view();
    let mut op = Search {
        find: "OLD".into(),
        replace: "$1".into(),
        regex: false,
        case_sensitive: false,
        fields: [false, false, true, false, false, true, false],
    };
    let first = op.run(&h, Drafts::new()).unwrap();
    assert_eq!((first.commits, first.replacements), (1, 2));
    assert_eq!(first.drafts[&h.repo.tip][2], "$1@example.org");
    op.regex = true;
    op.find = r"\$1(@.*)".into();
    op.replace = "old$1".into();
    assert!(op.run(&h, first.drafts).unwrap().drafts.is_empty());
    op.find = "(".into();
    assert!(op.run(&h, Drafts::new()).is_err());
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
    assert!(r.view().repo.backups.is_empty());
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
    h.preview(&change(&h, 200))
        .unwrap()
        .apply(false, false)
        .unwrap();
    assert_eq!(
        r.git(&["log", "-1", "--format=%an", "HEAD~200"]),
        "New Author"
    );
}
#[test]
fn ssh_signatures_can_be_replaced_or_removed() {
    let r = Repo::new();
    let key = r.0.path().join("testkey");
    assert!(
        Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&key)
            .status()
            .unwrap()
            .success()
    );
    r.git(&["config", "gpg.format", "ssh"]);
    r.git(&["config", "user.signingkey", key.to_str().unwrap()]);
    r.git(&["commit", "--allow-empty", "-S", "-m", "signed"]);
    let h = r.view();
    let p = h.preview(&change(&h, 1)).unwrap();
    assert_eq!(p.signed, 1);
    p.apply(false, true).unwrap();
    let next = r.view();
    assert!(next.rows[0].signed);
    next.preview(&change(&next, 0))
        .unwrap()
        .apply(false, false)
        .unwrap();
    assert!(!r.view().rows[0].signed);
}

#[test]
fn json_runner_requires_reviewed_tip_and_does_not_change_other_fields() {
    let r = Repo::new();
    let tip = r.view().repo.tip;
    let request = serde_json::json!({"path":r.path(),"branch":"main","edits":[{"hash":tip,"committerName":"Editor"}]});
    let run = |args: &[&str]| {
        let mut p = Command::new(env!("CARGO_BIN_EXE_bulk_rewrite"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        p.stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
        p.wait_with_output().unwrap()
    };
    let preview = run(&[]);
    let v: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(v["tip"], tip);
    assert_eq!(v["preview"]["changes"][0]["after"], "Editor");
    assert!(!run(&["--apply", "bogus"]).status.success());
    assert_eq!(r.view().repo.tip, tip);
    let result = run(&["--apply", &tip]);
    assert!(result.status.success());
    let v: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(v["newHead"], r.view().repo.tip);
    assert_eq!(r.git(&["log", "-1", "--format=%an %cn"]), "Alice Editor");
}

#[test]
fn backup_for_branch_with_slash_is_scoped_and_checked() {
    let r = Repo::new();
    r.git(&["branch", "topic/a"]);
    let h = Repository::open(r.path(), Some("topic/a"))
        .unwrap()
        .history()
        .unwrap();
    let applied = h
        .preview(&change(&h, 0))
        .unwrap()
        .apply(false, false)
        .unwrap();
    assert!(r.view().repo.backups.is_empty());
    let repo = Repository::open(r.path(), Some("topic/a")).unwrap();
    assert_eq!(repo.backups.len(), 1);
    r.git(&["update-ref", &applied.backup_ref, &applied.new_head]);
    assert!(repo.restore(0).is_err());
    let after = Repository::open(r.path(), Some("topic/a")).unwrap();
    assert_eq!(after.tip, applied.new_head);
    assert_eq!(after.backups.len(), 1);
}

#[test]
fn merge_itself_can_be_edited_and_parents_do_not_move() {
    let r = Repo::new();
    r.git(&["checkout", "-b", "side"]);
    r.commit("other", "feature");
    r.git(&["checkout", "main"]);
    r.commit("mainfile", "work");
    r.git(&["merge", "--no-ff", "side", "-m", "old merge"]);
    let h = r.view();
    let mut fields = h.rows[0].fields.clone();
    fields[0] = "new merge\n".into();
    let p = h
        .preview(&Drafts::from([(h.repo.tip.clone(), fields)]))
        .unwrap();
    assert_eq!(p.rewritten_count, 1);
    p.apply(false, false).unwrap();
    assert_eq!(r.view().rows[0].parents, h.rows[0].parents);
    assert_eq!(r.view().rows[0].fields[0], "new merge\n");
}
