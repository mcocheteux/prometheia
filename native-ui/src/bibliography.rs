use biblatex::{Bibliography, ChunksExt, EntryType, Person};
use prometheia_library::{BibliographyReference, Creator};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub fn read(path: &Path) -> Result<(Vec<BibliographyReference>, usize), String> {
    let size = path.metadata().map_err(|error| error.to_string())?.len();
    if size > 16 * 1024 * 1024 {
        return Err("Choose a bibliography smaller than 16 MB.".into());
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        if bytes.len() % 2 != 0 {
            return Err("Invalid UTF-16 bibliography.".into());
        }
        let little = bytes[0] == 0xff;
        let words = bytes[2..]
            .chunks_exact(2)
            .map(|pair| {
                let pair = [pair[0], pair[1]];
                if little {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            })
            .collect::<Vec<_>>();
        String::from_utf16(&words).map_err(|error| error.to_string())?
    } else {
        String::from_utf8(bytes).map_err(|error| error.to_string())?
    };
    let text = text.trim_start_matches('\u{feff}');
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "bib" | "bibtex" => parse_bibtex(text),
        "ris" => Ok(parse_ris(text)),
        _ => Err("Choose a BibTeX (.bib) or RIS (.ris) file.".into()),
    }
}

fn parse_bibtex(text: &str) -> Result<(Vec<BibliographyReference>, usize), String> {
    let bibliography = Bibliography::parse(text).map_err(|error| error.to_string())?;
    let mut references = Vec::new();
    let mut skipped = 0;
    for entry in bibliography.iter() {
        let field = |key: &str| {
            entry
                .fields
                .get(key)
                .map(|chunks| chunks.format_verbatim())
                .unwrap_or_default()
        };
        let title = field("title");
        if title.trim().is_empty() || matches!(entry.entry_type, EntryType::XData | EntryType::Set)
        {
            skipped += 1;
            continue;
        }
        let kind = match &entry.entry_type {
            EntryType::Article | EntryType::SuppPeriodical => "journalArticle",
            EntryType::Book | EntryType::Booklet | EntryType::MvBook | EntryType::Collection => {
                "book"
            }
            EntryType::InBook | EntryType::InCollection | EntryType::BookInBook => "bookSection",
            EntryType::InProceedings => "conferencePaper",
            EntryType::PhdThesis | EntryType::MastersThesis | EntryType::Thesis => "thesis",
            EntryType::TechReport | EntryType::Report => "report",
            EntryType::Patent => "patent",
            EntryType::Online => "webpage",
            EntryType::Software => "software",
            EntryType::Dataset => "dataset",
            EntryType::Unpublished => "manuscript",
            EntryType::Unknown(name) if name.eq_ignore_ascii_case("preprint") => "preprint",
            _ => "document",
        };
        let mut fields = BTreeMap::new();
        for (source, target) in [
            ("abstract", "abstractNote"),
            ("publisher", "publisher"),
            ("address", "place"),
            ("location", "place"),
            ("volume", "volume"),
            ("number", "issue"),
            ("pages", "pages"),
            ("pagetotal", "numPages"),
            ("edition", "edition"),
            ("doi", "DOI"),
            ("url", "url"),
            ("isbn", "ISBN"),
            ("issn", "ISSN"),
            ("language", "language"),
            ("series", "seriesTitle"),
            ("urldate", "accessDate"),
            ("institution", "institution"),
            ("school", "university"),
        ] {
            insert(&mut fields, target, field(source));
        }
        let date = field("date");
        insert(
            &mut fields,
            "date",
            if date.is_empty() { field("year") } else { date },
        );
        let (source, target) = match kind {
            "bookSection" => ("booktitle", "bookTitle"),
            "conferencePaper" => ("booktitle", "proceedingsTitle"),
            _ => ("journaltitle", "publicationTitle"),
        };
        let container = field(source);
        insert(
            &mut fields,
            target,
            if container.is_empty() && source == "journaltitle" {
                field("journal")
            } else {
                container
            },
        );
        insert(&mut fields, "citationKey", entry.key.clone());
        let creators = ["author", "editor", "translator"]
            .into_iter()
            .flat_map(|role| {
                entry
                    .get_as::<Vec<Person>>(role)
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |person| {
                        let family = [person.prefix, person.name, person.suffix]
                            .into_iter()
                            .filter(|part| !part.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        Creator {
                            given: person.given_name,
                            family,
                            role: role.into(),
                            literal: false,
                        }
                    })
            })
            .collect();
        references.push(BibliographyReference {
            title,
            kind: kind.into(),
            fields,
            creators,
            tags: tags(&field("keywords")),
        });
    }
    Ok((references, skipped))
}

fn insert(fields: &mut BTreeMap<String, String>, name: &str, value: String) {
    if !value.trim().is_empty() {
        fields.insert(name.into(), value.trim().into());
    }
}

fn tags(text: &str) -> Vec<String> {
    text.split([',', ';'])
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn parse_ris(text: &str) -> (Vec<BibliographyReference>, usize) {
    let pattern = regex::Regex::new(r"^([A-Z][A-Z0-9])\s+-\s?(.*)$").unwrap();
    let mut records = Vec::new();
    let mut active = Vec::<(String, String)>::new();
    for line in text.lines() {
        if let Some(matches) = pattern.captures(line) {
            let key = matches[1].to_owned();
            if key == "TY" && !active.is_empty() {
                records.push(std::mem::take(&mut active));
            }
            if key == "ER" {
                if !active.is_empty() {
                    records.push(std::mem::take(&mut active));
                }
            } else if key == "TY" || !active.is_empty() {
                active.push((key, matches[2].trim().to_owned()));
            }
        } else if let Some((_, value)) = active.last_mut() {
            if !line.trim().is_empty() {
                value.push('\n');
                value.push_str(line.trim());
            }
        }
    }
    if !active.is_empty() {
        records.push(active);
    }
    let count = records.len();
    let references: Vec<_> = records.into_iter().filter_map(ris_reference).collect();
    let skipped = count - references.len();
    (references, skipped)
}

fn ris_reference(record: Vec<(String, String)>) -> Option<BibliographyReference> {
    let first = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| {
                record
                    .iter()
                    .find(|(k, v)| k == key && !v.is_empty())
                    .map(|(_, v)| v.clone())
            })
            .unwrap_or_default()
    };
    let kind = match first(&["TY"]).as_str() {
        "JOUR" | "EJOUR" | "JFULL" => "journalArticle",
        "BOOK" | "EBOOK" | "EDBOOK" => "book",
        "CHAP" | "ECHAP" => "bookSection",
        "CONF" | "CPAPER" => "conferencePaper",
        "THES" => "thesis",
        "RPRT" => "report",
        "PAT" => "patent",
        "ELEC" => "webpage",
        "BLOG" => "blogPost",
        "DATA" => "dataset",
        "COMP" => "software",
        "MANSCPT" | "UNPB" => "manuscript",
        _ => "document",
    };
    let title = first(if kind == "book" {
        &["TI", "T1", "CT", "BT"]
    } else {
        &["TI", "T1", "CT"]
    });
    if title.is_empty() {
        return None;
    }
    let mut fields = BTreeMap::new();
    for (keys, target) in [
        (&["AB", "N2"][..], "abstractNote"),
        (&["DO"][..], "DOI"),
        (&["UR"][..], "url"),
        (&["PB"][..], "publisher"),
        (&["CY", "PP"][..], "place"),
        (&["LA"][..], "language"),
        (&["VL"][..], "volume"),
        (&["IS"][..], "issue"),
        (&["ET"][..], "edition"),
        (&["JA", "J2"][..], "journalAbbreviation"),
    ] {
        insert(&mut fields, target, first(keys));
    }
    let container = match kind {
        "bookSection" => "bookTitle",
        "conferencePaper" => "proceedingsTitle",
        _ => "publicationTitle",
    };
    if kind != "book" {
        insert(
            &mut fields,
            container,
            first(&["JF", "JO", "T2", "BT", "JA", "J2"]),
        );
    }
    let date = first(&["Y1", "DA", "PY"]);
    let date = date.trim_end_matches('/').replace('/', "-");
    insert(&mut fields, "date", date);
    let start = first(&["SP"]);
    let end = first(&["EP"]);
    let pages = if start.is_empty() {
        end
    } else if end.is_empty() || start == end || start.ends_with(&format!("-{end}")) {
        start
    } else {
        format!("{start}-{end}")
    };
    insert(&mut fields, "pages", pages);
    for (_, serial) in record.iter().filter(|(key, _)| key == "SN") {
        let digits = serial.replace(['-', ' '], "");
        if digits.len() == 8 {
            insert(&mut fields, "ISSN", serial.clone());
        }
        if matches!(digits.len(), 10 | 13) {
            insert(&mut fields, "ISBN", serial.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    let edited_book = first(&["TY"]) == "EDBOOK";
    let creators = record
        .iter()
        .filter_map(|(key, value)| {
            let role = match key.as_str() {
                "AU" | "A1" if !edited_book => "author",
                "AU" | "A1" | "ED" | "A2" => "editor",
                _ => return None,
            };
            if value.is_empty() {
                return None;
            }
            let mut parts = value.split(',').map(str::trim);
            let family = parts.next().unwrap_or_default();
            let given = parts.next().unwrap_or_default();
            let family = std::iter::once(family)
                .chain(parts)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let identity = (role.to_owned(), family.clone(), given.to_owned());
            seen.insert(identity).then(|| Creator {
                family,
                given: given.into(),
                role: role.into(),
                literal: given.is_empty(),
            })
        })
        .collect();
    let keywords = record
        .iter()
        .filter(|(key, _)| key == "KW")
        .map(|(_, v)| v.as_str())
        .collect::<Vec<_>>()
        .join(";");
    Some(BibliographyReference {
        title,
        kind: kind.into(),
        fields,
        creators,
        tags: tags(&keywords),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_bibtex_and_ris_with_the_same_doi() {
        let (bib, skipped) = parse_bibtex(r#"@article{key, title={A {PDF} study}, author={Doe, Jane and Smith, John}, year={2026}, doi={10.1000/test}, journal={Journal}, keywords={one, two}}"#).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(bib[0].fields["DOI"], "10.1000/test");
        assert_eq!(bib[0].creators.len(), 2);
        let (ris, skipped) = parse_ris(
            "TY  - JOUR\nTI  - A PDF study\nAU  - Doe, Jane\nDO  - 10.1000/test\nPY  - 2026\nKW  - one\nER  -\n",
        );
        assert_eq!(skipped, 0);
        assert_eq!(ris[0].fields["DOI"], bib[0].fields["DOI"]);
        assert_eq!(ris[0].creators[0].given, "Jane");
        let temp = tempfile::tempdir().unwrap();
        let library = prometheia_library::Library::open(temp.path()).unwrap();
        assert_eq!(
            library.import_bibliography(&bib, None, true).unwrap().added,
            1
        );
        assert!(library.snapshot().unwrap().references.is_empty());
        library.import_bibliography(&bib, None, false).unwrap();
        assert_eq!(
            library
                .import_bibliography(&ris, None, false)
                .unwrap()
                .existing,
            1
        );
        assert_eq!(library.snapshot().unwrap().references.len(), 1);
    }
}
