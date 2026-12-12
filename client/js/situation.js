// Stadtlage: Kachel in der Kopfleiste und Fenster mit Ereignislog (filterbar nach
// Kategorie), Katastrophen (Stufe, Messwert, Gegenmaßnahme, Gesundheit) und
// Kriminalität (bekannte Taten, Aufklärung, Dunkelziffer, Sicherheit je Viertel).
// Ereignisse kommen aus /api/ereignisse, alles andere aus stats.
import { fmt, fmt1, escapeHtml } from './util.js';
import { lineChart } from './charts.js';

const $ = (id) => document.getElementById(id);

const REITER = [
  ['ereignisse', 'Ereignisse'],
  ['katastrophen', 'Katastrophen'],
  ['kriminalitaet', 'Kriminalität'],
];

const STUFE = {
  normal: { text: 'Normal', cls: 'good', icon: '✓' },
  vorwarnung: { text: 'Vorwarnung', cls: 'warning', icon: '!' },
  ausbruch: { text: 'Ausbruch', cls: 'critical', icon: '✕' },
  abklingen: { text: 'Klingt ab', cls: 'serious', icon: '▼' },
};

export class SituationPanel {
  constructor({ getHistory, onPerson, onBuilding }) {
    this.getHistory = getHistory;
    this.onPerson = onPerson;
    this.onBuilding = onBuilding;
    this.k = null;
    this.tab = 'ereignisse';
    this.kat = '';
    this.log = null;
    this.timer = null;
    $('lageBtn').addEventListener('click', () => this.toggle());
    $('lageClose').addEventListener('click', () => this.toggle(false));
    $('lageReiter').innerHTML = REITER.map(([id, name]) => `<button type="button" role="tab" class="reiter" data-tab="${id}" aria-selected="${id === this.tab}">${name}</button>`).join('');
    $('lageReiter').addEventListener('click', (e) => {
      const b = e.target.closest('button[data-tab]');
      if (!b) return;
      this.show(b.dataset.tab);
    });
    $('lageInhalt').addEventListener('click', (e) => {
      const f = e.target.closest('button[data-kat]');
      if (f) {
        this.kat = f.dataset.kat;
        this.load();
        return;
      }
      const p = e.target.closest('button[data-person]');
      if (p) return this.onPerson(Number(p.dataset.person));
      const g = e.target.closest('button[data-gebaeude]');
      if (g) return this.onBuilding(Number(g.dataset.gebaeude));
    });
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') this.toggle(false);
    });
  }

  get open() {
    return !$('lagePanel').hidden;
  }

  toggle(force) {
    const open = force ?? !this.open;
    $('lagePanel').hidden = !open;
    $('lageBtn').setAttribute('aria-expanded', String(open));
    clearInterval(this.timer);
    if (open) {
      this.render();
      this.load();
      this.timer = setInterval(() => this.tab === 'ereignisse' && this.load(), 5000);
    }
  }

  show(tab) {
    this.tab = tab;
    if (!this.open) this.toggle(true);
    else this.render();
    if (tab === 'ereignisse') this.load();
  }

  async load() {
    if (!this.open || this.tab !== 'ereignisse') return;
    try {
      const q = this.kat ? `?kat=${encodeURIComponent(this.kat)}&n=200` : '?n=200';
      const res = await fetch(`api/ereignisse${q}`);
      if (!res.ok) return;
      this.log = await res.json();
      this.render();
    } catch {
      // nächster Versuch beim nächsten Takt
    }
  }

  // stats.katastrophen und stats.kriminalitaet
  update(k, krimi) {
    if (!k) return;
    this.k = k;
    this.krimi = krimi || this.krimi;
    const laufend = k.lagen.filter((l) => l.stufe === 'ausbruch' || l.stufe === 'abklingen');
    const warn = k.lagen.filter((l) => l.stufe === 'vorwarnung');
    const wert = $('lageWert');
    const sub = $('lageSub');
    if (laufend.length) {
      wert.textContent = laufend.map((l) => l.name).join(', ');
      wert.className = 'wert krit';
    } else if (warn.length) {
      wert.textContent = `Vorwarnung`;
      wert.className = 'wert warn';
    } else {
      wert.textContent = 'Ruhig';
      wert.className = 'wert';
    }
    sub.textContent = warn.length && !laufend.length ? warn.map((l) => l.name).join(', ') : `${fmt1(k.kranke_prozent)} % krank`;
    if (this.open && this.tab !== 'ereignisse') this.render();
  }

  onHistory() {
    if (this.open && this.tab === 'katastrophen') this.render();
  }

  // neue Meldung im Datenstrom: Liste auffrischen
  onNews() {
    if (this.open && this.tab === 'ereignisse') this.load();
  }

  render() {
    for (const b of $('lageReiter').querySelectorAll('button')) b.setAttribute('aria-selected', String(b.dataset.tab === this.tab));
    const el = $('lageInhalt');
    if (this.tab === 'ereignisse') this.renderLog(el);
    else if (this.tab === 'kriminalitaet') this.renderCrime(el);
    else this.renderDisasters(el);
  }

  renderLog(el) {
    const log = this.log;
    if (!log) {
      el.innerHTML = '<p class="leer">Ereignisse werden geladen …</p>';
      return;
    }
    const chips = [{ key: '', name: 'Alle', anzahl: log.gesamt }, ...log.kategorien]
      .map((k) => `<button type="button" class="filter" data-kat="${k.key}" aria-pressed="${k.key === this.kat}">${escapeHtml(k.name)} <span>${fmt(k.anzahl)}</span></button>`)
      .join('');
    const rows = log.ereignisse.map((e) => {
      const links = [
        e.personName ? `<button type="button" class="link" data-person="${e.person}">${escapeHtml(e.personName)}</button>` : '',
        e.gebaeude !== undefined ? `<button type="button" class="link" data-gebaeude="${e.gebaeude}">Gebäude zeigen</button>` : '',
      ].join('');
      return `<li class="ereignis kat-${e.kat}"><span class="wann">Tag ${e.tag} · ${escapeHtml(e.jahreszeit)} · ${e.uhr}</span><span class="text">${escapeHtml(e.text)}</span>${links ? `<span class="links">${links}</span>` : ''}</li>`;
    }).join('');
    el.innerHTML = `<div class="filterleiste" role="group" aria-label="Kategorie">${chips}</div>${rows ? `<ol class="ereignisliste">${rows}</ol>` : '<p class="leer">Noch keine Ereignisse in dieser Kategorie.</p>'}`;
  }

  renderCrime(el) {
    const c = this.krimi;
    if (!c) {
      el.innerHTML = '<p class="leer">Noch keine Daten.</p>';
      return;
    }
    const arten = c.je_art.filter((a) => a[0] !== 'bestechung' || a[2] > 0);
    const max = Math.max(1, ...arten.map((a) => a[2]));
    const sicher = c.sicherheit.map(([name, v]) => `<div class="zeile"><span>${escapeHtml(name)}</span><div class="meter"><span style="width:${Math.max(0, Math.min(100, v))}%"></span></div><b>${fmt(v)}</b></div>`).join('');
    const zeilen = arten.map(([, name, n]) => `<div class="zeile"><span>${escapeHtml(name)}</span><div class="meter"><span style="width:${(n / max) * 100}%"></span></div><b>${fmt(n)}</b></div>`).join('');
    el.innerHTML = `<div class="leitwerte">
        <div class="leitwert"><span class="label">Bekannte Taten (20 Tage)</span><span class="wert">${fmt(c.bekannt)}</span><span class="sub">${fmt1(c.je_1000)} je 1000 Einwohner</span></div>
        <div class="leitwert"><span class="label">Aufklärungsquote</span><span class="wert">${fmt(c.aufklaerungsquote)} %</span><span class="sub">${fmt(c.aufgeklaert)} aufgeklärt · ${fmt(c.verurteilt)} Urteile</span></div>
        <div class="leitwert"><span class="label">Dunkelziffer</span><span class="wert">${fmt(c.dunkelziffer)}</span><span class="sub">nie angezeigt, nur hier sichtbar</span></div>
        <div class="leitwert"><span class="label">Polizei</span><span class="wert">${fmt(c.polizei)} %</span><span class="sub">${c.gericht ? 'Gericht urteilt' : 'ohne Gericht: nur Ermahnung'}</span></div>
        <div class="leitwert"><span class="label">Strafen laufen</span><span class="wert">${fmt(c.haeftlinge + c.sozialdienst)}</span><span class="sub">${fmt(c.haeftlinge)} Haft · ${fmt(c.sozialdienst)} Sozialdienst · ${fmt(c.vorbestraft)} vorbestraft</span></div>
        <div class="leitwert"><span class="label">Unruhe (20 Tage)</span><span class="wert">${fmt(c.proteste)}</span><span class="sub">Proteste · ${fmt(c.streiks)} Streiks${c.streik ? ` · Streik in ${escapeHtml(c.streik)}` : ''}</span></div>
      </div>
      ${c.held ? `<p class="held">Superheld: <b>${escapeHtml(c.held)}</b> verhindert Taten in seinem Viertel.</p>` : ''}
      <div class="zweispaltig">
        <div><h3>Bekannte Taten nach Art (20 Tage)</h3><div class="balken">${zeilen}</div></div>
        <div><h3>Sicherheit je Viertel</h3><div class="balken">${sicher}</div></div>
      </div>
      <figure class="lagechart"><figcaption>Bekannte Taten und Urteile je Tag</figcaption><div id="chartTaten"></div><div class="legende"><span><i style="background:var(--series-1)"></i>bekannt</span><span><i style="background:var(--series-2)"></i>Urteile</span></div></figure>`;
    const tage = (this.getHistory().tage || []).filter((d) => d.taten !== undefined);
    if (tage.length > 1) {
      // zweite Linie (Urteile) mit derselben Skala in dasselbe Diagramm
      const top = Math.max(2, ...tage.map((d) => d.taten));
      const opt = { min: 0, max: top, width: 760, height: 130, axisLabel: (x) => `Tag ${fmt(x)}` };
      lineChart($('chartTaten'), tage.map((d) => ({ x: d.tag, y: d.taten, label: `Tag ${d.tag}` })), { ...opt, unit: 'Taten' });
      const urteile = document.createElement('div');
      lineChart(urteile, tage.map((d) => ({ x: d.tag, y: d.verurteilt ?? 0, label: `Tag ${d.tag}` })), { ...opt, unit: 'Urteile', color: 'var(--series-2)' });
      const svg = $('chartTaten').querySelector('svg');
      const line = urteile.querySelector('path[fill="none"]');
      if (svg && line) svg.appendChild(line);
    } else {
      $('chartTaten').innerHTML = '<p class="leer">Der Verlauf beginnt nach dem ersten Tag.</p>';
    }
  }

  renderDisasters(el) {
    const k = this.k;
    if (!k) {
      el.innerHTML = '<p class="leer">Noch keine Daten.</p>';
      return;
    }
    const cards = k.lagen.map((l) => {
      const st = STUFE[l.stufe] || STUFE.normal;
      const hinweis = l.stufe === 'vorwarnung' && l.ausbruch_in !== undefined
        ? `Ausbruch in ${fmt(l.ausbruch_in)} Stunden, wenn sich nichts ändert`
        : l.stufe === 'ausbruch' ? `seit ${fmt(l.stunden)} Stunden, Stärke ${fmt(l.staerke * 100)} %`
          : l.stufe === 'abklingen' ? `Folgen noch ${fmt(l.staerke * 100)} %` : 'kein Anlass zur Sorge';
      const wert = l.art === 'verschmutzung' ? `${fmt(l.wert)} von 100` : `${fmt1(l.wert)}`;
      return `<div class="lagekarte"><div class="lagekopf"><b>${escapeHtml(l.name)}</b><span class="status ${st.cls}"><i aria-hidden="true">${st.icon}</i><b>${st.text}</b></span></div>
        <dl><dt>Messwert</dt><dd>${wert} <small>${escapeHtml(l.einheit)}</small></dd>
        <dt>Warnschwelle</dt><dd>${fmt1(l.schwelle)}</dd>
        <dt>Gegenmaßnahme</dt><dd>${escapeHtml(l.gegenmassnahme)} · ${fmt(l.schutz * 100)} %</dd>
        <dt>Ausbrüche</dt><dd>${fmt(l.ausbrueche)}</dd></dl>
        <p class="sub">${hinweis}</p></div>`;
    }).join('');
    const quar = k.quarantaene ? ` · Quarantäne: ${escapeHtml(k.quarantaene)}` : '';
    el.innerHTML = `<div class="lagekarten">${cards}</div>
      <h3>Gesundheit</h3>
      <div class="leitwerte">
        <div class="leitwert"><span class="label">Kranke</span><span class="wert">${fmt(k.kranke)}</span><span class="sub">${fmt1(k.kranke_prozent)} % der Einwohner</span></div>
        <div class="leitwert"><span class="label">Geimpft oder genesen</span><span class="wert">${fmt(k.geimpft)}</span></div>
        <div class="leitwert"><span class="label">Krankenhausversorgung</span><span class="wert">${fmt(k.versorgung_gesundheit)} %</span><span class="sub">${quar.slice(3) || '&nbsp;'}</span></div>
      </div>
      <figure class="lagechart"><figcaption>Kranke am Tagesende</figcaption><div id="chartKranke"></div></figure>`;
    const tage = this.getHistory().tage || [];
    const pts = tage.filter((d) => d.kranke !== undefined).map((d) => ({ x: d.tag, y: d.kranke, label: `Tag ${d.tag}` }));
    if (pts.length > 1) lineChart($('chartKranke'), pts, { unit: 'Kranke', min: 0, width: 760, height: 130, axisLabel: (x) => `Tag ${fmt(x)}` });
    else $('chartKranke').innerHTML = '<p class="leer">Der Verlauf beginnt nach dem ersten Tag.</p>';
  }
}
