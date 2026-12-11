// Endauswertung: erscheint, wenn die Stadt ausgestorben ist (Ereignis „ende“ oder
// beim Laden einer ausgestorbenen Stadt). „Karte zeigen“ schließt das Fenster.
import { fmt, fmt1, escapeHtml } from './util.js';

const $ = (id) => document.getElementById(id);

export class EndPanel {
  constructor() {
    $('endeClose').addEventListener('click', () => { $('endePanel').hidden = true; });
  }

  async load() {
    try {
      const res = await fetch('api/endauswertung');
      if (!res.ok) return;
      this.show(await res.json());
    } catch { /* bleibt geschlossen */ }
  }

  show(r) {
    const e = r.eckdaten;
    const rk = r.rekorde;
    const row = (k, v) => (v ? `<dt>${k}</dt><dd>${v}</dd>` : '');
    const rekord = (x, einheit) => (x?.name ? `${escapeHtml(x.name)} (${fmt1(x[einheit])} ${einheit === 'kinder' ? 'Kinder' : 'Tage'})` : '');
    let html = `<p class="stand">${escapeHtml(r.stadt)} bestand ${fmt1(e.tage)} Tage (${fmt1(e.jahre)} Jahre).</p>`;
    if (r.wendepunkt) html += `<p>${escapeHtml(r.wendepunkt.text)}</p>`;
    html += '<h3>Eckdaten</h3><dl>';
    html += row('Höchste Einwohnerzahl', fmt(e.hoechsteEinwohnerzahl));
    html += row('Geburten', fmt(e.geburten));
    html += row('Todesfälle', fmt(e.tode));
    html += row('Ausgewandert', fmt(e.auswanderer));
    html += row('Generationen', fmt(e.generationen));
    html += '</dl><h3>Rekorde</h3><dl>';
    html += row('Älteste Person', rekord(rk.aeltester, 'tage'));
    html += row('Längste Ehe', rekord(rk.laengsteEhe, 'tage'));
    html += row('Größte Familie', rekord(rk.groessteFamilie, 'kinder'));
    html += '</dl><h3>Technologie</h3>';
    const t = r.technologie;
    html += `<p>${fmt(t.erforscht)} von ${fmt(t.gesamt)} Stufen erforscht${t.zuletzt.length ? `, zuletzt: ${t.zuletzt.map(escapeHtml).join(', ')}` : ''}.</p>`;
    $('endeInhalt').innerHTML = html;
    $('endePanel').hidden = false;
  }
}
