"use strict";
const { invoke } = window.__TAURI__.core;

const $ = (id) => document.getElementById(id);
let zones = [];      // [{id, name, kind}]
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

function toggleRow(id, enabled) {
  const row = $(id);
  row.classList.toggle("disabled", !enabled);
  row.querySelectorAll("input").forEach((i) => (i.disabled = !enabled));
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

function renderProfiles() {
  const sel = $("profile");
  sel.replaceChildren();
  if (!profiles.active) {
    const o = document.createElement("option");
    o.value = "";
    o.textContent = "(unsaved)";
    sel.append(o);
  }
  for (const n of profiles.names) {
    const o = document.createElement("option");
    o.value = n;
    o.textContent = n === profiles.default ? `${n} ★` : n;
    sel.append(o);
  }
  sel.value = profiles.active ?? "";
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
  setStatus(`Saved “${profiles.active}”`);
}

let deleteArmed = null;
function resetDelete() {
  clearTimeout(deleteArmed);
  deleteArmed = null;
  $("delete").textContent = "Delete";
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

  $("profile").addEventListener("change", (ev) =>
    run(async () => {
      const name = ev.target.value;
      if (!name) return;
      await idle();
      try {
        await invoke("load_profile", { name });
        setStatus("");
      } finally {
        modified = false;
        await refresh();
      }
    })
  );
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
        setStatus(`“${name}” exists; Save as again to overwrite`, true);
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
        $("delete").textContent = "Confirm delete";
        $("delete").classList.add("danger");
        deleteArmed = setTimeout(resetDelete, 3000);
        return;
      }
      const name = profiles.active;
      resetDelete();
      await invoke("delete_profile", { name });
      await refresh();
      setStatus(`Deleted “${name}”`);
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
