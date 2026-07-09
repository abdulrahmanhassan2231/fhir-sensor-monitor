use rusqlite::{params, Connection, Result};
use std::sync::Mutex;

/// Opens (creating if needed) the SQLite database file and makes sure the
/// `observations` table exists with the current schema.
pub fn init() -> Mutex<Connection> {
    let conn = Connection::open("sensor_data.db").expect("failed to open sensor_data.db");
    conn.execute(
        "CREATE TABLE IF NOT EXISTS observations (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            kind           TEXT NOT NULL,
            value          REAL NOT NULL,
            effective_time TEXT NOT NULL,
            source         TEXT NOT NULL,
            patient        TEXT NOT NULL DEFAULT 'SIM-001'
        )",
        [],
    )
    .expect("failed to create observations table");

    // Migration for databases created by an earlier version of this project
    // (before the patient column existed). Errors are ignored on purpose:
    // if the column already exists, this fails harmlessly.
    let _ = conn.execute(
        "ALTER TABLE observations ADD COLUMN patient TEXT NOT NULL DEFAULT 'SIM-001'",
        [],
    );

    Mutex::new(conn)
}

/// A reading on its way IN to the database — no id yet, SQLite assigns one.
pub struct NewObservation {
    pub kind: String,
    pub value: f64,
    pub effective_time: String,
    pub source: String,
    pub patient: String,
}

/// A reading read back OUT of the database, id included.
pub struct StoredObservation {
    pub id: i64,
    pub kind: String,
    pub value: f64,
    pub effective_time: String,
    pub source: String,
    pub patient: String,
}

pub fn insert(conn: &Connection, obs: &NewObservation) -> Result<()> {
    conn.execute(
        "INSERT INTO observations (kind, value, effective_time, source, patient)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![obs.kind, obs.value, obs.effective_time, obs.source, obs.patient],
    )?;
    Ok(())
}

/// Most recent `limit` readings, oldest first.
pub fn recent(conn: &Connection, limit: i64) -> Result<Vec<StoredObservation>> {
    let mut stmt = conn.prepare(
        "SELECT id, kind, value, effective_time, source, patient
         FROM observations ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit], |row| {
        Ok(StoredObservation {
            id: row.get(0)?,
            kind: row.get(1)?,
            value: row.get(2)?,
            effective_time: row.get(3)?,
            source: row.get(4)?,
            patient: row.get(5)?,
        })
    })?;
    let mut out: Vec<StoredObservation> = rows.filter_map(|r| r.ok()).collect();
    out.reverse();
    Ok(out)
}

/// Distinct patient names that have at least one stored reading.
pub fn patients(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT DISTINCT patient FROM observations ORDER BY patient")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(
            "CREATE TABLE observations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL, value REAL NOT NULL,
                effective_time TEXT NOT NULL, source TEXT NOT NULL,
                patient TEXT NOT NULL DEFAULT 'SIM-001'
            )",
            [],
        ).unwrap();
        conn
    }

    #[test]
    fn insert_and_read_back_a_reading() {
        let conn = test_conn();
        insert(&conn, &NewObservation {
            kind: "pulse".into(), value: 82.0,
            effective_time: "2026-01-01T00:00:00Z".into(),
            source: "simulated".into(), patient: "SIM-001".into(),
        }).unwrap();

        let rows = recent(&conn, 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].patient, "SIM-001");
    }

    #[test]
    fn distinct_patients_are_listed() {
        let conn = test_conn();
        for p in ["SIM-001", "heart", "heart"] {
            insert(&conn, &NewObservation {
                kind: "pulse".into(), value: 80.0,
                effective_time: "2026-01-01T00:00:00Z".into(),
                source: "submitted".into(), patient: p.into(),
            }).unwrap();
        }
        let list = patients(&conn).unwrap();
        assert_eq!(list.len(), 2);
    }
}
