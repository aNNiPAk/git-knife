//! Run the local Git executable directly. No shell, checkout or network operations.
use crate::Result;
use std::{
    io::Write,
    process::{Command, Stdio},
    thread,
};

pub fn run(path: &str, args: &[&str], env: &[(&str, &str)], data: Option<&str>) -> Result<String> {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_NAMESPACE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_SHALLOW_FILE",
        "GIT_GRAFT_FILE",
    ] {
        cmd.env_remove(key);
    }
    cmd.arg("-C")
        .arg(path)
        .args(args)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .envs(env.iter().copied())
        .stdin(if data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut process = cmd.spawn().map_err(|e| format!("Cannot start Git: {e}"))?;
    // cat-file can fill stdout before it has consumed all of stdin.
    let (out, write) = thread::scope(|scope| {
        let writer = process
            .stdin
            .take()
            .zip(data)
            .map(|(mut pipe, input)| scope.spawn(move || pipe.write_all(input.as_bytes())));
        (process.wait_with_output(), writer.map(|task| task.join()))
    });
    let out = out.map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if let Some(result) = write {
        result
            .map_err(|_| "Git stream error")?
            .map_err(|e| e.to_string())?;
    }
    String::from_utf8(out.stdout).map_err(|_| {
        "The data is not valid UTF-8. The operation stopped without converting the data.".into()
    })
}
pub fn read(path: &str, args: &[&str]) -> Result<String> {
    Ok(run(path, args, &[], None)?
        .trim_end_matches(['\r', '\n'])
        .to_owned())
}
