# git-knife

Edit commit messages, names, email addresses, and dates on a local Git branch.
You can edit commits on both sides of a merge. The file contents stay the same.

This fork of [TheRealYT/git-knife](https://github.com/TheRealYT/git-knife) uses Rust and GPUI.

## Run from source

Install Git and [Rust](https://rustup.rs/). On Windows, install the Visual Studio C++ build tools and the Windows SDK.
On macOS, install Xcode and the Metal toolchain.
On Linux, install the [build dependencies](.github/workflows/ci.yml) and use a Vulkan driver.

Run this command in the project directory.

```sh
cargo run --locked
```

To open a specific branch, use `cargo run --locked -- /path/to/repo main`.

## Edit a branch

1. Select **Browse** and open a local repository.
2. Select **Branch** and choose a branch.
3. Select a commit and edit its fields. For several commits, use **Find and replace**.
4. Select **Review**. Check the affected commits and signatures.
5. Select **Back up and apply**.

**Find and replace** searches only the commits you loaded. Select **Load all** to search the full history.

Use the calendar or select a number and turn the mouse wheel.
You can also type `DDMMYYYY` and `HHMMSS` without separators.
Use **Tab** or **Left** and **Right** to move between numbers. Use **Up** and **Down** to change a number.
Each date keeps its UTC offset. Select **Advanced** to edit the offsets.
**Copy author date and time** also copies the offset when **Advanced** is on.

Rewritten commits get new IDs and lose their original signatures. You can sign them again during review.
Check with your team before you change shared history. The app does not push changes.

## Restore a branch

Select **Backups**, choose a backup, and select **Restore**.
Select **Back up and restore** to confirm. The app stops if the file contents differ.
