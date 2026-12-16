use rusqlite::{Connection, params};
use std::error::Error;
use std::path::Path;
use std::time::Instant;

const REFERENCES: usize = 10_000;
const TOPICS: [&str; 8] = [
    "spatial memory",
    "urban morphology",
    "cognitive mapping",
    "cartographic interfaces",
    "wayfinding",
    "public space",
    "visual landmarks",
    "navigation cues",
];
const QUERIES: [&str; 6] = [
    "\"spatial memory\"",
    "cartographic AND interfaces",
    "urban AND morphology",
    "landmark*",
    "\"public space\"",
    "unmatchedkeyword",
];

fn seed(path: &Path) -> Result<(), Box<dyn Error>> {
    let mut db = Connection::open(path)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS refs (
            id INTEGER PRIMARY KEY, title TEXT NOT NULL, authors TEXT NOT NULL, abstract TEXT NOT NULL
         );
         CREATE VIRTUAL TABLE IF NOT EXISTS refs_search USING fts5(
            title, authors, abstract, content='refs', content_rowid='id'
         );"
    )?;
    let tx = db.transaction()?;
    {
        let mut insert = tx.prepare(
            "INSERT OR REPLACE INTO refs(id, title, authors, abstract) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for id in 0..REFERENCES {
            let topic = TOPICS[id % TOPICS.len()];
            let title = format!("Comparative study of {topic}: report {}", id + 1);
            let authors = format!("Research group {}, Analyst {}", id % 120, id % 600);
            let abstract_text = format!(
                "This synthetic reference examines {topic} across three settings.                  We compare observations, document confounding variables, and test                  how the sample varies across time and place. Dataset reference {id}."
            );
            insert.execute(params![id + 1, title, authors, abstract_text])?;
        }
    }
    tx.execute(
        "INSERT INTO refs_search(refs_search) VALUES ('rebuild')",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

fn benchmark(path: &Path) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let count: usize = db.query_row("SELECT count(*) FROM refs", [], |row| row.get(0))?;
    assert_eq!(count, REFERENCES);
    let mut library = db.prepare("SELECT title, authors FROM refs ORDER BY id LIMIT 50")?;
    let first_screen = library
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(first_screen.len(), 50);
    println!(
        "Open index + fetch first 50 rows: {:.3} ms",
        start.elapsed().as_secs_f64() * 1_000.0
    );
    let mut search = db.prepare(
        "SELECT rowid, title FROM refs_search WHERE refs_search MATCH ?1 ORDER BY rank LIMIT 30",
    )?;
    let mut durations = Vec::new();
    for index in 0..240 {
        let query = QUERIES[index % QUERIES.len()];
        let start = Instant::now();
        let hits = search
            .query_map([query], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(hits.len(), if query == "unmatchedkeyword" { 0 } else { 30 });
        durations.push(start.elapsed().as_secs_f64() * 1_000.0);
    }
    durations.sort_by(f64::total_cmp);
    println!(
        "Search p50 / p95 / max (240 queries): {:.3} / {:.3} / {:.3} ms",
        durations[119], durations[227], durations[239]
    );
    println!(
        "SQLite index and source data: {} bytes",
        path.metadata()?.len()
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, command, database] = args.as_slice() else {
        return Err("Usage: prometheia-bench <seed|run> <database>".into());
    };
    match command.as_str() {
        "seed" => seed(Path::new(database)),
        "run" => benchmark(Path::new(database)),
        _ => Err("Expected seed or run".into()),
    }
}
