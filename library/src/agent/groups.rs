use super::{
    AgentLibrary,
    author_names::{author_labels, author_search_keys},
    clipped,
    discovery::{SHARED_PAPERS, is_thematic_term, normalize_labels},
    require_enabled,
};
use crate::{Error, Library, Result};
use rusqlite::Connection;
use serde::Serialize;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Author,
    Tag,
    Topic,
}

impl Kind {
    pub(super) fn parse(name: &str) -> Result<Self> {
        match name {
            "author" => Ok(Self::Author),
            "tag" => Ok(Self::Tag),
            "topic" => Ok(Self::Topic),
            _ => Err(Error::Invalid(
                "Choose an author, tag, or topic group.".into(),
            )),
        }
    }

    fn columns(self) -> &'static str {
        match self {
            Self::Author => {
                "r.authors,coalesce((SELECT c.creators FROM creator_details c WHERE c.reference_id=r.id),'[]')"
            }
            Self::Tag => "r.tags",
            Self::Topic => "r.title,r.fields",
        }
    }
}

pub struct ResearchGroupRef<'a> {
    pub kind: &'a str,
    pub key: &'a str,
}

#[derive(Serialize)]
pub struct ResearchGroups {
    kind: String,
    shared_papers: usize,
    groups: Vec<ResearchGroup>,
}

#[derive(Serialize)]
pub struct ResearchGroup {
    key: String,
    label: String,
    paper_count: usize,
    example_paper_ids: Vec<String>,
    #[serde(skip)]
    title_count: usize,
    #[serde(skip)]
    first_member: usize,
    #[serde(skip)]
    other_members: Vec<usize>,
}

pub(super) struct GroupLabel {
    pub name: String,
    pub from_title: bool,
}

#[derive(Serialize)]
pub(super) struct EvidenceGroup {
    kind: &'static str,
    key: String,
    label: String,
    evidence_paper_ids: Vec<String>,
    #[serde(skip)]
    title_count: usize,
}

/// Group only the search hits. The keys can be used to expand a follow-up search
/// to the full group within the caller's current collection grants.
pub(super) fn evidence_groups(db: &Connection, papers: &[String]) -> Result<Vec<EvidenceGroup>> {
    if papers.len() < 2 {
        return Ok(Vec::new());
    }
    let mut statement = db.prepare_cached(
        "SELECT r.id,r.title,r.fields,r.authors,coalesce(c.creators,'[]')
         FROM json_each(?1) p JOIN refs r ON r.id=p.value
         LEFT JOIN creator_details c ON c.reference_id=r.id ORDER BY r.id",
    )?;
    let mut rows = statement.query([serde_json::to_string(papers)?])?;
    let mut authors = BTreeMap::new();
    let mut topics = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let title: String = row.get(1)?;
        let fields: BTreeMap<String, String> = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let names: Vec<String> = serde_json::from_str(&row.get::<_, String>(3)?)?;
        let creators = row.get_ref(4)?.as_str().map_err(rusqlite::Error::from)?;
        for (key, name) in author_labels(&names, creators)? {
            add_evidence_label(
                &mut authors,
                "author",
                &id,
                key,
                GroupLabel {
                    name,
                    from_title: false,
                },
            );
        }
        let abstract_text = fields.get("abstractNote").map_or("", String::as_str);
        for (key, label) in topic_phrases(&title, abstract_text) {
            add_evidence_label(&mut topics, "topic", &id, key, label);
        }
    }
    let mut result = Vec::new();
    for (groups, deduplicate) in [(topics, true), (authors, false)] {
        let mut ranked: Vec<_> = groups
            .into_values()
            .filter(|group| group.evidence_paper_ids.len() >= 2)
            .collect();
        ranked.sort_by(|a, b| {
            b.title_count
                .cmp(&a.title_count)
                .then_with(|| b.evidence_paper_ids.len().cmp(&a.evidence_paper_ids.len()))
                .then_with(|| a.key.cmp(&b.key))
        });
        let mut seen = BTreeSet::new();
        result.extend(
            ranked
                .into_iter()
                .filter(|group| !deduplicate || seen.insert(group.evidence_paper_ids.clone()))
                .take(3),
        );
    }
    Ok(result)
}

fn add_evidence_label(
    groups: &mut BTreeMap<String, EvidenceGroup>,
    kind: &'static str,
    id: &str,
    key: String,
    label: GroupLabel,
) {
    if key.chars().count() > 256 {
        return;
    }
    let group = groups.entry(key.clone()).or_insert_with(|| EvidenceGroup {
        kind,
        key,
        label: String::new(),
        evidence_paper_ids: Vec::new(),
        title_count: 0,
    });
    if group.evidence_paper_ids.is_empty() || (label.from_title && group.title_count == 0) {
        group.label = label.name;
    }
    group.evidence_paper_ids.push(id.into());
    group.title_count += usize::from(label.from_title);
}

#[derive(Clone, Copy)]
enum Scope<'a> {
    Shared(Option<&'a str>),
    Local(Option<&'a str>),
}

impl AgentLibrary {
    pub fn list_research_groups(
        &self,
        kind: &str,
        query: Option<&str>,
        collection: Option<&str>,
        limit: u32,
    ) -> Result<ResearchGroups> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            let (shared_papers, groups) =
                list_groups(tx, kind, query, Scope::Shared(collection), Some(limit))?;
            Ok(ResearchGroups {
                kind: kind.into(),
                shared_papers,
                groups,
            })
        })
    }
}

impl Library {
    pub fn research_groups(
        &self,
        kind: &str,
        query: Option<&str>,
        collection: Option<&str>,
    ) -> Result<Vec<ResearchGroup>> {
        let (_, groups) = list_groups(
            &self.connect()?,
            kind,
            query,
            Scope::Local(collection),
            Some(25),
        )?;
        Ok(groups)
    }

    pub fn all_research_groups(
        &self,
        kind: &str,
        query: Option<&str>,
        collection: Option<&str>,
    ) -> Result<Vec<ResearchGroup>> {
        let (_, groups) = list_groups(
            &self.connect()?,
            kind,
            query,
            Scope::Local(collection),
            None,
        )?;
        Ok(groups)
    }

    /// Build a sparse desktop graph from complete group memberships. The
    /// examples returned by list_research_groups are deliberately capped and
    /// cannot establish the true overlap between groups.
    pub fn research_group_map_links(
        &self,
        kind: &str,
        keys: &[String],
        collection: Option<&str>,
    ) -> Result<Vec<(usize, usize, usize)>> {
        let kind = Kind::parse(kind)?;
        let indices: BTreeMap<_, _> = keys
            .iter()
            .enumerate()
            .map(|(i, key)| (key.as_str(), i))
            .collect();
        let dense = keys.len() > 64;
        let mut memberships = vec![Vec::<usize>::new(); keys.len()];
        let mut candidates = BTreeSet::new();
        visit_groups(
            &self.connect()?,
            kind,
            Scope::Local(collection),
            |paper, _, labels| {
                let mut members = labels
                    .keys()
                    .filter_map(|key| indices.get(key.as_str()).copied())
                    .collect::<Vec<_>>();
                members.sort_unstable();
                for (position, &group) in members.iter().enumerate() {
                    memberships[group].push(paper);
                    if dense {
                        // Connect to representative recurring groups and nearby
                        // ranked groups. Exact overlap is calculated below.
                        for &peer in members
                            .iter()
                            .take(2)
                            .chain(members.iter().skip(position.saturating_sub(2)).take(5))
                        {
                            if peer != group {
                                candidates.insert((group.min(peer), group.max(peer)));
                            }
                        }
                    } else {
                        for &peer in members.iter().skip(position + 1) {
                            candidates.insert((group, peer));
                        }
                    }
                }
            },
        )?;
        let mut links = candidates
            .into_iter()
            .map(|(from, to)| {
                let (left, right) = (&memberships[from], &memberships[to]);
                let mut i = 0;
                let mut j = 0;
                let mut count = 0;
                while i < left.len() && j < right.len() {
                    match left[i].cmp(&right[j]) {
                        std::cmp::Ordering::Less => i += 1,
                        std::cmp::Ordering::Greater => j += 1,
                        std::cmp::Ordering::Equal => {
                            count += 1;
                            i += 1;
                            j += 1;
                        }
                    }
                }
                (from, to, count)
            })
            .collect::<Vec<_>>();
        links.sort_by_key(|&(from, to, count)| (std::cmp::Reverse(count), from, to));
        if dense {
            let mut degree = vec![0; keys.len()];
            links.retain(|&(from, to, _)| {
                if degree[from] >= 3 && degree[to] >= 3 {
                    return false;
                }
                degree[from] += 1;
                degree[to] += 1;
                true
            });
        }
        Ok(links)
    }

    pub fn research_group_papers(
        &self,
        group: &ResearchGroupRef<'_>,
        collection: Option<&str>,
    ) -> Result<Vec<String>> {
        matching_papers(&self.connect()?, group, Scope::Local(collection))
    }
}

fn list_groups(
    db: &Connection,
    kind: &str,
    query: Option<&str>,
    scope: Scope<'_>,
    limit: Option<u32>,
) -> Result<(usize, Vec<ResearchGroup>)> {
    let kind = Kind::parse(kind)?;
    let query = query
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(|term| match kind {
            Kind::Author => author_search_keys(term),
            Kind::Topic => vec![topic_key(term)],
            _ => vec![term.to_lowercase()],
        });
    let distinct_topics = matches!(kind, Kind::Topic) && query.is_none();
    let mut groups = BTreeMap::new();
    let total = visit_groups(db, kind, scope, |index, paper_id, labels| {
        for (key, label) in labels {
            if query
                .as_ref()
                .is_some_and(|keys| !keys.iter().any(|word| key.contains(word)))
            {
                continue;
            }
            let GroupLabel { name, from_title } = label;
            let group = groups.entry(key.clone()).or_insert_with(|| ResearchGroup {
                key,
                label: String::new(),
                paper_count: 0,
                example_paper_ids: Vec::new(),
                title_count: 0,
                first_member: index,
                other_members: Vec::new(),
            });
            if group.paper_count == 0 || (from_title && group.title_count == 0) {
                group.label = name;
            }
            if distinct_topics && group.paper_count != 0 {
                group.other_members.push(index);
            }
            group.paper_count += 1;
            group.title_count += usize::from(from_title);
            if group.example_paper_ids.len() < 5 {
                group.example_paper_ids.push(paper_id.into());
            }
        }
    })?;
    let mut groups: Vec<_> = groups
        .into_values()
        .filter(|group| limit.is_none() || query.is_some() || group.paper_count >= 2)
        .collect();
    groups.sort_by(|a, b| {
        b.title_count
            .cmp(&a.title_count)
            .then_with(|| b.paper_count.cmp(&a.paper_count))
            .then_with(|| a.key.cmp(&b.key))
    });
    let limit = limit.map_or(usize::MAX, |limit| limit.clamp(1, 25) as usize);
    if distinct_topics {
        // Several phrases can lead to the exact same cluster. Keep the highest-ranked
        // label so each result represents a different set of papers.
        let mut seen = BTreeSet::new();
        groups = groups
            .into_iter()
            .filter_map(|mut group| {
                seen.insert((group.first_member, std::mem::take(&mut group.other_members)))
                    .then_some(group)
            })
            .take(limit)
            .collect();
    } else {
        groups.truncate(limit);
    }
    Ok((total, groups))
}

/// Resolve each group's membership against the same SQLite snapshot as the requesting search.
pub(super) fn group_paper_ids(
    db: &Connection,
    group: &ResearchGroupRef<'_>,
    collection: Option<&str>,
) -> Result<Vec<String>> {
    matching_papers(db, group, Scope::Shared(collection))
}

fn matching_papers(
    db: &Connection,
    group: &ResearchGroupRef<'_>,
    scope: Scope<'_>,
) -> Result<Vec<String>> {
    let kind = Kind::parse(group.kind)?;
    if group.key.trim().is_empty() || group.key.chars().count() > 256 {
        return Err(Error::Invalid(
            "Choose a group key returned by list_research_groups.".into(),
        ));
    }
    let mut ids = Vec::new();
    let author_keys = match kind {
        Kind::Author => author_search_keys(group.key),
        _ => Vec::new(),
    };
    let topic = matches!(kind, Kind::Topic).then(|| topic_key(group.key));
    let mut legacy_ids = Vec::new();
    visit_groups(db, kind, scope, |_, id, labels| {
        if labels.contains_key(group.key)
            || topic.as_ref().is_some_and(|key| labels.contains_key(key))
            || author_keys
                .first()
                .is_some_and(|key| labels.contains_key(key))
        {
            ids.push(id.into());
        } else if author_keys
            .get(1)
            .is_some_and(|key| labels.contains_key(key))
        {
            legacy_ids.push(id.into());
        }
    })?;
    Ok(if ids.is_empty() { legacy_ids } else { ids })
}

fn visit_groups(
    db: &Connection,
    kind: Kind,
    scope: Scope<'_>,
    mut visit: impl FnMut(usize, &str, BTreeMap<String, GroupLabel>),
) -> Result<usize> {
    let shared = format!("r.id IN ({SHARED_PAPERS})");
    let (predicate, collection) = match scope {
        Scope::Shared(collection) => (shared.as_str(), collection),
        Scope::Local(collection) => (
            "NOT EXISTS (SELECT 1 FROM merged_refs WHERE alias=r.id) AND
             (?1 IS NULL OR r.id IN (
                 SELECT coalesce(merged_refs.keeper, m.reference_id) FROM memberships m
                 LEFT JOIN merged_refs ON merged_refs.alias=m.reference_id WHERE m.collection_id=?1
             ))",
            collection,
        ),
    };
    let mut statement = db.prepare(&format!(
        "SELECT r.id,{} FROM refs r
         WHERE ({predicate}) AND r.kind<>'note' ORDER BY r.id",
        kind.columns(),
    ))?;
    let mut rows = statement.query([collection])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        let labels = match kind {
            Kind::Author | Kind::Tag => {
                let labels: Vec<String> = serde_json::from_str(&row.get::<_, String>(1)?)?;
                let normalized = match kind {
                    Kind::Author => author_labels(
                        &labels,
                        row.get_ref(2)?.as_str().map_err(rusqlite::Error::from)?,
                    )?,
                    _ => normalize_labels(labels.iter()),
                };
                normalized
                    .into_iter()
                    .filter(|(key, _)| key.chars().count() <= 256)
                    .map(|(key, name)| {
                        (
                            key,
                            GroupLabel {
                                name,
                                from_title: false,
                            },
                        )
                    })
                    .collect()
            }
            Kind::Topic => {
                let title: String = row.get(1)?;
                let fields: BTreeMap<String, String> =
                    serde_json::from_str(&row.get::<_, String>(2)?)?;
                let abstract_text = fields.get("abstractNote").map_or("", String::as_str);
                topic_phrases(&title, abstract_text)
            }
        };
        let id: String = row.get(0)?;
        visit(count, &id, labels);
        count += 1;
    }
    Ok(count)
}

pub(super) fn topic_phrases(title: &str, abstract_text: &str) -> BTreeMap<String, GroupLabel> {
    let mut phrases = BTreeMap::new();
    visit_topic_phrases(title, abstract_text, |first, second, from_title| {
        let first_key = topic_word(first);
        let second_key = topic_word(second);
        if first_key != second_key {
            phrases
                .entry(format!("{first_key} {second_key}"))
                .or_insert_with(|| GroupLabel {
                    name: format!("{first} {second}"),
                    from_title,
                });
        }
    });
    phrases
}

fn topic_key(text: &str) -> String {
    let lowered = text.to_lowercase();
    let words: Vec<_> = lowered
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(topic_word)
        .collect();
    if words.is_empty() {
        lowered
    } else {
        words.join(" ")
    }
}

// Apply a limited English plural fold to phrase matching keys. The UI displays
// wording from the source rather than fragments produced by normalization.
pub(super) fn topic_word(word: &str) -> Cow<'_, str> {
    if word.len() <= 4
        || !word.ends_with('s')
        || !word.bytes().all(|byte| byte.is_ascii_lowercase())
        || word.ends_with("ss")
        || word.ends_with("is")
        || word.ends_with("us")
        || word.ends_with("ics")
        || word.ends_with("ous")
        || matches!(
            word,
            "bias" | "cosmos" | "diabetes" | "news" | "series" | "species"
        )
    {
        return Cow::Borrowed(word);
    }
    if let Some(base) = word.strip_suffix("ies") {
        return if matches!(word, "movies" | "cookies" | "zombies") {
            Cow::Borrowed(&word[..word.len() - 1])
        } else {
            Cow::Owned(format!("{base}y"))
        };
    }
    let ending = if ["sses", "shes", "ches", "xes", "zzes"]
        .iter()
        .any(|suffix| word.ends_with(suffix))
    {
        2
    } else {
        1
    };
    Cow::Borrowed(&word[..word.len() - ending])
}

pub(super) fn visit_topic_phrases(
    title: &str,
    abstract_text: &str,
    mut visit: impl FnMut(&str, &str, bool),
) {
    for (text, from_title) in [
        (clipped(title, 400), true),
        (clipped(abstract_text, 1200), false),
    ] {
        // Keep the words in each phrase adjacent within the source sentence.
        for sentence in text.split(['.', '?', '!', ';', ':', '\n']) {
            let mut previous: Option<String> = None;
            for word in sentence
                .split(|c: char| !c.is_alphanumeric())
                .filter(|word| !word.is_empty())
            {
                let word = word.to_lowercase();
                if !is_thematic_term(&word) || word.chars().count() > 48 {
                    previous = None;
                    continue;
                }
                if let Some(first) = previous.as_deref().filter(|first| *first != word) {
                    visit(first, &word, from_title);
                }
                previous = Some(word);
            }
        }
    }
}
