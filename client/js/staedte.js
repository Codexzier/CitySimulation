// Städteübersicht als 2D-Seite (Baustein B14): Kopf, Weltkarte, Stadtkacheln im Stil der
// TFT-Anzeige, beendete Städte und eine große Ansicht mit Zeitleiste der Kartenaufnahmen.
// Ein Abruf (/api/welt/anzeige) liefert alle Städte: im Schnelldurchlauf alle 2 s, sonst
// alle 15 s.

const $ = (id) => document.getElementById(id);
const zahl = (n, d = 0) => Number(n ?? 0).toLocaleString('de-DE', { maximumFractionDigits: d });
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({
  '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
}[c]));

// Kachelfarben wie farbe_kachel in tft/src/layout.rs (ein Test prüft, dass sie gleich bleiben)
const FARBEN = {
  S: '#5c626a', // Straße
  B: '#2b3a2d', // freies Grundstück
  P: '#3f8f4a', // Park
  G: '#9a7b55', // Gleis
  H: '#e8c57a', // Bahnhof, Haltestelle
  W: '#e08a5c', // Wohnen
  I: '#9c8fb8', // Industrie
  V: '#5fb0d6', // Versorgung
  O: '#f2d85e', // Öffentlich
  '.': '#1a241c', // Land
};
const LEGENDE = [['W', 'Wohnen'], ['I', 'Industrie'], ['V', 'Versorgung'], ['O', 'Öffentlich'],
  ['P', 'Park'], ['S', 'Straße'], ['G', 'Bahn']];
// Farben der TFT-Anzeige für Hintergrund, Text und Töne
const TFT = {
  grund: '#101418', linie: '#2a3138', text: '#f2f4f6', leise: '#8a96a3',
  gut: '#6cc97a', warnung: '#f0b43c', kritisch: '#f05a4f',
};
const SYSTEME = {
  kapitalismus: 'Kapitalismus', planwirtschaft: 'Planwirtschaft', kommunismus: 'Kommunismus',
  grundeinkommen: 'Grundeinkommen', anarchie: 'Anarchie',
};
const STATUS = { laeuft: 'läuft', pausiert: 'pausiert', fertig: 'fertig', abgebrochen: 'abgebrochen' };
const GRUND = { ausgestorben: 'ausgestorben', erobert: 'erobert' };

const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const RGB = Object.fromEntries(Object.entries(FARBEN).map(([k, v]) => [k, rgb(v)]));

let daten = null;
let gross = null;
const kacheln = new Map(); // nr → { el, raster }
let weltPunkte = []; // Trefferflächen der Weltkarte

function dauer(s) {
  if (s == null) return '–';
  if (s < 90) return `${zahl(s)} s`;
  if (s < 5400) return `${zahl(Math.round(s / 60))} min`;
  if (s < 48 * 3600) return `${zahl(s / 3600, 1)} h`;
  return `${zahl(s / 86400, 1)} Tage`;
}

function melden(text, fehler = false) {
  const m = $('meldung');
  m.textContent = text;
  m.className = text ? `meldung ${fehler ? 'fehler' : 'ok'}` : 'meldung';
}

const ton = (wert, gut, schlecht) => (wert >= gut ? 'gut' : wert >= schlecht ? 'warnung' : 'kritisch');

// ------------------------------------------------------------------ Karte zeichnen
const puffer = document.createElement('canvas');

/** Zeichnet das Raster (eine Zeichenkette je Zeile) als Kacheln, Kante an Kante. */
function zeichneKarte(canvas, raster) {
  const dpr = window.devicePixelRatio || 1;
  const seite = Math.max(1, Math.round(canvas.clientWidth * dpr));
  if (canvas.width !== seite || canvas.height !== seite) {
    canvas.width = seite;
    canvas.height = seite;
  }
  const ctx = canvas.getContext('2d');
  ctx.fillStyle = FARBEN['.'];
  ctx.fillRect(0, 0, seite, seite);
  const n = raster?.length ?? 0;
  if (!n) return;
  // eine Kachel = ein Bildpunkt, danach ohne Glätten hochskaliert
  const img = new ImageData(n, n);
  for (let j = 0; j < n; j++) {
    const zeile = raster[j];
    for (let i = 0; i < n; i++) {
      const c = RGB[zeile[i]] || RGB['.'];
      const o = (j * n + i) * 4;
      img.data[o] = c[0];
      img.data[o + 1] = c[1];
      img.data[o + 2] = c[2];
      img.data[o + 3] = 255;
    }
  }
  puffer.width = n;
  puffer.height = n;
  puffer.getContext('2d').putImageData(img, 0, 0);
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(puffer, 0, 0, seite, seite);
}

// ------------------------------------------------------------------ Kopf
function kopfZeigen(d) {
  const k = d.kopf;
  const feld = (titel, wert) => `<div class="wert"><span class="titel">${titel}</span><strong>${wert}</strong></div>`;
  const s = k.staedte || {};
  const staedte = `${zahl(s.laufend)} laufend · ${zahl(s.ausgestorben)} ausgestorben · ${zahl(s.erobert)} erobert`;
  let html;
  if (d.modus === 'schnelldurchlauf') {
    html = feld('Modus', `Schnelldurchlauf, ${esc(STATUS[k.status] || k.status)}`)
      + feld('Jahr', `${zahl(k.jahr)} von ${zahl(k.zielJahre)}`)
      + feld('Restzeit', k.status === 'laeuft' ? `etwa ${dauer(k.restSekunden)}` : '–')
      + feld('CPU', `${zahl(k.cpuProzent, 1)} % (Grenze ${zahl(k.cpuGrenze)} %)`)
      + feld('Städte', staedte)
      + (k.reisende ? feld('Reisende', zahl(k.reisende)) : '');
    if (k.grund) html += `<div class="sub breitzeile">Ende: ${esc(k.grund)}</div>`;
  } else {
    html = feld('Modus', 'Normalbetrieb')
      + (k.jahr != null ? feld('Jahr', zahl(k.jahr)) : '')
      + feld('Städte', staedte);
  }
  $('kopf').innerHTML = html;
  const aktiv = d.modus === 'schnelldurchlauf' && (k.status === 'laeuft' || k.status === 'pausiert');
  $('laufKnoepfe').hidden = !aktiv;
  $('pause').textContent = k.status === 'pausiert' ? 'Fortsetzen' : 'Pause';
  $('ergebnisLink').hidden = d.modus !== 'schnelldurchlauf';
}

// ------------------------------------------------------------------ Weltkarte
function zeichneWelt(d) {
  const canvas = $('weltkarte');
  const dpr = window.devicePixelRatio || 1;
  const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
  const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  const ctx = canvas.getContext('2d');
  ctx.fillStyle = TFT.grund;
  ctx.fillRect(0, 0, w, h);
  weltPunkte = [];
  const orte = d.orte || [];
  if (!orte.length) {
    ctx.fillStyle = TFT.leise;
    ctx.font = `${13 * dpr}px system-ui, sans-serif`;
    ctx.fillText('Keine Städte', 12 * dpr, 24 * dpr);
    return;
  }
  // Ausschnitt mit Rand, gleicher Maßstab in beiden Richtungen
  const xs = orte.map((o) => o.xKm);
  const ys = orte.map((o) => o.yKm);
  const rand = 25;
  const minX = Math.min(...xs) - rand;
  const maxX = Math.max(...xs) + rand;
  const minY = Math.min(...ys) - rand;
  const maxY = Math.max(...ys) + rand;
  const m = Math.min(w / (maxX - minX), h / (maxY - minY));
  const ox = (w - (maxX - minX) * m) / 2;
  const oy = (h - (maxY - minY) * m) / 2;
  const px = (o) => [ox + (o.xKm - minX) * m, oy + (o.yKm - minY) * m];
  // Gitter alle 20 km über die ganze Fläche
  ctx.strokeStyle = TFT.linie;
  ctx.lineWidth = 1;
  const sichtX = [minX - ox / m, minX + (w - ox) / m];
  const sichtY = [minY - oy / m, minY + (h - oy) / m];
  for (let x = Math.ceil(sichtX[0] / 20) * 20; x <= sichtX[1]; x += 20) {
    const X = ox + (x - minX) * m;
    ctx.beginPath(); ctx.moveTo(X, 0); ctx.lineTo(X, h); ctx.stroke();
  }
  for (let y = Math.ceil(sichtY[0] / 20) * 20; y <= sichtY[1]; y += 20) {
    const Y = oy + (y - minY) * m;
    ctx.beginPath(); ctx.moveTo(0, Y); ctx.lineTo(w, Y); ctx.stroke();
  }
  // Maßstab
  ctx.fillStyle = TFT.leise;
  ctx.font = `${11 * dpr}px system-ui, sans-serif`;
  ctx.fillRect(10 * dpr, h - 12 * dpr, 20 * m, 2 * dpr);
  ctx.fillText('20 km', 10 * dpr, h - 17 * dpr);
  // Verbindungen: Folgestadt dünn zur Herkunft, Handel grau, Krieg rot
  const nachNr = new Map(orte.map((o) => [o.nr, o]));
  for (const v of d.verbindungen || []) {
    const a = nachNr.get(v.von);
    const b = nachNr.get(v.nach);
    if (!a || !b) continue;
    const [x1, y1] = px(a);
    const [x2, y2] = px(b);
    ctx.save();
    if (v.art === 'krieg') { ctx.strokeStyle = TFT.kritisch; ctx.lineWidth = 2.5 * dpr; }
    else if (v.art === 'handel') { ctx.strokeStyle = '#9aa3ad'; ctx.lineWidth = 2 * dpr; }
    else { ctx.strokeStyle = TFT.leise; ctx.lineWidth = 1 * dpr; ctx.setLineDash([4 * dpr, 4 * dpr]); }
    ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.stroke();
    ctx.restore();
  }
  // Städte: lebende als Punkt (Größe nach Einwohnern), beendete als Ring
  ctx.font = `${12 * dpr}px system-ui, sans-serif`;
  ctx.textBaseline = 'middle';
  for (const o of [...orte].sort((a, b) => Number(a.lebt) - Number(b.lebt))) {
    const [x, y] = px(o);
    const r = Math.min(16, Math.max(4, 3 + Math.sqrt(o.einwohner || 0) / 6)) * dpr;
    ctx.beginPath();
    ctx.arc(x, y, r, 0, Math.PI * 2);
    if (o.lebt) {
      ctx.fillStyle = TFT.text;
      ctx.fill();
    } else {
      ctx.strokeStyle = TFT.leise;
      ctx.lineWidth = 1.5 * dpr;
      ctx.stroke();
    }
    weltPunkte.push({ nr: o.nr, x: x / dpr, y: y / dpr, r: Math.max(r / dpr, 10), lebt: o.lebt });
    // beendete Städte ohne Namen, sonst wird die Karte bei langen Läufen unlesbar
    if (!o.lebt) continue;
    ctx.fillStyle = TFT.text;
    const text = `${o.name} · ${zahl(o.einwohner)}`;
    const breite = ctx.measureText(text).width;
    const links = x + r + 5 * dpr + breite > w;
    ctx.fillText(text, links ? x - r - 5 * dpr - breite : x + r + 5 * dpr, y);
  }
}

// ------------------------------------------------------------------ Stadtkacheln
function forschungText(f) {
  if (f.aktiv) return `${f.aktiv} ${zahl(f.prozent)} %`;
  if (f.gesamt > 0 && f.erforscht >= f.gesamt) return 'alles erforscht';
  return `keine Wahl (${f.erforscht}/${f.gesamt})`;
}

function zeilen(s) {
  const lageTon = s.lage.stufe === 'ausbruch' ? 'kritisch' : s.lage.stufe === 'vorwarnung' ? 'warnung' : 'gut';
  const z = [
    ['Einwohner', zahl(s.einwohner), ''],
    ['Zufriedenheit', `${zahl(s.zufriedenheit)} %`, ton(s.zufriedenheit, 60, 40)],
    ['Forschung', forschungText(s.forschung), ''],
    ['Stadtlage', s.lage.text, lageTon],
  ];
  if (s.zusammenhalt != null) z.push(['Zusammenhalt', zahl(s.zusammenhalt), ton(s.zusammenhalt, 60, 40)]);
  else z.push(['Stadtkasse', `${zahl(s.kasse)} Taler`, s.kasse < 0 ? 'kritisch' : '']);
  z.push(['Lage nach außen', s.krieg ? 'Krieg' : 'Frieden', s.krieg ? 'kritisch' : 'gut']);
  return z;
}

function werteHtml(s, d) {
  const ort = (d.orte || []).find((o) => o.nr === s.id);
  const seit = d.modus === 'schnelldurchlauf' && ort ? ` · seit Jahr ${zahl(ort.gruendungJahr)}` : '';
  const herkunft = s.herkunft != null ? (d.orte || []).find((o) => o.nr === s.herkunft) : null;
  return `<div class="name">${esc(s.stadt)}</div>
    <div class="unter">${esc(SYSTEME[s.system] || s.wirtschaft)}${seit}${herkunft ? ` · aus ${esc(herkunft.name)}` : ''}</div>
    <dl>${zeilen(s).map(([t, w, k]) => `<div class="zeile"><dt>${t}</dt><dd class="${k ? `ton-${k}` : ''}">${esc(w)}</dd></div>`).join('')}</dl>`;
}

function kachelnZeigen(d) {
  const box = $('kacheln');
  const da = new Set();
  for (const s of d.staedte) {
    da.add(s.id);
    let k = kacheln.get(s.id);
    if (!k) {
      const el = document.createElement('article');
      el.className = 'kachel';
      el.tabIndex = 0;
      el.setAttribute('role', 'button');
      el.innerHTML = '<div class="werte"></div><canvas class="minikarte" role="img"></canvas>';
      el.addEventListener('click', () => oeffnen(s.id, el));
      el.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); oeffnen(s.id, el); }
      });
      box.appendChild(el);
      k = { el, raster: '' };
      kacheln.set(s.id, k);
    }
    k.el.setAttribute('aria-label', `${s.stadt} groß ansehen`);
    k.el.querySelector('canvas').setAttribute('aria-label', `Karte von ${s.stadt}`);
    k.el.querySelector('.werte').innerHTML = werteHtml(s, d);
    const roh = s.karte.raster.join('\n');
    if (roh !== k.raster) {
      k.raster = roh;
      zeichneKarte(k.el.querySelector('canvas'), s.karte.raster);
    }
  }
  for (const [nr, k] of kacheln) {
    if (!da.has(nr)) {
      k.el.remove();
      kacheln.delete(nr);
    }
  }
  $('keineStadt').hidden = d.staedte.length > 0;
}

function beendetZeigen(d) {
  // die zuletzt beendeten zuerst
  const liste = [...(d.beendet || [])].sort((a, b) => (b.bis ?? 0) - (a.bis ?? 0));
  $('beendetBereich').hidden = liste.length === 0;
  $('beendet').innerHTML = liste.map((b) => {
    const jahre = b.von != null ? `${zahl(b.von)}–${zahl(b.bis)}` : `bis ${zahl(b.bis)}`;
    const schnell = d.modus === 'schnelldurchlauf';
    const verlauf = schnell ? `<button class="klein" data-verlauf="${b.nr}">Verlauf ansehen</button> ` : '';
    return `<tr><td>${esc(b.name)}</td><td class="zahl">${jahre}</td><td>${esc(GRUND[b.grund] || b.grund)}</td>
      <td>${verlauf}<a href="${esc(b.link)}">${schnell ? 'Endauswertung' : 'Endauswertung in 3D'}</a></td></tr>`;
  }).join('');
}

function render() {
  if (!daten) return;
  kopfZeigen(daten);
  zeichneWelt(daten);
  kachelnZeigen(daten);
  beendetZeigen(daten);
  if (gross) grossAktualisieren();
}

// ------------------------------------------------------------------ Große Ansicht
function stadtJetzt(nr) {
  return daten?.staedte.find((s) => s.id === nr) || null;
}

async function json(pfad) {
  const res = await fetch(pfad, { cache: 'no-store' });
  if (!res.ok) throw new Error(String(res.status));
  return res.json();
}

async function oeffnen(nr, von) {
  const ort = (daten?.orte || []).find((o) => o.nr === nr);
  const jetzt = stadtJetzt(nr);
  gross = { nr, von, verlauf: null, aufnahmen: [], index: 0, folgen: true, timer: null, geladen: 0 };
  $('grossName').textContent = jetzt?.stadt || ort?.name || `Stadt ${nr}`;
  $('gross3d').hidden = !jetzt;
  $('gross3d').href = `/stadt/${nr}/`;
  $('grossWerte').innerHTML = '';
  $('gross').hidden = false;
  document.body.classList.add('offen');
  $('grossZu').focus();
  grossAktualisieren();
  if (daten?.modus === 'schnelldurchlauf') await verlaufLaden(nr);
}

/** Holt Jahreswerte und neue Aufnahmen (in Stücken zu 100). */
async function verlaufLaden(nr) {
  if (!gross || gross.nr !== nr || gross.laedt) return;
  gross.laedt = true;
  try {
    gross.verlauf = await json(`/api/welt/staedte/${nr}/verlauf`);
    let ab = gross.aufnahmen.length ? gross.aufnahmen[gross.aufnahmen.length - 1].jahr + 1 : 0;
    while (ab != null && gross && gross.nr === nr) {
      const teil = await json(`/api/welt/staedte/${nr}/aufnahmen?ab=${ab}`);
      if (!gross || gross.nr !== nr) return;
      gross.aufnahmen.push(...teil.aufnahmen);
      ab = teil.weiter;
      grossAktualisieren();
    }
    if (gross) gross.geladen = Date.now();
  } catch {
    if (gross) $('grossHinweis').textContent = 'Verlauf nicht erreichbar.';
  } finally {
    if (gross) gross.laedt = false;
  }
  grossAktualisieren();
}

function schliessen() {
  if (!gross) return;
  clearInterval(gross.timer);
  const von = gross.von;
  gross = null;
  $('gross').hidden = true;
  document.body.classList.remove('offen');
  if (von?.isConnected) von.focus();
}

/** Stellungen des Reglers: alle Aufnahmen, dazu „jetzt“, solange die Stadt lebt. */
function stellungen() {
  const jetzt = stadtJetzt(gross.nr);
  return gross.aufnahmen.length + (jetzt ? 1 : 0);
}

function grossAktualisieren() {
  if (!gross) return;
  const jetzt = stadtJetzt(gross.nr);
  const n = stellungen();
  const regler = $('regler');
  regler.max = String(Math.max(0, n - 1));
  if (gross.folgen) gross.index = Math.max(0, n - 1);
  gross.index = Math.min(gross.index, Math.max(0, n - 1));
  regler.value = String(gross.index);
  const schnell = daten?.modus === 'schnelldurchlauf';
  $('zeitleiste').hidden = !schnell || n < 2;
  const a = gross.aufnahmen[gross.index];
  let jahrText = '';
  if (a) {
    zeichneKarte($('grossKarte'), a.raster);
    jahrText = gross.index === 0
      ? `Gründung (Jahr ${zahl(a.jahr)}) · ${zahl(a.einwohner)} Einwohner`
      : `Jahr ${zahl(a.jahr)} · ${zahl(a.einwohner)} Einwohner`;
  } else if (jetzt) {
    zeichneKarte($('grossKarte'), jetzt.karte.raster);
    jahrText = `jetzt · ${zahl(jetzt.einwohner)} Einwohner`;
  } else {
    zeichneKarte($('grossKarte'), []);
  }
  $('reglerJahr').textContent = jahrText;
  let hinweis = '';
  if (!schnell) hinweis = 'Verlauf und Zeitleiste gibt es im Schnelldurchlauf; hier die Karte von jetzt.';
  else if (gross.laedt && !gross.aufnahmen.length) hinweis = 'Aufnahmen werden geladen …';
  else if (gross.verlauf) {
    const n = gross.aufnahmen.length;
    hinweis = `Kartenaufnahme alle ${gross.verlauf.aufnahmeJahre} Jahre · ${zahl(n)} ${n === 1 ? 'Aufnahme' : 'Aufnahmen'}`;
  }
  $('grossHinweis').textContent = hinweis;
  $('grossWerte').innerHTML = jetzt ? werteHtml(jetzt, daten) : endeText();
  zeichneVerlauf(a ? a.jahr : null);
}

function endeText() {
  const e = gross.verlauf?.ende;
  if (!e) return '';
  return `<p class="sub">${e.grund === 'lebt' ? 'lebte bis zum Ende des Laufs' : `${esc(GRUND[e.grund] || e.grund)} im Jahr ${zahl(e.jahr)}`}</p>`;
}

/** Einwohner (linke Skala) und Zufriedenheit (0–100) über alle Jahre. */
function zeichneVerlauf(markeJahr) {
  const canvas = $('verlauf');
  const dpr = window.devicePixelRatio || 1;
  const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
  const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  const ctx = canvas.getContext('2d');
  ctx.fillStyle = TFT.grund;
  ctx.fillRect(0, 0, w, h);
  const jahre = gross?.verlauf?.jahre || [];
  ctx.font = `${11 * dpr}px system-ui, sans-serif`;
  ctx.fillStyle = TFT.leise;
  if (jahre.length < 2) {
    ctx.fillText(daten?.modus === 'schnelldurchlauf' ? 'Noch kein ganzes Jahr gerechnet' : 'Nur im Schnelldurchlauf', 10 * dpr, 20 * dpr);
    return;
  }
  const l = 44 * dpr;
  const r = 10 * dpr;
  const o = 12 * dpr;
  const u = 22 * dpr;
  const j0 = jahre[0].jahr;
  const j1 = jahre[jahre.length - 1].jahr;
  const maxEw = Math.max(1, ...jahre.map((j) => j.einwohner));
  const x = (j) => l + ((j - j0) / Math.max(1, j1 - j0)) * (w - l - r);
  const yEw = (v) => h - u - (v / maxEw) * (h - u - o);
  const yZ = (v) => h - u - (v / 100) * (h - u - o);
  ctx.strokeStyle = TFT.linie;
  ctx.lineWidth = 1;
  ctx.beginPath(); ctx.moveTo(l, o); ctx.lineTo(l, h - u); ctx.lineTo(w - r, h - u); ctx.stroke();
  ctx.fillText(zahl(maxEw), 4 * dpr, o + 4 * dpr);
  ctx.fillText('0', 4 * dpr, h - u);
  ctx.fillText(`Jahr ${zahl(j0)}`, l, h - 6 * dpr);
  const ende = `Jahr ${zahl(j1)}`;
  ctx.fillText(ende, w - r - ctx.measureText(ende).width, h - 6 * dpr);
  const schritt = Math.max(1, Math.floor(jahre.length / (w - l - r)));
  const linie = (y, farbe) => {
    ctx.strokeStyle = farbe;
    ctx.lineWidth = 1.5 * dpr;
    ctx.beginPath();
    for (let i = 0; i < jahre.length; i += schritt) {
      const p = jahre[i];
      if (i === 0) ctx.moveTo(x(p.jahr), y(p));
      else ctx.lineTo(x(p.jahr), y(p));
    }
    ctx.stroke();
  };
  linie((p) => yZ(p.zufriedenheit), TFT.gut);
  linie((p) => yEw(p.einwohner), FARBEN.W);
  if (markeJahr != null) {
    ctx.strokeStyle = TFT.text;
    ctx.lineWidth = 1 * dpr;
    ctx.setLineDash([3 * dpr, 3 * dpr]);
    const X = x(Math.min(Math.max(markeJahr, j0), j1));
    ctx.beginPath(); ctx.moveTo(X, o); ctx.lineTo(X, h - u); ctx.stroke();
    ctx.setLineDash([]);
  }
}

function abspielen() {
  if (!gross) return;
  if (gross.timer) {
    clearInterval(gross.timer);
    gross.timer = null;
    $('abspielen').textContent = '▶';
    return;
  }
  const n = stellungen();
  if (gross.index >= n - 1) gross.index = 0;
  gross.folgen = false;
  $('abspielen').textContent = '❚❚';
  gross.timer = setInterval(() => {
    if (!gross) return;
    const max = stellungen() - 1;
    if (gross.index >= max) {
      clearInterval(gross.timer);
      gross.timer = null;
      gross.folgen = true;
      $('abspielen').textContent = '▶';
      return;
    }
    gross.index += 1;
    grossAktualisieren();
  }, 150);
  grossAktualisieren();
}

// ------------------------------------------------------------------ Steuerung des Laufs
async function senden(pfad, daten = {}) {
  const body = { ...daten };
  const kw = $('kennwort').value || sessionStorage.getItem('kennwort');
  if (kw) body.kennwort = kw;
  try {
    const res = await fetch(pfad, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
    const v = await res.json().catch(() => ({}));
    if (res.status === 403) {
      $('kennwortZeile').hidden = false;
      $('kennwort').focus();
      melden('Bitte das Kennwort der Einrichtung eingeben und noch einmal drücken.', true);
      return false;
    }
    if (!res.ok || v.ok === false) {
      melden(v.fehler || `Fehler ${res.status}`, true);
      return false;
    }
    melden('');
    return true;
  } catch {
    melden('Server nicht erreichbar.', true);
    return false;
  }
}

$('pause').addEventListener('click', async () => {
  const an = daten?.kopf?.status !== 'pausiert';
  if (await senden('/api/einrichtung/schnelldurchlauf/pause', { pause: an })) holen(false);
});
$('abbrechen').addEventListener('click', async () => {
  if (!confirm('Schnelldurchlauf abbrechen? Der Bericht entsteht bis zum erreichten Jahr.')) return;
  melden('Lauf wird abgebrochen …');
  if (await senden('/api/einrichtung/schnelldurchlauf/abbrechen')) {
    melden('Abgebrochen, der Bericht ist geschrieben.');
    holen(false);
  }
});
$('kennwort').addEventListener('change', () => sessionStorage.setItem('kennwort', $('kennwort').value));
$('kennwort').value = sessionStorage.getItem('kennwort') || '';

$('grossZu').addEventListener('click', schliessen);
$('gross').addEventListener('click', (e) => { if (e.target === $('gross')) schliessen(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') schliessen(); });
$('regler').addEventListener('input', () => {
  if (!gross) return;
  gross.index = Number($('regler').value);
  gross.folgen = gross.index >= stellungen() - 1;
  grossAktualisieren();
});
$('abspielen').addEventListener('click', abspielen);
$('weltkarte').addEventListener('click', (e) => {
  const b = $('weltkarte').getBoundingClientRect();
  const x = e.clientX - b.left;
  const y = e.clientY - b.top;
  const nah = weltPunkte.filter((q) => Math.hypot(q.x - x, q.y - y) <= q.r);
  const p = nah.find((q) => q.lebt) || nah[0];
  if (p) oeffnen(p.nr, $('weltkarte'));
});

$('beendet').addEventListener('click', (e) => {
  const knopf = e.target.closest('button[data-verlauf]');
  if (knopf) oeffnen(Number(knopf.dataset.verlauf), knopf);
});

$('kartenlegende').innerHTML = LEGENDE
  .map(([c, name]) => `<span><i class="farbe" style="background:${FARBEN[c]}"></i>${name}</span>`).join('');

let zeitgeber = null;
async function holen(weiter = true) {
  try {
    daten = await json('/api/welt/anzeige');
    render();
    if ($('meldung').classList.contains('fehler') && $('meldung').textContent.startsWith('Server')) melden('');
    // offene große Ansicht: Verlauf alle 15 s nachladen
    if (gross && daten.modus === 'schnelldurchlauf' && Date.now() - gross.geladen > 15000) verlaufLaden(gross.nr);
  } catch {
    melden('Server nicht erreichbar, neuer Versuch …', true);
  }
  if (weiter) {
    clearTimeout(zeitgeber);
    zeitgeber = setTimeout(holen, (daten?.abrufSekunden ?? 15) * 1000);
  }
}

let groesse = 0;
window.addEventListener('resize', () => {
  clearTimeout(groesse);
  groesse = setTimeout(() => {
    for (const k of kacheln.values()) k.raster = '';
    render();
  }, 150);
});

holen();
