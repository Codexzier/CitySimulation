// Fenster „Forschungsweg wählen“: Technologiebaum mit 8 Zweigen als Zeilen,
// Stufen als Felder in Zweigfarbe; Klick zeigt Details und wählt die Forschung.
import { fmt, escapeHtml } from './util.js';

const $ = (id) => document.getElementById(id);
const LINIEN = { L: 'Landwirtschaft', I: 'Infrastruktur' };
const STATUS_TEXT = { erforscht: 'erforscht', aktiv: 'wird erforscht', waehlbar: 'wählbar', gesperrt: 'gesperrt' };

export class ResearchPanel {
  constructor({ onNews }) {
    this.onNews = onNews;
    this.tree = null;
    this.selected = null;
    this.error = '';
    $('forschungBtn').addEventListener('click', () => this.toggle());
    $('forschungClose').addEventListener('click', () => this.toggle(false));
    $('forschungBaum').addEventListener('click', (e) => {
      const b = e.target.closest('button[data-id]');
      if (b) this.select(b.dataset.id);
    });
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') this.toggle(false);
    });
  }

  get open() {
    return !$('forschungPanel').hidden;
  }

  toggle(force) {
    const open = force ?? !this.open;
    $('forschungPanel').hidden = !open;
    $('forschungBtn').setAttribute('aria-expanded', String(open));
    if (open) this.load();
  }

  async load() {
    try {
      const res = await fetch('api/forschung');
      if (!res.ok) return;
      this.tree = await res.json();
      this.updateSummary(this.tree.stand);
      this.render();
    } catch { /* nächster Versuch beim nächsten Ereignis */ }
  }

  // Live-Ereignis: Forschung gewählt oder abgeschlossen
  onEvent(stand) {
    this.updateSummary(stand);
    if (this.open) this.load();
  }

  updateSummary(st) {
    if (!st) return;
    this.stand = st;
    const name = st.aktiv ? st.aktiv.replace(/^\S+ \S+ /, '') : 'keine Wahl';
    $('forschungWert').textContent = st.aktiv ? `${fmt(st.prozent)} %` : '–';
    $('forschungMeter').style.width = `${st.aktiv ? st.prozent : 0}%`;
    $('forschungMeter').style.background = st.farbe || 'var(--accent)';
    $('forschungSub').textContent = name;
    $('forschungSub').classList.toggle('warn', !st.aktiv);
    $('forschungBtn').title = `Forschungsweg wählen\n${st.aktiv ? `Aktiv: ${st.aktiv} (${fmt(st.punkte)} von ${fmt(st.kosten)} Punkten)` : 'Keine Forschung gewählt'}\n`
      + `${fmt(st.erforscht)} von ${fmt(st.gesamt)} Stufen erforscht · ${fmt(st.punkteTag)} Punkte je Tag`;
    if (this.open) this.renderStand();
  }

  renderStand() {
    const st = this.stand;
    if (!st) return;
    const home = st.angestellte - st.vorOrt;
    const team = `${fmt(st.angestellte)} Angestellte (${fmt(st.vorOrt)} vor Ort${home > 0 ? `, ${fmt(home)} im Homeoffice` : ''})`;
    const wahl = this.tree?.wahl;
    const vonHand = !wahl || wahl.jetzt === 'hand';
    const auto = vonHand
      ? (this.tree?.autoWahlTage ? ` Ohne Wahl nimmt die Stadt nach ${this.tree.autoWahlTage} Tagen die günstigste Stufe.` : '')
      : ` Die nächste Forschung wählt: ${escapeHtml(wahl.jetztName)}.`;
    const grund = !vonHand && wahl.begruendung ? `<br><span class="sub">${escapeHtml(wahl.begruendung)}</span>` : '';
    $('forschungStand').innerHTML = st.aktiv
      ? `<b>${escapeHtml(st.aktiv)}</b>: ${fmt(st.punkte)} von ${fmt(st.kosten)} Punkten · ${fmt(st.punkteTag)} Punkte je Tag · ${team} · ${fmt(st.erforscht)} von ${fmt(st.gesamt)} erforscht${vonHand ? '' : ` · gewählt von: ${escapeHtml(wahl.jetztName)}`}${grund}`
      : `<b>Keine Forschung gewählt.</b> Die Punkte gehen in den Vorrat (${fmt(st.vorrat)}).${auto} ${team} · ${fmt(st.erforscht)} von ${fmt(st.gesamt)} erforscht`;
  }

  render() {
    const t = this.tree;
    if (!t) return;
    this.renderStand();
    const prozent = t.stand.prozent;
    const rows = [];
    for (const z of t.zweige) {
      const linien = [...new Set(z.stufen.map((s) => s.linie))];
      for (const l of linien) {
        const name = linien.length > 1 ? `${z.name} · ${LINIEN[l] || l}` : z.name;
        const cells = z.stufen.filter((s) => s.linie === l).map((s) => {
          const sel = s.id === this.selected ? ' gewaehlt' : '';
          const bar = s.status === 'aktiv' ? `<i style="width:${prozent}%"></i>` : '';
          const tip = `${s.name} (${STATUS_TEXT[s.status]})${s.fehlt.length ? `\nEs fehlt: ${s.fehlt.join(', ')}` : ''}`;
          return `<button class="stufe ${s.status}${sel}" data-id="${s.id}" title="${escapeHtml(tip)}">${bar}<b>${s.nr}</b><span>${escapeHtml(s.name)}</span></button>`;
        });
        rows.push(`<div class="zweig" style="--farbe:${z.farbe}"><div class="zweigname">${escapeHtml(name)}</div><div class="stufen">${cells.join('')}</div></div>`);
      }
    }
    $('forschungBaum').innerHTML = rows.join('');
    this.renderDetail();
  }

  find(id) {
    for (const z of this.tree?.zweige || []) {
      const s = z.stufen.find((x) => x.id === id);
      if (s) return { s, z };
    }
    return null;
  }

  select(id) {
    this.selected = id;
    this.error = '';
    this.render();
  }

  renderDetail() {
    const box = $('forschungDetail');
    const found = this.selected && this.find(this.selected);
    if (!found) {
      box.innerHTML = '<p class="sub">Eine Stufe anklicken, um Wirkung, Kosten und Voraussetzungen zu sehen.</p>';
      return;
    }
    const { s, z } = found;
    const row = (k, v) => (v ? `<dt>${k}</dt><dd>${v}</dd>` : '');
    let html = `<h3 style="color:${z.farbe}">${escapeHtml(z.name)} ${s.nr}: ${escapeHtml(s.name)}</h3><p>${escapeHtml(s.text)}</p><dl>`;
    html += row('Kosten', `${fmt(s.kosten)} Punkte${s.braucht.length ? ' (mit Querverknüpfung +20 %)' : ''}`);
    html += row('Stand', STATUS_TEXT[s.status]);
    html += row('Braucht', s.braucht.map(escapeHtml).join(', '));
    html += row('Es fehlt', s.fehlt.map(escapeHtml).join(', '));
    html += row('Schaltet frei', s.gebaeude ? escapeHtml(s.gebaeude) : '');
    html += row('Hinweis', s.wartet.length ? `Ein Teil wirkt erst mit ${s.wartet.map(escapeHtml).join(' und ')}.` : '');
    html += '</dl>';
    const vonHand = !this.tree.wahl || this.tree.wahl.art === 'hand';
    if (s.status === 'waehlbar' && !vonHand) {
      html += `<p class="sub">In dieser Stadt wählt die Forschung: ${escapeHtml(this.tree.wahl.name)} (beim Gründen festgelegt).</p>`;
    }
    if (s.status === 'waehlbar' && vonHand) {
      if (this.tree.schluessel) {
        const key = localStorage.getItem('forschungSchluessel') || '';
        html += `<label class="schluessel">Forschungsschlüssel <input id="forschungKey" type="password" value="${escapeHtml(key)}" autocomplete="off"></label>`;
      }
      html += `<button id="forschungWahl" class="knopf primaer">Diese Forschung wählen</button>`;
    }
    if (this.error) html += `<p class="fehler">${escapeHtml(this.error)}</p>`;
    box.innerHTML = html;
    $('forschungWahl')?.addEventListener('click', () => this.choose(s.id));
  }

  async choose(id) {
    const body = { id };
    const keyInput = $('forschungKey');
    if (keyInput) {
      body.schluessel = keyInput.value;
      localStorage.setItem('forschungSchluessel', keyInput.value);
    }
    try {
      const res = await fetch('api/forschung/wahl', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
      });
      const data = await res.json();
      if (!res.ok) {
        this.error = data.fehler || 'Auswahl nicht möglich';
        this.renderDetail();
        return;
      }
      this.error = '';
      this.tree = data;
      this.updateSummary(data.stand);
      this.render();
    } catch {
      this.error = 'Keine Verbindung zur Simulation';
      this.renderDetail();
    }
  }
}
