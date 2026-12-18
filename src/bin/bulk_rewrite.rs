//! Read a single JSON request. The second invocation must name the reviewed tip.
use git_knife::{Edit, Repository, Result};
use serde::Deserialize;
use std::io;
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    path: String,
    branch: String,
    edits: Vec<Edit>,
    #[serde(default)]
    sign: bool,
    #[serde(default)]
    resign: bool,
}
fn execute() -> Result<()> {
    let request: Request =
        serde_json::from_reader(io::stdin().lock()).map_err(|e| format!("JSON error: {e}"))?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut history = Repository::open(&request.path, Some(&request.branch))?.history()?;
    history.load_all()?;
    let plan = history.preview(&history.drafts(request.edits)?)?;
    let tip = &history.repo.tip;
    match args.as_slice() {
        [] => println!("{}", serde_json::json!({"tip":tip,"preview":plan})),
        [mode, expected] if mode == "--apply" && expected == tip => {
            let result = plan.apply(request.sign, request.resign)?;
            println!("{}", serde_json::json!(result));
        }
        _ => {
            return Err(
                "To apply changes, pass --apply and the full tip hash from the preview".into(),
            );
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = execute() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
