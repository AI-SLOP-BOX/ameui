//! `.ame` package manifest, SemVer constraint resolver, and lockfile generator (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    pub const fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        let parts: Vec<&str> = raw.trim().split('.').collect();
        if parts.len() != 3 {
            return Err(format!("invalid semver '{raw}'"));
        }
        let parse_part = |part: &str, name: &str| -> Result<u64, String> {
            if part.is_empty()
                || !part.bytes().all(|b| b.is_ascii_digit())
                || (part.len() > 1 && part.starts_with('0'))
            {
                return Err(format!("invalid {name} in '{raw}'"));
            }
            part.parse::<u64>()
                .map_err(|_| format!("invalid {name} in '{raw}'"))
        };
        let major = parse_part(parts[0], "major")?;
        let minor = parse_part(parts[1], "minor")?;
        let patch = parse_part(parts[2], "patch")?;
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionReq {
    Caret(SemVer),
    Tilde(SemVer),
    Exact(SemVer),
    Gte(SemVer),
}

impl VersionReq {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let s = raw.trim();
        if let Some(rest) = s.strip_prefix('^') {
            Ok(Self::Caret(SemVer::parse(rest)?))
        } else if let Some(rest) = s.strip_prefix('~') {
            Ok(Self::Tilde(SemVer::parse(rest)?))
        } else if let Some(rest) = s.strip_prefix(">=") {
            Ok(Self::Gte(SemVer::parse(rest)?))
        } else if let Some(rest) = s.strip_prefix('=') {
            Ok(Self::Exact(SemVer::parse(rest)?))
        } else {
            Ok(Self::Caret(SemVer::parse(s)?))
        }
    }

    pub fn matches(&self, v: SemVer) -> bool {
        match *self {
            Self::Exact(target) => v == target,
            Self::Gte(min) => v >= min,
            Self::Tilde(min) => v >= min && v.major == min.major && v.minor == min.minor,
            Self::Caret(min) => {
                if v < min {
                    return false;
                }
                if min.major > 0 {
                    v.major == min.major
                } else if min.minor > 0 {
                    v.major == 0 && v.minor == min.minor
                } else {
                    v == min
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmePackageSpec {
    pub name: String,
    pub version: SemVer,
    pub dependencies: BTreeMap<String, String>,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedPackage {
    pub name: String,
    pub version: SemVer,
    pub sha256: String,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmeLockfile {
    pub packages: BTreeMap<String, LockedPackage>,
}

/// Deterministic `.ame` package registry & dependency resolver.
#[derive(Debug, Default)]
pub struct PackageRegistry {
    catalog: HashMap<String, Vec<AmePackageSpec>>,
}

impl PackageRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn publish(&mut self, spec: AmePackageSpec) {
        let entry = self.catalog.entry(spec.name.clone()).or_default();
        entry.push(spec);
        entry.sort_by_key(|a| std::cmp::Reverse(a.version));
    }

    /// Resolves `root_deps` into a deterministic [`AmeLockfile`], detecting cycles and version conflicts.
    pub fn resolve(&self, root_deps: &BTreeMap<String, String>) -> Result<AmeLockfile, String> {
        let mut initial_pending = Vec::with_capacity(root_deps.len());
        let mut initial_constraints: BTreeMap<String, Vec<VersionReq>> = BTreeMap::new();
        for (name, req_str) in root_deps {
            let req = VersionReq::parse(req_str)?;
            initial_constraints
                .entry(name.clone())
                .or_default()
                .push(req.clone());
            initial_pending.push((name.clone(), req));
        }

        fn has_cycle(
            selected: &BTreeMap<String, AmePackageSpec>,
            node: &str,
            visiting: &mut HashSet<String>,
            visited: &mut HashSet<String>,
        ) -> Option<String> {
            if visited.contains(node) {
                return None;
            }
            if !visiting.insert(node.to_owned()) {
                return Some(node.to_owned());
            }
            if let Some(spec) = selected.get(node) {
                for dep in spec.dependencies.keys() {
                    if let Some(cyc) = has_cycle(selected, dep, visiting, visited) {
                        return Some(cyc);
                    }
                }
            }
            visiting.remove(node);
            visited.insert(node.to_owned());
            None
        }

        fn solve(
            reg: &PackageRegistry,
            pending: Vec<(String, VersionReq)>,
            selected: &BTreeMap<String, AmePackageSpec>,
            constraints: &BTreeMap<String, Vec<VersionReq>>,
        ) -> Result<BTreeMap<String, AmePackageSpec>, String> {
            let Some((name, req)) = pending.first().cloned() else {
                let mut visiting = HashSet::new();
                let mut visited = HashSet::new();
                for pkg in selected.keys() {
                    if let Some(cyc) = has_cycle(selected, pkg, &mut visiting, &mut visited) {
                        return Err(format!("dependency cycle detected involving '{cyc}'"));
                    }
                }
                return Ok(selected.clone());
            };
            let rest = &pending[1..];

            if let Some(existing) = selected.get(&name) {
                if !req.matches(existing.version) {
                    return Err(format!("no version of '{name}' satisfies all constraints"));
                }
                return solve(reg, rest.to_vec(), selected, constraints);
            }

            let candidates = reg
                .catalog
                .get(&name)
                .ok_or_else(|| format!("package '{name}' not found in registry"))?;
            let reqs = constraints.get(&name);
            let mut last_err = format!("no version of '{name}' satisfies all constraints");

            for spec in candidates {
                if !req.matches(spec.version) {
                    continue;
                }
                if reqs.is_some_and(|list| !list.iter().all(|c| c.matches(spec.version))) {
                    continue;
                }
                let mut next_selected = selected.clone();
                next_selected.insert(name.clone(), spec.clone());

                let mut next_constraints = constraints.clone();
                let mut next_pending = rest.to_vec();
                let mut parse_ok = true;
                for (dep_name, dep_req_str) in &spec.dependencies {
                    match VersionReq::parse(dep_req_str) {
                        Ok(dep_req) => {
                            next_constraints
                                .entry(dep_name.clone())
                                .or_default()
                                .push(dep_req.clone());
                            next_pending.push((dep_name.clone(), dep_req));
                        }
                        Err(err) => {
                            last_err = err;
                            parse_ok = false;
                            break;
                        }
                    }
                }
                if !parse_ok {
                    continue;
                }
                match solve(reg, next_pending, &next_selected, &next_constraints) {
                    Ok(sol) => return Ok(sol),
                    Err(err) => last_err = err,
                }
            }
            Err(last_err)
        }

        let selected = solve(
            self,
            initial_pending,
            &BTreeMap::new(),
            &initial_constraints,
        )?;

        let packages = selected
            .into_iter()
            .map(|(name, spec)| {
                (
                    name.clone(),
                    LockedPackage {
                        name,
                        version: spec.version,
                        sha256: spec.sha256,
                        dependencies: spec.dependencies.keys().cloned().collect(),
                    },
                )
            })
            .collect();

        Ok(AmeLockfile { packages })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolver_picks_highest_compatible_versions_and_detects_cycles() {
        let mut reg = PackageRegistry::new();
        reg.publish(AmePackageSpec {
            name: "ame-icons".into(),
            version: SemVer::new(1, 2, 0),
            dependencies: BTreeMap::new(),
            sha256: "aaa".into(),
        });
        reg.publish(AmePackageSpec {
            name: "ame-icons".into(),
            version: SemVer::new(2, 0, 0),
            dependencies: BTreeMap::new(),
            sha256: "bbb".into(),
        });
        reg.publish(AmePackageSpec {
            name: "ame-charts".into(),
            version: SemVer::new(0, 4, 1),
            dependencies: BTreeMap::from([("ame-icons".into(), "^1.0.0".into())]),
            sha256: "ccc".into(),
        });

        let root = BTreeMap::from([("ame-charts".into(), "^0.4.0".into())]);
        let lock = reg.resolve(&root).unwrap();
        assert_eq!(lock.packages["ame-icons"].version, SemVer::new(1, 2, 0));
        assert_eq!(lock.packages["ame-charts"].version, SemVer::new(0, 4, 1));

        reg.publish(AmePackageSpec {
            name: "cycle-a".into(),
            version: SemVer::new(1, 0, 0),
            dependencies: BTreeMap::from([("cycle-b".into(), "^1.0.0".into())]),
            sha256: "ca".into(),
        });
        reg.publish(AmePackageSpec {
            name: "cycle-b".into(),
            version: SemVer::new(1, 0, 0),
            dependencies: BTreeMap::from([("cycle-a".into(), "^1.0.0".into())]),
            sha256: "cb".into(),
        });
        let cycle_root = BTreeMap::from([("cycle-a".into(), "^1.0.0".into())]);
        assert!(reg.resolve(&cycle_root).unwrap_err().contains("cycle"));
    }
}
