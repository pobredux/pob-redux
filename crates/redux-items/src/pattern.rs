use std::borrow::Cow;

const MAX_CAPTURES: usize = 32;
const UNCLOSED: isize = -1;

#[derive(Clone, Debug)]
pub struct Match<'s> {
    pub start: usize,
    pub end: usize,
    pub caps: Vec<&'s str>,
}

impl<'s> Match<'s> {
    pub fn cap(&self, index: usize) -> &'s str {
        self.caps.get(index).copied().unwrap_or("")
    }
}

struct State<'a> {
    src: &'a [u8],
    pat: &'a [u8],
    level: usize,
    caps: [(usize, isize); MAX_CAPTURES],
    depth: u32,
}

fn class(c: u8, cl: u8) -> bool {
    let res = match cl.to_ascii_lowercase() {
        b'a' => c.is_ascii_alphabetic(),
        b'c' => c.is_ascii_control(),
        b'd' => c.is_ascii_digit(),
        b'l' => c.is_ascii_lowercase(),
        b'p' => c.is_ascii_punctuation(),
        b's' => c == b' ' || (9..=13).contains(&c),
        b'u' => c.is_ascii_uppercase(),
        b'w' => c.is_ascii_alphanumeric(),
        b'x' => c.is_ascii_hexdigit(),
        _ => return cl == c,
    };
    if cl.is_ascii_uppercase() {
        !res
    } else {
        res
    }
}

impl State<'_> {
    fn class_end(&self, mut p: usize) -> usize {
        let c = self.pat.get(p).copied().unwrap_or(0);
        p += 1;
        match c {
            b'%' => p + 1,
            b'[' => {
                if self.pat.get(p) == Some(&b'^') {
                    p += 1;
                }
                loop {
                    let Some(&c) = self.pat.get(p) else {
                        return self.pat.len();
                    };
                    p += 1;
                    if c == b'%' {
                        p += 1;
                    }
                    if self.pat.get(p) == Some(&b']') {
                        return p + 1;
                    }
                }
            }
            _ => p,
        }
    }

    fn set_matches(&self, c: u8, mut p: usize, end: usize) -> bool {
        let mut positive = true;
        p += 1;
        if self.pat.get(p) == Some(&b'^') {
            positive = false;
            p += 1;
        }
        while p < end {
            if self.pat[p] == b'%' && p + 1 < end {
                p += 1;
                if class(c, self.pat[p]) {
                    return positive;
                }
                p += 1;
            } else if self.pat.get(p + 1) == Some(&b'-') && p + 2 < end {
                if self.pat[p] <= c && c <= self.pat[p + 2] {
                    return positive;
                }
                p += 3;
            } else {
                if self.pat[p] == c {
                    return positive;
                }
                p += 1;
            }
        }
        !positive
    }

    fn single(&self, s: usize, p: usize, ep: usize) -> bool {
        let Some(&c) = self.src.get(s) else {
            return false;
        };
        match self.pat[p] {
            b'.' => true,
            b'%' => self.pat.get(p + 1).is_some_and(|&cl| class(c, cl)),
            b'[' => self.set_matches(c, p, ep - 1),
            pc => pc == c,
        }
    }

    fn balance(&self, s: usize, p: usize) -> Option<usize> {
        let (open, close) = (*self.pat.get(p)?, *self.pat.get(p + 1)?);
        if self.src.get(s) != Some(&open) {
            return None;
        }
        let mut depth = 1;
        for i in s + 1..self.src.len() {
            let c = self.src[i];
            if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            } else if c == open {
                depth += 1;
            }
        }
        None
    }

    fn run(&mut self, s: usize, p: usize) -> Option<usize> {
        if self.depth > 180 {
            return None;
        }
        self.depth += 1;
        let result = self.step(s, p);
        self.depth -= 1;
        result
    }

    fn step(&mut self, mut s: usize, mut p: usize) -> Option<usize> {
        loop {
            let Some(&pc) = self.pat.get(p) else {
                return Some(s);
            };
            match pc {
                b'(' => {
                    if self.level >= MAX_CAPTURES {
                        return None;
                    }
                    let (next, len) = if self.pat.get(p + 1) == Some(&b')') { (p + 2, 0) } else { (p + 1, UNCLOSED) };
                    self.caps[self.level] = (s, len);
                    self.level += 1;
                    let result = self.run(s, next);
                    if result.is_none() {
                        self.level -= 1;
                    }
                    return result;
                }
                b')' => {
                    let open = (0..self.level).rev().find(|&i| self.caps[i].1 == UNCLOSED)?;
                    self.caps[open].1 = (s - self.caps[open].0) as isize;
                    let result = self.run(s, p + 1);
                    if result.is_none() {
                        self.caps[open].1 = UNCLOSED;
                    }
                    return result;
                }
                b'$' if p + 1 == self.pat.len() => {
                    return (s == self.src.len()).then_some(s);
                }
                b'%' if self.pat.get(p + 1) == Some(&b'b') => {
                    s = self.balance(s, p + 2)?;
                    p += 4;
                    continue;
                }
                b'%' if self.pat.get(p + 1) == Some(&b'f') => {
                    p += 2;
                    let ep = self.class_end(p);
                    let prev = if s == 0 { 0 } else { self.src[s - 1] };
                    let cur = self.src.get(s).copied().unwrap_or(0);
                    if self.set_matches(prev, p, ep - 1) || !self.set_matches(cur, p, ep - 1) {
                        return None;
                    }
                    p = ep;
                    continue;
                }
                b'%' if self.pat.get(p + 1).is_some_and(u8::is_ascii_digit) => {
                    let index = (self.pat[p + 1] - b'1') as usize;
                    if index >= self.level || self.caps[index].1 < 0 {
                        return None;
                    }
                    let (start, len) = self.caps[index];
                    let text = &self.src[start..start + len as usize];
                    if !self.src[s..].starts_with(text) {
                        return None;
                    }
                    s += text.len();
                    p += 2;
                    continue;
                }
                _ => {}
            }
            let ep = self.class_end(p);
            let hit = self.single(s, p, ep);
            match self.pat.get(ep) {
                Some(b'?') => {
                    if hit {
                        if let Some(end) = self.run(s + 1, ep + 1) {
                            return Some(end);
                        }
                    }
                    p = ep + 1;
                }
                Some(b'*') => return self.expand(s, p, ep),
                Some(b'+') => return if hit { self.expand(s + 1, p, ep) } else { None },
                Some(b'-') => loop {
                    if let Some(end) = self.run(s, ep + 1) {
                        return Some(end);
                    }
                    if !self.single(s, p, ep) {
                        return None;
                    }
                    s += 1;
                },
                _ => {
                    if !hit {
                        return None;
                    }
                    s += 1;
                    p = ep;
                }
            }
        }
    }

    fn expand(&mut self, s: usize, p: usize, ep: usize) -> Option<usize> {
        let mut count = 0;
        while self.single(s + count, p, ep) {
            count += 1;
        }
        loop {
            if let Some(end) = self.run(s + count, ep + 1) {
                return Some(end);
            }
            if count == 0 {
                return None;
            }
            count -= 1;
        }
    }
}

fn slice(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end).unwrap_or("")
}

pub fn find_at<'s>(text: &'s str, pattern: &str, init: usize) -> Option<Match<'s>> {
    let src = text.as_bytes();
    let (pat, anchored) = match pattern.as_bytes() {
        [b'^', rest @ ..] => (rest, true),
        all => (all, false),
    };
    let literal = pat.first().copied().filter(|c| !b"^$*+?.([%-".contains(c) && !matches!(pat.get(1), Some(b'*' | b'?' | b'-')));
    let mut s = init;
    while s <= src.len() {
        if let (Some(first), false) = (literal, anchored) {
            s += src[s..].iter().position(|c| *c == first)?;
        }
        let mut state = State { src, pat, level: 0, caps: [(0, 0); MAX_CAPTURES], depth: 0 };
        if let Some(end) = state.run(s, 0) {
            let caps = state.caps[..state.level]
                .iter()
                .map(|&(start, len)| slice(text, start, start + len.max(0) as usize))
                .collect();
            return Some(Match { start: s, end, caps });
        }
        if anchored {
            return None;
        }
        s += 1;
    }
    None
}

pub fn find<'s>(text: &'s str, pattern: &str) -> Option<Match<'s>> {
    find_at(text, pattern, 0)
}

pub fn is_match(text: &str, pattern: &str) -> bool {
    find(text, pattern).is_some()
}

pub fn capture<'s>(text: &'s str, pattern: &str) -> Option<&'s str> {
    let found = find(text, pattern)?;
    match found.caps.first() {
        Some(first) => Some(first),
        None => Some(slice(text, found.start, found.end)),
    }
}

pub fn gmatch<'s>(text: &'s str, pattern: &str) -> Vec<Match<'s>> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = find_at(text, pattern, at) {
        at = if found.end == found.start { found.end + 1 } else { found.end };
        out.push(found);
    }
    out
}

pub fn gsub_with<'s>(text: &'s str, pattern: &str, mut replace: impl FnMut(&Match<'s>) -> Option<String>) -> Cow<'s, str> {
    let mut out = String::new();
    let (mut at, mut copied, mut changed) = (0, 0, false);
    let anchored = pattern.starts_with('^');
    while let Some(found) = find_at(text, pattern, at) {
        let (start, end) = (found.start, found.end);
        if let Some(with) = replace(&found) {
            out.push_str(slice(text, copied, start));
            out.push_str(&with);
            copied = end;
            changed = true;
        }
        if anchored {
            break;
        }
        at = if end == start { end + 1 } else { end };
    }
    if !changed {
        return Cow::Borrowed(text);
    }
    out.push_str(slice(text, copied, text.len()));
    Cow::Owned(out)
}

pub fn gsub<'s>(text: &'s str, pattern: &str, with: &str) -> Cow<'s, str> {
    gsub_with(text, pattern, |found| {
        if !with.contains('%') {
            return Some(with.to_string());
        }
        let mut out = String::new();
        let mut chars = with.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('0') => out.push_str(slice(text, found.start, found.end)),
                Some(d) if d.is_ascii_digit() => {
                    let index = d as usize - '1' as usize;
                    if index == 0 && found.caps.is_empty() {
                        out.push_str(slice(text, found.start, found.end));
                    } else {
                        out.push_str(found.cap(index));
                    }
                }
                Some(other) => out.push(other),
                None => {}
            }
        }
        Some(out)
    })
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('%');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_captures_and_sets() {
        let m = find("Adds 3 to 7 Fire", "(%d+) to (%d+) (%a+)").unwrap();
        assert_eq!((m.start, m.end), (5, 16));
        assert_eq!(m.caps, ["3", "7", "Fire"]);
        assert_eq!(capture("{range:0.5}x", "{range:([^}]+)}"), Some("0.5"));
        assert_eq!(capture("a-b", "[%-]"), Some("-"));
        assert!(is_match("Item]x", "[]]"));
    }

    #[test]
    fn replaces_like_lua() {
        assert_eq!(gsub("a(b)c(d)", "%b()", ""), "ac");
        assert_eq!(gsub("hello", "", "-"), "-h-e-l-l-o-");
        assert_eq!(gsub("1-2", "(%d)%-(%d)", "%2-%1"), "2-1");
        assert_eq!(gsub("  x  ", "^%s*(.-)%s*$", "%1"), "x");
        assert_eq!(gsub("abc", "^a", "z"), "zbc");
    }

    #[test]
    fn frontier_and_lazy() {
        assert_eq!(gsub("THE (quick) fox", "%f[%a]%a+", "W"), "W (W) W");
        assert_eq!(capture("one and two", "^(.-) and "), Some("one"));
    }
}
