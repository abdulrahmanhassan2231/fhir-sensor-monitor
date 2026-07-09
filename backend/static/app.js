// ---- WebSocket connection ----
const wsProtocol = location.protocol === "https:" ? "wss:" : "ws:";
const wsUrl = `${wsProtocol}//${location.host}/ws`;
document.getElementById("wsUrl").textContent = wsUrl;

const socket = new WebSocket(wsUrl);
const statusEl = document.getElementById("status");
const statusDot = document.getElementById("statusDot");
const clockEl = document.getElementById("clock");

function setLive(isLive) {
  statusEl.textContent = isLive ? "LIVE" : "DISCONNECTED";
  statusEl.className = isLive ? "live" : "down";
  statusDot.className = "status-dot " + (isLive ? "live" : "down");
}

socket.onopen = () => setLive(true);
socket.onclose = () => {
  setLive(false);
  statusEl.textContent = "RECONNECTING…";
  setTimeout(() => location.reload(), 2000);
};
socket.onerror = (e) => console.error("WS error", e);
socket.onmessage = (event) => handleObservation(JSON.parse(event.data));

setInterval(() => { clockEl.textContent = new Date().toLocaleTimeString(); }, 1000);

// ---- Per-patient state ----
const WINDOW = 3;
const MAX_POINTS = 60;
const SIM_PATIENT = "SIM-001";

// patientName -> { buffers: {pulse:[], spo2:[]}, smoothed: {pulse:[], spo2:[]} }
const patients = new Map();
let selectedPatient = SIM_PATIENT;
let pointSeq = 0; // unique id per plotted point (timestamps collide within the same second)

function ensurePatient(name) {
  if (!patients.has(name)) {
    patients.set(name, {
      buffers: { pulse: [], spo2: [] },
      smoothed: { pulse: [], spo2: [] },
    });
    renderTabs();
  }
  return patients.get(name);
}

function renderTabs() {
  const bar = document.getElementById("patientTabs");
  bar.innerHTML = "";
  for (const name of patients.keys()) {
    const btn = document.createElement("button");
    btn.className = "tab" + (name === selectedPatient ? " active" : "");
    btn.textContent = name === SIM_PATIENT ? "SIM-001 (live)" : name;
    btn.onclick = () => selectPatient(name);
    bar.appendChild(btn);
  }
}

function selectPatient(name) {
  selectedPatient = name;
  renderTabs();
  refreshReadouts();
  updateChart("pulse");
  updateChart("spo2");
}

function sma(arr) {
  if (arr.length < WINDOW) return null;
  const slice = arr.slice(-WINDOW);
  return slice.reduce((a, b) => a + b, 0) / WINDOW;
}

function handleObservation(obs) {
  const code = obs.code.coding[0].code;
  const raw = obs.valueQuantity.value;
  const key = code === "8867-4" ? "pulse" : "spo2";
  const patient = (obs.subject && obs.subject.display) || SIM_PATIENT;
  ingestReading(patient, key, raw, new Date(obs.effectiveDateTime));
}

function ingestReading(patientName, key, raw, time) {
  const p = ensurePatient(patientName);
  p.buffers[key].push({ t: time, raw });
  if (p.buffers[key].length > MAX_POINTS) p.buffers[key].shift();

  const avg = sma(p.buffers[key].map(d => d.raw));
  if (avg !== null) {
    p.smoothed[key].push({ id: ++pointSeq, t: p.buffers[key].at(-1).t, value: avg, raw });
    if (p.smoothed[key].length > MAX_POINTS) p.smoothed[key].shift();
  }

  if (patientName === selectedPatient) {
    refreshReadouts();
    updateChart(key);
  }
}

function refreshReadouts() {
  const p = patients.get(selectedPatient);
  const hrEl = document.getElementById("hrValue");
  const spEl = document.getElementById("spo2Value");
  const hr = p && p.smoothed.pulse.at(-1);
  const sp = p && p.smoothed.spo2.at(-1);

  hrEl.textContent = hr ? Math.round(hr.value) : "——";
  hrEl.classList.toggle("alert", !!hr && (hr.value < 50 || hr.value > 120));
  spEl.textContent = sp ? sp.value.toFixed(1) : "——";
  spEl.classList.toggle("alert", !!sp && sp.value < 92);
}

// On first load, pull recent readings from the database so charts and tabs
// aren't empty after a refresh — proof the data persists.
async function preloadFromHistory() {
  try {
    const res = await fetch("/api/history?limit=300");
    if (!res.ok) return;
    const rows = await res.json();
    for (const r of rows) {
      ingestReading(r.patient, r.kind, r.value, new Date(r.effective_time));
    }
    selectPatient(selectedPatient);
  } catch (err) {
    console.error("Failed to preload history:", err);
  }
}
preloadFromHistory();

// ---- Submitting readings ----
async function postReading(kind, value, patient) {
  try {
    const res = await fetch("/api/observation", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ kind, value, patient }),
    });
    if (!res.ok) console.error("Server rejected reading:", await res.text());
    return res.ok;
  } catch (err) {
    console.error("Failed to submit reading:", err);
    return false;
  }
}

document.getElementById("manualForm").addEventListener("submit", async (e) => {
  e.preventDefault();
  const kind = document.getElementById("manualKind").value;
  const valueInput = document.getElementById("manualValue");
  const value = parseFloat(valueInput.value);
  if (Number.isNaN(value)) return;

  // Manual readings never go into the simulator's stream - the sim adds two
  // readings per second and would instantly average your value away. On the
  // SIM tab they go to (and switch you to) a dedicated MANUAL tab instead.
  let target = selectedPatient;
  if (target === SIM_PATIENT) {
    target = "MANUAL";
    ensurePatient(target);
    selectPatient(target);
  }
  await postReading(kind, value, target);
  valueInput.value = "";
  valueInput.focus();
});

// ---- CSV upload with smart column detection ----
// Supports two formats:
//   1. Simple:  pulse,84   /   spo2,97.2   (one reading per line, no header)
//   2. Tabular with a header row: finds a heart-rate column by name
//      (pulse, hr, bpm, heartrate, thalach) and optionally an SpO2 column
//      (spo2, o2, sat...). Each data row becomes one reading, replayed in
//      order onto a new patient tab named after the file.
const uploadStatus = document.getElementById("uploadStatus");

function setUploadStatus(msg, isError) {
  uploadStatus.textContent = msg;
  uploadStatus.style.color = isError ? "#FF5C5C" : "";
}

function parseCsv(text) {
  const lines = text.split(/\r?\n/).map(l => l.trim()).filter(Boolean);
  if (lines.length === 0) return { readings: [], error: "File is empty." };

  const firstCells = lines[0].split(",").map(c => c.trim().toLowerCase());
  const simpleKinds = new Set(["pulse", "spo2"]);

  // Format 1: simple kind,value lines
  if (simpleKinds.has(firstCells[0])) {
    const readings = [];
    for (const line of lines) {
      const [k, v] = line.split(",");
      const kind = (k || "").trim().toLowerCase();
      const value = parseFloat(v);
      if (simpleKinds.has(kind) && Number.isFinite(value)) readings.push({ kind, value });
    }
    return { readings };
  }

  // Format 2: tabular with header — detect columns by name
  const hrNames = ["pulse", "hr", "bpm", "heartrate", "heart_rate", "thalach"];
  const spo2Names = ["spo2", "o2sat", "oxygen", "sat", "o2"];
  const hrCol = firstCells.findIndex(c => hrNames.includes(c));
  const spCol = firstCells.findIndex(c => spo2Names.includes(c));

  if (hrCol === -1 && spCol === -1) {
    return {
      readings: [],
      error: `No usable column found. Header was: ${firstCells.join(", ")}. ` +
             `Expected a column named one of: ${hrNames.join("/")} or ${spo2Names.join("/")}.`,
    };
  }

  const readings = [];
  for (const line of lines.slice(1)) {
    const cells = line.split(",");
    if (hrCol !== -1) {
      const v = parseFloat(cells[hrCol]);
      if (Number.isFinite(v) && v > 0 && v <= 300) readings.push({ kind: "pulse", value: v });
    }
    if (spCol !== -1) {
      const v = parseFloat(cells[spCol]);
      if (Number.isFinite(v) && v > 0 && v <= 100) readings.push({ kind: "spo2", value: v });
    }
  }
  return { readings };
}

document.getElementById("csvInput").addEventListener("change", (e) => {
  const file = e.target.files[0];
  if (!file) return;
  const patientName = file.name.replace(/\.[^.]+$/, "").replace(/[^A-Za-z0-9_-]/g, "-").slice(0, 24) || "upload";
  const reader = new FileReader();

  reader.onload = async () => {
    const { readings, error } = parseCsv(reader.result);
    if (error) { setUploadStatus(error, true); e.target.value = ""; return; }
    if (readings.length === 0) { setUploadStatus("No valid readings found in file.", true); e.target.value = ""; return; }

    ensurePatient(patientName);
    selectPatient(patientName);
    setUploadStatus(`Replaying ${readings.length} readings as patient "${patientName}"…`);

    let sent = 0;
    for (const r of readings) {
      if (await postReading(r.kind, r.value, patientName)) sent++;
      setUploadStatus(`Replaying "${patientName}": ${sent}/${readings.length}`);
      await new Promise(res => setTimeout(res, 120)); // replay pacing so the chart animates
    }
    setUploadStatus(`Done — ${sent} readings stored for "${patientName}". Switch tabs to compare.`);
    e.target.value = "";
  };
  reader.readAsText(file);
});

// ---- Database history panel ----
async function refreshHistory() {
  try {
    const res = await fetch("/api/history?limit=15");
    if (!res.ok) return;
    const rows = await res.json();
    const tbody = document.querySelector("#historyTable tbody");
    tbody.innerHTML = rows.slice().reverse().map(r => `
      <tr>
        <td>${r.id}</td>
        <td>${r.patient}</td>
        <td class="type-${r.kind === 'pulse' ? 'pulse' : 'spo2'}">${r.kind}</td>
        <td>${r.value.toFixed(1)}</td>
        <td>${r.effective_time.replace('T', ' ').replace(/\.\d+(\+00:00|Z)$/, 'Z')}</td>
      </tr>
    `).join("");
  } catch (err) {
    console.error("Failed to load history:", err);
  }
}
refreshHistory();
setInterval(refreshHistory, 4000);

// ---- D3 per-channel strip charts ----
const tooltip = d3.select("#tooltip");

function buildChannel(svgSelector, color) {
  const svg = d3.select(svgSelector);
  const vb = svg.node().viewBox.baseVal;
  const width = vb.width, height = vb.height;
  const margin = { top: 10, right: 10, bottom: 18, left: 34 };
  const innerW = width - margin.left - margin.right;
  const innerH = height - margin.top - margin.bottom;

  const g = svg.append("g").attr("transform", `translate(${margin.left},${margin.top})`);
  const gridG = g.append("g").attr("class", "grid");
  const xAxisG = g.append("g").attr("class", "axis").attr("transform", `translate(0,${innerH})`);
  const yAxisG = g.append("g").attr("class", "axis");
  const path = g.append("path").attr("class", color === "hr" ? "line-hr" : "line-spo2");

  return { svg, g, gridG, xAxisG, yAxisG, path, innerW, innerH };
}

const charts = {
  pulse: buildChannel("#hrTrace svg", "hr"),
  spo2: buildChannel("#spo2Trace svg", "spo2"),
};

const yDomains = { pulse: [40, 220], spo2: [80, 100] };

function updateChart(key) {
  const c = charts[key];
  const p = patients.get(selectedPatient);
  const data = p ? p.smoothed[key] : [];

  if (data.length === 0) {
    c.path.datum([]).attr("d", null);
    c.g.selectAll(".pt").remove();
    return;
  }

  const x = d3.scaleTime().domain(d3.extent(data, d => d.t)).range([0, c.innerW]);
  const y = d3.scaleLinear().domain(yDomains[key]).range([c.innerH, 0]);

  c.gridG.call(d3.axisLeft(y).tickSize(-c.innerW).tickFormat("").ticks(4));
  c.xAxisG.call(d3.axisBottom(x).ticks(5).tickFormat(d3.timeFormat("%H:%M:%S")));
  c.yAxisG.call(d3.axisLeft(y).ticks(4));

  const line = d3.line().x(d => x(d.t)).y(d => y(d.value)).curve(d3.curveMonotoneX);
  c.path.datum(data).attr("d", line);

  const dots = c.g.selectAll(".pt").data(data, d => d.id);
  dots.join(
    enter => enter.append("circle")
      .attr("class", "pt")
      .attr("r", 2.5)
      .attr("fill", key === "pulse" ? "#38FF9C" : "#2FD3F2")
      .attr("cx", d => x(d.t))
      .attr("cy", d => y(d.value))
      .on("mouseover", (event, d) => {
        tooltip.style("opacity", 1)
          .html(`RAW ${d.raw.toFixed(1)} &middot; SMA ${d.value.toFixed(1)}`)
          .style("left", (event.pageX + 12) + "px")
          .style("top", (event.pageY - 24) + "px");
      })
      .on("mouseout", () => tooltip.style("opacity", 0)),
    update => update.attr("cx", d => x(d.t)).attr("cy", d => y(d.value)),
    exit => exit.remove()
  );
}

ensurePatient(SIM_PATIENT);
