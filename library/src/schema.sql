PRAGMA journal_mode = WAL;
CREATE TABLE IF NOT EXISTS refs (
    id TEXT PRIMARY KEY, title TEXT NOT NULL, kind TEXT NOT NULL, authors TEXT NOT NULL,
    fields TEXT NOT NULL, tags TEXT NOT NULL, zotero_key TEXT, starred INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS deleted_references (
    reference_id TEXT PRIMARY KEY
);
CREATE TABLE IF NOT EXISTS crossref_metrics (
    doi TEXT PRIMARY KEY, citation_count INTEGER, reference_count INTEGER,
    checked_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS crossref_notices (
    doi TEXT PRIMARY KEY REFERENCES crossref_metrics(doi) ON DELETE CASCADE,
    notices TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS datacite_metrics (
    doi TEXT PRIMARY KEY, citation_count INTEGER, reference_count INTEGER,
    checked_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS openalex_metrics (
    doi TEXT PRIMARY KEY, citation_count INTEGER NOT NULL, checked_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS collections (
    id TEXT PRIMARY KEY, parent_id TEXT REFERENCES collections(id) DEFERRABLE INITIALLY DEFERRED,
    name TEXT NOT NULL, library TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS deleted_zotero_collections (
    collection_id TEXT PRIMARY KEY
);
CREATE TABLE IF NOT EXISTS memberships (
    collection_id TEXT NOT NULL REFERENCES collections(id),
    reference_id TEXT NOT NULL REFERENCES refs(id), sort_order INTEGER NOT NULL,
    PRIMARY KEY (collection_id, reference_id)
);
CREATE TABLE IF NOT EXISTS attachments (
    id TEXT PRIMARY KEY, reference_id TEXT NOT NULL REFERENCES refs(id),
    title TEXT NOT NULL, filename TEXT NOT NULL, digest TEXT, source_path TEXT
);
CREATE TABLE IF NOT EXISTS zotero_pdf_status (
    attachment_id TEXT PRIMARY KEY REFERENCES attachments(id) ON DELETE CASCADE,
    issue TEXT
);
CREATE TABLE IF NOT EXISTS zotero_membership_exclusions (
    reference_id TEXT REFERENCES refs(id) ON DELETE CASCADE,
    collection_id TEXT REFERENCES collections(id) ON DELETE CASCADE,
    PRIMARY KEY (reference_id, collection_id)
);
CREATE TABLE IF NOT EXISTS notes (
    id TEXT PRIMARY KEY, reference_id TEXT NOT NULL REFERENCES refs(id),
    attachment_id TEXT REFERENCES attachments(id), title TEXT NOT NULL, html TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS note_positions (
    note_id TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
    position TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS annotations (
    id TEXT PRIMARY KEY, attachment_id TEXT NOT NULL REFERENCES attachments(id),
    kind INTEGER NOT NULL, text TEXT NOT NULL, comment TEXT NOT NULL, color TEXT NOT NULL,
    page_label TEXT NOT NULL, position TEXT NOT NULL, sort_index TEXT NOT NULL, author TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS memberships_by_reference ON memberships(reference_id, collection_id);
CREATE INDEX IF NOT EXISTS refs_attachments ON attachments(reference_id);
CREATE INDEX IF NOT EXISTS attachments_digest ON attachments(digest);
CREATE INDEX IF NOT EXISTS refs_notes ON notes(reference_id);
CREATE INDEX IF NOT EXISTS attachment_annotations ON annotations(attachment_id);

CREATE TABLE IF NOT EXISTS annotation_edits (
    annotation_id TEXT PRIMARY KEY REFERENCES annotations(id),
    text TEXT, comment TEXT, color TEXT, deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS note_edits (
    note_id TEXT PRIMARY KEY REFERENCES notes(id),
    title TEXT, plain_text TEXT, deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS creator_details (
    reference_id TEXT PRIMARY KEY REFERENCES refs(id),
    creators TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS agent_config (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
);
CREATE TABLE IF NOT EXISTS agent_note_permission (
    singleton INTEGER PRIMARY KEY REFERENCES agent_config(singleton) ON DELETE CASCADE
);
CREATE TRIGGER IF NOT EXISTS agent_reset_note_permission AFTER UPDATE ON agent_config
BEGIN
    DELETE FROM agent_note_permission WHERE singleton=NEW.singleton;
END;
CREATE TABLE IF NOT EXISTS agent_collections (
    collection_id TEXT PRIMARY KEY REFERENCES collections(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS agent_project_permission (
    singleton INTEGER PRIMARY KEY REFERENCES agent_config(singleton) ON DELETE CASCADE
);
CREATE TRIGGER IF NOT EXISTS agent_reset_project_permission AFTER UPDATE ON agent_config
BEGIN
    DELETE FROM agent_project_permission WHERE singleton=NEW.singleton;
END;
CREATE TABLE IF NOT EXISTS agent_pdf_permission (
    singleton INTEGER PRIMARY KEY REFERENCES agent_config(singleton) ON DELETE CASCADE
);
CREATE TRIGGER IF NOT EXISTS agent_reset_pdf_permission AFTER UPDATE ON agent_config
BEGIN
    DELETE FROM agent_pdf_permission WHERE singleton=NEW.singleton;
END;
CREATE TABLE IF NOT EXISTS agent_pdf_activity (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), revision TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS agent_project_proposals (
    id TEXT PRIMARY KEY, payload TEXT, created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_config (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), target TEXT NOT NULL, automatic INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sync_health (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), attempted_at INTEGER NOT NULL, issue TEXT
);
CREATE TABLE IF NOT EXISTS sync_checkpoint (
    destination TEXT PRIMARY KEY, revision TEXT NOT NULL, synced_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sync_membership_checkpoint (
    destination TEXT PRIMARY KEY REFERENCES sync_checkpoint(destination) ON DELETE CASCADE,
    revision TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS pdf_indexed (
    digest TEXT PRIMARY KEY, pages INTEGER NOT NULL, ocr INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS pdf_index_failures (
    digest TEXT PRIMARY KEY, reason TEXT NOT NULL
);
CREATE VIRTUAL TABLE IF NOT EXISTS pdf_page_text
    USING fts5(digest, page UNINDEXED, text, tokenize='unicode61');
CREATE TABLE IF NOT EXISTS reading_inbox (
    reference_id TEXT PRIMARY KEY REFERENCES refs(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS saved_searches (
    id INTEGER PRIMARY KEY, name TEXT NOT NULL, query TEXT NOT NULL, pdf INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS saved_pdf_search_collections (
    search_id INTEGER PRIMARY KEY REFERENCES saved_searches(id) ON DELETE CASCADE,
    collection_id TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS saved_pdf_search_modes (
    search_id INTEGER PRIMARY KEY REFERENCES saved_searches(id) ON DELETE CASCADE,
    mode TEXT NOT NULL CHECK(mode IN ('any','near','phrase'))
);
CREATE TABLE IF NOT EXISTS merged_refs (
    alias TEXT PRIMARY KEY REFERENCES refs(id) ON DELETE CASCADE,
    keeper TEXT NOT NULL REFERENCES refs(id) ON DELETE CASCADE CHECK(alias<>keeper)
);
CREATE TABLE IF NOT EXISTS research_projects (
    id INTEGER PRIMARY KEY, name TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS research_project_folders (
    project_id INTEGER PRIMARY KEY REFERENCES research_projects(id) ON DELETE CASCADE,
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS research_clips (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES research_projects(id) ON DELETE CASCADE,
    attachment TEXT NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
    page INTEGER NOT NULL CHECK(page>0), rects TEXT NOT NULL, text TEXT NOT NULL, image TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS evidence_rows (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES research_projects(id) ON DELETE CASCADE,
    attachment TEXT NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
    page INTEGER NOT NULL CHECK(page>0),
    method TEXT NOT NULL, sample TEXT NOT NULL, finding TEXT NOT NULL, limitation TEXT NOT NULL
);
