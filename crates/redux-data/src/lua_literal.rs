//! Reads the table literals in PoB's Lua files that hold words to show. Nothing is run.

use rustc_hash::FxHashMap;

/// A value written in a Lua file. What only running the file would tell stays as its text.
#[derive(Clone, Debug, PartialEq)]
pub enum LuaLiteral {
    Nil,
    Bool(bool),
    Number(f64),
    Text(String),
    Table(LuaTable),
    Code(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LuaTable {
    pub list: Vec<LuaLiteral>,
    pub fields: Vec<(String, LuaLiteral)>,
}

impl LuaTable {
    pub fn get(&self, name: &str) -> Option<&LuaLiteral> {
        self.fields.iter().rev().find(|(own, _)| own == name).map(|(_, value)| value)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.get(name)?.as_text()
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        match self.get(name)? {
            LuaLiteral::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn is_true(&self, name: &str) -> bool {
        self.get(name) == Some(&LuaLiteral::Bool(true))
    }

    pub fn table(&self, name: &str) -> Option<&LuaTable> {
        self.get(name)?.as_table()
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.list.iter().filter_map(LuaLiteral::as_text)
    }
}

impl LuaLiteral {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_table(&self) -> Option<&LuaTable> {
        match self {
            Self::Table(table) => Some(table),
            _ => None,
        }
    }

    /// The table that starts at the first `{` after `marker`.
    pub fn table_after(source: &str, marker: &str) -> Option<LuaTable> {
        let from = source.find(marker)? + marker.len();
        let open = from + source[from..].find('{')?;
        Reader { bytes: source.as_bytes(), at: open }.table()
    }

    /// The value of one expression, which can join texts with `..`.
    pub fn parse(source: &str) -> Option<Self> {
        Reader { bytes: source.as_bytes(), at: 0 }.value()
    }
}

/// What a short expression over known numbers gives: joined texts, products, `tostring`, `m_floor` and `s_format` with `%g`.
pub(crate) enum Expression {
    Text(String),
    Number(f64),
}

impl Expression {
    pub fn value(source: &str, numbers: &FxHashMap<String, f64>) -> Option<Self> {
        Reader { bytes: source.as_bytes(), at: 0 }.joined(numbers)
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Text(_) => None,
            Self::Number(own) => Some(*own),
        }
    }

    pub fn text(self) -> String {
        match self {
            Self::Text(own) => own,
            Self::Number(own) => own.to_string(),
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &[u8] {
        self.bytes.get(self.at..).unwrap_or_default()
    }

    fn text(&self, from: usize, to: usize) -> String {
        String::from_utf8_lossy(self.bytes.get(from..to).unwrap_or_default()).into_owned()
    }

    fn skip_space(&mut self) {
        loop {
            let blank = self.rest().iter().take_while(|byte| byte.is_ascii_whitespace()).count();
            self.at += blank;
            if !self.rest().starts_with(b"--") {
                return;
            }
            self.at += 2;
            if self.long_bracket().is_none() {
                self.at += self.rest().iter().take_while(|&&byte| byte != b'\n').count();
            }
        }
    }

    fn long_bracket(&mut self) -> Option<String> {
        let rest = self.rest();
        let level = rest.strip_prefix(b"[")?.iter().take_while(|&&byte| byte == b'=').count();
        if rest.get(level + 1) != Some(&b'[') {
            return None;
        }
        let close = [b"]".as_slice(), &b"=".repeat(level), b"]"].concat();
        let start = self.at + level + 2;
        let body = self.bytes.get(start..)?;
        let length = body.windows(close.len()).position(|part| part == close)?;
        self.at = start + length + close.len();
        let text = String::from_utf8_lossy(&body[..length]).replace("\r\n", "\n");
        Some(text.strip_prefix('\n').map_or(text.clone(), str::to_string))
    }

    fn quoted(&mut self) -> Option<String> {
        let quote = *self.rest().first().filter(|byte| matches!(byte, b'"' | b'\''))?;
        self.at += 1;
        let mut out = Vec::new();
        loop {
            let byte = *self.rest().first()?;
            self.at += 1;
            match byte {
                _ if byte == quote => return Some(String::from_utf8_lossy(&out).into_owned()),
                b'\\' => {
                    let escaped = *self.rest().first()?;
                    self.at += 1;
                    match escaped {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'0'..=b'9' => {
                            let more = self.rest().iter().take(2).take_while(|byte| byte.is_ascii_digit()).count();
                            out.push(self.text(self.at - 1, self.at + more).parse().ok()?);
                            self.at += more;
                        }
                        b'\r' if self.rest().first() == Some(&b'\n') => {
                            self.at += 1;
                            out.push(b'\n');
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        self.quoted().or_else(|| self.long_bracket())
    }

    fn word(&mut self) -> String {
        let from = self.at;
        self.at += self.rest().iter().take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_').count();
        self.text(from, self.at)
    }

    fn ends_value(&mut self) -> bool {
        self.skip_space();
        matches!(self.rest().first(), None | Some(b',' | b';' | b'}'))
    }

    fn value(&mut self) -> Option<LuaLiteral> {
        self.skip_space();
        let from = self.at;
        if self.rest().first() == Some(&b'{') {
            if let Some(table) = self.table() {
                if self.ends_value() {
                    return Some(LuaLiteral::Table(table));
                }
            }
        } else if let Some(mut text) = self.string() {
            while !self.ends_value() && self.rest().starts_with(b"..") {
                self.at += 2;
                self.skip_space();
                match self.string() {
                    Some(more) => text.push_str(&more),
                    None => return self.code(from),
                }
            }
            if self.ends_value() {
                return Some(LuaLiteral::Text(text));
            }
        } else if self.rest().first().is_some_and(|byte| byte.is_ascii_digit() || matches!(byte, b'-' | b'.')) {
            let length = self.rest().iter().take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'+')).count();
            let number = self.text(self.at, self.at + length).parse().ok();
            self.at += length;
            if let (Some(number), true) = (number, self.ends_value()) {
                return Some(LuaLiteral::Number(number));
            }
        } else {
            let known = match self.word().as_str() {
                "nil" => Some(LuaLiteral::Nil),
                "true" => Some(LuaLiteral::Bool(true)),
                "false" => Some(LuaLiteral::Bool(false)),
                _ => None,
            };
            if let (Some(known), true) = (known, self.ends_value()) {
                return Some(known);
            }
        }
        self.code(from)
    }

    fn joined(&mut self, numbers: &FxHashMap<String, f64>) -> Option<Expression> {
        let mut out = self.product(numbers)?;
        loop {
            if self.next_is("..") {
                out = Expression::Text(out.text() + &self.product(numbers)?.text());
            } else if self.next_is("-") {
                out = Expression::Number(out.number()? - self.product(numbers)?.number()?);
            } else {
                return Some(out);
            }
        }
    }

    fn product(&mut self, numbers: &FxHashMap<String, f64>) -> Option<Expression> {
        let mut out = self.atom(numbers)?;
        loop {
            if self.next_is("*") {
                out = Expression::Number(out.number()? * self.atom(numbers)?.number()?);
            } else if self.next_is("/") {
                out = Expression::Number(out.number()? / self.atom(numbers)?.number()?);
            } else {
                return Some(out);
            }
        }
    }

    fn next_is(&mut self, sign: &str) -> bool {
        self.skip_space();
        let found = self.rest().starts_with(sign.as_bytes());
        self.at += if found { sign.len() } else { 0 };
        found
    }

    fn atom(&mut self, numbers: &FxHashMap<String, f64>) -> Option<Expression> {
        self.skip_space();
        if let Some(text) = self.string() {
            return Some(Expression::Text(text));
        }
        let from = self.at;
        loop {
            self.word();
            let joins = self.rest().first() == Some(&b'.') && self.rest().get(1) != Some(&b'.');
            match self.rest().first() {
                Some(b'[' | b']' | b'"') => self.at += 1,
                _ if joins => self.at += 1,
                _ => break,
            }
        }
        let name = self.text(from, self.at);
        if let Some(number) = numbers.get(&name).copied().or_else(|| name.parse().ok()) {
            return Some(Expression::Number(number));
        }
        if !self.next_is("(") {
            return None;
        }
        let mut given = vec![self.joined(numbers)?];
        while self.next_is(",") {
            given.push(self.joined(numbers)?);
        }
        if !self.next_is(")") {
            return None;
        }
        let mut given = given.into_iter();
        let first = given.next()?;
        Some(match name.as_str() {
            "tostring" => Expression::Text(first.text()),
            "m_floor" => Expression::Number(first.number()?.floor()),
            "s_format" => Expression::Text(given.fold(first.text(), |words, own| words.replacen("%g", &own.text(), 1)).replace("%%", "%")),
            _ => return None,
        })
    }

    /// Everything up to the comma or bracket that ends the value.
    fn code(&mut self, from: usize) -> Option<LuaLiteral> {
        self.at = from;
        let (mut brackets, mut blocks) = (0usize, 0usize);
        loop {
            self.skip_space();
            let byte = *self.rest().first()?;
            if brackets == 0 && blocks == 0 && matches!(byte, b',' | b';' | b'}') {
                return Some(LuaLiteral::Code(self.text(from, self.at).trim().to_string()));
            }
            if self.string().is_some() {
                continue;
            }
            if byte.is_ascii_alphabetic() || byte == b'_' {
                match self.word().as_str() {
                    "function" | "if" | "do" | "repeat" => blocks += 1,
                    "end" | "until" => blocks = blocks.checked_sub(1)?,
                    _ => {}
                }
                continue;
            }
            match byte {
                b'(' | b'{' | b'[' => brackets += 1,
                b')' | b'}' | b']' => brackets = brackets.checked_sub(1)?,
                _ => {}
            }
            self.at += 1;
        }
    }

    fn table(&mut self) -> Option<LuaTable> {
        self.at += 1;
        let mut out = LuaTable::default();
        loop {
            self.skip_space();
            match self.rest().first()? {
                b'}' => {
                    self.at += 1;
                    return Some(out);
                }
                b',' | b';' => self.at += 1,
                _ => match self.key() {
                    Some(key) => {
                        let value = self.value()?;
                        if key.parse() == Ok(out.list.len() + 1) {
                            out.list.push(value);
                        } else {
                            out.fields.push((key, value));
                        }
                    }
                    None => {
                        let value = self.value()?;
                        out.list.push(value);
                    }
                },
            }
        }
    }

    fn key(&mut self) -> Option<String> {
        let from = self.at;
        let key = if self.rest().first() == Some(&b'[') && !matches!(self.rest().get(1), Some(b'[' | b'=')) {
            self.at += 1;
            self.skip_space();
            let start = self.at;
            let key = self.string().unwrap_or_else(|| {
                self.at += self.rest().iter().take_while(|&&byte| byte != b']').count();
                self.text(start, self.at).trim().to_string()
            });
            self.skip_space();
            self.at += 1;
            key
        } else {
            self.word()
        };
        self.skip_space();
        if !key.is_empty() && self.rest().first() == Some(&b'=') && self.rest().get(1) != Some(&b'=') {
            self.at += 1;
            return Some(key);
        }
        self.at = from;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_words_and_leaves_code_alone() {
        let source = r#"local x = {
            { section = "General", col = 1 }, -- a comment }
            { var = "a", label = "One " .. 'two\n', tooltip = [[
long "text"]], apply = function(val, list) if val then for i = 1, 2 do list:New({ val }) end end end, default = -1.5 },
            { var = "b", list = data.list, tooltip = s_format("%d, %s", 1, "}"), ["odd key"] = true, [4] = nil },
        }"#;
        let table = LuaLiteral::table_after(source, "local x").unwrap();
        let rows: Vec<&LuaTable> = table.list.iter().filter_map(LuaLiteral::as_table).collect();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].text("label"), Some("One two\n"));
        assert_eq!(rows[1].text("tooltip"), Some("long \"text\""));
        assert_eq!(rows[1].number("default"), Some(-1.5));
        assert_eq!(rows[2].get("list"), Some(&LuaLiteral::Code("data.list".into())));
        assert_eq!(rows[2].get("tooltip"), Some(&LuaLiteral::Code("s_format(\"%d, %s\", 1, \"}\")".into())));
        assert!(rows[2].is_true("odd key") && rows[2].get("4") == Some(&LuaLiteral::Nil));
        let numbers = FxHashMap::from_iter([("data.a[2]".to_string(), 2.5)]);
        let told = |code: &str| Expression::value(code, &numbers).map(Expression::text);
        assert_eq!(told("[[a ]]..tostring(m_floor(data.a[2] * 10 / 2))..'%' , other"), Some("a 12%".into()));
        assert_eq!(told("s_format(\"%g%% of\", data.a[2] / 2)"), Some("1.25% of".into()));
        assert_eq!(told("data.b"), None);
        assert_eq!(LuaLiteral::parse("{ 1, 'a' }").and_then(|v| v.as_table().map(|t| t.list.len())), Some(2));
    }
}
