use anyhow::Context;
use clap::CommandFactory;
use clap_complete::Shell;
use clap_complete::generate;
use codex_core::config::ConfigService;
use codex_core::config::find_codex_home;
use std::ffi::OsStr;
use std::io::Write;
use std::path::PathBuf;

use crate::MultitoolCli;

const BIN_NAME: &str = "codex";
const PROFILE_COMPLETION_COMMAND: &str = "__complete-profiles";
const ZSH_COMPLETION_HEADER: &str = "#compdef codex\n\n";
const ZSH_PROFILE_SPEC: &str = ":CONFIG_PROFILE:_default";
const ZSH_PROFILE_SPEC_REPLACEMENT: &str = ":CONFIG_PROFILE:_codex_profiles";
const ZSH_PROFILE_HELPER: &str = r#"(( $+functions[_codex_profiles] )) ||
_codex_profiles() {
    local -a profiles
    profiles=("${(@f)$(_call_program profile-names codex __complete-profiles)}")
    (( $#profiles == 0 )) && return 1
    _describe -t profiles 'config profile' profiles "$@"
}

"#;

pub(crate) fn print_completion(shell: Shell) -> anyhow::Result<()> {
    match shell {
        Shell::Zsh => {
            let completion = render_zsh_completion()?;
            std::io::stdout().write_all(completion.as_bytes())?;
        }
        _ => {
            let mut app = MultitoolCli::command();
            generate(shell, &mut app, BIN_NAME, &mut std::io::stdout());
        }
    }

    Ok(())
}

pub(crate) async fn handle_internal_completion_command() -> anyhow::Result<bool> {
    let Some(command) = std::env::args_os().nth(1) else {
        return Ok(false);
    };
    if command != OsStr::new(PROFILE_COMPLETION_COMMAND) {
        return Ok(false);
    }

    print_completion_profiles().await?;
    Ok(true)
}

async fn print_completion_profiles() -> anyhow::Result<()> {
    let codex_home = find_codex_home().context("failed to resolve CODEX_HOME")?;
    let profile_names = load_profile_names(codex_home).await?;
    let mut stdout = std::io::stdout().lock();

    for profile_name in profile_names {
        writeln!(stdout, "{profile_name}")?;
    }

    Ok(())
}

async fn load_profile_names(codex_home: PathBuf) -> anyhow::Result<Vec<String>> {
    let mut profile_names = ConfigService::new_with_defaults(codex_home)
        .load_user_saved_config()
        .await
        .context("failed to load configuration profiles")?
        .profiles
        .into_keys()
        .collect::<Vec<_>>();
    profile_names.sort_unstable();
    Ok(profile_names)
}

fn render_zsh_completion() -> anyhow::Result<String> {
    let mut app = MultitoolCli::command();
    let mut completion = Vec::new();
    generate(Shell::Zsh, &mut app, BIN_NAME, &mut completion);
    let completion = String::from_utf8(completion).context("zsh completion was not valid UTF-8")?;
    Ok(inject_dynamic_profile_completion(completion))
}

fn inject_dynamic_profile_completion(completion: String) -> String {
    if !completion.contains(ZSH_PROFILE_SPEC) {
        return completion;
    }

    let completion = completion.replace(ZSH_PROFILE_SPEC, ZSH_PROFILE_SPEC_REPLACEMENT);
    if let Some(rest) = completion.strip_prefix(ZSH_COMPLETION_HEADER) {
        format!("{ZSH_COMPLETION_HEADER}{ZSH_PROFILE_HELPER}{rest}")
    } else {
        format!("{ZSH_PROFILE_HELPER}{completion}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_config::CONFIG_TOML_FILE;
    use pretty_assertions::assert_eq;
    use tempfile::tempdir;

    #[test]
    fn zsh_completion_uses_dynamic_profile_completer() -> anyhow::Result<()> {
        let completion = render_zsh_completion()?;

        assert!(completion.contains(ZSH_PROFILE_SPEC_REPLACEMENT));
        assert!(completion.contains("_codex_profiles()"));
        assert_eq!(completion.matches("__complete-profiles").count(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn load_profile_names_sorts_profiles() -> anyhow::Result<()> {
        let codex_home = tempdir().expect("tempdir");
        std::fs::write(
            codex_home.path().join(CONFIG_TOML_FILE),
            r#"
[profiles.zeta]
model = "gpt-5"

[profiles.alpha]
model = "gpt-5-mini"
"#,
        )?;

        let profile_names = load_profile_names(codex_home.path().to_path_buf()).await?;

        assert_eq!(profile_names, vec!["alpha".to_string(), "zeta".to_string()]);
        Ok(())
    }
}
