use super::*;
use std::{
    borrow::Cow,
    fmt,
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::PathBuf,
};
use tempfile::NamedTempFile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        })
    }
}
impl Encoding {
    pub(super) fn detect(bytes: &[u8]) -> Self {
        if bytes.starts_with(b"\xef\xbb\xbf") {
            Self::Utf8Bom
        } else if bytes.starts_with(b"\xff\xfe") {
            Self::Utf16Le
        } else if bytes.starts_with(b"\xfe\xff") {
            Self::Utf16Be
        } else {
            Self::Utf8
        }
    }
    pub(super) fn bom(self) -> &'static [u8] {
        match self {
            Self::Utf8 => b"",
            Self::Utf8Bom => b"\xef\xbb\xbf",
            Self::Utf16Le => b"\xff\xfe",
            Self::Utf16Be => b"\xfe\xff",
        }
    }
    pub(super) fn is_utf16(self) -> bool {
        matches!(self, Self::Utf16Le | Self::Utf16Be)
    }
    pub(super) fn unit(self, unit: [u8; 2]) -> u16 {
        if self == Self::Utf16Le {
            u16::from_le_bytes(unit)
        } else {
            u16::from_be_bytes(unit)
        }
    }
    pub(super) fn bytes(self, ch: u16) -> [u8; 2] {
        if self == Self::Utf16Le {
            ch.to_le_bytes()
        } else {
            ch.to_be_bytes()
        }
    }
    fn decode(self, bytes: &[u8]) -> io::Result<Cow<'_, str>> {
        let bytes = &bytes[self.bom().len()..];
        if !self.is_utf16() {
            if bytes.contains(&0) {
                return Err(invalid("embedded NUL, refusing binary text edit"));
            }
            return std::str::from_utf8(bytes)
                .map(Cow::Borrowed)
                .map_err(|_| invalid("not UTF-8 or BOM-marked UTF-16"));
        }
        if !bytes.len().is_multiple_of(2) {
            return Err(invalid("incomplete UTF-16 unit"));
        }
        let units = bytes.as_chunks::<2>().0.iter().map(|b| self.unit(*b));
        let text = char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|_| invalid("unpaired UTF-16 surrogate"))?;
        if text.contains('\0') {
            return Err(invalid("embedded NUL in UTF-16"));
        }
        Ok(Cow::Owned(text))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ending {
    Lf,
    CrLf,
    Cr,
}
impl fmt::Display for Ending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
            Self::Cr => "CR",
        })
    }
}
impl Ending {
    pub(super) fn marker(self) -> char {
        match self {
            Self::Lf => 'L',
            Self::CrLf => 'W',
            Self::Cr => 'C',
        }
    }
}

/// CRLF/CR become LF in memory. The dominant terminator is used for inserted lines.
pub(super) fn normalize(raw: &str) -> (Cow<'_, str>, String, Ending) {
    if !raw.as_bytes().contains(&b'\r') {
        return (
            Cow::Borrowed(raw),
            "L".repeat(memchr::memchr_iter(b'\n', raw.as_bytes()).count()),
            Ending::Lf,
        );
    }
    let mut out = String::with_capacity(raw.len());
    let mut breaks = String::new();
    let mut counts = [0usize; 3];
    let mut pos = 0;
    for at in memchr::memchr2_iter(b'\r', b'\n', raw.as_bytes()) {
        if at < pos {
            continue;
        }
        out.push_str(&raw[pos..at]);
        out.push('\n');
        pos = at + 1;
        let i = if raw.as_bytes()[at] == b'\n' {
            0
        } else if raw.as_bytes().get(pos) == Some(&b'\n') {
            pos += 1;
            1
        } else {
            2
        };
        counts[i] += 1;
        breaks.push(['L', 'W', 'C'][i]);
    }
    out.push_str(&raw[pos..]);
    let mut i = 0;
    for j in [1, 2] {
        if counts[j] > counts[i] {
            i = j
        }
    }
    (
        Cow::Owned(out),
        breaks,
        [Ending::Lf, Ending::CrLf, Ending::Cr][i],
    )
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
fn conflict() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "File changed on disk. Reload, save as a new file, or explicitly confirm overwrite.",
    )
}
fn target_path(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| invalid("expected file name"))?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(fs::canonicalize(parent)?.join(name))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Source {
    pub(super) path: PathBuf,
    hash: [u8; 32],
    len: u64,
}
impl Source {
    fn changed(&self) -> io::Result<bool> {
        let meta = match fs::symlink_metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
            Err(e) => return Err(e),
        };
        if !meta.is_file() || meta.len() != self.len {
            return Ok(true);
        }
        let f = File::open(&self.path)?;
        let mut hash = blake3::Hasher::new();
        io::copy(&mut f.take(self.len.saturating_add(1)), &mut hash)?;
        Ok(hash.finalize().as_bytes() != &self.hash)
    }
}
#[derive(Debug, Clone)]
pub struct Receipt {
    created: bool,
    source: Source,
    id: u64,
    identity: Arc<()>,
}

impl Receipt {
    pub fn created_path(&self) -> Option<&Path> {
        self.created.then_some(self.source.path.as_path())
    }
}

impl Buffer {
    /// Limit checked on metadata and during reading so a concurrent grow
    /// cannot turn a small-file open into an unbounded allocation.
    pub fn load(path: &Path) -> io::Result<Self> {
        Self::load_limited(path, DEFAULT_LIMIT)
    }
    pub fn load_limited(path: &Path, limit: u64) -> io::Result<Self> {
        let path = fs::canonicalize(path)?;
        let meta = fs::metadata(&path)?;
        if !meta.is_file() {
            return Err(invalid("not a regular file"));
        }
        let size_error =
            || io::Error::new(io::ErrorKind::FileTooLarge, "file exceeds editable limit");
        if meta.len() > limit {
            return Err(size_error());
        }
        let mut bytes = Vec::new();
        File::open(&path)?
            .take(limit.saturating_add(1))
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err(size_error());
        }
        let encoding = Encoding::detect(&bytes);
        let raw = encoding.decode(&bytes)?;
        let data = Data::from_raw(&raw, encoding);
        let source = Source {
            path,
            hash: *blake3::hash(&bytes).as_bytes(),
            len: bytes.len() as u64,
        };
        Ok(Self::initial(data, Some(source)))
    }
    pub fn changed_on_disk(&self) -> io::Result<bool> {
        self.snapshot().changed_on_disk()
    }
    /// Apply receipts in completion order, with at most one writer per buffer.
    /// Saving an older snapshot never clears newer edits.
    pub fn mark_saved(&mut self, receipt: Receipt) {
        if Arc::ptr_eq(&self.identity, &receipt.identity) {
            self.saved = Some(receipt.id);
            self.source = Some(receipt.source);
        }
    }
}

struct DigestWriter<W> {
    inner: W,
    hash: blake3::Hasher,
    len: u64,
}
impl<W: Write> Write for DigestWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hash.update(&buf[..n]);
        self.len += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl Snapshot {
    pub fn changed_on_disk(&self) -> io::Result<bool> {
        self.source.as_ref().map_or(Ok(false), Source::changed)
    }
    pub fn write_to(&self, mut w: impl Write) -> io::Result<()> {
        let enc = self.data.encoding;
        w.write_all(enc.bom())?;
        let mut write = |s: &str| -> io::Result<()> {
            if enc.is_utf16() {
                for unit in s.encode_utf16() {
                    w.write_all(&enc.bytes(unit))?;
                }
            } else {
                w.write_all(s.as_bytes())?;
            }
            Ok(())
        };
        let mut endings = self.data.breaks.chars();
        for chunk in self.rope().chunks() {
            let mut pos = 0;
            for i in memchr::memchr_iter(b'\n', chunk.as_bytes()) {
                write(&chunk[pos..i])?;
                write(match endings.next() {
                    Some('W') => "\r\n",
                    Some('C') => "\r",
                    _ => "\n",
                })?;
                pos = i + 1;
            }
            write(&chunk[pos..])?;
        }
        Ok(())
    }
    /// Publish via an fsynced sibling only after rechecking the baseline.
    /// Force never follows symlink destinations or overrides read-only files.
    pub fn save(&self, path: &Path, force: bool) -> io::Result<Receipt> {
        let path = target_path(path)?;
        let parent = path.parent().unwrap();
        let source = self.source.as_ref().filter(|s| s.path == path);
        let mut tmp = NamedTempFile::new_in(parent)?;
        let mut out = DigestWriter {
            inner: tmp.as_file_mut(),
            hash: blake3::Hasher::new(),
            len: 0,
        };
        {
            let mut writer = BufWriter::with_capacity(64 * 1024, &mut out);
            self.write_to(&mut writer)?;
            writer.flush()?;
        }
        let mut receipt = Receipt {
            created: false,
            id: self.id,
            source: Source {
                path: path.clone(),
                hash: *out.hash.finalize().as_bytes(),
                len: out.len,
            },
            identity: self.identity.clone(),
        };
        let exists = match fs::symlink_metadata(&path) {
            Ok(meta) => {
                if !meta.is_file() || meta.permissions().readonly() {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "refusing nonregular, symlink or read-only destination",
                    ));
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::{MetadataExt, PermissionsExt};
                    if meta.nlink() > 1 && !force {
                        return Err(io::Error::new(
                            io::ErrorKind::AlreadyExists,
                            "atomic save would break hard link",
                        ));
                    }
                    tmp.as_file()
                        .set_permissions(fs::Permissions::from_mode(meta.mode() & 0o777))?;
                }
                true
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e),
        };
        tmp.as_file().sync_all()?;
        if !force
            && match source {
                Some(s) => s.changed()?,
                None => exists,
            }
        {
            return Err(conflict());
        }
        receipt.created = !exists;
        if exists {
            tmp.persist(&path)
        } else {
            tmp.persist_noclobber(&path)
        }
        .map_err(|e| e.error)?;
        sync_parent(parent)?;
        Ok(receipt)
    }
}
fn sync_parent(parent: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = parent;
    Ok(())
}

// Text materialized once per independent branch root, plus compact edit deltas.
// No execution state, secrets store or plugin state is deserialized here.
#[derive(Serialize, Deserialize)]
struct Journal {
    version: u16,
    source: Option<Source>,
    saved: Option<u64>,
    current: u64,
    next: u64,
    capacity: usize,
    nodes: Vec<Record>,
}
#[derive(Serialize, Deserialize)]
struct Record {
    revision: Revision,
    selections: Vec<Selection>,
    preferred: Option<u64>,
    encoding: Encoding,
    ending: Ending,
    root: Option<(String, String)>,
    delta: Vec<Patch>,
    reset_breaks: bool,
}

impl Buffer {
    /// Display metadata only. The compact v1 writer puts the source before the
    /// potentially very large history. Restore still validates the full file.
    pub fn recovery_source(file: &Path) -> Option<PathBuf> {
        if !fs::symlink_metadata(file).ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        File::open(file)
            .ok()?
            .take(16 * 1024)
            .read_to_end(&mut bytes)
            .ok()?;
        let mut de =
            serde_json::Deserializer::from_slice(bytes.strip_prefix(br#"{"version":1,"source":"#)?);
        let source = Option::<Source>::deserialize(&mut de).ok()??;
        Some(source.path)
    }

    fn undo_path(&self, directory: &Path) -> io::Result<PathBuf> {
        let source = self
            .source
            .as_ref()
            .ok_or_else(|| invalid("No saved source"))?;
        let key = blake3::hash(source.path.as_os_str().as_encoded_bytes());
        Ok(directory.join(format!("{}.undo", key.to_hex())))
    }

    /// Called on a writer thread with the exact snapshot acknowledged by Save.
    /// Unlike crash recovery, this journal survives a clean shutdown.
    pub fn persist_undo(&self, directory: &Path) -> io::Result<()> {
        if self.dirty() {
            return Err(invalid("Refusing to persist an unsaved revision as clean"));
        }
        let path = self.undo_path(directory)?;
        fs::create_dir_all(directory)?;
        if !fs::symlink_metadata(directory)?.is_dir() || path.is_symlink() {
            return Err(invalid("Unsafe undo history path"));
        }
        // Never evict the user's history without asking. Charge other files
        // against this profile's limit, allowing same-path replacement.
        let mut available = 256_u64 * 1024 * 1024;
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.path() != path && entry.file_type()?.is_file() {
                available = available.saturating_sub(entry.metadata()?.len());
            }
        }
        let limit = available.min(32 * 1024 * 1024);
        if self.rope().len_bytes() as u64 > limit {
            return Err(invalid("Undo storage limit reached"));
        }
        self.write_journal(&path, true, limit)
    }

    /// Start from a fresh file read. Never substitute cached text for on-disk
    /// content, including when a history file is stale or corrupted.
    pub fn resume_undo(&mut self, directory: &Path) -> io::Result<bool> {
        if self.dirty() || self.nodes.len() != 1 {
            return Err(invalid("Can only resume history on a fresh open"));
        }
        let path = self.undo_path(directory)?;
        if directory.is_symlink() {
            return Err(invalid("Unsafe undo directory"));
        }
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            result => result?,
        };
        if !meta.is_file() || meta.len() > 32 * 1024 * 1024 {
            return Err(invalid("Unsupported undo file"));
        }
        let mut previous = Self::restore(&path)?;
        let Some(prior) = &previous.source else {
            return Ok(false);
        };
        let src = self
            .source
            .as_ref()
            .ok_or_else(|| invalid("No saved source"))?;
        if previous.dirty()
            || prior.path != src.path
            || prior.hash != src.hash
            || prior.len != src.len
            || previous.encoding() != self.encoding()
            || previous.data().breaks != self.data().breaks
            || previous.rope() != self.rope()
        {
            return Ok(false);
        }
        // A newly opened document retains its own data and save identity.
        let index = previous.index;
        Arc::make_mut(&mut previous.nodes)[index].data = self.data().clone();
        previous.source = self.source.clone();
        previous.identity = self.identity.clone();
        *self = previous;
        Ok(true)
    }

    pub fn checkpoint(&self, path: &Path, history: bool) -> io::Result<()> {
        self.write_journal(path, history, 512 * 1024 * 1024)
    }
    fn write_journal(&self, path: &Path, history: bool, budget: u64) -> io::Result<()> {
        let path = target_path(path)?;
        let parent = path.parent().unwrap();
        if self.path() == Some(path.as_path()) {
            return Err(invalid("recovery path must be separate from document"));
        }
        let mut file = NamedTempFile::new_in(parent)?;
        let mut records = Vec::new();
        for (i, node) in self.nodes.iter().enumerate() {
            if !history && i != self.index {
                continue;
            }
            let mut rev = node.revision.clone();
            if !history {
                rev.parent = None
            }
            let root = rev
                .parent
                .is_none()
                .then(|| (node.data.text.to_string(), node.data.breaks.to_string()));
            records.push(Record {
                revision: rev,
                selections: if i == self.index {
                    self.normalized()
                } else {
                    node.selections.clone()
                },
                preferred: node.preferred.filter(|_| history),
                encoding: node.data.encoding,
                ending: node.data.ending,
                delta: if root.is_some() {
                    Vec::new()
                } else {
                    node.delta.clone()
                },
                root,
                reset_breaks: node.reset_breaks,
            });
        }
        let journal = Journal {
            version: 1,
            source: self.source.clone(),
            saved: self.saved,
            current: self.id(),
            next: self.next,
            capacity: self.capacity,
            nodes: records,
        };
        {
            let mut w = BufWriter::new(&mut file);
            serde_json::to_writer(&mut w, &journal)?;
            w.flush()?;
        }
        if file.as_file().metadata()?.len() > budget {
            return Err(invalid("Journal exceeds storage limit"));
        }
        file.as_file().sync_all()?;
        file.persist(path.as_path()).map_err(|e| e.error)?;
        sync_parent(parent)
    }
    pub fn restore(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let malformed = || invalid("invalid, oversized or unsupported recovery file");
        let budget = 512 * 1024 * 1024;
        if file.metadata()?.len() > budget {
            return Err(malformed());
        }
        let j: Journal = serde_json::from_reader(BufReader::new(file.take(budget + 1)))?;
        if j.version != 1
            || !(1..=4096).contains(&j.capacity)
            || j.nodes.len() > j.capacity
            || j.next >= u64::MAX / 2
            || j.source.as_ref().is_some_and(|s| !s.path.is_absolute())
        {
            return Err(malformed());
        }
        let mut nodes: VecDeque<Node> = VecDeque::new();
        for r in j.nodes {
            let id = r.revision.id;
            if id >= j.next
                || nodes.back().is_some_and(|n| n.revision.id >= id)
                || r.preferred.is_some_and(|p| p <= id || p >= j.next)
            {
                return Err(malformed());
            }
            let mut weight = 0;
            let data = if let Some((text, breaks)) = r.root {
                if r.revision.parent.is_some()
                    || !r.delta.is_empty()
                    || text.contains('\r')
                    || !breaks.bytes().all(|b| matches!(b, b'L' | b'W' | b'C'))
                    || breaks.len() != memchr::memchr_iter(b'\n', text.as_bytes()).count()
                {
                    return Err(malformed());
                }
                Data {
                    text: Rope::from_str(&text),
                    breaks: Rope::from_str(&breaks),
                    encoding: r.encoding,
                    ending: r.ending,
                }
            } else {
                let pid = r.revision.parent.ok_or_else(malformed)?;
                let i = nodes
                    .binary_search_by_key(&pid, |n| n.revision.id)
                    .map_err(|_| malformed())?;
                let mut data = nodes[i].data.clone();
                let mut boundary = data.text.len_chars();
                for p in r.delta.iter().rev() {
                    if p.range.end > boundary
                        || p.range.start > p.range.end
                        || p.text.contains('\r')
                    {
                        return Err(malformed());
                    }
                    weight += data.text.char_to_byte(p.range.end)
                        - data.text.char_to_byte(p.range.start)
                        + p.text.len();
                    data.apply(p);
                    boundary = p.range.start;
                }
                if r.reset_breaks {
                    data.all_endings(r.ending)
                }
                data.encoding = r.encoding;
                data
            };
            let selections = super::normalize(&r.selections, data.text.len_chars());
            nodes.push_back(Node {
                revision: r.revision,
                data,
                selections,
                preferred: r.preferred,
                delta: r.delta,
                reset_breaks: r.reset_breaks,
                weight,
            });
        }
        let index = nodes
            .binary_search_by_key(&j.current, |n| n.revision.id)
            .map_err(|_| malformed())?;
        Ok(Self {
            selections: nodes[index].selections.clone(),
            nodes: Arc::new(nodes),
            index,
            next: j.next,
            saved: j.saved,
            source: j.source,
            previous: VecDeque::new(),
            capacity: j.capacity,
            identity: Arc::new(()),
        })
    }
}
