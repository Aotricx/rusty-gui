use super::*;

fn field(out: &mut String, value: &str, external: bool) {
    let quote = value.contains([',', '"', '\r', '\n']);
    if quote {
        out.push('"');
    }
    // Keep caller-supplied names literal in spreadsheet programs.
    if external && value.trim_start().starts_with(['=', '+', '-', '@']) {
        out.push('\'');
    }
    for ch in value.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    if quote {
        out.push('"');
    }
}

impl SeriesChart {
    /// CSV text for the last laid-out page, excluding switched-off series.
    /// Returns an empty string when nothing is displayed. Measurements use a
    /// decimal point without grouping, units or custom shortening. Text labels
    /// starting with spreadsheet formula indicators receive a leading apostrophe.
    pub fn shown_csv(&self) -> String {
        let shown = || self.page().map(|i| &self.rows[i]).filter(|r| !r.hidden);
        if shown().next().is_none() {
            return String::new();
        }
        let numbers = Numbers {
            csv: true,
            ..Numbers::default()
        };
        let columns = shown()
            .find_map(|row| row.mark.as_ref().map(|m| m.fields(&numbers)))
            .unwrap_or_else(|| vec![("Value", String::new())]);
        let mut out = String::from("Name");
        let position = self.cursor.as_ref().map(|_| self.caption());
        if position.is_some() {
            out.push_str(",Position");
        }
        for (key, _) in &columns {
            out.push(',');
            out.push_str(if key.is_empty() { "Status" } else { key });
        }
        out.push_str("\r\n");
        for row in shown() {
            field(&mut out, &row.name, true);
            if let Some(value) = &position {
                out.push(',');
                field(&mut out, value, true);
            }
            if let Some(m) = &row.mark {
                for (key, value) in m.fields(&numbers) {
                    out.push(',');
                    if !matches!(value.as_str(), "—" | "No data") || matches!(key, "From" | "To")
                    {
                        field(&mut out, &value, matches!(key, "From" | "To"));
                    }
                }
            } else {
                for _ in &columns {
                    out.push(',');
                }
            }
            out.push_str("\r\n");
        }
        out
    }
}
