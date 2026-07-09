# Real-Time FHIR Sensor Monitor

A Rust/Actix server that streams simulated and user-submitted Pulse and SpO2
readings as FHIR-compliant `Observation` JSON over a WebSocket, persists them
in SQLite, and serves a live D3.js dashboard styled like a bedside patient
monitor.

## What it actually demonstrates

This mirrors the core pattern behind real remote patient monitoring (RPM)
systems: a sensor feed → a backend that timestamps, stores, and formats
readings into a standard interoperable format (FHIR) → a live-updating
clinician view, with no polling. The simulated feed stands in for a real
device; manual entry and CSV upload let anyone push real numbers through
that same pipeline; SQLite means the readings survive a page refresh or a
server restart instead of vanishing.

## Features

- Live WebSocket streaming, no client polling
- FHIR `Observation` JSON with correct LOINC codes for every reading
- 3-point Simple Moving Average smoothing on the frontend (raw values preserved)
- Manual "submit a reading" form + smart CSV upload — auto-detects heart-rate
  columns (pulse/hr/bpm/thalach) in tabular datasets like the UCI heart-disease set
- **Multi-patient tabs** — the simulated feed and every uploaded dataset get their
  own tab; uploaded rows replay onto the chart in sequence
- **SQLite persistence** — every reading (simulated or submitted) is stored, and
  the chart/history table reload it after a refresh or restart
- Out-of-range values flash red (HR outside 50–120 bpm, SpO2 below 92%)
- Single server serves the website, the WebSocket, and the database — one process, one port

## LOINC codes used

| Vital sign | LOINC code | Unit |
|---|---|---|
| Heart rate | `8867-4` | beats/minute |
| Oxygen saturation (SpO2) | `2708-6` | % |

## Requirements

- Rust (install via rustup.rs) — includes `cargo`
- Any modern browser

## Running locally

```bash
cd backend
cargo run
```

Then open **http://127.0.0.1:8080**. One command, one URL — the Rust server
serves the page, the WebSocket, and the database, all together. A file
`sensor_data.db` (SQLite) is created automatically in the `backend` folder
the first time you run it.

## Submitting your own data

- **Manual entry**: use the "Submit a reading" form on the page.
- **CSV upload**: two formats work —
  1. Simple lines: `pulse,84` / `spo2,97.2` (no header)
  2. A table with a header row: a heart-rate column named `pulse`, `hr`, `bpm`,
     `heartrate`, or `thalach` (and optionally an SpO2 column) is detected
     automatically — e.g. the UCI heart-disease dataset works as-is.
  Each uploaded file becomes its own patient tab and its rows replay onto the
  chart in sequence. The status line under the upload button reports progress
  or explains exactly why a file couldn't be used.

## The database

- Engine: SQLite (embedded — no separate database server to install or run)
- File: `backend/sensor_data.db`, created automatically on first run
- Table: `observations(id, kind, value, effective_time, source)` — `source`
  is `'simulated'` or `'submitted'` so you can tell them apart
- Endpoint: `GET /api/history?limit=N` returns the most recent readings as JSON
- The page's history table and the chart's initial state both read from here
  on load — refresh the page and your data is still there

## Making it reachable by other people (no domain needed)

Your laptop is still the server — this just gives it a temporary public
address so someone else can view it live while your machine is running.

```bash
# With `cargo run` already running in one terminal, in a second terminal:
cloudflared tunnel --url http://localhost:8080
```

This prints a `https://<random-words>.trycloudflare.com` URL. Anyone with
that link can open it and use the live monitor — as long as your laptop and
`cargo run` stay running. No account or domain required for this "quick
tunnel" mode (see cloudflare docs for installing `cloudflared`).

## Running the backend tests

```bash
cd backend
cargo test
```

Covers: FHIR `Observation` shape/LOINC correctness, and database insert/read.

## Project structure

```
fhir-sensor-monitor/
├── backend/
│   ├── Cargo.toml
│   ├── static/
│   │   ├── index.html      # page: channels, manual entry, CSV upload, history table
│   │   └── app.js          # WebSocket client, SMA, D3 charts, upload + history logic
│   ├── src/
│   │   ├── main.rs         # Actix server, routes, static file serving
│   │   ├── fhir.rs         # FHIR Observation model + unit tests
│   │   └── db.rs           # SQLite persistence + unit tests
│   └── sensor_data.db      # created automatically on first run (git-ignored)
├── GETTING_STARTED.md       # step-by-step setup for beginners
└── docs/
```

## Mapping this project onto a "Frontend / Backend / Database" submission

- **Frontend**: `backend/static/` (HTML, CSS, JS, D3 charts)
- **Backend**: `backend/src/main.rs`, `fhir.rs` (Actix web server, WebSocket, FHIR logic, API routes)
- **Database**: `backend/src/db.rs` (SQLite schema, insert/read logic) — the
  `.db` file itself is generated data, not checked into the repo (see `.gitignore`)

## Ideas for further work (good slide-deck "future work" bullets)

- Real sensor/device integration instead of the simulated feed
- Multiple simultaneous "patients"/rooms
- Authentication before allowing someone to submit readings
- Exporting a session's readings as a proper FHIR `Bundle`
- Swapping SQLite for a networked database (Postgres) if multiple servers ever need to share data

## Notes / known limitations

- The "quick tunnel" method above is meant for demos, not production use.
- Chart keeps only the most recent 40 points per vital sign to stay readable (the database itself keeps everything).
