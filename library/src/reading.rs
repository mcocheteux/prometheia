use crate::{Annotation, Error, Library, Note, Result};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params, params_from_iter};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct ReadingItems {
    pub id: String,
    pub notes: Vec<Note>,
    pub annotations: Vec<Annotation>,
}

pub(super) fn visit_notes(
    db: &Connection,
    reference: Option<&str>,
    include_note_bodies: bool,
    mut visit: impl FnMut(&str, Note),
) -> Result<()> {
    let bodies = if include_note_bodies {
        "n.html,e.plain_text"
    } else {
        "'',NULL"
    };
    let scope = if reference.is_some() {
        "AND n.reference_id=?1"
    } else {
        ""
    };
    let mut statement = db.prepare(&format!(
        "SELECT n.reference_id,n.id,coalesce(e.title,n.title),n.attachment_id,p.position,{bodies}
         FROM notes n LEFT JOIN note_edits e ON e.note_id=n.id
         LEFT JOIN note_positions p ON p.note_id=n.id
         WHERE coalesce(e.deleted,0)=0 {scope} ORDER BY 3,n.id",
    ))?;
    let mut rows = statement.query(params_from_iter(reference))?;
    while let Some(row) = rows.next()? {
        let id = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
        let position = row
            .get_ref(4)?
            .as_str_or_null()
            .map_err(rusqlite::Error::from)?;
        visit(
            id,
            Note {
                id: row.get(1)?,
                title: row.get(2)?,
                attachment: row.get(3)?,
                html: row.get(5)?,
                plain_text: row.get(6)?,
                position: position.and_then(|text| serde_json::from_str(text).ok()),
            },
        );
    }
    Ok(())
}

pub(super) fn visit_annotations(
    db: &Connection,
    reference: Option<&str>,
    mut visit: impl FnMut(&str, Annotation),
) -> Result<()> {
    let scope = if reference.is_some() {
        "AND a.reference_id=?1"
    } else {
        ""
    };
    let mut statement = db.prepare(&format!(
        "SELECT a.reference_id,n.id,n.attachment_id,n.kind,coalesce(e.text,n.text),coalesce(e.comment,n.comment),
                coalesce(e.color,n.color),n.page_label,n.position,n.sort_index,n.author
         FROM annotations n JOIN attachments a ON a.id=n.attachment_id
         LEFT JOIN annotation_edits e ON e.annotation_id=n.id
         WHERE coalesce(e.deleted,0)=0 {scope} ORDER BY n.sort_index,n.id",
    ))?;
    let mut rows = statement.query(params_from_iter(reference))?;
    while let Some(row) = rows.next()? {
        let id = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
        let position = row.get_ref(8)?.as_str().map_err(rusqlite::Error::from)?;
        visit(
            id,
            Annotation {
                id: row.get(1)?,
                attachment: row.get(2)?,
                kind: row.get(3)?,
                text: row.get(4)?,
                comment: row.get(5)?,
                color: row.get(6)?,
                page_label: row.get(7)?,
                position: serde_json::from_str(position)
                    .unwrap_or_else(|_| serde_json::Value::String(position.into())),
                sort_index: row.get(9)?,
                author: row.get(10)?,
            },
        );
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightPlacement {
    page_index: u32,
    rects: Vec<[f64; 4]>,
}

impl HighlightPlacement {
    fn position(&self) -> Result<String> {
        if self.rects.iter().flatten().any(|value| !value.is_finite())
            || self
                .rects
                .iter()
                .any(|[x1, y1, x2, y2]| x2 <= x1 || y2 <= y1)
        {
            return Err(Error::Invalid("Select text on a PDF page first.".into()));
        }
        Ok(serde_json::json!({"pageIndex": self.page_index, "rects": self.rects}).to_string())
    }
}

#[derive(Debug, Deserialize)]
pub struct HighlightText {
    pub text: String,
    pub comment: String,
    pub color: String,
}

impl HighlightText {
    fn check(&self) -> Result<()> {
        if self.color.len() != 7
            || !self.color.starts_with('#')
            || !self.color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(Error::Invalid("Choose a valid highlight color.".into()));
        }
        Ok(())
    }
}

impl Library {
    pub fn reading_items(&self, reference: &str) -> Result<Vec<ReadingItems>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let mut statement = tx.prepare(
            "SELECT id FROM refs WHERE id=?1 AND id NOT IN (SELECT alias FROM merged_refs)
             UNION ALL SELECT alias FROM merged_refs WHERE keeper=?1 ORDER BY id",
        )?;
        let ids = statement
            .query_map([reference], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter()
            .map(|id| {
                let mut notes = Vec::new();
                let mut annotations = Vec::new();
                visit_notes(&tx, Some(&id), false, |_, note| notes.push(note))?;
                visit_annotations(&tx, Some(&id), |_, annotation| annotations.push(annotation))?;
                Ok(ReadingItems {
                    id,
                    notes,
                    annotations,
                })
            })
            .collect()
    }

    pub fn create_highlight(
        &self,
        attachment: &str,
        page_label: &str,
        placement: HighlightPlacement,
        content: HighlightText,
    ) -> Result<String> {
        content.check()?;
        if content.text.trim().is_empty() || placement.rects.is_empty() {
            return Err(Error::Invalid("Select text on a PDF page first.".into()));
        }
        let position = placement.position()?;
        let sort_index = format!("{:08}|{:010}", placement.page_index, 0);
        Ok(self.connect()?.query_row(
            "INSERT INTO annotations (id,attachment_id,kind,text,comment,color,page_label,position,sort_index,author)
             VALUES ('local:' || lower(hex(randomblob(16))),?1,1,?2,?3,?4,?5,?6,?7,'')
             RETURNING id",
            params![attachment, content.text, content.comment, content.color, page_label, position, sort_index],
            |row| row.get(0),
        )?)
    }

    pub fn change_highlight(&self, id: &str, content: HighlightText) -> Result<()> {
        content.check()?;
        self.connect()?.execute(
            "INSERT INTO annotation_edits (annotation_id,text,comment,color) VALUES (?1,?2,?3,?4)
             ON CONFLICT(annotation_id) DO UPDATE SET text=excluded.text, comment=excluded.comment, color=excluded.color",
            params![id, content.text, content.comment, content.color],
        )?;
        Ok(())
    }

    pub fn remove_highlight(&self, id: &str) -> Result<()> {
        self.connect()?.execute(
            "INSERT INTO annotation_edits (annotation_id,deleted) VALUES (?1,1)
             ON CONFLICT(annotation_id) DO UPDATE SET deleted=1",
            [id],
        )?;
        Ok(())
    }

    pub fn restore_highlight(&self, id: &str) -> Result<()> {
        self.connect()?.execute(
            "UPDATE annotation_edits SET deleted=0 WHERE annotation_id=?1 AND deleted=1",
            [id],
        )?;
        Ok(())
    }

    pub fn create_reader_note(
        &self,
        reference: &str,
        attachment: Option<&str>,
        title: &str,
        text: &str,
    ) -> Result<()> {
        self.create_reader_note_at(reference, attachment, title, text, None)
    }

    pub fn create_reader_note_at(
        &self,
        reference: &str,
        attachment: Option<&str>,
        title: &str,
        text: &str,
        placement: Option<HighlightPlacement>,
    ) -> Result<()> {
        if title.trim().is_empty() && text.trim().is_empty() {
            return Err(Error::Invalid("Enter a note title or some text.".into()));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(attachment) = attachment {
            let owner: Option<String> = tx
                .query_row(
                    "SELECT reference_id FROM attachments WHERE id=?1",
                    [attachment],
                    |row| row.get(0),
                )
                .optional()?;
            if owner.as_deref() != Some(reference) {
                return Err(Error::Invalid(
                    "This PDF does not belong to the selected reference.".into(),
                ));
            }
        }
        let id = insert_note(&tx, "local:", reference, attachment, title, text)?;
        if let (Some(_), Some(placement)) = (attachment, placement) {
            tx.execute(
                "INSERT INTO note_positions (note_id,position) VALUES (?1,?2)",
                params![id, placement.position()?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn change_reader_note(&self, id: &str, title: &str, text: &str) -> Result<()> {
        if title.trim().is_empty() && text.trim().is_empty() {
            return Err(Error::Invalid("Enter a note title or some text.".into()));
        }
        self.connect()?.execute(
            "INSERT INTO note_edits (note_id,title,plain_text) VALUES (?1,?2,?3)
             ON CONFLICT(note_id) DO UPDATE SET title=excluded.title,plain_text=excluded.plain_text",
            params![id, title.trim(), text],
        )?;
        Ok(())
    }

    pub fn remove_reader_note(&self, id: &str) -> Result<()> {
        self.connect()?.execute(
            "INSERT INTO note_edits (note_id,deleted) VALUES (?1,1)
             ON CONFLICT(note_id) DO UPDATE SET deleted=1",
            [id],
        )?;
        Ok(())
    }

    pub fn restore_reader_note(&self, id: &str) -> Result<()> {
        self.connect()?.execute(
            "UPDATE note_edits SET deleted=0 WHERE note_id=?1 AND deleted=1",
            [id],
        )?;
        Ok(())
    }
}

pub(crate) fn insert_note(
    tx: &rusqlite::Transaction<'_>,
    id_prefix: &str,
    reference: &str,
    attachment: Option<&str>,
    title: &str,
    text: &str,
) -> Result<String> {
    let title = title.trim();
    let id: String = tx.query_row(
        "INSERT INTO notes (id,reference_id,attachment_id,title,html)
         VALUES (?1 || lower(hex(randomblob(16))),?2,?3,?4,'') RETURNING id",
        params![id_prefix, reference, attachment, title],
        |row| row.get(0),
    )?;
    tx.execute(
        "INSERT INTO note_edits (note_id,title,plain_text) VALUES (?1,?2,?3)",
        params![id, title, text],
    )?;
    Ok(id)
}
