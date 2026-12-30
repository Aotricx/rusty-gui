use super::*;
pub(super) fn column(mut n: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            break;
        }
        n = n / 26 - 1
    }
    out
}
impl Cells {
    pub(super) fn raw(&self, (r, k): Pos) -> &str {
        self.raw
            .get(r)
            .and_then(|row| row.get(k))
            .map_or("", String::as_str)
    }
    fn number(&self, p: Pos, depth: usize) -> Number {
        if p.0 >= self.raw.len() || p.1 >= self.width {
            return Err("#REF");
        }
        if let Some(v) = self.cache.borrow().get(&p) {
            return *v;
        }
        if depth > 96 {
            return Err("#DEPTH");
        }
        let source = self.raw(p).trim();
        let value = if let Some(text) = source.strip_prefix('=') {
            self.cache.borrow_mut().insert(p, Err("#CYCLE"));
            let mut parser = Expression {
                rest: text,
                cells: self,
            };
            let v = parser.expr(0, depth + 1);
            if v.is_ok() && !parser.rest.trim().is_empty() {
                Err("#SYNTAX")
            } else {
                v
            }
        } else if source.is_empty() {
            Ok(0.)
        } else {
            source.parse::<f64>().map_err(|_| "#VALUE")
        };
        let value = value.and_then(|n| if n.is_finite() { Ok(n) } else { Err("#NUM") });
        let mut cache = self.cache.borrow_mut();
        if value == Err("#DEPTH") {
            cache.remove(&p);
        } else {
            cache.insert(p, value);
        }
        value
    }
    pub(super) fn write(&mut self, p: Pos, v: String) -> String {
        self.cache.get_mut().clear();
        let row = &mut self.raw[p.0];
        if p.1 >= row.len() {
            row.resize(p.1 + 1, String::new())
        }
        std::mem::replace(&mut row[p.1], v)
    }
}
struct Expression<'a> {
    rest: &'a str,
    cells: &'a Cells,
}
impl Expression<'_> {
    fn eat(&mut self, c: char) -> bool {
        self.rest = self.rest.trim_start();
        if let Some(tail) = self.rest.strip_prefix(c) {
            self.rest = tail;
            true
        } else {
            false
        }
    }
    fn reference(&mut self) -> Result<Pos, &'static str> {
        self.rest = self.rest.trim_start();
        self.eat('$');
        let mut k = 0usize;
        while let Some(b) = self.rest.bytes().next().filter(u8::is_ascii_alphabetic) {
            k = k
                .checked_mul(26)
                .and_then(|n| n.checked_add((b.to_ascii_uppercase() - b'A' + 1) as usize))
                .ok_or("#REF")?;
            self.rest = &self.rest[1..]
        }
        self.eat('$');
        let n = self.rest.bytes().take_while(u8::is_ascii_digit).count();
        let r = self.rest[..n].parse::<usize>().map_err(|_| "#REF")?;
        self.rest = &self.rest[n..];
        Ok((
            r.checked_sub(1).ok_or("#REF")?,
            k.checked_sub(1).ok_or("#REF")?,
        ))
    }
    fn expr(&mut self, min: u8, depth: usize) -> Number {
        // Bound the combined parentheses and reference stack for pasted formulas.
        if depth > 96 {
            return Err("#DEPTH");
        }
        if self.rest.starts_with("#REF") {
            return Err("#REF");
        }
        let mut v = if self.eat('(') {
            let n = self.expr(0, depth + 1)?;
            if !self.eat(')') {
                return Err("#SYNTAX");
            }
            n
        } else if self.eat('-') {
            -self.expr(3, depth + 1)?
        } else if self
            .rest
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '$')
        {
            let len = self
                .rest
                .bytes()
                .take_while(u8::is_ascii_alphabetic)
                .count();
            if self.rest[len..].starts_with('(') {
                let op = self.rest[..len].to_ascii_uppercase();
                self.rest = &self.rest[len + 1..];
                let (r, k) = self.reference()?;
                if !self.eat(':') {
                    return Err("#SYNTAX");
                }
                let (s, l) = self.reference()?;
                if !self.eat(')') {
                    return Err("#SYNTAX");
                }
                if s.max(r) >= self.cells.raw.len() || k.max(l) >= self.cells.width {
                    return Err("#REF");
                }
                let mut total = 0.;
                let mut count = 0.;
                let mut low = f64::INFINITY;
                let mut high = f64::NEG_INFINITY;
                for i in r.min(s)..=r.max(s) {
                    // A range can include a caption or a ragged row.
                    let end = (k.max(l) + 1).min(self.cells.raw[i].len());
                    for j in k.min(l)..end {
                        let raw = self.cells.raw((i, j)).trim();
                        if raw.starts_with('=') || raw.parse::<f64>().is_ok() {
                            let value = self.cells.number((i, j), depth + 1)?;
                            total += value;
                            low = low.min(value);
                            high = high.max(value);
                            count += 1.;
                        }
                    }
                }
                match op.as_str() {
                    "SUM" => total,
                    "COUNT" => count,
                    "MIN" if count > 0. => low,
                    "MAX" if count > 0. => high,
                    "MIN" | "MAX" => 0.,
                    "AVERAGE" if count > 0. => total / count,
                    "AVERAGE" => return Err("#DIV/0"),
                    _ => return Err("#NAME"),
                }
            } else {
                let p = self.reference()?;
                self.cells.number(p, depth + 1)?
            }
        } else {
            let n = self
                .rest
                .bytes()
                .take_while(|b| b.is_ascii_digit() || *b == b'.')
                .count();
            let v = self.rest[..n].parse::<f64>().map_err(|_| "#SYNTAX")?;
            self.rest = &self.rest[n..];
            v
        };
        loop {
            self.rest = self.rest.trim_start();
            let Some(op) = self.rest.bytes().next() else {
                break;
            };
            let prec = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' => 2,
                _ => break,
            };
            if prec < min {
                break;
            }
            self.rest = &self.rest[1..];
            let rhs = self.expr(prec + 1, depth + 1)?;
            v = match op {
                b'+' => v + rhs,
                b'-' => v - rhs,
                b'*' => v * rhs,
                _ if rhs == 0. => return Err("#DIV/0"),
                _ => v / rhs,
            };
        }
        Ok(v)
    }
}
impl Cells {
    pub(super) fn value(&self, p: Pos) -> String {
        let text = self.raw(p);
        if text.trim_start().starts_with('=') {
            self.number(p, 0)
                .map_or_else(str::to_owned, |v| v.to_string())
        } else {
            text.into()
        }
    }
}
impl Cells {
    pub(super) fn references<'a>(
        &'a self,
        raw: &'a str,
    ) -> impl Iterator<Item = (usize, &'a str, Pos)> {
        let mut offset = 0;
        raw.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '$')
            .filter_map(move |token| {
                let start = offset;
                offset += token.len() + 1;
                let mut expr = Expression {
                    rest: token,
                    cells: self,
                };
                let pos = expr.reference().ok()?;
                expr.rest.is_empty().then_some((start, token, pos))
            })
    }
    pub(super) fn translated(&self, from: Pos, to: Pos) -> String {
        let raw = self.raw(from);
        if !raw.trim_start().starts_with('=') {
            return raw.into();
        }
        let mut out = String::new();
        let mut end = 0;
        for (start, token, (row, col)) in self.references(raw) {
            out.push_str(&raw[end..start]);
            end = start + token.len();
            let fixed_col = token.starts_with('$');
            let fixed_row = token.trim_start_matches('$').contains('$');
            let shift = |n: usize, a: usize, b: usize, fixed: bool| {
                if fixed {
                    Some(n)
                } else {
                    n.checked_add_signed(b as isize - a as isize)
                }
            };
            let (Some(r), Some(k)) = (
                shift(row, from.0, to.0, fixed_row),
                shift(col, from.1, to.1, fixed_col),
            ) else {
                return "=#REF".into();
            };
            if fixed_col {
                out.push('$')
            }
            out.push_str(&column(k));
            if fixed_row {
                out.push('$')
            }
            out.push_str(&r.saturating_add(1).to_string())
        }
        out.push_str(&raw[end..]);
        out
    }
}
