use crate::PluginConfig;

#[derive(Debug, Clone, Default)]
pub struct DetectionContext {
    pub processes: Vec<String>,
    pub window_titles: Vec<String>,
}

/// Check if a given plugin's triggers match against the current system state.
pub fn matches_triggers(plugin: &PluginConfig, context: &DetectionContext) -> bool {
    if let Some(ref proc) = plugin.triggers.process {
        if !context
            .processes
            .iter()
            .any(|p| p.to_lowercase().contains(&proc.to_lowercase()))
        {
            return false;
        }
    }

    if let Some(ref pattern) = plugin.triggers.process_glob {
        if !context
            .processes
            .iter()
            .any(|value| matches_glob(pattern, value))
        {
            return false;
        }
    }

    if !plugin.triggers.processes_any.is_empty()
        && !plugin.triggers.processes_any.iter().any(|pattern| {
            context
                .processes
                .iter()
                .any(|value| matches_glob(pattern, value))
        })
    {
        return false;
    }

    if !plugin.triggers.processes_all.is_empty()
        && !plugin.triggers.processes_all.iter().all(|pattern| {
            context
                .processes
                .iter()
                .any(|value| matches_glob(pattern, value))
        })
    {
        return false;
    }

    if plugin.triggers.exclude_processes.iter().any(|pattern| {
        context
            .processes
            .iter()
            .any(|value| matches_glob(pattern, value))
    }) {
        return false;
    }

    let visible_titles: Vec<&String> = context
        .window_titles
        .iter()
        .filter(|title| {
            !plugin
                .triggers
                .exclude_window_titles
                .iter()
                .any(|pattern| matches_glob(pattern, title))
        })
        .collect();

    if let Some(ref title_match) = plugin.triggers.window_title_contains {
        let wanted = title_match.to_lowercase();
        if !visible_titles
            .iter()
            .any(|title| title.to_lowercase().contains(&wanted))
        {
            return false;
        }
    }

    if let Some(ref pattern) = plugin.triggers.window_title_glob {
        if !visible_titles
            .iter()
            .any(|title| matches_glob(pattern, title))
        {
            return false;
        }
    }

    if !plugin.triggers.window_titles_any.is_empty()
        && !plugin.triggers.window_titles_any.iter().any(|pattern| {
            visible_titles
                .iter()
                .any(|title| matches_glob(pattern, title))
        })
    {
        return false;
    }

    true
}

pub fn should_match_plugin(
    plugin: &PluginConfig,
    detector_match: bool,
    context: &DetectionContext,
) -> bool {
    if plugin.triggers.has_rules() {
        return matches_triggers(plugin, context);
    }

    detector_match
}

fn matches_glob(pattern: &str, value: &str) -> bool {
    let pattern = pattern.to_lowercase();
    let value = value.to_lowercase();
    let pattern = pattern.as_bytes();
    let value = value.as_bytes();

    let mut dp = vec![vec![false; value.len() + 1]; pattern.len() + 1];
    dp[0][0] = true;

    for i in 1..=pattern.len() {
        if pattern[i - 1] == b'*' {
            dp[i][0] = dp[i - 1][0];
        }
    }

    for i in 1..=pattern.len() {
        for j in 1..=value.len() {
            dp[i][j] = match pattern[i - 1] {
                b'*' => dp[i - 1][j] || dp[i][j - 1],
                b'?' => dp[i - 1][j - 1],
                other => dp[i - 1][j - 1] && other == value[j - 1],
            };
        }
    }

    dp[pattern.len()][value.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(triggers: &str) -> PluginConfig {
        serde_json::from_str(&format!(
            r#"{{"id":"test","name":"Test","layout":{{"grid":[1,1]}},"triggers":{triggers}}}"#
        ))
        .unwrap()
    }

    #[test]
    fn detector_is_used_only_without_trigger_rules() {
        let context = DetectionContext::default();
        assert!(should_match_plugin(&plugin("{}"), true, &context));
        assert!(!should_match_plugin(&plugin("{}"), false, &context));
        assert!(!should_match_plugin(
            &plugin(r#"{"process":"spotify"}"#),
            true,
            &context
        ));
    }

    #[test]
    fn process_and_window_rules_combine_and_ignore_case() {
        let rules = plugin(
            r#"{"processesAny":["spotify*.exe"],"processesAll":["*.exe"],"windowTitlesAny":["*music*"],"excludeWindowTitles":["*private*"]}"#,
        );
        let mut context = DetectionContext {
            processes: vec!["Spotify.EXE".into()],
            window_titles: vec!["My MUSIC".into()],
        };
        assert!(should_match_plugin(&rules, false, &context));
        context.window_titles = vec!["Private music".into()];
        assert!(!should_match_plugin(&rules, false, &context));
        context.window_titles = vec!["My music".into()];
        context.processes = vec!["other.exe".into()];
        assert!(!should_match_plugin(&rules, true, &context));
    }

    #[test]
    fn excluded_process_wins_over_positive_rules() {
        let rules = plugin(r#"{"processGlob":"team?.exe","excludeProcesses":["helper*"]}"#);
        let mut context = DetectionContext {
            processes: vec!["teams.exe".into()],
            ..Default::default()
        };
        assert!(should_match_plugin(&rules, false, &context));
        context.processes.push("helper.exe".into());
        assert!(!should_match_plugin(&rules, false, &context));
    }
}
