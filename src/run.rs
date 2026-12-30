//! Runs other programs: git, and the command line tools of AI services.
use ai_providers::Server;
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c
}

/// Runs to the end, with a time limit. Errors carry the program's own words.
fn run(mut c: Command, input: Option<&str>, limit: Duration) -> Result<String, String> {
    let name = c.get_program().to_string_lossy().into_owned();
    let mut child = c
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{name} is not installed, or not on the PATH"),
            _ => format!("{name}: {e}"),
        })?;
    let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let out = std::thread::spawn(move || {
        let mut b = vec![];
        out.read_to_end(&mut b).ok();
        String::from_utf8_lossy(&b).into_owned()
    });
    let err = std::thread::spawn(move || {
        let mut b = vec![];
        err.read_to_end(&mut b).ok();
        String::from_utf8_lossy(&b).into_owned()
    });
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        let input = input.to_string();
        std::thread::spawn(move || pipe.write_all(input.as_bytes()));
    }
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() > limit => {
                child.kill().ok();
                child.wait().ok();
                return Err(format!("{name} took longer than {} seconds", limit.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if status.success() {
        return Ok(out);
    }
    let said = if err.trim().is_empty() { out } else { err };
    Err(clean(&said).lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"))
}

/// Drops the colour codes that terminal programs print.
fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
        } else if chars.next() == Some('[') {
            while chars.next().is_some_and(|c| !c.is_ascii_alphabetic()) {}
        }
    }
    out.trim().to_string()
}

// ---- git

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Git {
    pub repository: bool,
    pub branch: String,
    pub changed: usize,
    pub ahead: usize,
    pub behind: usize,
    pub remote: Option<String>,
    pub tracks: bool,
}

pub fn git(folder: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = command("git");
    // Never wait for a password in a console nobody can see.
    c.current_dir(folder).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0");
    run(c, None, Duration::from_secs(90))
}

pub fn status(folder: &Path) -> Git {
    // `.git` must be here: a repository further up is not the notes' own.
    if !folder.join(".git").exists() {
        return Git::default();
    }
    let mut s = Git { repository: true, ..Default::default() };
    for line in git(folder, &["status", "--porcelain=v2", "--branch"]).unwrap_or_default().lines() {
        if let Some(b) = line.strip_prefix("# branch.head ") {
            s.branch = b.into();
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            let mut n = ab.split(' ').map(|n| n[1..].parse().unwrap_or(0));
            (s.ahead, s.behind) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
            s.tracks = true;
        } else if !line.starts_with('#') {
            s.changed += 1;
        }
    }
    s.remote = git(folder, &["remote", "get-url", "origin"]).ok().map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
    s
}

pub fn commit(folder: &Path, message: &str) -> Result<String, String> {
    git(folder, &["add", "-A"])?;
    git(folder, &["commit", "-m", message]).map(|_| "Saved to git.".into())
}

pub fn sync(folder: &Path, state: &Git) -> Result<String, String> {
    if state.tracks {
        git(folder, &["pull", "--rebase", "--autostash"]).inspect_err(|_| {
            git(folder, &["rebase", "--abort"]).ok();
        })?;
        git(folder, &["push"])?;
    } else {
        git(folder, &["push", "-u", "origin", &state.branch])?;
    }
    Ok("Synced with the remote.".into())
}

// ---- AI edits

/// Command line tools that bring their own sign-in: id, name, program.
pub const TOOLS: [(&str, &str, &str); 3] =
    [("claude-code", "Claude Code", "claude"), ("codex", "Codex", "codex"), ("opencode", "OpenCode", "opencode")];

pub fn installed(tool: &str) -> bool {
    TOOLS.iter().any(|t| t.0 == tool && find(t.2).is_some())
}

/// The name of a tool or a provider.
pub fn service_name(id: &str) -> &'static str {
    TOOLS.iter().find(|t| t.0 == id).map(|t| t.1).or(ai_providers::find(id).map(|p| p.name)).unwrap_or("AI")
}

const RULES: &str = "Change the Markdown note as asked. Reply with the full new note and nothing else: \
     no comments before or after it, and no code fence around it.";

/// Sends the note and the request to a service and returns the new note. The
/// service gets text only: it is not asked to touch any file.
pub fn edit(service: &str, server: &Server, key: &str, note: &str, request: &str) -> Result<String, String> {
    let limit = Duration::from_secs(600);
    let text = format!("What to do: {request}\n\n--- NOTE ---\n{note}");
    let answer = match TOOLS.iter().find(|t| t.0 == service) {
        Some((_, name, program)) => ask_tool(name, program, &format!("{RULES} Do not use tools or files.\n\n{text}"), limit)?,
        None => ai_providers::ask(service, server, key, RULES, &text, limit)?,
    };
    let answer = unfence(&answer);
    if answer.is_empty() { Err("the answer was empty".into()) } else { Ok(format!("{answer}\n")) }
}

fn ask_tool(name: &str, program: &str, text: &str, limit: Duration) -> Result<String, String> {
    let path = find(program).ok_or(format!("{name} is not installed, or not on the PATH"))?;
    let mut c = command(&path.to_string_lossy());
    c.current_dir(std::env::temp_dir());
    match program {
        "claude" => c.args(["--print"]),
        "codex" => c.args(["exec", "--skip-git-repo-check", "--sandbox", "read-only", "-"]),
        _ => c.args(["run"]),
    };
    let answer = clean(&run(c, Some(text), limit)?);
    Ok(answer.rsplit_once("</think>").map_or(answer.as_str(), |(_, a)| a).trim().to_string())
}

/// Full path of a program on the PATH, with the endings Windows allows.
fn find(program: &str) -> Option<std::path::PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat"] } else { &[""] };
    let mut folders: Vec<_> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    folders.extend(dirs::home_dir().map(|h| h.join(".local").join("bin")));
    folders.iter().flat_map(|f| endings.iter().map(move |e| f.join(format!("{program}{e}")))).find(|p| p.is_file())
}

fn unfence(text: &str) -> &str {
    let inner = ["```markdown\n", "```md\n"].iter().find_map(|f| text.strip_prefix(f));
    inner.and_then(|t| t.strip_suffix("```")).unwrap_or(text).trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_answers() {
        assert_eq!(clean("\u{1b}[32mok\u{1b}[0m\n"), "ok");
        assert_eq!(unfence("```markdown\n# a\n```"), "# a");
        assert_eq!(unfence("# a\n```\nx\n```"), "# a\n```\nx\n```");
    }

    #[test]
    fn git_round_trip() {
        let base = std::env::temp_dir().join(format!("mrkdwn-git-{}", std::process::id()));
        let (notes, remote) = (base.join("notes"), base.join("remote"));
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::create_dir_all(&remote).unwrap();
        assert!(!status(&notes).repository);
        git(&remote, &["init", "--bare"]).unwrap();
        git(&notes, &["init", "-b", "main"]).unwrap();
        git(&notes, &["config", "user.name", "Test"]).unwrap();
        git(&notes, &["config", "user.email", "test@example.com"]).unwrap();
        git(&notes, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();
        std::fs::write(notes.join("a.md"), "x").unwrap();
        assert_eq!(status(&notes).changed, 1);
        commit(&notes, "first").unwrap();
        let s = status(&notes);
        assert_eq!((s.changed, s.tracks, s.branch.as_str()), (0, false, "main"));
        sync(&notes, &s).unwrap();
        std::fs::write(notes.join("a.md"), "y").unwrap();
        commit(&notes, "second").unwrap();
        assert_eq!(status(&notes).ahead, 1);
        sync(&notes, &status(&notes)).unwrap();
        assert_eq!((status(&notes).ahead, status(&notes).tracks), (0, true));
        std::fs::remove_dir_all(base).unwrap();
    }
}
