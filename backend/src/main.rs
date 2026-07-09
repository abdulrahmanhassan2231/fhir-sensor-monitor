use actix_files::Files;
use actix_web::{web, App, HttpServer, HttpRequest, HttpResponse};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use std::time::Duration;

mod fhir;
mod db;

use rusqlite::Connection;

type Db = Arc<Mutex<Connection>>;

/// The simulated feed is treated as its own "patient" so it gets a tab of
/// its own in the UI, alongside any uploaded datasets.
const SIM_PATIENT: &str = "SIM-001";

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let database: Db = Arc::new(db::init());

    let (tx, _rx) = broadcast::channel::<String>(200);
    let tx_sensor = tx.clone();
    let db_sensor = database.clone();

    // Simulated sensor loop — replace with real device I/O later.
    tokio::spawn(async move {
        let mut bpm: f64 = 80.0;
        let mut spo2: f64 = 97.0;
        loop {
            bpm += rand::random::<f64>() * 4.0 - 2.0;
            spo2 += rand::random::<f64>() * 1.0 - 0.5;
            spo2 = spo2.clamp(90.0, 100.0);

            broadcast_and_store(&tx_sensor, &db_sensor, "pulse", bpm, "simulated", SIM_PATIENT);
            broadcast_and_store(&tx_sensor, &db_sensor, "spo2", spo2, "simulated", SIM_PATIENT);

            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });

    println!("Server running at http://127.0.0.1:8080");
    println!("Data persisted to backend/sensor_data.db");

    let broadcast_data = web::Data::new(tx);
    let db_data = web::Data::new(database);

    HttpServer::new(move || {
        App::new()
            .app_data(broadcast_data.clone())
            .app_data(db_data.clone())
            .route("/ws", web::get().to(ws_handler))
            .route("/api/observation", web::post().to(submit_reading))
            .route("/api/history", web::get().to(get_history))
            .route("/api/patients", web::get().to(get_patients))
            .service(Files::new("/", "./static").index_file("index.html"))
    })
    .bind(("0.0.0.0", 8080))?
    .run()
    .await
}

/// Builds the FHIR Observation (with patient subject), broadcasts its JSON
/// to every connected client, and stores it in SQLite.
fn broadcast_and_store(
    tx: &broadcast::Sender<String>,
    database: &Db,
    kind: &str,
    value: f64,
    source: &str,
    patient: &str,
) {
    let observation = match kind {
        "pulse" => fhir::heart_rate_observation(value, patient),
        _ => fhir::spo2_observation(value, patient),
    };
    let effective_time = observation.effective_date_time.clone();
    if let Ok(json) = serde_json::to_string(&observation) {
        let _ = tx.send(json);
    }

    if let Ok(conn) = database.lock() {
        let _ = db::insert(&conn, &db::NewObservation {
            kind: kind.to_string(),
            value,
            effective_time,
            source: source.to_string(),
            patient: patient.to_string(),
        });
    }
}

async fn ws_handler(
    req: HttpRequest,
    stream: web::Payload,
    tx: web::Data<broadcast::Sender<String>>,
) -> Result<HttpResponse, actix_web::Error> {
    let (response, mut session, _msg_stream) = actix_ws::handle(&req, stream)?;
    let mut rx = tx.subscribe();

    actix_web::rt::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if session.text(msg).await.is_err() {
                break;
            }
        }
    });

    Ok(response)
}

#[derive(Deserialize)]
struct NewReading {
    kind: String,
    value: f64,
    /// Which patient tab this reading belongs to. Defaults to the simulated
    /// patient if omitted (e.g. manual entry without a patient chosen).
    patient: Option<String>,
}

async fn submit_reading(
    payload: web::Json<NewReading>,
    tx: web::Data<broadcast::Sender<String>>,
    database: web::Data<Db>,
) -> HttpResponse {
    if payload.kind != "pulse" && payload.kind != "spo2" {
        return HttpResponse::BadRequest().body("kind must be 'pulse' or 'spo2'");
    }
    if !payload.value.is_finite() || payload.value <= 0.0 || payload.value > 300.0 {
        return HttpResponse::BadRequest().body("value out of plausible range");
    }
    let patient = payload.patient.clone().unwrap_or_else(|| SIM_PATIENT.to_string());
    // Keep patient names short and simple; they're display labels.
    let patient: String = patient.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').take(24).collect();
    let patient = if patient.is_empty() { SIM_PATIENT.to_string() } else { patient };

    broadcast_and_store(&tx, &database, &payload.kind, payload.value, "submitted", &patient);
    HttpResponse::Ok().finish()
}

#[derive(Serialize)]
struct HistoryItem {
    id: i64,
    kind: String,
    value: f64,
    effective_time: String,
    source: String,
    patient: String,
}

#[derive(Deserialize)]
struct HistoryQuery {
    limit: Option<i64>,
}

async fn get_history(database: web::Data<Db>, query: web::Query<HistoryQuery>) -> HttpResponse {
    let limit = query.limit.unwrap_or(100).clamp(1, 1000);
    let conn = match database.lock() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };
    match db::recent(&conn, limit) {
        Ok(rows) => {
            let items: Vec<HistoryItem> = rows.into_iter().map(|r| HistoryItem {
                id: r.id, kind: r.kind, value: r.value,
                effective_time: r.effective_time, source: r.source, patient: r.patient,
            }).collect();
            HttpResponse::Ok().json(items)
        }
        Err(_) => HttpResponse::InternalServerError().finish(),
    }
}

async fn get_patients(database: web::Data<Db>) -> HttpResponse {
    let conn = match database.lock() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };
    match db::patients(&conn) {
        Ok(list) => HttpResponse::Ok().json(list),
        Err(_) => HttpResponse::InternalServerError().finish(),
    }
}
