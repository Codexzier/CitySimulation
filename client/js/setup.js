// Einrichtungsseite: Leistung, Speichern, Gründen der Städte, Spielstände, TFT-Anzeige,
// Folgestadt und die Reiter zur lesenden API.

const $ = (id) => document.getElementById(id);
const zahl = (n) => Number(n).toLocaleString('de-DE');
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({
  '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
}[c]));

let view = null;
let promptVorlage = '';
let apiGeladen = false;
let tftGeaendert = false;

// ------------------------------------------------------------------ Server
async function laden() {
  const res = await fetch('/api/einrichtung', { cache: 'no-store' });
  view = await res.json();
  render();
}

function melden(text, fehler = false) {
  const m = $('meldung');
  m.textContent = text;
  m.className = `meldung ${fehler ? 'fehler' : 'ok'}`;
}

async function senden(pfad, daten = {}, erfolg = '') {
  const knopf = document.activeElement instanceof HTMLButtonElement ? document.activeElement : null;
  if (knopf) knopf.disabled = true;
  try {
    const body = { ...daten };
    const kw = $('kennwort').value;
    if (kw) body.kennwort = kw;
    const res = await fetch(pfad, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
    const v = await res.json();
    if (!res.ok || v.ok === false) {
      melden(v.fehler || `Fehler ${res.status}`, true);
      if (res.status !== 403) await laden();
      return false;
    }
    view = v;
    render();
    if (erfolg) melden(erfolg);
    return true;
  } catch {
    melden('Der Server ist nicht erreichbar.', true);
    return false;
  } finally {
    if (knopf) knopf.disabled = false;
  }
}

// ------------------------------------------------------------------ Anzeige
function einwohnerFuer(ram) {
  return Math.max(0, Math.floor((ram - view.grundMb) * 1024 / view.kbJeEinwohner));
}

function leistungAnzeigen() {
  const cpu = Number($('cpu').value);
  const kerne = view.cpuKerne;
  $('cpuWert').textContent = `${cpu} %`;
  const n = Math.max(1, view.staedte.length || Number($('startStaedte').value));
  $('cpuSub').textContent = `${zahl((cpu / 100 * kerne).toFixed(1))} von ${kerne} Kernen`
    + (n > 1 ? `, je Stadt ${zahl(Math.round(cpu / n))} %` : '')
    + '. Die Simulation drosselt sich selbst, sobald sie die Grenze erreicht.';
  const ram = Number($('ram').value);
  $('ramWert').textContent = `${zahl(ram)} MB`;
  const ew = einwohnerFuer(ram);
  // immer auf mindestens 8 Städte geteilt (bei Obergrenze 9 durch 9)
  const teiler = Math.max(8, Number($('maxStaedte').value) || 1);
  const jeStadt = Math.min(100000, Math.floor(ew / teiler));
  $('ramSub').textContent = `Reicht für etwa ${zahl(ew)} Einwohner, je Stadt ${zahl(jeStadt)}`
    + ` (geteilt durch ${teiler} Städte)`
    + `. Bereich ${zahl(view.ram.minMb)}–${zahl(view.ram.maxMb)} MB (freier Speicher beim Start abzüglich 100 MB Reserve).`;
  for (const inp of document.querySelectorAll('.vorlage input[data-f="einwohner"]')) {
    inp.max = Math.min(2000, jeStadt);
  }
}

function vorlagenAnzeigen() {
  const e = view.einstellungen;
  const n = Number($('startStaedte').value);
  const wahl = view.wirtschaften
    .map((w) => `<option value="${w.key}">${esc(w.name)}</option>`).join('');
  const forschung = view.forschungswahlen
    .map((w) => `<option value="${w.key}">${esc(w.name)}</option>`).join('');
  $('vorlagen').innerHTML = e.vorlagen.slice(0, n).map((v, i) => `
    <div class="vorlage" data-i="${i}">
      <h3>Stadt ${i + 1}</h3>
      <div class="feld"><label for="v${i}name">Name</label>
        <input type="text" id="v${i}name" data-f="name" maxlength="40" value="${esc(v.name)}"></div>
      <div class="feld"><label for="v${i}wirtschaft">Wirtschaftsart</label>
        <select id="v${i}wirtschaft" data-f="wirtschaft">${wahl}</select></div>
      <div class="feld"><label for="v${i}forschungswahl">Forschung wählt</label>
        <select id="v${i}forschungswahl" data-f="forschungswahl">${forschung}</select>
        <div class="sub">Ohne Stadtrat (unter 20 Einwohnern) stimmen immer die Einwohner ab.</div></div>
      <div class="zwei">
        <div class="feld"><label for="v${i}einwohner">Starteinwohner</label>
          <input type="number" id="v${i}einwohner" data-f="einwohner" min="50" step="10" value="${v.einwohner}"></div>
        <div class="feld"><label for="v${i}bloecke">Kartengröße (Blöcke)</label>
          <input type="number" id="v${i}bloecke" data-f="bloecke" min="6" max="16" value="${v.bloecke}"></div>
        <div class="feld"><label for="v${i}steuer">Startsteuer %</label>
          <input type="number" id="v${i}steuer" data-f="steuer" min="0" max="60" step="5" value="${v.steuer}"></div>
      </div>
    </div>`).join('');
  e.vorlagen.slice(0, n).forEach((v, i) => {
    $(`v${i}wirtschaft`).value = v.wirtschaft;
    $(`v${i}forschungswahl`).value = v.forschungswahl || 'buergermeister';
  });
  leistungAnzeigen();
}

function vorlagenLesen() {
  const alle = view.einstellungen.vorlagen.map((v) => ({ ...v }));
  for (const karte of document.querySelectorAll('.vorlage')) {
    const v = alle[Number(karte.dataset.i)];
    for (const inp of karte.querySelectorAll('[data-f]')) {
      const f = inp.dataset.f;
      v[f] = inp.type === 'number' ? Number(inp.value) : inp.value;
    }
  }
  return alle;
}

function datum(ms) {
  return new Date(ms).toLocaleString('de-DE', { dateStyle: 'medium', timeStyle: 'short' });
}

function render() {
  const e = view.einstellungen;
  const laufen = view.staedte.length > 0;

  $('pause').hidden = !view.speicher.pausiert;
  $('pauseText').textContent = view.speicher.pausiert || '';
  $('kennwortZeile').hidden = !view.kennwortNoetig;
  $('kennwortHinweis').hidden = view.kennwortGesetzt || !view.gegruendet;

  $('stadtLinks').innerHTML = view.staedte
    .map((s) => `<a href="/stadt/${s.id}/">${esc(s.name)} ansehen</a>`).join('');

  $('cpu').value = e.cpuProzent;
  $('ram').min = view.ram.minMb;
  $('ram').max = view.ram.maxMb;
  $('ram').value = e.ramMb;
  $('speicher').value = e.speicherMinuten;
  $('maxStaedte').value = e.maxStaedte;
  $('maxStaedte').min = view.gegruendet ? e.maxStaedte : 1;
  $('maxStaedteSub').textContent = view.gegruendet
    ? 'kann nur steigen; Folgestädte entstehen durch Auswanderung'
    : 'Startstädte plus Folgestädte durch Auswanderung';
  $('folgeAuto').checked = !!e.folgestaedteAutomatisch;
  $('einstellungenAktionen').hidden = !laufen && !view.gegruendet;

  $('gruendung').hidden = laufen;
  if (!laufen) {
    $('startStaedte').value = e.startStaedte;
    vorlagenAnzeigen();
  }
  $('laufend').hidden = !laufen;
  $('staedteListe').innerHTML = view.staedte.map((s) => `
    <tr>
      <td>${esc(s.name)}${s.status !== 'läuft' ? ` <span class="sub">(${esc(s.status)})</span>` : ''}</td>
      <td class="zahl">${zahl(s.tag)}</td>
      <td class="zahl">${zahl(s.einwohner)}</td>
      <td>${esc(s.wirtschaftName)}</td>
      <td class="zahl">${zahl(s.reisende)}</td>
      <td><a href="/stadt/${s.id}/">ansehen</a></td>
    </tr>`).join('');
  folgestadtAnzeigen();

  const letzte = view.speicher.letzte;
  const takt = e.speicherMinuten === 1 ? 'jede Minute' : `alle ${zahl(e.speicherMinuten)} Minuten`;
  $('staendeSub').textContent = `Gespeichert wird ${takt} und beim Stoppen; die letzten 10 Stände bleiben.`
    + (letzte ? ` Zuletzt: ${datum(letzte.zeit)}.` : '');
  $('jetztSpeichern').disabled = !laufen || !!view.speicher.pausiert;
  $('neuBeginnen').disabled = !laufen;
  $('staende').innerHTML = view.spielstaende.length
    ? view.spielstaende.map((s) => `
      <tr>
        <td>${datum(s.zeit)}</td>
        <td>${s.staedte.map((c) => `${esc(c.name)}: Tag ${zahl(c.tag)}, ${zahl(c.einwohner)} Einwohner`).join('<br>') || '–'}</td>
        <td class="zahl">${zahl(Math.max(1, Math.round(s.bytes / 1024)))} KB</td>
        <td><button class="klein" data-laden="${esc(s.datei)}">Laden</button></td>
      </tr>`).join('')
    : '<tr><td colspan="4" class="sub">Noch kein Spielstand.</td></tr>';

  if (!tftGeaendert) tftAnzeigen(e.tft);
  tftSperren();

  if (document.activeElement !== $('engine')) $('engine').value = e.engine;
  if (document.activeElement !== $('massstab')) $('massstab').value = e.massstabM;
  promptAnzeigen();
  leistungAnzeigen();
}

// TFT-Anzeige am Pi: Standby oder Bildschirmschoner nach der Wartezeit
function tftAnzeigen(t) {
  $('tftRuhe').checked = t.ruheAktiv;
  for (const r of document.querySelectorAll('input[name="tftArt"]')) r.checked = r.value === t.ruheArt;
  $('tftMinuten').value = t.ruheMinuten;
}

function tftSperren() {
  const an = $('tftRuhe').checked;
  $('tftWahl').disabled = !an;
  $('tftMinuten').disabled = !an;
  $('tftMinuten').closest('.feld').classList.toggle('aus', !an);
}

function tftLesen() {
  const art = document.querySelector('input[name="tftArt"]:checked');
  const min = Math.round(Number($('tftMinuten').value));
  return {
    ruheAktiv: $('tftRuhe').checked,
    ruheArt: art ? art.value : 'standby',
    ruheMinuten: Math.min(1440, Math.max(1, Number.isFinite(min) ? min : 120)),
  };
}

function folgestadtAnzeigen() {
  const f = view.folgestadt;
  const box = $('folgestadt');
  if (!f) { box.innerHTML = ''; return; }
  const v = f.vorschlag;
  const wahl = view.wirtschaften
    .map((w) => `<option value="${w.key}"${w.key === v?.wirtschaft ? ' selected' : ''}>${esc(w.name)}</option>`).join('');
  const auto = view.einstellungen.folgestaedteAutomatisch;
  if (!f.bereit || auto) {
    box.innerHTML = `<div class="folge"><strong>Folgestadt:</strong> ${zahl(f.reisende)} von ${zahl(f.noetig)} Reisenden warten.
      ${auto ? '<div class="sub">Sie wird automatisch gegründet, sobald genug Reisende warten und ein Platz frei ist.</div>' : ''}
      ${f.grund ? `<div class="sub">${esc(f.grund)}</div>` : ''}</div>`;
    return;
  }
  box.innerHTML = `<div class="folge bereit">
    <h3>Folgestadt bereit: ${zahl(f.reisende)} Reisende warten</h3>
    <div class="sub">Herkunft: ${f.herkunft.map((h) => `${esc(h.name)} (${zahl(h.reisende)})`).join(', ')}.
      Übernommen werden ${zahl(v.forschungVoll)} Freischaltungen voll und ${zahl(v.forschungHalb)} zur Hälfte;
      Politik: ${esc(v.richtung)}.</div>
    <div class="zwei">
      <div class="feld"><label for="fName">Name</label><input type="text" id="fName" maxlength="40" value="${esc(v.name)}"></div>
      <div class="feld"><label for="fWirtschaft">Wirtschaftsart</label><select id="fWirtschaft">${wahl}</select></div>
      <div class="feld"><label for="fBloecke">Kartengröße (Blöcke)</label><input type="number" id="fBloecke" min="6" max="16" value="${v.bloecke}"></div>
      <div class="feld"><label for="fSteuer">Startsteuer %</label><input type="number" id="fSteuer" min="0" max="60" step="5" value="${v.steuer}"></div>
    </div>
    <div class="aktionen"><button id="folgeGruenden" class="haupt">Folgestadt gründen</button></div>
  </div>`;
  $('folgeGruenden').onclick = () => senden('/api/einrichtung/folgestadt', {
    name: $('fName').value,
    wirtschaft: $('fWirtschaft').value,
    bloecke: Number($('fBloecke').value),
    steuer: Number($('fSteuer').value),
    forschungswahl: v.forschungswahl,
  }, 'Folgestadt gegründet.');
}

// ------------------------------------------------------------------ API-Reiter
function promptAnzeigen() {
  if (!promptVorlage || !view) return;
  const e = view.einstellungen;
  const werte = {
    ENGINE: e.engine || 'Engine von VR-Openworld',
    API_URL: location.origin,
    API_SCHLUESSEL: view.apiSchluessel ? 'Wert von API_SCHLUESSEL aus docker-compose.yml' : '(kein Schlüssel nötig)',
    MASSSTAB_M: zahl(e.massstabM),
  };
  $('prompt').textContent = promptVorlage.replace(/\{\{(\w+)\}\}/g, (m, k) => werte[k] ?? m);
}

async function apiLaden() {
  if (apiGeladen) return;
  try {
    const res = await fetch('/api/v1/beschreibung');
    const doc = await res.json();
    apiGeladen = true;
    $('apiSub').textContent = `${doc.info.description} Version ${doc.info.version}.`
      + (view.apiSchluessel ? ' Ein API-Schlüssel ist gesetzt: Kopfzeile X-Api-Schluessel oder ?schluessel=… (für den Datenstrom).' : ' Ohne Schlüssel lesbar; CORS ist offen.');
    $('apiListe').innerHTML = Object.entries(doc.paths).map(([pfad, ops]) => {
      const op = ops.get;
      const params = (op.parameters || []).map((p) => `<li><code>${esc(p.name)}</code> (${esc(p.in)}) – ${esc(p.description || '')}</li>`).join('');
      const felder = op['x-felder'] ? `<li>${esc(op['x-felder'])}</li>` : '';
      return `<div class="endpunkt"><span class="methode">GET</span><span class="pfad">/api/v1${pfad === "/" ? "" : esc(pfad)}</span>
        <div>${esc(op.summary)}</div>
        ${op.description ? `<div class="sub">${esc(op.description)}</div>` : ''}
        ${params || felder ? `<ul>${params}${felder}</ul>` : ''}</div>`;
    }).join('');
  } catch {
    $('apiSub').textContent = 'Die API-Beschreibung ließ sich nicht laden.';
  }
}

function reiter(name) {
  for (const r of document.querySelectorAll('.reiter')) {
    const an = r.dataset.tab === name;
    r.setAttribute('aria-selected', String(an));
    $(`tab-${r.dataset.tab}`).hidden = !an;
  }
  if (name === 'api') apiLaden();
}

// ------------------------------------------------------------------ Ereignisse
for (const r of document.querySelectorAll('.reiter')) r.addEventListener('click', () => reiter(r.dataset.tab));
$('cpu').addEventListener('input', leistungAnzeigen);
$('ram').addEventListener('input', leistungAnzeigen);
$('maxStaedte').addEventListener('input', leistungAnzeigen);
$('startStaedte').addEventListener('change', () => {
  view.einstellungen.vorlagen = vorlagenLesen();
  vorlagenAnzeigen();
});
$('kennwort').addEventListener('change', () => sessionStorage.setItem('kennwort', $('kennwort').value));
$('kennwort').value = sessionStorage.getItem('kennwort') || '';

function leistung() {
  return {
    cpuProzent: Number($('cpu').value),
    ramMb: Number($('ram').value),
    speicherMinuten: Number($('speicher').value),
    maxStaedte: Number($('maxStaedte').value),
    folgestaedteAutomatisch: $('folgeAuto').checked,
  };
}

$('uebernehmen').addEventListener('click', () => senden('/api/einrichtung/einstellungen', leistung(), 'Einstellungen übernommen.'));
$('gruenden').addEventListener('click', async () => {
  melden('Städte werden gegründet …');
  const ok = await senden('/api/einrichtung/gruenden', {
    ...leistung(),
    startStaedte: Number($('startStaedte').value),
    vorlagen: vorlagenLesen(),
  }, 'Städte gegründet.');
  if (ok && view.staedte.length) location.href = `/stadt/${view.staedte[0].id}/`;
});
for (const id of ['tftRuhe', 'tftMinuten', 'tftWahl']) {
  $(id).addEventListener('input', () => { tftGeaendert = true; tftSperren(); });
}
$('tftUebernehmen').addEventListener('click', async () => {
  const tft = tftLesen();
  const text = !tft.ruheAktiv
    ? 'TFT-Einstellungen übernommen: Die Anzeige bleibt immer an.'
    : `TFT-Einstellungen übernommen: ${tft.ruheArt === 'standby' ? 'Standby' : 'Bildschirmschoner'} nach ${zahl(tft.ruheMinuten)} ${tft.ruheMinuten === 1 ? 'Minute' : 'Minuten'}.`;
  if (await senden('/api/einrichtung/einstellungen', { tft }, text)) {
    tftGeaendert = false;
    render();
  }
});
$('fortsetzen').addEventListener('click', () => senden('/api/einrichtung/fortsetzen', {}, 'Gespeichert, die Städte laufen weiter.'));
$('jetztSpeichern').addEventListener('click', () => senden('/api/einrichtung/speichern', {}, 'Gespeichert.'));
$('neuBeginnen').addEventListener('click', () => {
  if (!confirm('Alle Städte beenden? Der aktuelle Stand wird vorher gespeichert und lässt sich unten wieder laden.')) return;
  senden('/api/einrichtung/neu', {}, 'Alle Städte beendet. Du kannst neu gründen.');
});
$('staende').addEventListener('click', (ev) => {
  const datei = ev.target?.dataset?.laden;
  if (!datei) return;
  if (!confirm('Diesen Stand laden? Der aktuelle Stand wird vorher gespeichert.')) return;
  senden('/api/einrichtung/laden', { datei }, 'Spielstand geladen.');
});
$('promptSpeichern').addEventListener('click', () => senden('/api/einrichtung/einstellungen', {
  engine: $('engine').value,
  massstabM: Number($('massstab').value),
}, 'Angaben gespeichert.'));
$('engine').addEventListener('input', () => {
  if (!view) return;
  view.einstellungen.engine = $('engine').value;
  promptAnzeigen();
});
$('massstab').addEventListener('input', () => {
  if (!view) return;
  view.einstellungen.massstabM = Number($('massstab').value) || 8;
  promptAnzeigen();
});
$('kopieren').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText($('prompt').textContent);
    melden('Prompt kopiert.');
  } catch {
    const r = document.createRange();
    r.selectNodeContents($('prompt'));
    const sel = getSelection();
    sel.removeAllRanges();
    sel.addRange(r);
    melden('Kopieren nicht erlaubt (nur über https oder localhost) – der Text ist markiert, bitte mit Strg+C kopieren.', true);
  }
});

fetch('/einrichtung/api-prompt.txt').then((r) => r.text()).then((t) => { promptVorlage = t; promptAnzeigen(); });
laden().catch(() => melden('Der Server ist nicht erreichbar.', true));
// Einwohner, Tage und Reisende aktuell halten
setInterval(() => {
  if (document.hidden || document.activeElement?.closest?.('.vorlage, .folge, .feld')) return;
  laden().catch(() => {});
}, 15000);
