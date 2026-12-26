pub const NAME: &str = "SIGIL";
pub const KEY: &str = "sigil";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn home() -> std::path::PathBuf {
    std::env::var_os("SIGIL_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| dirs::config_dir().map(|p| p.join(KEY)))
        .expect("Cannot find config directory. Set SIGIL_HOME.")
}
