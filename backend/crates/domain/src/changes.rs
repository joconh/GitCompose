/// Names of the services whose directory contains one of the changed files.
///
/// Paths are relative to the repository root and use `/`. An empty directory
/// is the root itself.
pub fn affected_services<'a>(changed: &[&str], services: &[(&'a str, &str)]) -> Vec<&'a str> {
    services
        .iter()
        .filter(|(_, dir)| {
            changed.iter().any(|file| {
                dir.is_empty()
                    || file
                        .strip_prefix(dir)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
        })
        .map(|(name, _)| *name)
        .collect()
}
