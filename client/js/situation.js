// Stadtlage: Kachel in der Kopfleiste und Fenster mit Ereignislog (filterbar nach
// Kategorie), Katastrophen (Stufe, Messwert, Gegenmaßnahme, Gesundheit) und
// Kriminalität (bekannte Taten, Aufklärung, Dunkelziffer, Sicherheit je Viertel) und
// Politik (Stadtrat mit Wissen und Überzeugungen, Anträge mit Stimmen und Gründen).
// Ereignisse kommen aus /api/ereignisse, Politik aus /api/politik, alles andere aus stats.
import { fmt, fmt1, escapeHtml } from './util.js';
import { lineChart } from './charts.js';

const $ = (id) => document.getElementById(id);

const REITER = [
  ['ereignisse', 'Ereignisse'],
  ['katastrophen', 'Katastrophen'],
  ['kriminalitaet', 'Kriminalität'],
  ['politik', 'Politik'],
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
      this.timer = setInterval(() => (this.tab === 'ereignisse' || this.tab === 'politik') && this.load(), 5000);
    }
  }

  show(tab) {
    this.tab = tab;
    if (!this.open) this.toggle(true);
    else this.render();
    if (tab === 'ereignisse' || tab === 'politik') this.load();
  }

  async load() {
    if (!this.open) return;
    if (this.tab === 'politik') return this.loadPolitics();
    if (this.tab !== 'ereignisse') return;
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

  async loadPolitics() {
    try {
      const res = await fetch('api/politik');
      if (!res.ok) return;
      this.politik = await res.json();
      if (this.tab === 'politik') this.render();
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
    if (this.open && this.tab !== 'ereignisse' && this.tab !== 'politik') this.render();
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
    else if (this.tab === 'politik') this.renderPolitics(el);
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

  renderPolitics(el) {
    const p = this.politik;
    if (!p) {
      el.innerHTML = '<p class="leer">Politik wird geladen …</p>';
      return;
    }
    if (!p.aktiv) {
      el.innerHTML = `<p class="leer">Noch kein Stadtrat: Er wird ab ${fmt(p.abEinwohner)} Einwohnern gewählt.</p>`;
      return;
    }
    const person = (id, name) => `<button type="button" class="link" data-person="${id}">${escapeHtml(name)}</button>`;
    const bm = p.rat.find((m) => m.rolle !== 'Ratsmitglied');
    const steuer = p.steuern
      ? `${fmt(p.steuern.einkommen)} %${p.steuern.unternehmen !== null && p.steuern.unternehmen !== undefined ? ` · Unternehmen ${fmt(p.steuern.unternehmen)} %` : ''}`
      : 'keine';
    const g = p.gesetze;
    const gesetze = [g.umweltauflage ? 'Umweltauflage für Fabriken' : 'keine Umweltauflage', g.polizeiExtra ? `${g.polizeiExtra} Wachen nach Beschluss` : ''].filter(Boolean).join(' · ');
    const w = p.letzteWahl;
    const wahl = w ? `${w.art === 'frei' ? `${fmt(w.waehler)} Wähler` : escapeHtml(w.art)} an Tag ${fmt(w.tag)}` : '';
    const rat = p.rat.map((m) => {
      const werte = m.werte.map((x) => `<div class="zeile"><span>${escapeHtml(x.name)}</span><div class="meter"><span style="width:${x.wert}%"></span></div><b>${fmt(x.wert)}</b></div>`).join('');
      const wissen = m.wissen.map((x) => `<tr><th scope="row">${escapeHtml(x.name)}</th><td>${escapeHtml(x.text)}</td><td>${escapeHtml(x.quelle)} <small>(${fmt(x.glaubwuerdigkeit)})</small></td><td>vor ${fmt(x.alterTage)} T.</td><td class="echt">${escapeHtml(x.echt)}</td></tr>`).join('');
      return `<details class="ratkarte"><summary><b>${person(m.id, m.name)}</b> <span class="rolle">${escapeHtml(m.rolle)} · ${escapeHtml(m.richtung)} · Beliebtheit ${fmt(m.beliebtheit)}</span><span class="gedanke">„${escapeHtml(m.gedanke || '…')}“</span></summary>
        <div class="zweispaltig"><div><h4>Überzeugungen (Sturheit ${fmt(m.sturheit)})</h4><div class="balken">${werte}</div></div>
        <div><h4>Wissen (Fehler bis ±${fmt(m.fehlerProzent)} %)</h4><table class="wissen"><thead><tr><th>Größe</th><th>glaubt</th><th>Quelle</th><th>Alter</th><th>tatsächlich</th></tr></thead><tbody>${wissen}</tbody></table></div></div></details>`;
    }).join('');
    const antraege = p.antraege.map((a) => {
      const stimmen = a.stimmen.map((s) => `<li class="${s.ja ? 'ja' : 'nein'}">${person(s.id, s.name)}: ${escapeHtml(s.grund)}${s.bestochen ? ' <b class="bestochen">bestochen, aufgeflogen</b>' : ''}</li>`).join('');
      const buerger = a.buerger ? ` · Bürgerentscheid ${fmt(a.buerger.ja)}:${fmt(a.buerger.nein)}` : '';
      return `<li class="antrag"><div class="antragkopf"><span class="wann">Tag ${a.tag} · ${a.uhr}</span><b>${escapeHtml(a.vorhaben)}</b><span class="status ${a.angenommen ? 'good' : 'serious'}"><b>${a.angenommen ? 'angenommen' : 'abgelehnt'}</b></span><span>${a.ja}:${a.nein} (${escapeHtml(a.mehrheit)})${buerger}</span></div>
        <p class="sub">Anlass: ${escapeHtml(a.anlass)} · Antrag von ${person(a.von, a.vonName)} · tatsächlich: ${escapeHtml(a.echt)}</p>
        <ul class="stimmen">${stimmen}</ul>${a.bilanz ? `<p class="bilanz">${escapeHtml(a.bilanz)}</p>` : ''}</li>`;
    }).join('');
    const richtungen = Object.entries(p.richtungen);
    const maxR = Math.max(1, ...richtungen.map((r) => r[1]));
    const verteilung = richtungen.map(([n, v]) => `<div class="zeile"><span>${escapeHtml(n)}</span><div class="meter"><span style="width:${(v / maxR) * 100}%"></span></div><b>${fmt(v)}</b></div>`).join('');
    el.innerHTML = `<div class="leitwerte">
        <div class="leitwert"><span class="label">${escapeHtml(bm?.rolle || 'Bürgermeister')}</span><span class="wert">${bm ? person(bm.id, bm.name) : '–'}</span><span class="sub">${escapeHtml(bm?.richtung || '')}</span></div>
        <div class="leitwert"><span class="label">Einkommensteuer</span><span class="wert">${steuer}</span><span class="sub">${p.steuern ? 'Stadtrat entscheidet' : 'Stadt zahlt direkt'}</span></div>
        <div class="leitwert"><span class="label">Strafmaß</span><span class="wert">${fmt(g.strafmass)} von 3</span><span class="sub">${escapeHtml(gesetze)}</span></div>
        <div class="leitwert"><span class="label">Kasse</span><span class="wert">${escapeHtml(p.kasse)}</span><span class="sub">Kredit bis ${escapeHtml(p.kreditGrenze)} · Kürzung: ${escapeHtml(p.kuerzung.bereiche)}</span></div>
        <div class="leitwert"><span class="label">Nächste Wahl</span><span class="wert">Tag ${fmt(p.naechsteWahl)}</span><span class="sub">${wahl}</span></div>
        <div class="leitwert"><span class="label">Quellen</span><span class="wert">${4 + (p.quellen.medien ? 1 : 0) + (p.quellen.sozialeMedien ? 1 : 0)}</span><span class="sub">${['Statistikamt, Berater, Beschwerden, Freunde', p.quellen.medien ? 'Medien' : '', p.quellen.sozialeMedien ? 'Soziale Medien' : ''].filter(Boolean).join(', ')}${p.buergerentscheid ? ' · Bürgerentscheid' : ''}</span></div>
      </div>
      ${p.anarchie ? `<p class="held">Anarchie: keine Stadtregierung, große Fragen entscheidet die Versammlung. Zusammenhalt ${fmt(p.anarchie.zusammenhalt)} von 100 (${escapeHtml(p.anarchie.lage)})${p.anarchie.unter40Tage ? `, seit ${fmt(p.anarchie.unter40Tage)} Tagen unter 40` : ''}${p.anarchie.letzteFrage ? ` · Ordnungsfrage an Tag ${fmt(p.anarchie.letzteFrage[0] + 1)}: ${fmt(p.anarchie.letzteFrage[1])} ja, ${fmt(p.anarchie.letzteFrage[2])} nein` : ''}</p>` : ''}
      ${p.warnungen.length ? `<p class="held">Offene Vorwarnung vor ${p.anarchie ? 'der Versammlung' : 'dem Rat'}: ${escapeHtml(p.warnungen.join(', '))}</p>` : ''}
      <h3>Stadtrat (${fmt(p.rat.length)} Sitze)</h3>
      <div class="ratliste">${rat}</div>
      <h3>Richtungen der Wähler</h3><div class="balken richtungen">${verteilung}</div>
      <h3>Anträge</h3>
      ${antraege ? `<ol class="antraege">${antraege}</ol>` : '<p class="leer">Noch keine Anträge.</p>'}`;
  }
}
