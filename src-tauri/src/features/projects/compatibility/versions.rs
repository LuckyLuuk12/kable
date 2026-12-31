//! Version ordering and range matching for the formats mod loaders use.
//!
//! These follow the loaders rather than the `semver` crate, because mods commonly use versions
//! such as `26.3.0.1`, `0.9.2+mc26.3` or `>=26.3-` that strict SemVer rejects.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

/// Syntax a version range is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RangeSyntax {
    /// Fabric and Quilt predicates: `>=1.2 <2`, `~1.2`, `1.2.x`.
    Fabric,
    /// Forge and NeoForge Maven ranges: `[1.2,2)`.
    Maven,
}

/// Whether `version` lies in at least one of `ranges`. No ranges means any version.
///
/// Returns `None` when that can't be determined, e.g. for an unexpanded `${version}` placeholder.
pub fn matches_any(syntax: RangeSyntax, ranges: &[String], version: &str) -> Option<bool> {
    if ranges.is_empty() {
        return Some(true);
    }

    let mut undetermined = false;

    for range in ranges {
        let result = match syntax {
            RangeSyntax::Fabric => matches_fabric(range, version),
            RangeSyntax::Maven => matches_maven(range, version),
        };

        match result {
            Some(true) => return Some(true),
            Some(false) => {}
            None => undetermined = true,
        }
    }

    if undetermined {
        None
    } else {
        Some(false)
    }
}

fn is_placeholder(text: &str) -> bool {
    text.trim().is_empty() || text.contains("${")
}

// ---- Fabric ----

/// A Fabric "semantic" version: any number of numeric components plus an optional pre-release.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FabricVersion {
    components: Vec<u64>,
    /// `Some("")` (from `1.2-`) sorts before every other pre-release of the same version.
    pre_release: Option<String>,
}

impl FabricVersion {
    fn parse(text: &str) -> Option<Self> {
        let without_build = text.split_once('+').map_or(text, |(version, _)| version);
        let (core, pre_release) = match without_build.split_once('-') {
            Some((core, pre_release)) => (core, Some(pre_release.to_string())),
            None => (without_build, None),
        };

        if pre_release.as_deref().is_some_and(|pre| !pre.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
            return None;
        }

        let components = core.split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u64>>>()?;

        Some(Self { components, pre_release })
    }

    fn component(&self, index: usize) -> u64 {
        self.components.get(index).copied().unwrap_or(0)
    }

    fn compare(&self, other: &Self) -> Ordering {
        let length = self.components.len().max(other.components.len());

        for index in 0..length {
            let ordering = self.component(index).cmp(&other.component(index));

            if ordering != Ordering::Equal {
                return ordering;
            }
        }

        match (&self.pre_release, &other.pre_release) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => compare_pre_release(a, b),
        }
    }
}

fn compare_pre_release(a: &str, b: &str) -> Ordering {
    let mut a_parts = a.split('.').filter(|part| !part.is_empty());
    let mut b_parts = b.split('.').filter(|part| !part.is_empty());

    loop {
        let (a, b) = match (a_parts.next(), b_parts.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a), Some(b)) => (a, b),
        };

        let ordering = match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => a.cmp(b),
        };

        if ordering != Ordering::Equal {
            return ordering;
        }
    }
}

/// Matches space-separated predicates, all of which must hold.
fn matches_fabric(range: &str, version: &str) -> Option<bool> {
    if range.contains("${") {
        return None;
    }

    let mut matched = true;

    for predicate in range.split_whitespace() {
        matched &= matches_fabric_predicate(predicate, version)?;
    }

    Some(matched)
}

fn matches_fabric_predicate(predicate: &str, version: &str) -> Option<bool> {
    if predicate == "*" {
        return Some(true);
    }

    if is_placeholder(version) {
        return None;
    }

    let (operator, bound) = [">=", "<=", ">", "<", "=", "~", "^"]
        .into_iter()
        .find_map(|operator| predicate.strip_prefix(operator).map(|bound| (operator, bound)))
        .unwrap_or(("=", predicate));

    let actual = FabricVersion::parse(version);

    if let Some(prefix) = wildcard_prefix(bound) {
        if operator != "=" {
            return None;
        }

        return match actual {
            Some(actual) => Some(prefix.iter().enumerate().all(|(index, value)| actual.component(index) == *value)),
            None => Some(prefix.is_empty()),
        };
    }

    let (Some(actual), Some(expected)) = (actual, FabricVersion::parse(bound)) else {
        // Versions that aren't numeric can only be compared for equality.
        return Some(matches!(operator, "=" | ">=" | "<=") && version == bound);
    };

    let ordering = actual.compare(&expected);

    Some(match operator {
        ">=" => ordering.is_ge(),
        "<=" => ordering.is_le(),
        ">" => ordering.is_gt(),
        "<" => ordering.is_lt(),
        "~" => ordering.is_ge() && actual.component(0) == expected.component(0) && actual.component(1) == expected.component(1),
        "^" => ordering.is_ge() && actual.component(0) == expected.component(0),
        _ => ordering.is_eq(),
    })
}

/// Numeric components before the wildcard in ranges like `1.2.x`, or `None` without a wildcard.
fn wildcard_prefix(bound: &str) -> Option<Vec<u64>> {
    let core = bound.split(['+', '-']).next().unwrap_or(bound);
    let parts: Vec<&str> = core.split('.').collect();
    let wildcard = parts.iter().position(|part| matches!(*part, "x" | "X" | "*"))?;

    parts[..wildcard].iter().map(|part| part.parse().ok()).collect()
}

// ---- Maven ----

fn matches_maven(range: &str, version: &str) -> Option<bool> {
    let range = range.trim();

    // A bare version is only a recommendation in Maven, so it accepts everything.
    if range.is_empty() || range == "*" || (!range.contains(['[', '(', '$'])) {
        return Some(true);
    }

    if is_placeholder(version) || range.contains("${") {
        return None;
    }

    let mut rest = range;

    while !rest.is_empty() {
        let lower_inclusive = match rest.chars().next()? {
            '[' => true,
            '(' => false,
            _ => return None,
        };
        let end = rest.find([']', ')'])?;
        let upper_inclusive = rest[end..].starts_with(']');
        let body = &rest[1..end];

        let in_range = match body.split_once(',') {
            None => compare_maven(version, body.trim()).is_eq(),
            Some((lower, upper)) => {
                let (lower, upper) = (lower.trim(), upper.trim());
                let above = lower.is_empty() || {
                    let ordering = compare_maven(version, lower);
                    ordering.is_gt() || (lower_inclusive && ordering.is_eq())
                };
                let below = upper.is_empty() || {
                    let ordering = compare_maven(version, upper);
                    ordering.is_lt() || (upper_inclusive && ordering.is_eq())
                };

                above && below
            }
        };

        if in_range {
            return Some(true);
        }

        rest = rest[end + 1..].trim_start_matches([',', ' ']);
    }

    Some(false)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum MavenToken {
    /// Known qualifiers in order; 5 is the release itself, i.e. "no qualifier".
    Qualifier(u8),
    OtherQualifier(String),
    Number(u64),
}

const MAVEN_RELEASE: MavenToken = MavenToken::Qualifier(5);

fn maven_tokens(version: &str) -> Vec<MavenToken> {
    let lowercase = version.to_lowercase();
    let mut tokens = Vec::new();
    let mut rest = lowercase.as_str();

    while let Some(first) = rest.chars().next() {
        if !first.is_alphanumeric() {
            rest = &rest[first.len_utf8()..];
            continue;
        }

        let numeric = first.is_ascii_digit();
        let end = rest.find(|c: char| !c.is_alphanumeric() || c.is_ascii_digit() != numeric).unwrap_or(rest.len());
        let (token, remainder) = rest.split_at(end);
        rest = remainder;

        tokens.push(if numeric {
            MavenToken::Number(token.parse().unwrap_or(u64::MAX))
        } else {
            match token {
                "alpha" | "a" => MavenToken::Qualifier(0),
                "beta" | "b" => MavenToken::Qualifier(1),
                "milestone" | "m" => MavenToken::Qualifier(2),
                "rc" | "cr" => MavenToken::Qualifier(3),
                "snapshot" => MavenToken::Qualifier(4),
                "ga" | "final" | "release" => MAVEN_RELEASE,
                "sp" => MavenToken::Qualifier(6),
                other => MavenToken::OtherQualifier(other.to_string()),
            }
        });
    }

    tokens
}

/// Orders two versions the way Maven does, which also suits the versions of Fabric and Quilt loader.
pub fn compare_maven(a: &str, b: &str) -> Ordering {
    let (a, b) = (maven_tokens(a), maven_tokens(b));

    // A missing token equals zero or "release", whichever its counterpart is compared with.
    let padding = |other: &MavenToken| if matches!(other, MavenToken::Number(_)) { MavenToken::Number(0) } else { MAVEN_RELEASE };

    for index in 0..a.len().max(b.len()) {
        let ordering = match (a.get(index), b.get(index)) {
            (Some(a), Some(b)) => a.cmp(b),
            (Some(a), None) => a.cmp(&padding(a)),
            (None, Some(b)) => padding(b).cmp(b),
            (None, None) => Ordering::Equal,
        };

        if ordering != Ordering::Equal {
            return ordering;
        }
    }

    Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fabric(range: &str, version: &str) -> Option<bool> {
        matches_any(RangeSyntax::Fabric, &[range.to_string()], version)
    }

    fn maven(range: &str, version: &str) -> Option<bool> {
        matches_any(RangeSyntax::Maven, &[range.to_string()], version)
    }

    #[test]
    fn fabric_ranges_follow_the_loader() {
        for (range, version, expected) in [
            ("*", "anything", true),
            (">=26.1 <26.4.2", "26.3", true),
            (">26.2.999", "26.3", true),
            ("~26.3", "26.3.1", true),
            ("~26.3", "26.4", false),
            ("~26.3-", "26.3-rc.1", true),
            (">=26.3", "26.3-rc.1", false),
            ("26.3.x", "26.3", true),
            ("26.x", "27.0", false),
            ("^1.2", "1.9", true),
            ("=0.9.2+mc26.3", "0.9.2+mc26.4", true),
            ("0.9.4+mc26.3", "0.9.4-beta.2+mc26.3", false),
            (">=0.30.2- <0.31.0-", "0.31.0-alpha", false),
            ("<3.0.0.22", "3.0.0.5", true),
            (">=26.3.0.1", "26.3.0.3", true),
            ("<0.9.4-beta.10", "0.9.4-beta.2", true),
            (">=1.0", "3.2c", false),
            ("=3.2c", "3.2c", true),
        ] {
            assert_eq!(fabric(range, version), Some(expected), "{version} in {range}");
        }
    }

    #[test]
    fn placeholders_are_undetermined() {
        assert_eq!(fabric("~${minecraft_version}", "26.3"), None);
        assert_eq!(fabric(">=1.0", "${version}"), None);
        assert_eq!(maven("[1.0,)", "${file.jarVersion}"), None);
    }

    #[test]
    fn any_range_may_match() {
        let ranges = ["26.2".to_string(), "26.3".to_string()];

        assert_eq!(matches_any(RangeSyntax::Fabric, &ranges, "26.3"), Some(true));
        assert_eq!(matches_any(RangeSyntax::Fabric, &ranges, "26.1"), Some(false));
    }

    #[test]
    fn maven_ranges_follow_the_loader() {
        for (range, version, expected) in [
            ("[1.20,1.21)", "1.20.1", true),
            ("[1.20,1.21)", "1.21", false),
            ("(,1.0]", "1.0.0", true),
            ("[47,)", "47.2.0", true),
            ("[1.0]", "1.0", true),
            ("[1.0,1.1),[2.0,)", "2.5", true),
            ("[1.0,1.1),[2.0,)", "1.5", false),
            ("[21.1.0-beta,)", "21.1.0", true),
            ("[2.0,)", "2.0-beta", false),
            ("1.0", "0.5", true),
        ] {
            assert_eq!(maven(range, version), Some(expected), "{version} in {range}");
        }
    }
}
