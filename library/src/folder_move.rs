use crate::{
    Error, Library, Result, add_collection_memberships, collection_membership_scope,
    remove_collection_memberships, validate_collection_selection,
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

type Membership = (String, String, Option<i64>, bool);

#[derive(Serialize, Deserialize)]
pub struct FolderMove {
    pub changed: usize,
    source: String,
    destination: String,
    references: Vec<String>,
    before: Vec<Membership>,
    after: Vec<Membership>,
}

fn memberships(
    db: &Connection,
    references: &[String],
    source: &str,
    destination: &str,
) -> Result<Vec<Membership>> {
    let encoded = serde_json::to_string(references)?;
    let mut statement = db.prepare(
        "WITH pairs AS (
            SELECT collection_id,reference_id FROM memberships WHERE collection_id IN (?2,?3)
            UNION
            SELECT collection_id,reference_id FROM zotero_membership_exclusions WHERE collection_id IN (?2,?3)
         )
         SELECT p.collection_id,p.reference_id,m.sort_order,e.reference_id IS NOT NULL
         FROM pairs p
         JOIN json_each(?1) j ON p.reference_id=j.value
         LEFT JOIN memberships m USING(collection_id,reference_id)
         LEFT JOIN zotero_membership_exclusions e USING(collection_id,reference_id)
         ORDER BY p.collection_id,p.reference_id",
    )?;
    Ok(statement
        .query_map(params![encoded, source, destination], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

impl Library {
    pub fn move_references_with_undo(
        &self,
        references: &[String],
        source: &str,
        destination: &str,
    ) -> Result<FolderMove> {
        if references.is_empty() || source == destination {
            return Err(Error::Invalid(
                "Select references and choose a different folder.".into(),
            ));
        }
        let encoded = serde_json::to_string(references)?;
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_collection_selection(&tx, &encoded, source)?;
        validate_collection_selection(&tx, &encoded, destination)?;
        let scope = collection_membership_scope();
        let moved: Vec<String> = {
            let mut query = tx.prepare(&format!("{scope} SELECT DISTINCT keeper FROM removed"))?;
            query
                .query_map(params![encoded, source], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let moved_encoded = serde_json::to_string(&moved)?;
        let related = {
            let mut query = tx.prepare(
                "SELECT value FROM json_each(?1)
                 UNION SELECT alias FROM merged_refs WHERE keeper IN (SELECT value FROM json_each(?1))",
            )?;
            query
                .query_map([&moved_encoded], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?
        };
        let before = memberships(&tx, &related, source, destination)?;
        add_collection_memberships(&tx, &moved_encoded, destination)?;
        let changed = remove_collection_memberships(&tx, &moved_encoded, source)?;
        let after = memberships(&tx, &related, source, destination)?;
        tx.commit()?;
        Ok(FolderMove {
            changed,
            source: source.into(),
            destination: destination.into(),
            references: related,
            before,
            after,
        })
    }

    pub fn undo_folder_move(&self, receipt: FolderMove) -> Result<()> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let encoded = serde_json::to_string(&receipt.references)?;
        validate_collection_selection(&tx, &encoded, &receipt.source)?;
        validate_collection_selection(&tx, &encoded, &receipt.destination)?;
        let current = memberships(
            &tx,
            &receipt.references,
            &receipt.source,
            &receipt.destination,
        )?;
        if current == receipt.before {
            return Ok(());
        }
        if current != receipt.after {
            return Err(Error::Invalid("The folder memberships changed after this move. Review the papers before moving them again.".into()));
        }

        for table in ["memberships", "zotero_membership_exclusions"] {
            tx.execute(
                &format!(
                    "DELETE FROM {table} WHERE collection_id IN (?2,?3)
                       AND reference_id IN (SELECT value FROM json_each(?1))"
                ),
                params![encoded, receipt.source, receipt.destination],
            )?;
        }
        for (folder, reference, order, excluded) in receipt.before {
            if let Some(order) = order {
                tx.execute(
                    "INSERT INTO memberships VALUES (?1,?2,?3)",
                    params![folder, reference, order],
                )?;
            }
            if excluded {
                tx.execute("INSERT INTO zotero_membership_exclusions (collection_id,reference_id) VALUES (?1,?2)",
                    params![folder, reference])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
