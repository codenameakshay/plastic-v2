use anyhow::{Result, bail};
use std::borrow::Cow;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/skill_docs.rs"));

const CHAT_SKILLS: &[(&str, &str)] = &[
    ("accessibility", include_str!("../../../skills/plastic-chat/accessibility/SKILL.md")),
    ("brand-safe", include_str!("../../../skills/plastic-chat/brand-safe/SKILL.md")),
    ("compliance", include_str!("../../../skills/plastic-chat/compliance/SKILL.md")),
];

fn guide(path: &str, body: &'static str) -> Cow<'static, str> {
    match path {
        "commands/look.md" => format!("{body}\n\n\
            If a code graphic fails at a requested time, `look` renders the other layers and reports the time, graphic, and error on stderr. Each JSON frame has a `warnings` array. This also applies to both frames produced by `--compare`.\n").into(),
        _ => body.into(),
    }
}

pub fn skill_files() -> Vec<(&'static str, &'static str)> {
    static GUIDES: OnceLock<Vec<(&str, Cow<'static, str>)>> = OnceLock::new();
    GUIDES.get_or_init(|| FILES.iter().map(|(path, body)| (*path, guide(path, body))).collect())
        .iter().map(|(path, body)| (*path, body.as_ref())).collect()
}

fn topic(path: &str) -> &str {
    let filename = path.rsplit('/').next().unwrap_or(path);
    if filename == "SKILL.md" {
        "skill"
    } else {
        filename.trim_end_matches(".md")
    }
}

pub fn get(requested: Option<&str>) -> Result<String> {
    let Some(requested) = requested else {
        let mut out = String::from(
            "# Plastic help\n\nUse `plastic docs TOPIC` to print a guide. Start with `skill`.\n",
        );
        for (title, prefix) in [
            ("Overview", "SKILL.md"),
            ("Commands", "commands/"),
            ("Techniques", "techniques/"),
        ] {
            out.push_str(&format!("\n## {title}\n\n"));
            for (path, _) in FILES.iter().filter(|(path, _)| path.starts_with(prefix)) {
                out.push_str(&format!("- {}\n", topic(path)));
            }
        }
        out.push_str("\n## Chat skills\n\n");
        for (name, _) in CHAT_SKILLS {
            out.push_str(&format!("- {name}\n"));
        }
        return Ok(out);
    };
    let requested = requested.trim_end_matches(".md").to_ascii_lowercase();
    let canonical = match requested.as_str() {
        "render" => "export",
        "projects" | "new" | "import" | "package" | "show" => "project",
        "undo" => "history",
        "open" | "screenshot" => "app",
        "skills" | "doctor" | "mcp" | "docs" => "agents",
        "search" | "transcript" | "transcribe" | "captions" => "audio",
        "music" | "sfx" | "voices" => "voice",
        "probe" | "cutout" | "mattes" => "media",
        "import-premiere" => "premiere",
        "edit" | "set" => "source",
        "grade" => "color-grading",
        _ => requested.as_str(),
    };
    if let Some((_, body)) = CHAT_SKILLS.iter().find(|(name, _)| *name == canonical) {
        return Ok((*body).to_owned());
    }
    if let Some((_, body)) = skill_files().into_iter().find(|(path, _)| topic(path) == canonical) {
        return Ok(body.to_owned());
    }
    bail!("unknown docs topic {requested:?}; run plastic docs for the topic list")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{Parser, error::ErrorKind};

    #[test]
    fn chat_guides_are_listed_and_printed() {
        let index = get(None).unwrap();
        for (name, heading) in [
            ("accessibility", "# Accessibility"),
            ("brand-safe", "# Brand-safe edit"),
            ("compliance", "# Delivery compliance"),
        ] {
            assert!(index.lines().any(|line| line == format!("- {name}")));
            let guide = get(Some(name)).unwrap();
            assert!(guide.lines().any(|line| line == heading));
        }
    }

    #[test]
    fn index_lists_the_new_command_guides() {
        let index = get(None).unwrap();
        for topic in ["generate", "recipes", "proxy", "premiere"] {
            assert!(index.lines().any(|line| line == format!("- {topic}")));
            assert!(get(Some(topic)).unwrap().contains("plastic "));
        }
        assert_eq!(get(Some("import-premiere")).unwrap(), get(Some("premiere")).unwrap());
    }

    #[test]
    fn examples_parse_as_cli_commands() {
        let mut examples = 0;
        for (path, body) in skill_files() {
            for example in examples_in(body) {
                for command in shell_commands(&example)
                    .unwrap_or_else(|error| panic!("{path}: {example}\n{error}"))
                {
                    let first = command.iter().take_while(|token| env_assignment(token)).count();
                    let command = &command[first..];
                    if command.first().is_some_and(|arg| arg == "plastic") && command.len() > 1 {
                        examples += 1;
                        let mut syntax = command.to_vec();
                        // The workflow test resolves the name after the guide's rename.
                        // This syntax test has no project library.
                        if let [_, project, show, target] = syntax.as_mut_slice()
                            && project == "project"
                            && show == "show"
                            && !target.starts_with('-')
                            && !target.contains('/')
                        {
                            *target = "./demo.plastic".into();
                        }
                        match crate::Cli::try_parse_from(syntax) {
                            Ok(_) => {}
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
                                ) => {}
                            Err(e) => panic!("{path}: {example}\n{e}"),
                        }
                    }
                }
            }
        }
        assert!(
            examples >= 50,
            "only found {examples} executable examples across the embedded docs"
        );
    }

    fn examples_in(body: &str) -> Vec<String> {
        let mut fence = None;
        let mut pending = String::new();
        let mut examples = Vec::new();
        for line in body.lines() {
            let line = line.trim_start();
            if let Some(language) = line.strip_prefix("```") {
                if let Some(shell) = fence.take() {
                    if shell && !pending.is_empty() {
                        pending.push('\\');
                        examples.push(std::mem::take(&mut pending));
                    }
                } else {
                    fence = Some(matches!(
                        language.trim(),
                        "sh" | "shell" | "shell-session" | "bash" | "zsh" | "console" | ""
                    ));
                }
                continue;
            }
            if let Some(shell) = fence {
                if !shell {
                    continue;
                }
                let line = line.strip_prefix("$ ").unwrap_or(line);
                if let Some(first) = line.strip_suffix('\\') {
                    pending.push_str(first);
                    pending.push(' ');
                } else {
                    pending.push_str(line);
                    examples.push(std::mem::take(&mut pending));
                }
            } else {
                // Inline examples use backtick code spans. All command segments are checked.
                examples.extend(line.split('`').skip(1).step_by(2).map(str::to_owned));
            }
        }
        if fence == Some(true) && !pending.is_empty() {
            pending.push('\\');
            examples.push(pending);
        }
        examples
    }

    fn env_assignment(word: &str) -> bool {
        word.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    }

    fn shell_commands(line: &str) -> Result<Vec<Vec<String>>, &'static str> {
        if !line.split(['|', '&', ';']).any(|segment| {
            segment.split_whitespace().find(|word| !env_assignment(word)) == Some("plastic")
        }) {
            return Ok(Vec::new());
        }
        let mut cmds = Vec::new();
        let mut argv = Vec::new();
        let mut word = String::new();
        let mut quoting = None;
        let mut started = false;
        let mut redirect = false;
        let mut command_required = false;
        let mut chars = line.chars().peekable();
        let push =
            |word: &mut String, argv: &mut Vec<String>, started: &mut bool, redirect: &mut bool| {
                if *started {
                    let word = std::mem::take(word);
                    if !*redirect {
                        argv.push(word);
                    }
                    *started = false;
                    *redirect = false;
                }
            };
        while let Some(c) = chars.next() {
            if quoting == Some(c) {
                quoting = None;
            } else if c == '\\' && quoting != Some('\'') {
                if let Some(next) = chars.next() {
                    word.push(next);
                    started = true;
                    command_required = false;
                } else {
                    return Err("dangling escape");
                }
            } else if quoting.is_some() {
                word.push(c);
            } else {
                match c {
                    '\'' | '"' => {
                        quoting = Some(c);
                        started = true;
                        command_required = false;
                    }
                    '#' if !started => break,
                    '<' | '>' => {
                        if redirect {
                            return Err("multiple redirections or missing redirection target");
                        }
                        push(&mut word, &mut argv, &mut started, &mut redirect);
                        redirect = true;
                    }
                    ';' | '|' | '&' => {
                        if chars.peek() == Some(&c) && matches!(c, '|' | '&') {
                            chars.next();
                        }
                        push(&mut word, &mut argv, &mut started, &mut redirect);
                        if redirect || argv.is_empty() {
                            return Err("operator without a complete command");
                        }
                        cmds.push(std::mem::take(&mut argv));
                        command_required = true;
                    }
                    c if c.is_whitespace() => {
                        push(&mut word, &mut argv, &mut started, &mut redirect)
                    }
                    c => {
                        word.push(c);
                        started = true;
                        command_required = false;
                    }
                }
            }
        }
        if quoting.is_some() {
            return Err("unclosed quote");
        }
        push(&mut word, &mut argv, &mut started, &mut redirect);
        if redirect {
            return Err("missing redirection target");
        }
        if !argv.is_empty() {
            cmds.push(argv);
        }
        if command_required {
            return Err("operator without a following command");
        }
        if cmds.is_empty() {
            return Err("empty command");
        }
        Ok(cmds)
    }

    #[test]
    fn scanner_handles_quoted_argument_redirection_pipelines_and_continuations() {
        let body = "Run `plastic project list`.\n```sh\nplastic source print ./p.plastic --tsx > timeline.tsx\nplastic audio search ./p.plastic \\\n  \"hello | world\" | jq .\n```\n```tsx\nplastic not-a-command\n```";
        let actual: Vec<_> = examples_in(body)
            .iter()
            .flat_map(|line| shell_commands(line).unwrap())
            .collect();
        assert_eq!(
            actual,
            vec![
                vec!["plastic", "project", "list"],
                vec!["plastic", "source", "print", "./p.plastic", "--tsx"],
                vec!["plastic", "audio", "search", "./p.plastic", "hello | world"],
                vec!["jq", "."],
            ]
        );
    }

    #[test]
    fn scanner_rejects_malformed_shell_commands_instead_of_partially_parsing_them() {
        for malformed in [
            "plastic audio search ./demo.plastic \"unfinished",
            "plastic project list >",
            "plastic project list |",
            "plastic project list \\",
            "plastic project list ; ; plastic docs",
        ] {
            assert!(shell_commands(malformed).is_err(), "accepted {:?}", malformed);
        }
        assert!(shell_commands("The word plastic appears in prose.").unwrap().is_empty());
        assert_eq!(
            shell_commands("MODE=offline plastic docs && echo topic | plastic docs").unwrap(),
            vec![
                vec!["MODE=offline", "plastic", "docs"],
                vec!["echo", "topic"],
                vec!["plastic", "docs"],
            ]
        );
    }

    #[test]
    fn scanner_rejects_continuations_terminated_by_fence_or_eof_without_leaking() {
        let body = "```sh\nplastic docs \\\n```\n```sh\nplastic docs\n```";
        let examples = examples_in(body);
        assert_eq!(examples.len(), 2);
        assert!(examples[0].ends_with('\\'));
        assert!(shell_commands(&examples[0]).is_err());
        assert_eq!(
            shell_commands(&examples[1]).unwrap(),
            vec![vec!["plastic", "docs"]]
        );

        let examples = examples_in("```sh\nplastic docs \\");
        assert_eq!(examples.len(), 1);
        assert!(examples[0].ends_with('\\'));
        assert!(shell_commands(&examples[0]).is_err());
    }
}
