// Startpunkt im Browser: lädt Modelle, verbindet sich mit dem Live-Datenstrom
// der Simulation und zeichnet die Stadt.
import * as THREE from 'three';
import { Assets } from './assets.js';
import { CityView } from './world.js';
import { AgentView } from './agents.js';
import { Environment } from './environment.js';
import { CameraRig } from './camera.js';
import { PerfGovernor } from './perf.js';
import { UI } from './ui.js';
import { ResearchPanel } from './research.js';
import { EndPanel } from './ending.js';
import { EconomyPanel } from './economy.js';
import { SituationPanel } from './situation.js';

const canvas = document.getElementById('szene');
const probe = new PerfGovernor({});
const renderer = new THREE.WebGLRenderer({ canvas, antialias: !probe.weakDevice, powerPreference: 'high-performance' });
renderer.outputColorSpace = THREE.SRGBColorSpace;
renderer.shadowMap.type = THREE.PCFShadowMap;
renderer.shadowMap.autoUpdate = false;
renderer.setSize(window.innerWidth, window.innerHeight, false);

const scene = new THREE.Scene();
const camera = new THREE.PerspectiveCamera(35, window.innerWidth / window.innerHeight, 0.5, 2000);

let initData = null;
let city = null;
let agents = null;
let env = null;
let perf = null;
const clock = { simAt: 0, perfAt: performance.now(), rate: 1 };
const simNow = () => clock.simAt + (performance.now() - clock.perfAt) * clock.rate;
let selection = null;
let infoTimer = null;
// ?tageszeit=12 hält die Beleuchtung auf einer festen Uhrzeit (z. B. für Bildschirmfotos)
const params = new URLSearchParams(location.search);
const fixedHod = params.has('tageszeit') ? Number(params.get('tageszeit')) : null;
// Schnelldurchlauf und sehr hohes Test-Tempo: der Server gibt die Stunde des Lichts vor (9 Uhr)
let serverHod = null;
// ?wetter=regen|schnee|nebel|klar zeigt ein bestimmtes Wetter (nur Darstellung)
const weatherOverride = params.has('wetter') ? { typ: params.get('wetter'), wolken: params.get('wetter') === 'klar' ? 5 : 90 } : null;

const ui = new UI({
  onInfoPerson: (id) => openInfo('person', id, true),
  onInfoBuilding: (id) => openInfo('gebaeude', id, true),
  onFollow: (id) => {
    if (!agents.positionOf(id)) {
      ui.news('Diese Person ist gerade in einem Gebäude oder in der Bahn – Folgen startet, sobald sie wieder sichtbar ist.', true);
    }
    rig.follow = id;
    rig.focus(...(agents.positionOf(id) || [rig.target.x, rig.target.z]).slice(0, 2), 10);
  },
  onOverview: () => {
    rig.userMoved = false;
    rig.overview(initData.world.size, camera.aspect, perf.cropped ? 0.55 : 1, true);
  },
  onQuality: (v) => perf.setManual(v === 'auto' ? 'auto' : Number(v)),
});
const research = new ResearchPanel({ onNews: (t) => ui.news(t) });
const ending = new EndPanel();
const economy = new EconomyPanel({ getHistory: () => ui.history });
const situation = new SituationPanel({
  getHistory: () => ui.history,
  onPerson: (id) => openInfo('person', id, true),
  onBuilding: (id) => openInfo('gebaeude', id, true),
});
ui.onResearch = () => research.toggle(true);
ui.onPolitics = () => situation.show('politik');
ui.onTempo = async (faktor) => {
  try {
    const res = await fetch('api/tempo', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ faktor }),
    });
    const v = await res.json();
    if (res.ok) applyTempo(v);
    else ui.news(v.fehler || 'Das Tempo ließ sich nicht umstellen.');
  } catch {
    ui.news('Das Tempo ließ sich nicht umstellen.');
  }
};
ui.onClose = () => {
  selection = null;
  rig.follow = null;
  clearInterval(infoTimer);
};

const rig = new CameraRig(camera, canvas, onClick);

// ------------------------------------------------------------------ Auswahlmarkierung
const marker = new THREE.Mesh(
  new THREE.RingGeometry(0.42, 0.52, 40).rotateX(-Math.PI / 2),
  new THREE.MeshBasicMaterial({ color: 0x3987e5, transparent: true, opacity: 0.9, depthWrite: false }),
);
marker.renderOrder = 30;
marker.visible = false;
scene.add(marker);

function selectionPosition() {
  if (!selection) return null;
  if (selection.typ === 'person') {
    const p = agents.positionOf(selection.id);
    return p ? { x: p[0], z: p[1], r: p[2] === 'c' ? 0.6 : 0.45 } : null;
  }
  if (selection.typ === 'gebaeude') {
    const e = city.buildings.get(selection.id);
    return e ? { x: e.plot.x, z: e.plot.z, r: 2 } : null;
  }
  if (selection.typ === 'fahrzeug') {
    const [line, k] = String(selection.id).split(':').map(Number);
    const t = agents.trainPositions.find((p) => p.line === line && p.k === k);
    return t ? { x: t.x, z: t.z, r: 1.1 } : null;
  }
  if (selection.typ === 'station') {
    const st = city.stations?.[selection.id];
    return st ? { x: st.px, z: st.pz, r: 1.3 } : null;
  }
  return null;
}

// ------------------------------------------------------------------ Klicks
function onClick(cx, cy) {
  if (!initData) return;
  const r = canvas.getBoundingClientRect();
  const hit = agents.pick(cx - r.left, cy - r.top, camera, r.width, r.height);
  if (hit) return openInfo(hit.typ, hit.id);
  const ray = rig.rayAt(cx, cy);
  const b = city.pickBuilding(ray);
  const st = city.pickStation(ray);
  if (st && (!b || st.dist < b.dist)) return openInfo('station', st.id);
  if (b) return openInfo('gebaeude', b.id);
  ui.closeInfo();
}

async function openInfo(typ, id, focus = false) {
  selection = { typ, id };
  clearInterval(infoTimer);
  const load = async () => {
    if (!selection || selection.typ !== typ || selection.id !== id) return;
    try {
      const res = await fetch(`api/info?typ=${encodeURIComponent(typ)}&id=${encodeURIComponent(id)}`);
      if (!res.ok) {
        if (res.status === 404) ui.closeInfo();
        return;
      }
      const info = await res.json();
      if (selection && selection.typ === typ && selection.id === id) ui.showInfo(info);
    } catch { /* nächster Versuch */ }
  };
  await load();
  infoTimer = setInterval(load, 2500);
  if (focus) {
    const p = selectionPosition();
    if (p) rig.focus(p.x, p.z, typ === 'person' ? 10 : 18);
  }
}

// ------------------------------------------------------------------ Datenstrom
// Neue Rate ab jetzt: die bisherige Zeit bleibt, nur das Tempo ändert sich
function setRate(rate) {
  if (!rate || rate === clock.rate) return;
  clock.simAt = simNow();
  clock.perfAt = performance.now();
  clock.rate = rate;
  if (agents) agents.rate = rate;
}

function applyTempo(tempo) {
  setRate(tempo.rate);
  ui.setTempo(tempo);
}

// Kommt der Server dem Test-Tempo nicht hinterher, läuft die Uhr mit der erreichten Rate
function applyReachedRate(rate) {
  if (!rate) return;
  ui.setTempoIst(rate);
  const want = ui.tempo?.rate || rate;
  const target = Math.min(rate, want);
  if (Math.abs(target - clock.rate) > clock.rate * 0.05) setRate(target);
}

function sync(sim) {
  const err = sim - simNow();
  if (Math.abs(err) > 3000 * clock.rate) {
    clock.simAt = sim;
    clock.perfAt = performance.now();
  } else {
    clock.simAt += err * 0.1;
  }
}

function onInit(init) {
  const first = !initData;
  initData = init;
  clock.simAt = init.clock.sim;
  clock.perfAt = performance.now();
  clock.rate = init.cfg.zeitraffer;
  if (!perf) {
    perf = new PerfGovernor({ limitPercent: init.cfg.clientLimit, maxFps: init.cfg.clientMaxFps, onChange: applyQuality });
  }
  if (!env) env = new Environment(scene, renderer, assets);
  if (weatherOverride) env.setWeather(weatherOverride);
  assets.setCatalog(init.katalog);
  if (!city) city = new CityView(scene, assets, { onlyBoxes: params.get('quader') === '1' });
  city.build(init);
  env.setCity(init.world.size);
  if (!agents) agents = new AgentView(scene, assets, init);
  agents.reset(init);
  ui.setInit(init);
  research.updateSummary(init.stats.forschung);
  economy.update(init.stats.wirtschaft);
  situation.update(init.stats.katastrophen, init.stats.kriminalitaet);
  if (init.stats.leben?.ausgestorben) ending.load();
  if (research.open) research.load();
  env.air = init.stats.luft.index;
  serverHod = init.stats.zeit?.tageszeit ?? null;
  rig.setBounds(init.world.size);
  if (first) rig.overview(init.world.size, camera.aspect);
  applyQuality(perf.settings, perf.level);
  ui.loading(null);
}

function onDelta(msg) {
  if (!initData) return;
  sync(msg.sim);
  const now = performance.now();
  let hist = false;
  for (const ev of msg.ev) {
    switch (ev.e) {
      case 'a': agents.upsert(ev); break;
      case 'h': agents.hide(ev.id); break;
      case 'm': agents.emote(ev.id, ev.k, ev.d, now); break;
      case 'bm': agents.buildingEmote(ev.id, ev.k, ev.d, now); break;
      case 'b': city.setBuilding(ev.b, true); break;
      case 'bx': city.removeBuilding(ev.id); break;
      case 'roads': city.setRoads(ev.roads); break;
      case 'line':
        city.setBlocked(ev.plots);
        city.setLines(ev.lines, ev.stations);
        agents.setLines(ev.lines);
        break;
      case 'news': ui.news(ev.text); situation.onNews(); break;
      case 'hist': ui.addHistory(ev, false); hist = true; break;
      case 'forschung': research.onEvent(ev.stand); break;
      case 'ende': ending.load(); break;
      case 'tempo': applyTempo(ev.tempo); break;
      case 'figuren': agents.setAgents(ev.agents); break;
      // Karte gewachsen: Stadt mit der neuen Größe neu laden
      case 'karte': reconnect(); return;
      default: break;
    }
  }
  if (hist) {
    ui.renderHistory();
    economy.onHistory();
    situation.onHistory();
  }
}

// Nummer der Stadt aus /stadt/<nr>/ (ohne Präfix die erste Stadt)
const cityId = Number(location.pathname.match(/^\/stadt\/(\d+)\//)?.[1]) || null;

async function loadCities() {
  try {
    const v = await (await fetch('/api/staedte', { cache: 'no-store' })).json();
    ui.setCities(v.staedte, cityId ?? v.staedte[0]?.id);
    ui.pause({ pausiert: !!v.pausiert, fehler: v.pausiert });
  } catch { /* Umschalter bleibt aus */ }
}

// Stadt beendet (Einrichtung „neu gründen“ oder anderer Spielstand geladen)?
let checking = false;
async function checkCityGone() {
  if (checking) return;
  checking = true;
  try {
    const res = await fetch('api/status', { cache: 'no-store' });
    if (res.status === 404) location.href = '/';
    else if (res.ok && (await res.json()).einrichtung) location.href = '/einrichtung.html';
  } catch { /* Server weg: EventSource verbindet neu */ }
  setTimeout(() => { checking = false; }, 5000);
}

let source = null;
function reconnect() {
  source?.close();
  connect();
}

function connect() {
  const es = new EventSource('events');
  source = es;
  es.addEventListener('init', (e) => { onInit(JSON.parse(e.data)); loadCities(); });
  es.addEventListener('pause', (e) => ui.pause(JSON.parse(e.data)));
  es.addEventListener('d', (e) => onDelta(JSON.parse(e.data)));
  es.addEventListener('s', (e) => {
    const msg = JSON.parse(e.data);
    if (!initData) return;
    sync(msg.sim);
    applyReachedRate(msg.stats.leistung?.rate);
    ui.updateStats(msg.stats);
    research.updateSummary(msg.stats.forschung);
    economy.update(msg.stats.wirtschaft);
    situation.update(msg.stats.katastrophen, msg.stats.kriminalitaet);
    env.air = msg.stats.luft.index;
    serverHod = msg.stats.zeit?.tageszeit ?? null;
  });
  es.addEventListener('w', (e) => {
    const w = JSON.parse(e.data);
    env?.setWeather({ ...w, ...weatherOverride });
    ui.updateWeather(w);
  });
  es.onopen = () => ui.connection(true);
  es.onerror = () => { ui.connection(false); checkCityGone(); };
}

// ------------------------------------------------------------------ Qualität
function applyQuality(settings, level, mode) {
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, settings.pixelRatio));
  env?.setShadows(settings.shadows);
  city?.setShadows(settings.shadows);
  if (env?.precip) env.precipType = '__neu'; // Partikelzahl neu anlegen
  if (mode === 'ausschnitt' && initData && !rig.userMoved) {
    rig.overview(initData.world.size, camera.aspect, 0.55, true);
    ui.news('Leistungsgrenze erreicht: Statt der ganzen Stadt wird ein Ausschnitt gezeigt.');
  }
}

// ------------------------------------------------------------------ Darstellung
let lastFrame = performance.now();
let lastUi = 0;
function frame(now) {
  requestAnimationFrame(frame);
  if (!initData || !perf.shouldRender(now)) return;
  const t0 = performance.now();
  const dt = Math.min(0.1, (now - lastFrame) / 1000);
  lastFrame = now;
  const sim = simNow();
  const follow = rig.follow ? agents.positionOf(rig.follow) : null;
  rig.update(dt, follow);
  const settings = perf.settings;
  const height = canvas.clientHeight;
  const far = rig.distance > settings.farDist;
  agents.update(sim, now, camera, {
    far, dt, height, night: env.night > 0.3, emotes: !far || settings.emotesFar,
    buildingTop: (id) => city.buildingTop(id),
  });
  city.update(dt);
  env.update(sim, now, dt, {
    cycleMs: initData.cfg.cycleMs, center: rig.target, cameraDistance: rig.distance, camera, height,
    lamps: city.lamps, carFronts: agents.carFronts, factoryTops: city.factoryTops, quality: perf.level,
    snowUniform: city.snowUniform, fixedHod: fixedHod ?? serverHod,
  });
  const sp = selectionPosition();
  marker.visible = !!sp;
  if (sp) {
    const pulse = 1 + Math.sin(now / 250) * 0.06;
    marker.position.set(sp.x, 0.05, sp.z);
    marker.scale.setScalar(sp.r * pulse);
  }
  renderer.render(scene, camera);
  perf.record(performance.now() - t0);
  if (now - lastUi > 1000) {
    lastUi = now;
    ui.perf(perf, settings, perf.level);
  }
}

// Für Tests im Headless-Browser
window.__screenOf = (x, z, y = 0.5) => {
  const v = new THREE.Vector3(x, y, z).project(camera);
  const r = canvas.getBoundingClientRect();
  return [Math.round((v.x * 0.5 + 0.5) * r.width + r.left), Math.round((-v.y * 0.5 + 0.5) * r.height + r.top)];
};
window.__someBuilding = (kind) => {
  for (const e of city.buildings.values()) if (e.b.k === kind) return [e.b.id, e.plot.x, e.plot.z];
  return null;
};
window.__debug = () => ({
  cam: camera.position.toArray().map((v) => +v.toFixed(2)), dist: rig.distance, calls: renderer.info.render.calls,
  tris: renderer.info.render.triangles, fps: perf?.fps, level: perf?.level, agents: agents?.agents.size,
  buildings: city?.buildings.size, children: scene.children.length,
});

window.addEventListener('resize', () => {
  renderer.setSize(window.innerWidth, window.innerHeight, false);
  camera.aspect = window.innerWidth / window.innerHeight;
  camera.updateProjectionMatrix();
});

// ------------------------------------------------------------------ Start
const assets = new Assets((done, total) => ui.loading(done, total));
try {
  await assets.load();
  ui.setEmotes(assets);
  ui.loading(1, 1, 'Verbinde mit der Simulation …');
  connect();
  requestAnimationFrame(frame);
} catch (err) {
  console.error(err);
  ui.loading(0, 1, `Fehler beim Laden: ${err.message}`);
}
