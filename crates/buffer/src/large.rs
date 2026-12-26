//! Never map a mutable source path. Map only a private CoW snapshot, or stream
//! with positional reads. Concurrent truncation must return an error, not SIGBUS.
use super::*;
use memmap2::Mmap;
use std::{
    fmt::Write as _,
    fs::{self, File, Metadata},
    io::{self, Write},
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

pub const DEFAULT_LIMIT: u64 = 128 * 1024 * 1024;
const CHUNK: usize = 256 * 1024;
const MAX_PAGE: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub enum Opened {
    Text(Buffer),
    Large(LargeFile),
}
pub fn open(path: &Path, limit: u64) -> io::Result<Opened> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if meta.len() > limit {
        return LargeFile::new(path, false).map(Opened::Large);
    }
    match Buffer::load_limited(path, limit) {
        Ok(b) => Ok(Opened::Text(b)),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            LargeFile::new(path, true).map(Opened::Large)
        }
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
            LargeFile::new(path, false).map(Opened::Large)
        }
        Err(e) => Err(e),
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    inode: (u64, u64, i64, i64),
}
impl From<Metadata> for Stamp {
    fn from(m: Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: m.len(),
            modified: m.modified().ok(),
            #[cfg(unix)]
            inode: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
        }
    }
}
#[derive(Default, Debug)]
struct Index {
    bytes: u64,
    breaks: u64,
    marks: Vec<(u64, u64)>,
    stride: u64,
}

#[derive(Debug, Clone)]
pub struct LargeFile {
    file: Arc<File>,
    path: PathBuf,
    stamp: Stamp,
    map: Option<Arc<Mmap>>,
    encoding: Encoding,
    binary: bool,
    index: Arc<Mutex<Index>>,
}

// Anonymous files are used only in the OS temporary directory. Reflinks are
// opportunistic (Linux, supported filesystem, same volume), never required.
#[cfg(target_os = "linux")]
fn try_reflink(file: &File) -> Option<Arc<Mmap>> {
    use std::os::fd::AsRawFd;
    let private = tempfile::tempfile().ok()?;
    // SAFETY: FICLONE takes live destination and source descriptors, no pointers.
    if unsafe { libc::ioctl(private.as_raw_fd(), libc::FICLONE, file.as_raw_fd()) } != 0 {
        return None;
    }
    // SAFETY: private is an anonymous, uniquely owned snapshot. The only writable
    // handle drops here, no mutable source-file mapping exists.
    unsafe { Mmap::map(&private) }.ok().map(Arc::new)
}
#[cfg(not(target_os = "linux"))]
fn try_reflink(_: &File) -> Option<Arc<Mmap>> {
    None
}

fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"))
    } else {
        Ok(())
    }
}
fn invalid(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, s)
}
impl LargeFile {
    fn new(path: &Path, binary: bool) -> io::Result<Self> {
        let path = fs::canonicalize(path)?;
        let file = Arc::new(File::open(&path)?);
        let stamp = Stamp::from(file.metadata()?);
        let map = try_reflink(&file);
        let mut this = Self {
            file,
            path,
            stamp,
            map,
            encoding: Encoding::Utf8,
            binary,
            index: Arc::new(Mutex::new(Index {
                stride: CHUNK as u64,
                ..Index::default()
            })),
        };
        let head = this.read(0, 8192)?;
        let enc = Encoding::detect(&head);
        this.encoding = enc;
        this.binary |= if enc.is_utf16() {
            head.as_chunks::<2>().0.contains(&[0, 0])
        } else {
            head.contains(&0) || std::str::from_utf8(&head).is_err_and(|e| e.error_len().is_some())
        };
        this.check()?;
        Ok(this)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn len(&self) -> u64 {
        self.stamp.len
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn mapped(&self) -> bool {
        self.map.is_some()
    }
    pub fn binary(&self) -> bool {
        self.binary
    }
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }
    fn check(&self) -> io::Result<()> {
        if Stamp::from(fs::symlink_metadata(&self.path)?) != self.stamp
            || Stamp::from(self.file.metadata()?) != self.stamp
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "File changed while reading. Reopen to refresh.",
            ));
        }
        Ok(())
    }
    /// Explicit opt-in when automatic CoW mapping is unavailable. Bounded disk
    /// budget, cancellable copy, anonymous local backing. Never map mutable data.
    pub fn map_snapshot(&mut self, budget: u64, cancel: &AtomicBool) -> io::Result<()> {
        self.check()?;
        if self.mapped() || self.is_empty() {
            return Ok(());
        }
        if self.len() > budget {
            return Err(invalid("insufficient snapshot budget"));
        }
        let mut private = tempfile::tempfile()?;
        let mut pos = 0;
        while pos < self.len() {
            cancelled(cancel)?;
            let bytes = self.read(pos, CHUNK)?;
            private.write_all(&bytes)?;
            pos += bytes.len() as u64;
        }
        self.check()?;
        // SAFETY: private has no visible name or other handles. It is never written
        // after this point. Closing the descriptor preserves the read-only mapping.
        self.map = Some(Arc::new(unsafe { Mmap::map(&private) }?));
        Ok(())
    }
    pub fn edit(&self, limit: u64) -> io::Result<Buffer> {
        self.check()?;
        if self.binary {
            return Err(invalid("binary data cannot be edited as text"));
        }
        let b = Buffer::load_limited(&self.path, limit)?;
        self.check()?;
        Ok(b)
    }
    fn read(&self, offset: u64, size: usize) -> io::Result<Vec<u8>> {
        let end = offset.saturating_add(size as u64).min(self.len());
        if end <= offset {
            return Ok(Vec::new());
        }
        if let Some(map) = &self.map {
            return map
                .get(offset as usize..end as usize)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "snapshot shortened"));
        }
        let mut bytes = vec![0; (end - offset) as usize];
        let mut pos = 0;
        while pos < bytes.len() {
            #[cfg(unix)]
            let n = std::os::unix::fs::FileExt::read_at(
                &*self.file,
                &mut bytes[pos..],
                offset + pos as u64,
            )?;
            #[cfg(windows)]
            let n = std::os::windows::fs::FileExt::seek_read(
                &*self.file,
                &mut bytes[pos..],
                offset + pos as u64,
            )?;
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "file truncated",
                ));
            }
            pos += n;
        }
        Ok(bytes)
    }
    /// Byte windows include every scalar starting inside the requested range.
    /// Adjacent UTF-8/16 windows concatenate without cutting code points.
    pub fn page(&self, offset: u64, bytes: usize) -> io::Result<String> {
        self.check()?;
        if bytes > MAX_PAGE {
            return Err(invalid("page exceeds 4 MiB"));
        }
        let end = offset.saturating_add(bytes as u64).min(self.len());
        if offset >= end {
            return Ok(String::new());
        }
        let text = if self.binary {
            let data = self.read(offset, bytes)?;
            let mut out = String::new();
            for (i, row) in data.chunks(16).enumerate() {
                let _ = write!(&mut out, "{:012x}  ", offset + (i * 16) as u64);
                for b in row {
                    let _ = write!(&mut out, "{b:02x} ");
                }
                out.push_str(&"   ".repeat(16 - row.len()));
                out.push(' ');
                for b in row {
                    out.push(if b.is_ascii_graphic() {
                        *b as char
                    } else {
                        '.'
                    })
                }
                out.push('\n');
            }
            out
        } else if self.encoding.is_utf16() {
            let start = (offset.max(2) + 1) & !1;
            let data = self.read(start, bytes + 4)?;
            let mut units = Vec::new();
            let mut prior_high = false;
            for (i, u) in data.as_chunks::<2>().0.iter().enumerate() {
                let unit = self.encoding.unit(*u);
                let low = (0xdc00..=0xdfff).contains(&unit);
                if start + (i * 2) as u64 >= end && !(low && prior_high) {
                    break;
                }
                if i != 0 || !low {
                    units.push(unit)
                }
                prior_high = (0xd800..=0xdbff).contains(&unit);
            }
            String::from_utf16_lossy(&units)
        } else {
            let start = offset.max(self.encoding.bom().len() as u64);
            if start >= end {
                return Ok(String::new());
            }
            let data = self.read(start, bytes + 3)?;
            let continuation = |b: &u8| b & 0xc0 == 0x80;
            let mut i = 0;
            while data.get(i).is_some_and(continuation) {
                i += 1
            }
            let mut j = (end - start) as usize;
            while data.get(j).is_some_and(continuation) {
                j += 1
            }
            String::from_utf8_lossy(&data[i.min(j)..j]).into_owned()
        };
        self.check()?;
        Ok(text)
    }
    /// Literal streaming search with an overlap for matches across chunk edges.
    pub fn find(&self, query: &str, start: u64, cancel: &AtomicBool) -> io::Result<Option<u64>> {
        self.check()?;
        if query.is_empty() || query.len() > CHUNK {
            return Err(invalid("expected a query of 1..=262144 bytes"));
        }
        let wide = !self.binary && self.encoding.is_utf16();
        let needle = if wide {
            query
                .encode_utf16()
                .flat_map(|c| self.encoding.bytes(c))
                .collect::<Vec<_>>()
        } else {
            query.as_bytes().to_vec()
        };
        let finder = memchr::memmem::Finder::new(&needle);
        let mut at = start;
        while at < self.len() {
            cancelled(cancel)?;
            let data = self.read(at, CHUNK + needle.len() - 1)?;
            let mut from = 0;
            while let Some(i) = finder.find(&data[from..]) {
                let found = at + (i + from) as u64;
                if !wide || found.is_multiple_of(2) {
                    self.check()?;
                    return Ok(Some(found));
                }
                from += i + 1;
            }
            at = at.saturating_add(CHUNK as u64);
        }
        self.check()?;
        Ok(None)
    }
    fn break_positions(&self, start: u64, bytes: usize) -> io::Result<Vec<u64>> {
        let wide = self.encoding.is_utf16() && !self.binary;
        let step = if wide { 2 } else { 1 };
        let data = self.read(start, bytes + step)?;
        let mut breaks = Vec::new();
        let unit = |at: usize| -> u16 {
            if let Some(&b) = data.get(at) {
                if wide {
                    self.encoding
                        .unit([b, data.get(at + 1).copied().unwrap_or_default()])
                } else {
                    b as u16
                }
            } else {
                0
            }
        };
        for i in (0..bytes.min(data.len())).step_by(step) {
            let u = unit(i);
            if u == 10 || u == 13 && unit(i + step) != 10 {
                breaks.push(start + (i + step) as u64)
            }
        }
        Ok(breaks)
    }
    /// Sparse checkpoints are coarsened as the file grows. At most 65,536
    /// marks plus one scan chunk; does not retain per-line offsets.
    pub fn index_next(&self, bytes: usize) -> io::Result<(u64, u64)> {
        self.check()?;
        let mut idx = self
            .index
            .lock()
            .map_err(|_| io::Error::other("index unavailable"))?;
        let mut todo = bytes as u64;
        if self.encoding.is_utf16() && !self.binary {
            todo = todo.div_ceil(2).saturating_mul(2)
        }
        while idx.bytes < self.len() && todo > 0 {
            let step = todo.min(CHUNK as u64).min(self.len() - idx.bytes);
            let positions = self.break_positions(idx.bytes, step as usize)?;
            idx.bytes += step;
            idx.breaks += positions.len() as u64;
            if let Some(&p) = positions.last()
                && p.saturating_sub(idx.marks.last().map_or(0, |m| m.1)) >= idx.stride
            {
                if idx.marks.len() >= 65536 {
                    idx.marks = idx.marks.iter().copied().step_by(2).collect();
                    idx.stride = idx.stride.saturating_mul(2);
                }
                let line = idx.breaks;
                idx.marks.push((line, p));
            }
            todo -= step;
        }
        self.check()?;
        Ok((idx.bytes, idx.breaks + 1))
    }
    /// Look up a zero-based line in the indexed prefix. None means not yet
    /// indexed or beyond EOF, and can be retried after index_next.
    pub fn line_offset(&self, line: u64) -> io::Result<Option<u64>> {
        self.check()?;
        let idx = self
            .index
            .lock()
            .map_err(|_| io::Error::other("index unavailable"))?;
        if line > idx.breaks {
            return Ok(None);
        }
        let i = idx.marks.partition_point(|m| m.0 <= line);
        let (mut row, mut at) = if i == 0 { (0, 0) } else { idx.marks[i - 1] };
        let end = idx.bytes;
        drop(idx);
        if row == line {
            return Ok(Some(at));
        }
        while at < end {
            let size = (end - at).min(CHUNK as u64);
            let offsets = self.break_positions(at, size as usize)?;
            if line - row <= offsets.len() as u64 {
                self.check()?;
                return Ok(Some(offsets[(line - row - 1) as usize]));
            }
            row += offsets.len() as u64;
            at += size;
        }
        Ok(None)
    }
}
