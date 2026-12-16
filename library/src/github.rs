use crate::{Library, Result};
use rusqlite::params;
use url::Url;

/// Return the repository root, even if the source links to a file or release.
pub fn github_repository(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || "()[]{}<>\x22'\x60“”‘’".contains(c))
        .find_map(|token| {
            if !token
                .as_bytes()
                .windows(10)
                .any(|part| part.eq_ignore_ascii_case(b"github.com"))
            {
                return None;
            }
            let token = token.trim_end_matches(['.', ',', ';', ':', '!', '?', '。', '，']);
            let url = Url::parse(token)
                .or_else(|_| Url::parse(&format!("https://{token}")))
                .ok()?;
            if !matches!(url.scheme(), "http" | "https")
                || !matches!(url.host_str(), Some("github.com" | "www.github.com"))
                || !url.username().is_empty()
                || url.password().is_some()
                || url.port().is_some()
            {
                return None;
            }

            let mut path = url.path_segments()?;
            let owner = path.next()?;
            let repo = path.next()?;
            let repo = repo.strip_suffix(".git").unwrap_or(repo);
            if owner.is_empty()
                || owner.len() > 39
                || owner.starts_with('-')
                || owner.ends_with('-')
                || !owner
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                || matches!(
                    owner.to_ascii_lowercase().as_str(),
                    "about"
                        | "apps"
                        | "collections"
                        | "contact"
                        | "events"
                        | "explore"
                        | "features"
                        | "login"
                        | "marketplace"
                        | "new"
                        | "notifications"
                        | "orgs"
                        | "pricing"
                        | "search"
                        | "security"
                        | "settings"
                        | "site"
                        | "sponsors"
                        | "topics"
                        | "trending"
                        | "users"
                )
                || repo.is_empty()
                || repo.len() > 100
                || matches!(repo, "." | "..")
                || !repo
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            {
                return None;
            }
            Some(format!("https://github.com/{owner}/{repo}"))
        })
}

impl Library {
    pub fn reference_github_repository(&self, reference: &str) -> Result<Option<String>> {
        let db = self.connect()?;
        let mut metadata = db.prepare(
            "SELECT json_extract(fields,'$.abstractNote'),
                    coalesce(nullif(json_extract(fields,'$.url'),''), json_extract(fields,'$.URL')),
                    json_extract(fields,'$.extra')
             FROM refs WHERE id=?1 OR id IN (SELECT alias FROM merged_refs WHERE keeper=?1)
             ORDER BY id<>?1, id",
        )?;
        let mut rows = metadata.query([reference])?;
        while let Some(row) = rows.next()? {
            for field in 0..3 {
                if let Some(repo) = row
                    .get::<_, Option<String>>(field)?
                    .as_deref()
                    .and_then(github_repository)
                {
                    return Ok(Some(repo));
                }
            }
        }

        let mut attachments = db.prepare(
            "SELECT DISTINCT digest FROM attachments
             WHERE digest IS NOT NULL AND
                   (reference_id=?1 OR reference_id IN (SELECT alias FROM merged_refs WHERE keeper=?1))
             ORDER BY digest",
        )?;
        let mut pages = db
            .prepare("SELECT text FROM pdf_page_text WHERE pdf_page_text MATCH ?1 ORDER BY page")?;
        let mut files = attachments.query([reference])?;
        while let Some(file) = files.next()? {
            let digest: String = file.get(0)?;
            if self.available_pdf(&digest).is_none() {
                continue;
            }
            let phrase = format!(
                r#"digest: "{}" AND text: "github.com""#,
                digest.replace('"', "\"\"")
            );
            let mut matches = pages.query(params![phrase])?;
            while let Some(page) = matches.next()? {
                if let Some(repo) = github_repository(&page.get::<_, String>(0)?) {
                    return Ok(Some(repo));
                }
            }
        }
        Ok(None)
    }
}
