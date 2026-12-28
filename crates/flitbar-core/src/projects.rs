//! What Flitbar knows about a project folder.

use crate::language::fill;

/// The state of a repository and how its project is started.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Project {
    pub branch: String,
    pub changed: usize,
    pub ahead: usize,
    pub behind: usize,
    pub run: Option<String>,
}

impl Project {
    /// Reads the answer of `git status --porcelain=v2 --branch`.
    pub fn from_status(text: &str) -> Self {
        let mut project = Self::default();
        for line in text.lines() {
            if let Some(branch) = line.strip_prefix("# branch.head ") {
                project.branch = branch.to_owned();
            } else if let Some(counts) = line.strip_prefix("# branch.ab ") {
                let mut counts = counts.split(' ').map(|count| count[1..].parse().unwrap_or(0));
                (project.ahead, project.behind) = (counts.next().unwrap_or(0), counts.next().unwrap_or(0));
            } else if !line.starts_with('#') && !line.is_empty() {
                project.changed += 1;
            }
        }
        project
    }

    /// For example `main, 3 changed, 1 to push`.
    pub fn describe(&self) -> String {
        let parts = [(self.changed, "{} changed"), (self.ahead, "{} to push"), (self.behind, "{} to pull")];
        let parts = parts.iter().filter(|(count, _)| *count > 0).map(|(count, what)| fill(what, &[count]));
        let branch = Some(self.branch.clone()).filter(|branch| !branch.is_empty());
        branch.into_iter().chain(parts).collect::<Vec<_>>().join(", ")
    }
}

/// The usual command to start a project, from the names in its folder and its `package.json`.
/// The result is one of a few fixed commands and never contains text from the project.
pub fn run_command(names: &[String], package: Option<&str>) -> Option<String> {
    let has = |name: &str| names.iter().any(|known| known.eq_ignore_ascii_case(name));
    let scripts = package
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .and_then(|package| package.get("scripts")?.as_object().cloned());
    if let Some(script) = scripts.and_then(|all| ["dev", "start", "serve"].into_iter().find(|s| all.contains_key(*s))) {
        let manager = match () {
            () if has("pnpm-lock.yaml") => "pnpm",
            () if has("yarn.lock") => "yarn",
            () if has("bun.lock") || has("bun.lockb") => "bun",
            () => "npm",
        };
        return Some(format!("{manager} run {script}"));
    }
    let known = [
        ("Cargo.toml", "cargo run"),
        ("go.mod", "go run ."),
        ("manage.py", "python manage.py runserver"),
        ("compose.yaml", "docker compose up"),
        ("docker-compose.yml", "docker compose up"),
    ];
    let command = known.into_iter().find(|(name, _)| has(name)).map(|(_, command)| command);
    let dotnet = || names.iter().any(|name| name.to_lowercase().ends_with(".csproj")).then_some("dotnet run");
    command.or_else(dotnet).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_becomes_a_short_line() {
        let text = "# branch.oid 1234\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -0\n\
                    1 .M N... 100644 100644 100644 a b src/a.rs\n? new.txt\n";
        let project = Project::from_status(text);
        assert_eq!((project.changed, project.ahead, project.behind), (2, 2, 0));
        assert_eq!(project.describe(), "main, 2 changed, 2 to push");
        assert_eq!(Project::from_status("").describe(), "");
        assert_eq!(Project::from_status("# branch.head dev\n").describe(), "dev");
    }

    #[test]
    fn projects_are_started_the_usual_way() {
        let run = |names: &[&str], package| {
            run_command(&names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>(), package)
        };
        let vite = Some(r#"{"scripts":{"build":"vite build","dev":"vite & del *"}}"#);
        assert_eq!(run(&["package.json", "pnpm-lock.yaml"], vite).as_deref(), Some("pnpm run dev"));
        assert_eq!(run(&["package.json"], vite).as_deref(), Some("npm run dev"));
        assert_eq!(run(&["Cargo.toml"], None).as_deref(), Some("cargo run"));
        assert_eq!(run(&["App.csproj"], None).as_deref(), Some("dotnet run"));
        assert_eq!(run(&["package.json"], Some("{")), None);
        assert_eq!(run(&["README.md"], None), None);
    }
}
