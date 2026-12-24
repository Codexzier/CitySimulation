// Ergebnis des Schnelldurchlaufs: Lauf, Rangliste, Städte und Zeitleiste
// (dieselben Daten wie bericht.json im Ordner data/ergebnisse/lauf-<Datum>/).

const $ = (id) => document.getElementById(id);
const zahl = (n, d = 0) => Number(n ?? 0).toLocaleString('de-DE', { maximumFractionDigits: d });
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({
  '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
}[c]));
const SYSTEME = {
  kapitalismus: 'Kapitalismus', planwirtschaft: 'Planwirtschaft', kommunismus: 'Kommunismus',
  grundeinkommen: 'Grundeinkommen', anarchie: 'Anarchie',
};
const STATUS = { laeuft: 'läuft noch', pausiert: 'pausiert', fertig: 'fertig', abgebrochen: 'abgebrochen' };

function dauer(s) {
  if (s < 5400) return `${zahl(Math.round(s / 60))} min`;
  if (s < 48 * 3600) return `${zahl(s / 3600, 1)} h`;
  return `${zahl(s / 86400, 1)} Tage`;
}

function render(b) {
  const l = b.lauf;
  $('lauf').innerHTML = `
    <div><strong>${zahl(l.jahre)} von ${zahl(l.zielJahre)} Jahren</strong> · ${esc(STATUS[l.status] || l.status)}${l.grund ? ` (${esc(l.grund)})` : ''}</div>
    <div class="sub">Seed ${l.seed} · ${l.einstellungen.startStaedte} Startstädte · CPU-Grenze ${zahl(l.einstellungen.cpuProzent)} % · Rechenzeit ${dauer(l.rechenzeitSekunden)}</div>
    <div class="sub">Dateien: <code>data/ergebnisse/lauf-${esc(l.datum)}/</code> (bericht.json, staedte.csv, jahre.csv)</div>`;
  const liste = (titel, rows, einheit) => `<div><h3>${titel}</h3><ol>${rows.map((r) =>
    `<li>${esc(r.name)} <span class="sub">${zahl(r.wert, 1)}${einheit}</span></li>`).join('')}</ol></div>`;
  $('rangliste').innerHTML = liste('Höchste Einwohnerzahl', b.rangliste.einwohner, '')
    + liste('Mittlere Zufriedenheit', b.rangliste.zufriedenheit, '')
    + liste('Lebensdauer', b.rangliste.lebensdauer, ' Jahre');
  $('staedte').innerHTML = b.staedte.map((s) => {
    const ende = s.ende ? (s.ende.grund === 'lebt' ? 'lebt' : `${esc(s.ende.grund)} (Jahr ${zahl(s.ende.jahr)})`) : 'lebt';
    const wechsel = s.wechsel.map((w) => `${SYSTEME[w.nach] || w.nach} ab Jahr ${zahl(w.jahr)}`).join(', ');
    const start = s.wechsel.length ? s.wechsel[0].von : s.system;
    const kat = Object.entries(s.katastrophen).map(([k, n]) => `${esc(k)} ${zahl(n)}`).join(', ') || '–';
    const m = s.mittel;
    return `<tr id="stadt-${s.nr}">
      <td>${esc(s.name)}</td>
      <td>${esc(s.herkunftName)}</td>
      <td class="zahl">${zahl(s.gruendungJahr)}–${zahl(s.ende?.jahr ?? l.jahre)}</td>
      <td>${ende}</td>
      <td>${esc(SYSTEME[start] || start)}${wechsel ? `<div class="sub">${esc(wechsel)}</div>` : ''}</td>
      <td class="zahl">${zahl(s.hoechstEinwohner)} <span class="sub">(Jahr ${zahl(s.hoechstJahr)})</span></td>
      <td class="zahl">${zahl(s.einwohner)}</td>
      <td class="zahl">${zahl(s.generationen)}</td>
      <td class="zahl">${zahl(s.forschungStufen)}${s.forschungJahr ? ` <span class="sub">(zuletzt Jahr ${zahl(s.forschungJahr)})</span>` : ''}</td>
      <td class="zahl">${zahl(m.bipKopf, 1)}</td>
      <td class="zahl">${zahl(m.gini, 2)}</td>
      <td class="zahl">${zahl(m.arbeitslosenquote, 1)}</td>
      <td class="zahl">${zahl(m.zufriedenheit, 1)}</td>
      <td class="zahl">${zahl(m.luft, 1)}</td>
      <td>${kat}</td>
      <td class="zahl">${zahl(s.taten)} (${zahl(s.aufgeklaert)})</td>
      <td>${s.folgestaedte.map((nr) => esc(b.staedte.find((x) => x.nr === nr)?.name ?? nr)).join(', ') || '–'}</td>
    </tr>`;
  }).join('');
  $('zeitleiste').innerHTML = b.zeitleiste.map((e) =>
    `<li><span class="sub">Jahr ${zahl(e.jahr)}</span> ${esc(e.text)}</li>`).join('');
}

let gesprungen = false;

async function laden() {
  try {
    const res = await fetch('/api/schnelldurchlauf/bericht', { cache: 'no-store' });
    if (!res.ok) {
      $('meldung').textContent = 'Es gibt noch keinen Schnelldurchlauf. Starte ihn auf der Einrichtungsseite.';
      return;
    }
    const b = await res.json();
    render(b);
    // Sprung zur Stadt aus der Städteübersicht (#stadt-<nr>)
    if (!gesprungen && /^#stadt-\d+$/.test(location.hash)) {
      gesprungen = true;
      const zeile = document.querySelector(location.hash);
      zeile?.classList.add('markiert');
      zeile?.scrollIntoView({ block: 'center' });
    }
    if (b.lauf.status === 'laeuft' || b.lauf.status === 'pausiert') {
      $('meldung').textContent = 'Zwischenbericht: der Lauf rechnet noch, die Seite aktualisiert sich alle 15 s.';
      setTimeout(laden, 15000);
    } else {
      $('meldung').textContent = '';
    }
  } catch {
    $('meldung').textContent = 'Der Server ist nicht erreichbar.';
  }
}

laden();
