const EXTENSIONS: [&str; 10] = [
    "yml", "yaml", "env", "conf", "json", "sh", "xml", "ini", "toml", "sql",
];

/// Whether the absolute path `path` is `dir` or lies below it, comparing whole
/// components. Anything containing `..` is treated as outside.
pub fn is_within(path: &str, dir: &str) -> bool {
    let parts = |p: &str| -> Vec<String> {
        p.split('/')
            .filter(|c| !c.is_empty() && *c != ".")
            .map(str::to_string)
            .collect()
    };
    let (inner, outer) = (parts(path), parts(dir));
    path.starts_with('/') && !inner.iter().any(|c| c == "..") && inner.starts_with(&outer)
}

/// Whether a file in a service directory may be shown in the dashboard.
pub fn is_viewable(file_name: &str) -> bool {
    file_name == "Dockerfile"
        || file_name.rsplit_once('.').is_some_and(|(_, extension)| {
            EXTENSIONS.iter().any(|e| extension.eq_ignore_ascii_case(e))
        })
}
