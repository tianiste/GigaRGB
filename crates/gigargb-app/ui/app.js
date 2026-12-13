"use strict";
const { invoke } = window.__TAURI__.core;

const $ = (id) => document.getElementById(id);
let zones = [];      // [{id, name, kind}]
let effects = [];    // [{id, label, uses_color, uses_speed}]
let settings = {};   // id -> {id, effect, color, brightness, speed}
let selected = null;

// ---- hardware writes: one in flight, latest pending wins (no flooding while dragging)
let inFlight = false;
let pending = null;
function send(list) {
  pending = list;
  if (!inFlight) pump();
}
async function pump() {
  while (pending) {
    const list = pending;
    pending = null;
    inFlight = true;
    try {
      await invoke("apply", { settings: list });
      setStatus("");
    } catch (e) {
      setStatus(String(e), true);
    }
    inFlight = false;
  }
}

function setStatus(text, isError = false) {
  const s = $("status");
  s.textContent = text;
  s.classList.toggle("error", isError);
}

function effectInfo(id) {
  return effects.find((e) => e.id === id);
}

function swatchStyle(s) {
  if (s.effect === "off") return "transparent";
  if (s.effect === "cycle" || s.effect === "wave")
    return "conic-gradient(red, yellow, lime, cyan, blue, magenta, red)";
  return "#" + s.color;
}

function renderZones() {
  const ul = $("zones");
  ul.replaceChildren();
  for (const z of zones) {
    const li = document.createElement("li");
    const b = document.createElement("button");
    b.setAttribute("aria-current", String(z.id === selected));
    const sw = document.createElement("span");
    sw.className = "swatch";
    sw.style.background = swatchStyle(settings[z.id]);
    const t = document.createElement("span");
    t.className = "zone-text";
    const n = document.createElement("span");
    n.textContent = z.name;
    const k = document.createElement("span");
    k.className = "zone-kind";
    k.textContent = `${z.kind} · ${effectInfo(settings[z.id].effect).label}`;
    t.append(n, k);
    b.append(sw, t);
    b.addEventListener("click", () => select(z.id));
    li.append(b);
    ul.append(li);
  }
}

function renderEditor() {
  const s = settings[selected];
  const e = effectInfo(s.effect);
  $("zone-title").textContent = zones.find((z) => z.id === selected).name;
  $("effect").value = s.effect;
  $("color").value = "#" + s.color;
  $("color-hex").value = "#" + s.color;
  $("brightness").value = s.brightness;
  $("brightness-out").textContent = s.brightness;
  $("speed").value = s.speed;
  $("speed-out").textContent = s.speed;
  const off = s.effect === "off";
  toggleRow("color-row", e.uses_color);
  toggleRow("speed-row", e.uses_speed);
  $("brightness").disabled = off;
  $("brightness").closest(".row").classList.toggle("disabled", off);
  const argb = zones.find((z) => z.id === selected).kind.includes("ARGB");
  $("leds-row").hidden = !argb;
  $("leds").value = String(s.leds);
}

function toggleRow(id, enabled) {
  const row = $(id);
  row.classList.toggle("disabled", !enabled);
  row.querySelectorAll("input").forEach((i) => (i.disabled = !enabled));
}

function select(id) {
  selected = id;
  renderZones();
  renderEditor();
}

// Any edit applies instantly to the selected zone.
function edit(patch) {
  Object.assign(settings[selected], patch);
  renderZones();
  renderEditor();
  send([{ ...settings[selected] }]);
}

function wire() {
  $("effect").addEventListener("change", (ev) => edit({ effect: ev.target.value }));
  $("color").addEventListener("input", (ev) => edit({ color: ev.target.value.slice(1).toLowerCase() }));
  $("color-hex").addEventListener("change", (ev) => {
    const v = ev.target.value.trim().replace(/^#/, "").toLowerCase();
    if (/^[0-9a-f]{6}$/.test(v)) edit({ color: v });
    else renderEditor();
  });
  $("brightness").addEventListener("input", (ev) => edit({ brightness: Number(ev.target.value) }));
  $("speed").addEventListener("input", (ev) => edit({ speed: Number(ev.target.value) }));
  $("leds").addEventListener("change", (ev) => edit({ leds: Number(ev.target.value) }));
  $("apply-all").addEventListener("click", () => {
    const src = settings[selected];
    // LED count is a property of the header, not of the look: keep each zone's own.
    for (const z of zones) settings[z.id] = { ...src, id: z.id, leds: settings[z.id].leds };
    renderZones();
    send(zones.map((z) => ({ ...settings[z.id] })));
  });
}

async function init() {
  const st = await invoke("get_state");
  zones = st.zones;
  effects = st.effects;
  for (const s of st.settings) settings[s.id] = s;
  const sel = $("effect");
  for (const e of effects) {
    const o = document.createElement("option");
    o.value = e.id;
    o.textContent = e.label;
    sel.append(o);
  }
  for (const n of st.led_counts) {
    const o = document.createElement("option");
    o.value = String(n);
    o.textContent = String(n);
    $("leds").append(o);
  }
  wire();
  select(zones[0].id);
}

init().catch((e) => setStatus(String(e), true));
