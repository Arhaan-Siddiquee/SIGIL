//! Manual update checks. Only a key pinned outside the project can authorize
//! a package. Network access, staging and installation are separate actions.
use command_group::CommandGroup;
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering as Memory},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

#[cfg(target_os = "linux")]
pub mod appimage;

const NAME: &str = "sigil-update-v1.txt";
const HOST: &str = "https://github.com/Arhaan-Siddiquee/SIGIL/releases";
const LIMIT: u64 = 128 * 1024;
const MAX_SIZE: u64 = 512 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;
fn text(e: impl ToString) -> String {
    e.to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    public_key: String,
    source: String,
    #[serde(default)]
    previews: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    product: String,
    schema: u32,
    version: String,
    created: u64,
    expires: u64,
    packages: Vec<Package>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    file: String,
    bytes: u64,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    version: String,
    file: String,
    bytes: u64,
    sha256: String,
    newer: bool,
    expires: u64,
    config: [u8; 32],
    source: Source,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    Folder(PathBuf),
    Github(Option<String>),
}

fn release(s: &str) -> Result<Version> {
    let v = Version::parse(s).map_err(text)?;
    if !v.build.is_empty() || s.len() > 64 {
        return Err("Use a canonical release version without build metadata".into());
    }
    Ok(v)
}

fn decode<const N: usize>(data: &[u8]) -> Result<[u8; N]> {
    if data.len() != 2 * N || !data.iter().all(u8::is_ascii_hexdigit) {
        return Err("Invalid hex length or character".into());
    }
    let mut bytes = [0u8; N];
    for (slot, chunk) in bytes.iter_mut().zip(data.as_chunks::<2>().0) {
        *slot = u8::from_str_radix(std::str::from_utf8(chunk).map_err(text)?, 16).map_err(text)?;
    }
    Ok(bytes)
}

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(text)?
        .as_secs())
}

fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let f = regular(path, max)?;
    f.take(max + 1).read_to_end(&mut bytes).map_err(text)?;
    if bytes.len() as u64 > max {
        return Err("File grew beyond its limit".into());
    }
    Ok(bytes)
}

fn regular(path: &Path, max: u64) -> Result<File> {
    let m = path
        .symlink_metadata()
        .map_err(|e| format!("{} · {e}", path.display()))?;
    if !m.is_file() || m.len() > max {
        return Err("Expected a regular file within the size limit".into());
    }
    File::open(path).map_err(text)
}

fn config(home: &Path) -> Result<(Config, [u8; 32])> {
    if !home.is_absolute() {
        return Err("Choose an absolute SIGIL profile directory".into());
    }
    let bytes = read(&home.join("updates.toml"), 8192)?;
    let config: Config =
        toml::from_str(std::str::from_utf8(&bytes).map_err(text)?).map_err(text)?;
    Ok((config, Sha256::digest(&bytes).into()))
}

impl Source {
    fn parse(s: &str) -> Result<Self> {
        if s == "github:stable" {
            return Ok(Self::Github(None));
        }
        if let Some(tag) = s.strip_prefix("github:v") {
            return Ok(Self::Github(Some(release(tag)?.to_string())));
        }
        let dir = Path::new(s);
        if dir.is_absolute() && dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Ok(Self::Folder(dir.to_owned()));
        }
        Err("Use an absolute update folder, github:stable or github:vVERSION".into())
    }
    fn fetch(
        &self,
        name: &str,
        version: Option<&str>,
        max: u64,
        out: &mut NamedTempFile,
        stop: &AtomicBool,
    ) -> Result<()> {
        if stop.load(Memory::Acquire) {
            return Err("Cancelled".into());
        }
        match self {
            Self::Folder(dir) => {
                let mut f = regular(&dir.join(name), max)?.take(max + 1);
                copy(&mut f, out, stop)?;
            }
            Self::Github(tag) => {
                let prefix = match version.or(tag.as_deref()) {
                    Some(v) => format!("{HOST}/download/v{v}"),
                    None => format!("{HOST}/latest/download"),
                };
                // Never search the project or its PATH for an update downloader.
                #[cfg(windows)]
                let curl = std::env::var_os("SystemRoot")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .ok_or("Missing system directory")?
                    .join("System32")
                    .join("curl.exe");
                #[cfg(not(windows))]
                let curl = PathBuf::from("/usr/bin/curl");
                let mut cmd = Command::new(&curl);
                cmd.current_dir(curl.parent().ok_or("Missing curl location")?);
                cmd.args([
                    "-q",
                    "--silent",
                    "--fail",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--max-redirs",
                    "4",
                    "--connect-timeout",
                    "10",
                    "--max-time",
                    "120",
                    "--max-filesize",
                    &max.to_string(),
                ])
                .arg(format!("{prefix}/{name}"))
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::from(out.reopen().map_err(text)?));
                let mut child = cmd
                    .group_spawn()
                    .map_err(|e| format!("Cannot start curl · {e}"))?;
                let deadline = Instant::now() + Duration::from_secs(125);
                loop {
                    let status = child.try_wait();
                    if stop.load(Memory::Acquire)
                        || Instant::now() >= deadline
                        || status.is_err()
                        || out.as_file().metadata().map_or(true, |m| m.len() > max)
                    {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("Update fetch interrupted or too large".into());
                    }
                    if let Ok(Some(exit)) = status {
                        if !exit.success() {
                            return Err(format!(
                                "GitHub download failed ({exit}). Check the release and your connection."
                            ));
                        }
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
        if out.as_file().metadata().map_err(text)?.len() > max {
            return Err("Download exceeds limit".into());
        }
        out.as_file().sync_all().map_err(text)
    }
}

fn copy(input: &mut impl Read, out: &mut impl Write, stop: &AtomicBool) -> Result<(u64, String)> {
    let mut chunk = [0; 64 * 1024];
    let mut hash = Sha256::new();
    let mut total = 0;
    loop {
        if stop.load(Memory::Acquire) {
            return Err("Cancelled".into());
        }
        let n = input.read(&mut chunk).map_err(text)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_SIZE {
            return Err("Package exceeded size limit".into());
        }
        hash.update(&chunk[..n]);
        out.write_all(&chunk[..n]).map_err(text)?;
    }
    Ok((total, hex(&hash.finalize())))
}

fn identity(path: &Path, stop: &AtomicBool) -> Result<(u64, String)> {
    copy(&mut regular(path, MAX_SIZE)?, &mut std::io::sink(), stop)
}

fn package_name(version: &str) -> Result<String> {
    use std::env::consts::{ARCH, OS};
    let ending = match OS {
        "windows" => "-setup.exe",
        "linux" => ".AppImage",
        "macos" => ".dmg",
        _ => return Err("Unsupported operating system".into()),
    };
    Ok(format!("SIGIL-{version}-{OS}-{ARCH}{ending}"))
}

fn verify(
    raw: &[u8],
    cfg: &Config,
    stamp: [u8; 32],
    current: &str,
    time: u64,
    source: Source,
) -> Result<Offer> {
    let (sig, payload) = raw
        .split_at_checked(129)
        .ok_or("Truncated update manifest")?;
    if sig[128] != b'\n' || raw.len() as u64 > LIMIT {
        return Err("Invalid update envelope".into());
    }
    let key = VerifyingKey::from_bytes(&decode(cfg.public_key.as_bytes())?).map_err(text)?;
    key.verify_strict(payload, &Signature::from_bytes(&decode(&sig[..128])?))
        .map_err(|_| "Update publisher signature did not verify")?;
    let data: Index = serde_json::from_slice(payload).map_err(text)?;
    if data.product != "SIGIL"
        || data.schema != 1
        || data.created > time.saturating_add(300)
        || data.expires <= time
        || data.expires <= data.created
        || data.expires - data.created > 90 * 86400
    {
        return Err("Wrong product, schema or update validity period".into());
    }
    let next = release(&data.version)?;
    if !next.pre.is_empty() && (!cfg.previews || matches!(source, Source::Github(None))) {
        return Err("Preview update rejected by channel settings".into());
    }
    if let Source::Github(Some(v)) = &source
        && v != &data.version
    {
        return Err("Release tag mismatch".into());
    }
    let order = next.cmp_precedence(&release(current)?);
    if order == Ordering::Less {
        return Err("Refusing an older update".into());
    }
    let name = package_name(&data.version)?;
    let mut packages = data.packages.into_iter().filter(|p| p.file == name);
    let p = packages
        .next()
        .ok_or("No update package for this OS and CPU")?;
    if packages.next().is_some() || !(1..=MAX_SIZE).contains(&p.bytes) {
        return Err("Duplicate or invalid package".into());
    }
    decode::<32>(p.sha256.as_bytes())?;
    Ok(Offer {
        version: data.version,
        file: p.file,
        sha256: p.sha256.to_ascii_lowercase(),
        bytes: p.bytes,
        newer: order == Ordering::Greater,
        expires: data.expires,
        config: stamp,
        source,
    })
}

#[derive(Clone)]
pub struct Feed {
    source: String,
    public_key: String,
    previews: bool,
    stamp: [u8; 32],
}
impl Feed {
    pub fn read(home: &Path) -> Result<Self> {
        let (cfg, stamp) = config(home)?;
        let _ = VerifyingKey::from_bytes(&decode(cfg.public_key.as_bytes())?).map_err(text)?;
        Source::parse(&cfg.source)?;
        Ok(Self {
            source: cfg.source,
            public_key: cfg.public_key,
            previews: cfg.previews,
            stamp,
        })
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn public_key(&self) -> &str {
        &self.public_key
    }
    pub fn previews(&self) -> bool {
        self.previews
    }
    pub fn check(&self, home: &Path, current: &str, stop: &AtomicBool) -> Result<Offer> {
        let (cfg, stamp) = config(home)?;
        if stamp != self.stamp {
            return Err("Update source changed. Reopen Updates before checking.".into());
        }
        let source = Source::parse(&cfg.source)?;
        decode::<32>(cfg.public_key.as_bytes())?;
        let mut temp = NamedTempFile::new().map_err(text)?;
        source.fetch(NAME, None, LIMIT, &mut temp, stop)?;
        let bytes = read(temp.path(), LIMIT)?;
        verify(&bytes, &cfg, stamp, current, now()?, source)
    }
}

pub fn check(home: &Path, current: &str, stop: &AtomicBool) -> Result<Offer> {
    Feed::read(home)?.check(home, current, stop)
}

impl Offer {
    pub fn file(&self) -> &str {
        &self.file
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
    pub fn newer(&self) -> bool {
        self.newer
    }
    pub fn network(&self) -> bool {
        matches!(self.source, Source::Github(_))
    }
    fn validate(&self, home: &Path) -> Result<()> {
        if config(home)?.1 != self.config
            || self.expires <= now()?
            || package_name(&self.version)? != self.file
        {
            return Err("Update settings changed or manifest expired. Check again.".into());
        }
        Ok(())
    }
    fn matches(&self, path: &Path, stop: &AtomicBool) -> Result<()> {
        let (size, hash) = identity(path, stop)?;
        if size != self.bytes || hash != self.sha256 {
            return Err("Package verification failed. No update applied.".into());
        }
        Ok(())
    }
    pub fn stage(&self, home: &Path, stop: &AtomicBool) -> Result<PathBuf> {
        self.validate(home)?;
        let dir = home.join("downloads");
        fs::create_dir_all(&dir).map_err(text)?;
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("Expected a real downloads directory".into());
        }
        let dest = dir.join(&self.file);
        if dest.try_exists().map_err(text)? {
            self.matches(&dest, stop)?;
            return Ok(dest);
        }
        let mut tmp = NamedTempFile::new_in(&dir).map_err(text)?;
        self.source
            .fetch(&self.file, Some(&self.version), self.bytes, &mut tmp, stop)?;
        self.matches(tmp.path(), stop)?;
        self.validate(home)?;
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o700))
                .map_err(text)?;
        }
        tmp.persist_noclobber(&dest).map_err(text)?;
        Ok(dest)
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").expect("string formatting");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::{Value, json};

    struct Fixture {
        dir: tempfile::TempDir,
        secret: SigningKey,
        index: Value,
        stop: AtomicBool,
    }
    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut seed = [0; 32];
            getrandom::fill(&mut seed).unwrap();
            let secret = SigningKey::from_bytes(&seed);
            let key = hex(&secret.verifying_key().to_bytes());
            let mut config = toml::Table::new();
            config.insert("public_key".to_string(), key.into());
            config.insert("source".to_string(), dir.path().to_str().unwrap().into());
            fs::write(
                dir.path().join("updates.toml"),
                toml::to_string(&config).unwrap(),
            )
            .unwrap();
            let file = package_name("1.2.0").unwrap();
            let bytes = b"\x7fELF0000AI\x02only for local tests";
            fs::write(dir.path().join(&file), bytes).unwrap();
            let created = now().unwrap();
            let index = json!({"product":"SIGIL","schema":1,"version":"1.2.0","created":created,
                "expires":created+3600,"packages":[{"file":file,"bytes":bytes.len(),"sha256":hex(&Sha256::digest(bytes))}]});
            Self {
                dir,
                secret,
                index,
                stop: AtomicBool::new(false),
            }
        }
        fn sign(&self, index: &Value) {
            let json = serde_json::to_vec(index).unwrap();
            let mut bytes = hex(&self.secret.sign(&json).to_bytes()).into_bytes();
            bytes.push(b'\n');
            bytes.extend_from_slice(&json);
            fs::write(self.dir.path().join(NAME), bytes).unwrap();
        }
        fn check(&self) -> Result<Offer> {
            check(self.dir.path(), "1.0.0", &self.stop)
        }
    }

    #[test]
    fn signed_stage_rollback_and_cancellation() {
        let f = Fixture::new();
        f.sign(&f.index);
        let home = f.dir.path();
        let offer = f.check().unwrap();
        assert!(offer.newer());
        assert!(!check(home, "1.2.0", &f.stop).unwrap().newer());
        assert!(check(home, "1.3.0", &f.stop).is_err());
        assert!(offer.stage(home, &AtomicBool::new(true)).is_err());
        let stage = offer.stage(home, &f.stop).unwrap();
        assert_eq!(offer.stage(home, &f.stop).unwrap(), stage);
        #[cfg(target_os = "linux")]
        appimage::exercise(home, &offer, &f.stop);
        fs::write(&stage, "corrupt").unwrap();
        assert!(offer.stage(home, &f.stop).is_err());
        assert_eq!(fs::read(&stage).unwrap(), b"corrupt");
        fs::remove_file(stage).unwrap();
        fs::write(home.join(offer.file()), "changed").unwrap();
        assert!(offer.stage(home, &f.stop).is_err());
        assert_eq!(home.join("downloads").read_dir().unwrap().count(), 0);
    }
    #[test]
    fn rejects_substitution_tampering_expiry_and_ambiguity() {
        let f = Fixture::new();
        f.sign(&f.index);
        let checked = f.check().unwrap();
        let home = f.dir.path();
        let mut bytes = fs::read(home.join(NAME)).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(home.join(NAME), bytes).unwrap();
        assert!(f.check().unwrap_err().contains("signature"));
        for key in [
            "schema", "product", "expires", "created", "version", "packages",
        ] {
            let mut data = f.index.clone();
            data[key] = match key {
                "schema" => json!(2),
                "product" => json!("different"),
                "expires" => json!(now().unwrap()),
                "created" => json!(now().unwrap() + 1000),
                "version" => json!("1.2.0-dev.1"),
                _ => json!([data[key][0], data[key][0]]),
            };
            f.sign(&data);
            assert!(f.check().is_err(), "{key}");
        }
        let other = Fixture::new();
        assert!(checked.stage(other.dir.path(), &f.stop).is_err());
        let mut unsafe_path = f.index.clone();
        unsafe_path["packages"][0]["file"] = json!("../sigil-editor");
        f.sign(&unsafe_path);
        assert!(f.check().is_err());
        for source in [
            "http://invalid",
            "github:v../file",
            "./build",
            "github:v2.0.0+local",
        ] {
            assert!(Source::parse(source).is_err());
        }
    }
}
