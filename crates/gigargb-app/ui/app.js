"use strict";
const { invoke } = window.__TAURI__.core;

const $ = (id) => document.getElementById(id);
let zones = [];      // [{id, name, kind, has_speed}]
let effects = [];    // [{id, label, uses_color, uses_speed}]
let settings = {};   // id -> {id, effect, color, brightness, speed, leds}
let profiles = { names: [], default: null, active: null };
let modified = false;
let selected = null;

// ---- hardware writes: one in flight, latest pending wins (no flooding while dragging)
let pending = null;
let pumping = null; // Promise while a write loop runs
function send(list) {
  pending = list;
  if (!pumping) pumping = pump().finally(() => (pumping = null));
}
async function pump() {
  while (pending) {
    const list = pending;
    pending = null;
    try {
      await invoke("apply", { settings: list });
      setStatus("");
    } catch (e) {
      setStatus(String(e), true);
    }
  }
}
async function idle() {
  while (pumping) await pumping;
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

// ---- rendering
function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

// Animation length for the little preview strip: speed 1 (slow) .. 10 (fast).
function previewDuration(s) {
  return `${(6.6 - s.speed * 0.6).toFixed(1)}s`;
}

function renderZones() {
  const ul = $("zones");
  ul.replaceChildren();
  for (const z of zones) {
    const s = settings[z.id];
    const off = s.effect === "off";
    const li = document.createElement("li");
    const b = el("button", "zone-card");
    b.type = "button";
    b.setAttribute("aria-current", String(z.id === selected));
    const top = el("span", "zone-top");
    const sw = el("span", "swatch");
    sw.style.background = swatchStyle(s);
    top.append(el("span", "zone-name", z.name), sw);
    const meta = off
      ? `${z.kind} Â· Off`
      : `${z.kind} Â· ${effectInfo(s.effect).label} Â· ${s.brightness}%`;
    const glow = el("span", `glow fx-${s.effect}`);
    glow.setAttribute("aria-hidden", "true");
    if (!off) {
      const fill = el("span");
      fill.style.background = swatchStyle(s).replace("conic-gradient(", "linear-gradient(90deg, ");
      fill.style.opacity = String(Math.max(0.15, s.brightness / 100));
      glow.style.setProperty("--dur", previewDuration(s));
      glow.append(fill);
    }
    b.append(top, el("span", "zone-kind", meta), glow);
    b.addEventListener("click", () => select(z.id));
    li.append(b);
    ul.append(li);
  }
  $("zone-count").textContent = `${zones.length} zone${zones.length === 1 ? "" : "s"}`;
}

function toggleRow(id, enabled) {
  const row = $(id);
  row.classList.toggle("disabled", !enabled);
  row.querySelectorAll("input, button").forEach((i) => (i.disabled = !enabled));
}

function renderEditor() {
  const s = settings[selected];
  const e = effectInfo(s.effect);
  $("zone-title").textContent = zones.find((z) => z.id === selected).name;
  $("effect").value = s.effect;
  $("color").value = "#" + s.color;
  $("color-hex").value = "#" + s.color.toUpperCase();
  for (const b of document.querySelectorAll(".swatch-btn"))
    b.setAttribute("aria-pressed", String(b.dataset.color === s.color.toLowerCase()));
  $("zone-kind").textContent = zones.find((z) => z.id === selected).kind;
  $("brightness").value = s.brightness;
  $("brightness-out").textContent = `${s.brightness}%`;
  $("brightness").style.setProperty("--fill", `${s.brightness}%`);
  $("speed").value = s.speed;
  $("speed-out").textContent = `${s.speed} / 10`;
  $("speed").style.setProperty("--fill", `${((s.speed - 1) / 9) * 100}%`);
  const off = s.effect === "off";
  toggleRow("color-row", e.uses_color);
  toggleRow("speed-row", e.uses_speed && zones.find((z) => z.id === selected).has_speed);
  $("brightness").disabled = off;
  $("brightness").closest(".row").classList.toggle("disabled", off);
  const argb = zones.find((z) => z.id === selected).kind.includes("ARGB");
  $("leds-row").hidden = !argb;
  $("leds").value = String(s.leds);
}

const BOLT =
  '<svg class="bolt" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M13 2 4.5 13.5H11L10 22l8.5-11.5H12L13 2z"/></svg>';

function renderProfiles() {
  const ul = $("profile");
  ul.replaceChildren();
  if (!profiles.active) {
    const li = document.createElement("li");
    const it = el("div", "profile-item unsaved");
    it.setAttribute("aria-current", "true");
    it.append(el("span", "profile-name", "(unsaved)"));
    li.append(it);
    ul.append(li);
  }
  for (const n of profiles.names) {
    const li = document.createElement("li");
    const b = el("button", "profile-item");
    b.type = "button";
    b.setAttribute("aria-current", String(n === profiles.active));
    b.append(el("span", "profile-name", n));
    if (n === profiles.default) {
      b.insertAdjacentHTML("beforeend", BOLT);
      b.title = "Applies at startup";
      b.setAttribute("aria-label", `${n} (applies at startup)`);
    }
    b.addEventListener("click", () => {
      if (n !== profiles.active) run(() => loadProfile(n));
    });
    li.append(b);
    ul.append(li);
  }
  $("profile-count").textContent = String(profiles.names.length);
  $("modified").hidden = !(modified && profiles.active);
  $("delete").disabled = !profiles.active;
  $("is-default").disabled = !profiles.active;
  $("is-default").checked = !!profiles.active && profiles.active === profiles.default;
  resetDelete();
}

function select(id) {
  selected = id;
  renderZones();
  renderEditor();
}

// ---- state from the backend
async function refresh() {
  const st = await invoke("get_state");
  zones = st.zones;
  effects = st.effects;
  settings = {};
  for (const s of st.settings) settings[s.id] = s;
  profiles = st.profiles;
  if (!selected || !settings[selected]) selected = zones[0].id;
  renderZones();
  renderEditor();
  renderProfiles();
  return st;
}

// Any edit applies instantly to the selected zone.
function edit(patch) {
  Object.assign(settings[selected], patch);
  markModified();
  renderZones();
  renderEditor();
  send([{ ...settings[selected] }]);
}

function markModified() {
  if (!modified) {
    modified = true;
    renderProfiles();
  }
}

// ---- profile actions
async function run(action) {
  try {
    await action();
  } catch (e) {
    setStatus(String(e), true);
  }
}

async function saveAs(name) {
  await idle(); // make sure the backend has every edit before saving
  await invoke("save_profile", { name });
  modified = false;
  await refresh();
  setStatus(`Saved â€œ${profiles.active}â€`);
}

async function loadProfile(name) {
  await idle();
  try {
    await invoke("load_profile", { name });
    setStatus("");
  } finally {
    modified = false;
    await refresh();
  }
}

let deleteArmed = null;
function resetDelete() {
  clearTimeout(deleteArmed);
  deleteArmed = null;
  $("delete").textContent = "Delete";
  $("delete").removeAttribute("title");
  $("delete").classList.remove("danger");
}

function showSaveAs(show) {
  $("save-as-bar").hidden = !show;
  if (show) {
    $("new-name").value = "";
    $("new-name").focus();
  }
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
    markModified();
    renderZones();
    send(zones.map((z) => ({ ...settings[z.id] })));
  });

  for (const b of document.querySelectorAll(".swatch-btn"))
    b.addEventListener("click", () => edit({ color: b.dataset.color }));
  $("save").addEventListener("click", () =>
    run(async () => {
      if (profiles.active) await saveAs(profiles.active);
      else showSaveAs(true);
    })
  );
  $("save-as").addEventListener("click", () => showSaveAs(true));
  $("save-as-cancel").addEventListener("click", () => showSaveAs(false));
  const submitName = () =>
    run(async () => {
      const name = $("new-name").value.trim();
      if (!name) return $("new-name").focus();
      if (profiles.names.includes(name) && name !== profiles.active) {
        setStatus(`â€œ${name}â€ exists; Save as again to overwrite`, true);
        if ($("new-name").dataset.confirm !== name) {
          $("new-name").dataset.confirm = name;
          return;
        }
      }
      delete $("new-name").dataset.confirm;
      await saveAs(name);
      showSaveAs(false);
    });
  $("save-as-ok").addEventListener("click", submitName);
  $("new-name").addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") submitName();
    if (ev.key === "Escape") showSaveAs(false);
  });
  $("delete").addEventListener("click", () =>
    run(async () => {
      if (!profiles.active) return;
      if (!deleteArmed) {
        // Two-step delete: first click arms, second click within 3 s deletes.
        $("delete").textContent = "Confirm";
        $("delete").title = "Click again to delete this profile";
        $("delete").classList.add("danger");
        deleteArmed = setTimeout(resetDelete, 3000);
        return;
      }
      const name = profiles.active;
      resetDelete();
      await invoke("delete_profile", { name });
      await refresh();
      setStatus(`Deleted â€œ${name}â€`);
    })
  );
  $("is-default").addEventListener("change", (ev) =>
    run(async () => {
      await invoke("set_default_profile", { name: ev.target.checked ? profiles.active : null });
      await refresh();
    })
  );
}

async function init() {
  const st = await invoke("get_state");
  const sel = $("effect");
  for (const e of st.effects) {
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
  const s = await refresh();
  if (s.error) setStatus(s.error, true);
  // Backend changes: tray profile switch, startup apply, resume, (dis)connect.
  await window.__TAURI__.event.listen("state-changed", async () => {
    if (pumping) return; // our own edits are in flight; the backend already has them
    const st = await refresh();
    setStatus(st.error ?? "", !!st.error);
  });
}

init().catch((e) => setStatus(String(e), true));
