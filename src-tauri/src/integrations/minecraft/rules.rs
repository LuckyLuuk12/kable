//! Evaluates the `rules` in version manifests, which limit libraries and arguments to certain systems.

use std::{cmp::Ordering, collections::HashMap, sync::LazyLock};

use super::versions::types::{OsRule, Rule};

/// What rules are compared with.
#[derive(Debug, Clone)]
pub struct RuleContext {
    os_name: &'static str,
    os_arch: &'static str,
    /// Conditions on the version don't match when it's unknown.
    os_version: Option<String>,
    /// Launcher features that are on. All others are off.
    features: &'static [&'static str],
}

impl RuleContext {
    /// This computer, with the features that Kable supports.
    pub fn current() -> &'static Self {
        static CURRENT: LazyLock<RuleContext> = LazyLock::new(|| RuleContext {
            os_name: os_name(),
            os_arch: std::env::consts::ARCH,
            os_version: os_version(),
            features: &["has_custom_resolution"],
        });

        &CURRENT
    }
}

/// The name of this operating system in version manifests.
pub fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "osx",
        other => other,
    }
}

fn os_version() -> Option<String> {
    #[cfg(windows)]
    {
        let version = windows_version::OsVersion::current();

        Some(format!("{}.{}.{}", version.major, version.minor, version.build))
    }

    #[cfg(not(windows))]
    {
        sysinfo::System::os_version()
    }
}

/// Whether the rules allow something: the last matching rule decides, and without any rules it's allowed.
pub fn rules_allow(rules: Option<&[Rule]>, context: &RuleContext) -> bool {
    let Some(rules) = rules else {
        return true;
    };

    rules.iter().filter(|rule| rule_matches(rule, context)).fold(false, |allowed, rule| match rule.action.as_deref() {
        Some("allow") => true,
        Some("disallow") => false,
        _ => allowed,
    })
}

fn rule_matches(rule: &Rule, context: &RuleContext) -> bool {
    rule.os.as_ref().is_none_or(|os| os_matches(os, context))
        && rule.features.as_ref().is_none_or(|features| features_match(features, context))
}

fn os_matches(os: &OsRule, context: &RuleContext) -> bool {
    if os.name.as_deref().is_some_and(|name| normalize_os(name) != context.os_name) {
        return false;
    }

    if os.arch.as_deref().is_some_and(|arch| normalize_arch(arch) != context.os_arch) {
        return false;
    }

    if os.version.is_none() && os.version_range.is_none() {
        return true;
    }

    let Some(version) = context.os_version.as_deref() else {
        return false;
    };

    let pattern_matches =
        os.version.as_deref().is_none_or(|pattern| regex::Regex::new(pattern).is_ok_and(|pattern| pattern.is_match(version)));

    let range_matches = os.version_range.as_ref().is_none_or(|range| {
        range.min.as_deref().is_none_or(|min| compare_versions(version, min) != Ordering::Less)
            && range.max.as_deref().is_none_or(|max| compare_versions(version, max) != Ordering::Greater)
    });

    pattern_matches && range_matches
}

fn features_match(features: &HashMap<String, bool>, context: &RuleContext) -> bool {
    features.iter().all(|(feature, required)| context.features.contains(&feature.as_str()) == *required)
}

fn normalize_os(name: &str) -> &str {
    match name {
        "mac" | "macos" => "osx",
        other => other,
    }
}

fn normalize_arch(arch: &str) -> &str {
    match arch {
        "arm64" => "aarch64",
        "amd64" | "x64" => "x86_64",
        other => other,
    }
}

fn compare_versions(left: &str, right: &str) -> Ordering {
    let parse = |version: &str| -> Vec<u64> {
        version
            .split('.')
            .map(|part| part.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0))
            .collect()
    };
    let (mut left, mut right) = (parse(left), parse(right));
    let length = left.len().max(right.len());

    left.resize(length, 0);
    right.resize(length, 0);
    left.cmp(&right)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(rules: serde_json::Value, context: &RuleContext) -> bool {
        let rules: Vec<Rule> = serde_json::from_value(rules).expect("the rules are valid");

        rules_allow(Some(&rules), context)
    }

    fn context(os_name: &'static str, os_arch: &'static str, os_version: Option<&str>) -> RuleContext {
        RuleContext { os_name, os_arch, os_version: os_version.map(str::to_string), features: &["has_custom_resolution"] }
    }

    #[test]
    fn the_last_matching_rule_decides() {
        let rules = serde_json::json!([{ "action": "allow" }, { "action": "disallow", "os": { "name": "osx" } }]);

        assert!(rules_allow(None, &context("linux", "x86_64", None)));
        assert!(allowed(rules.clone(), &context("linux", "x86_64", None)));
        assert!(!allowed(rules, &context("osx", "aarch64", None)));
        assert!(!allowed(serde_json::json!([{ "action": "allow", "os": { "name": "osx" } }]), &context("linux", "x86_64", None)));
    }

    #[test]
    fn compares_arch_and_os_version() {
        let windows = context("windows", "x86_64", Some("10.0.26300"));
        let arch = |arch: &str| serde_json::json!([{ "action": "allow", "os": { "arch": arch } }]);
        let version = serde_json::json!([{ "action": "allow", "os": { "name": "windows", "version": "^10\\." } }]);
        let range = serde_json::json!([{ "action": "allow", "os": { "versionRange": { "min": "10.0.17134" } } }]);

        assert!(!allowed(arch("x86"), &windows));
        assert!(allowed(arch("arm64"), &context("osx", "aarch64", None)));
        assert!(allowed(version.clone(), &windows));
        assert!(!allowed(version, &context("windows", "x86_64", None)));
        assert!(allowed(range.clone(), &windows));
        assert!(!allowed(range, &context("windows", "x86_64", Some("6.1.7601"))));
    }

    #[test]
    fn unknown_features_are_off() {
        let windows = context("windows", "x86_64", None);
        let feature = |name: &str| serde_json::json!([{ "action": "allow", "features": { name: true } }]);

        assert!(allowed(feature("has_custom_resolution"), &windows));
        assert!(!allowed(feature("is_demo_user"), &windows));
    }
}
