//! Text objects and same-line character searches. No language server or parser is needed.
use super::{Buffer, Sel, bounds};

fn category(c: char, big: bool) -> u8 {
    if c.is_whitespace() {
        0
    } else if big || c == '_' || c.is_alphanumeric() {
        1
    } else {
        2
    }
}

fn word(b: &Buffer, at: usize, big: bool, around: bool, count: usize) -> Option<Sel> {
    let r = b.rope();
    let (lo, hi) = bounds(b, at);
    if lo == hi {
        return None;
    }
    let mut a = if at == hi { b.prev_grapheme(at) } else { at };
    let mut z = a;
    let class = |i| category(r.char(i), big);
    let first = class(a);
    while a > lo && class(b.prev_grapheme(a)) == first {
        a = b.prev_grapheme(a);
    }
    for n in 0..count {
        if n > 0 {
            while z < hi && class(z) == 0 {
                z = b.next_grapheme(z);
            }
        }
        if z == hi {
            break;
        }
        let kind = class(z);
        while z < hi && class(z) == kind {
            z = b.next_grapheme(z);
        }
    }
    if around {
        if first == 0 && z < hi {
            let kind = class(z);
            while z < hi && class(z) == kind {
                z = b.next_grapheme(z);
            }
        } else if z < hi && class(z) == 0 {
            while z < hi && class(z) == 0 {
                z = b.next_grapheme(z);
            }
        } else {
            while a > lo && class(b.prev_grapheme(a)) == 0 {
                a = b.prev_grapheme(a);
            }
        }
    }
    Some(Sel { anchor: a, head: z })
}

fn pair(left: usize, right: usize, around: bool) -> Sel {
    Sel {
        anchor: left + usize::from(!around),
        head: right + usize::from(around),
    }
}

pub(super) fn object(
    b: &Buffer,
    at: usize,
    key: char,
    around: bool,
    count: usize,
    budget: &mut usize,
) -> Option<Sel> {
    let r = b.rope();
    let (open, close) = match key {
        'w' | 'W' => return word(b, at, key == 'W', around, count),
        '(' | ')' | 'b' => ('(', ')'),
        '[' | ']' => ('[', ']'),
        '{' | '}' | 'B' => ('{', '}'),
        '<' | '>' => ('<', '>'),
        '"' | '\'' | '`' => (key, key),
        _ => return None,
    };
    let (lo, hi) = if open == close {
        bounds(b, at)
    } else {
        (
            at.saturating_sub(65536),
            at.saturating_add(65536).min(r.len_chars()),
        )
    };
    let mut stack = Vec::new();
    let mut escaped = false;
    let mut enclosed = 0;
    for (i, ch) in r.slice(lo..hi).chars().enumerate() {
        *budget = budget.checked_sub(1)?;
        let pos = lo + i;
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == close && !stack.is_empty() {
            let a = stack.pop()?;
            if (a <= at || open == close) && at <= pos {
                enclosed += 1;
                if enclosed == count {
                    return Some(pair(a, pos, around));
                }
            }
        } else if ch == open {
            if pos > at && stack.is_empty() && open != close {
                return None;
            }
            stack.push(pos);
        }
    }
    None
}

#[derive(Clone, Copy)]
pub(super) struct Seek {
    pub target: char,
    pub forward: bool,
    pub until: bool,
}
impl Seek {
    pub fn new(motion: char, target: char) -> Self {
        Self {
            target,
            forward: motion.is_ascii_lowercase(),
            until: matches!(motion, 't' | 'T'),
        }
    }
    pub fn reverse(self) -> Self {
        Self {
            forward: !self.forward,
            ..self
        }
    }
    pub fn destination(self, b: &Buffer, at: usize, count: usize, repeat: bool) -> Option<usize> {
        let (lo, hi) = bounds(b, at);
        let mut p = at;
        let mut left = count;
        loop {
            let prev = p;
            if self.forward {
                if p >= hi {
                    return None;
                }
                p = b.next_grapheme(p);
                if p >= hi {
                    return None;
                }
            } else {
                if p <= lo {
                    return None;
                }
                p = b.prev_grapheme(p);
            }
            if b.rope().char(p) == self.target && !(repeat && self.until && prev == at) {
                left -= 1;
                if left == 0 {
                    return Some(if self.until { prev } else { p });
                }
            }
        }
    }
}
