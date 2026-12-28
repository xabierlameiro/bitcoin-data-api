//! Just enough markup to read the tables of a statistical release, or a feed.

/// The text of each cell, by table and row. Tags count as spaces. Tables inside
/// tables are not handled; the releases have none.
pub fn tables(page: &str) -> Vec<Vec<Vec<String>>> {
    elements(page, &["table"])
        .map(|table| {
            elements(table, &["tr"])
                .map(|row| elements(row, &["td", "th"]).map(text).collect())
                .collect()
        })
        .collect()
}

/// What is inside each of these elements, in order. One left open is dropped.
pub fn elements<'a>(
    page: &'a str,
    names: &'static [&'static str],
) -> impl Iterator<Item = &'a str> {
    let mut rest = page;
    std::iter::from_fn(move || {
        loop {
            rest = &rest[rest.find('<')? + 1..];
            let opened = names.iter().find(|name| {
                rest.strip_prefix(**name)
                    .is_some_and(|after| after.starts_with(|next: char| !next.is_alphanumeric()))
            });
            if let Some(name) = opened {
                let inside = &rest[rest.find('>')? + 1..];
                let (content, after) = inside.split_once(&format!("</{name}>"))?;
                rest = after;
                return Some(content);
            }
        }
    })
}

fn text(content: &str) -> String {
    let mut parts = content.split('<');
    let mut plain = parts.next().unwrap_or_default().to_owned();
    // The rest start inside a tag.
    for part in parts {
        plain.push(' ');
        plain.push_str(part.split_once('>').map_or("", |(_, after)| after));
    }
    let plain = plain.replace("&#xa0;", " ").replace("&nbsp;", " ");
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `- 17,843`: the sign apart, and commas. None for anything else.
pub fn number(cell: &str) -> Option<f64> {
    let digits = cell.replace([' ', ',', '+'], "");
    digits.parse().ok().filter(|value: &f64| value.is_finite())
}

/// Text without its entities. One that is not known stays as it came.
pub fn unescape(content: &str) -> String {
    let mut plain = String::with_capacity(content.len());
    let mut rest = content;
    while let Some((before, after)) = rest.split_once('&') {
        plain.push_str(before);
        let entity = after
            .split_once(';')
            .and_then(|(name, tail)| Some((character(name)?, tail)));
        rest = if let Some((character, tail)) = entity {
            plain.push(character);
            tail
        } else {
            plain.push('&');
            after
        };
    }
    plain + rest
}

fn character(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "apos" => Some('\''),
        "gt" => Some('>'),
        "lt" => Some('<'),
        "quot" => Some('"'),
        _ => {
            let code = entity.strip_prefix('#')?;
            let code = match code.strip_prefix(['x', 'X']) {
                Some(code) => u32::from_str_radix(code, 16),
                None => code.parse(),
            };
            char::from_u32(code.ok()?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_read_without_their_markup() {
        let page = r#"<p>a < b</p><table class="x"><thead><tr><th>Week<br>ended</th></tr></thead>
            <tr style="h"><td id="1"><p>&#xa0;<span>-</span><span>&#xa0; 1,2</span></p></td><td/></tr>
            </table><table><tr><td>2</td></tr></table>"#;
        assert_eq!(
            tables(page),
            [
                vec![vec!["Week ended".to_owned()], vec!["- 1,2".to_owned()]],
                vec![vec!["2".to_owned()]]
            ]
        );
    }

    #[test]
    fn only_numbers_are_numbers() {
        assert_eq!(number("6,749,679"), Some(6_749_679.0));
        assert_eq!(number("- 17,843"), Some(-17_843.0));
        assert_eq!(number("+ 6,572"), Some(6_572.0));
        for text in ["", "...", "(0)", "1,238.2 e", "inf"] {
            assert_eq!(number(text), None, "{text}");
        }
    }
}
