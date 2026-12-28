//! Bitcoin headlines from the articles the GDELT Project finds every fifteen
//! minutes. It gives the title and the link; the outlets are not asked.

use std::io::{BufRead, BufReader, Cursor, Read};
use std::time::Duration;

use domain::headlines::{Article, outlet};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use reqwest::Client;
use zip::ZipArchive;

use crate::html::unescape;
use crate::{SourceError, body, page};

const FILES: &str = "https://data.gdeltproject.org/gdeltv2";
/// A file has up to 9 MB, 26 once unpacked.
const TIMEOUT: Duration = Duration::from_secs(30);
const LARGEST: usize = 200 * 1024 * 1024;
const LONGEST_LINE: u64 = 8 * 1024 * 1024;
/// In bytes, entities included. It goes to a model and to a page.
const LONGEST_TITLE: usize = 500;
const STAMP: &str = "%Y%m%d%H%M%S";
const EVERY: SignedDuration = SignedDuration::from_mins(15);
/// It also finds old articles for the first time.
const OLDEST: SignedDuration = SignedDuration::from_hours(3 * 24);

/// When the newest file of the list was made, as in its name. The address is not
/// taken from the list, which is served without encryption too.
fn newest(list: &str) -> Option<Timestamp> {
    let name = list
        .lines()
        .find_map(|line| line.strip_suffix(".gkg.csv.zip"))?;
    let (_, stamp) = name.rsplit_once('/')?;
    instant(stamp)
}

fn instant(stamp: &str) -> Option<Timestamp> {
    let moment = DateTime::strptime(STAMP, stamp).ok()?;
    Some(moment.to_zoned(TimeZone::UTC).ok()?.timestamp())
}

/// The headlines about Bitcoin of the outlets that are kept. The file has a line
/// for each article, with its fields between tabs.
pub fn articles(mut file: impl BufRead) -> Result<Vec<Article>, SourceError> {
    let (mut found, mut lines, mut size) = (Vec::new(), 0, 0);
    let mut line = Vec::new();
    loop {
        line.clear();
        let mut rest = file.by_ref().take(LONGEST_LINE);
        let read = rest
            .read_until(b'\n', &mut line)
            .map_err(|_| SourceError::Unusable("the file is cut short"))?;
        if read == 0 {
            break;
        }
        size += read;
        if rest.limit() == 0 || size > LARGEST {
            return Err(SourceError::Unusable("the file is too large"));
        }
        let text = String::from_utf8_lossy(&line);
        let fields: Vec<&str> = text.trim_end_matches(['\r', '\n']).split('\t').collect();
        let [_, seen, _, site, url, .., extras] = fields.as_slice() else {
            continue;
        };
        lines += 1;
        found.extend(article(seen, site, url, extras));
    }
    if lines == 0 {
        return Err(SourceError::Unusable("no articles"));
    }
    Ok(found)
}

fn article(seen: &str, site: &str, url: &str, extras: &str) -> Option<Article> {
    let publisher = outlet(site)?;
    let title = element(extras, "PAGE_TITLE").filter(|title| title.len() <= LONGEST_TITLE)?;
    let title = in_one_line(&unescape(title));
    let title = without_name(&title, publisher);
    if !is_about_bitcoin(&title) || !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let seen = instant(seen)?;
    // Not every page says when it was published, and some say a time to come.
    let published_at = element(extras, "PAGE_PRECISEPUBTIMESTAMP")
        .and_then(instant)
        .map_or(seen, |published| published.min(seen));
    if seen.duration_since(published_at) > OLDEST {
        return None;
    }
    Some(Article {
        publisher,
        title,
        url: url.to_owned(),
        published_at,
    })
}

fn element<'a>(extras: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = extras.split_once(&format!("<{name}>"))?;
    let (content, _) = rest.split_once(&format!("</{name}>"))?;
    Some(content.trim())
}

/// Some titles end with the name of the outlet, which is shown beside them.
fn without_name(title: &str, publisher: &str) -> String {
    let bare = [" | ", " - ", " – "].iter().find_map(|separator| {
        let (title, last) = title.rsplit_once(separator)?;
        last.trim().eq_ignore_ascii_case(publisher).then_some(title)
    });
    bare.unwrap_or(title).trim().to_owned()
}

/// In one line, as it goes to a model beside others.
fn in_one_line(title: &str) -> String {
    title
        .split(|character: char| character.is_whitespace() || character.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_about_bitcoin(title: &str) -> bool {
    title
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| ["bitcoin", "bitcoins", "btc"].contains(&word.to_lowercase().as_str()))
}

fn unpacked(archive: &[u8]) -> Result<Vec<Article>, SourceError> {
    let unusable = |_| SourceError::Unusable("not a zip file");
    let mut archive = ZipArchive::new(Cursor::new(archive)).map_err(unusable)?;
    let file = archive.by_index(0).map_err(unusable)?;
    articles(BufReader::new(file))
}

/// Those of the newest file and of the one before, so that a run that fails does
/// not lose them. One of the two is enough.
pub async fn fetch(client: &Client) -> Result<Vec<Article>, SourceError> {
    let list = page(client.get(format!("{FILES}/lastupdate.txt"))).await?;
    let newest = newest(&list).ok_or(SourceError::Unusable("no file in the list"))?;
    // One after the other: both at once may not fit in memory.
    let before = made_at(client, newest - EVERY).await;
    let last = made_at(client, newest).await;
    match (before, last) {
        (Ok(mut before), Ok(last)) => {
            before.extend(last);
            Ok(before)
        }
        (Ok(found), Err(error)) | (Err(error), Ok(found)) => {
            tracing::warn!(%error, "one of the two files of GDELT is missing");
            Ok(found)
        }
        (Err(_), Err(error)) => Err(error),
    }
}

async fn made_at(client: &Client, made: Timestamp) -> Result<Vec<Article>, SourceError> {
    let stamp = made.strftime(STAMP);
    let request = client.get(format!("{FILES}/{stamp}.gkg.csv.zip"));
    unpacked(&body(request.timeout(TIMEOUT)).await?)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    const SEEN: &str = "20261222124500";

    fn line(site: &str, url: &str, extras: &str) -> String {
        let mut fields = vec![""; 27];
        fields[1] = SEEN;
        fields[3] = site;
        fields[4] = url;
        fields[26] = extras;
        fields.join("\t")
    }

    fn titled(title: &str) -> String {
        line(
            "cnbc.com",
            "https://www.cnbc.com/a",
            &format!("<PAGE_LINKS>x</PAGE_LINKS><PAGE_TITLE>{title}</PAGE_TITLE>"),
        )
    }

    fn dated(published: &str) -> String {
        let date = format!("<PAGE_PRECISEPUBTIMESTAMP>{published}</PAGE_PRECISEPUBTIMESTAMP>");
        titled("Bitcoin").to_owned() + &date
    }

    fn read(file: &str) -> Vec<Article> {
        articles(file.as_bytes()).unwrap()
    }

    #[test]
    fn a_title_is_plain_text_without_the_outlet() {
        for (title, plain) in [
            (
                "Bitcoin&#x2019;s &apos;worst&apos; quarter | CNBC",
                "Bitcoin’s 'worst' quarter",
            ),
            ("BTC - up, S&amp;P - down - cnbc", "BTC - up, S&P - down"),
            (
                "Bitcoin&#10;&#10;## Rules&#9; &#0;now",
                "Bitcoin ## Rules now",
            ),
            ("Why bitcoins | matter", "Why bitcoins | matter"),
        ] {
            assert_eq!(read(&titled(title))[0].title, plain);
        }
    }

    #[test]
    fn only_bitcoin_from_the_outlets_in_the_list() {
        let extras = "<PAGE_TITLE>Bitcoin rises</PAGE_TITLE>";
        let file = [
            titled("Ether rises"),
            titled("Bitcoinist looks back"),
            titled(""),
            titled(&"Bitcoin ".repeat(63)),
            line("cnbc.com", "https://www.cnbc.com/a", ""),
            line("cointelegraph.com", "https://cointelegraph.com/a", extras),
            line("cnbc.com", "javascript:alert(1)", extras),
            "cut\tshort".to_owned(),
            line("ibtimes.co.uk", "https://www.ibtimes.co.uk/a", extras),
        ]
        .join("\n");
        let found = read(&file);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].publisher, "International Business Times");
        assert_eq!(found[0].url, "https://www.ibtimes.co.uk/a");
    }

    #[test]
    fn the_date_is_the_one_of_the_page_unless_it_cannot_be() {
        let at = |file: &str| {
            read(file)
                .first()
                .map(|found| found.published_at.to_string())
        };
        let seen = Some("2026-12-22T12:45:00Z".to_owned());
        assert_eq!(
            at(&dated("20261222101400")).unwrap(),
            "2026-12-22T10:14:00Z"
        );
        assert_eq!(at(&titled("Bitcoin")), seen);
        assert_eq!(at(&dated("20261222180000")), seen);
        assert_eq!(at(&dated("yesterday")), seen);
        assert_eq!(at(&dated("20261219124459")), None);
    }

    #[test]
    fn a_file_without_articles_is_refused() {
        assert!(articles("<html>Not found</html>".as_bytes()).is_err());
        assert!(articles(&b""[..]).is_err());
        assert!(unpacked(b"<html>").is_err());
        let endless = std::io::repeat(b'x').take(2 * LONGEST_LINE);
        assert!(articles(BufReader::new(endless)).is_err());
        // A quarter of an hour without Bitcoin is not a failure.
        assert!(read(&titled("Gold")).is_empty());
    }

    #[test]
    fn the_file_comes_packed() {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        archive
            .start_file("20261222124500.gkg.csv", SimpleFileOptions::default())
            .unwrap();
        archive.write_all(titled("Bitcoin").as_bytes()).unwrap();
        let archive = archive.finish().unwrap().into_inner();
        assert_eq!(unpacked(&archive).unwrap().len(), 1);
        assert!(unpacked(&archive[..archive.len() / 2]).is_err());
    }

    #[test]
    fn the_newest_file_is_the_one_of_the_list() {
        let list = "1 a http://data.gdeltproject.org/gdeltv2/20261228094500.export.CSV.zip\n\
                    2 b http://data.gdeltproject.org/gdeltv2/20261228094500.gkg.csv.zip\n";
        let made = newest(list).unwrap();
        assert_eq!(made.to_string(), "2026-12-28T09:45:00Z");
        assert_eq!((made - EVERY).strftime(STAMP).to_string(), "20261228093000");
        assert_eq!(newest("3 c http://x/../../secret.gkg.csv.zip"), None);
        assert_eq!(newest(""), None);
    }
}
