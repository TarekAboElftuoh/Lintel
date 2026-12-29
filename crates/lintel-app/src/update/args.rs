//! What one copy of Lintel tells the next one during a swap.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateArgs {
    /// Run as the guard of this process.
    pub guard: Option<u32>,
    /// This is the new version; report under this token.
    pub token: Option<String>,
    /// The new version did not start, and this is the old one again.
    pub failed: bool,
    pub lang: Option<String>,
}

impl UpdateArgs {
    pub fn from_env() -> Self {
        Self::parse(std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()))
    }

    /// Files after `--send` are never read as options.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut out = Self::default();
        for arg in args.into_iter().take_while(|arg| !arg.starts_with("--send")) {
            if let Some(process) = arg.strip_prefix("--update-guard=") { out.guard = process.parse().ok(); }
            else if let Some(token) = arg.strip_prefix("--updated=") { out.token = Some(token.into()); }
            else if arg == "--update-failed" { out.failed = true; }
            else if let Some(lang @ ("ar" | "en")) = arg.strip_prefix("--lang=") { out.lang = Some(lang.into()); }
        }
        out
    }
}
