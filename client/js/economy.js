// Wirtschaftsansicht: Kachel in der Kopfleiste und Fenster mit den 12 Kennzahlen
// in sechs Reitern (Leistung, Arbeit, Einkommen, Staat, Bauen, Wohlbefinden).
// Verlauf aus den Tageswerten (history.tage[].wirtschaft), heutige Werte aus stats.wirtschaft.
import { fmt, fmt1, escapeHtml } from './util.js';
import { lineChart, columns, stackedBar } from './charts.js';

const $ = (id) => document.getElementById(id);

const REITER = [
  ['leistung', 'Leistung'],
  ['arbeit', 'Arbeit'],
  ['einkommen', 'Einkommen'],
  ['staat', 'Staat'],
  ['bauen', 'Bauen'],
  ['wohl', 'Wohlbefinden'],
];

const FARBEN = ['var(--series-1)', 'var(--series-2)', 'var(--series-3)', '#a970d6', '#d6a23a', '#4fb3c9', '#c75b8f', '#7a8a99'];

// Taler kurz: 12.345 → „12.345“, 1.234.567 → „1,2 Mio.“
export function taler(v) {
  if (v === null || v === undefined) return '–';
  const a = Math.abs(v);
  if (a >= 1e6) return `${fmt1(v / 1e6)} Mio.`;
  return fmt(v);
}

const dez = (v, n = 2) => v.toLocaleString('de-DE', { minimumFractionDigits: n, maximumFractionDigits: n });

// waagrechte Balken 0–100 % mit Beschriftung (lesbar auch mit langen Namen)
function bars(el, list) {
  el.innerHTML = `<div class="balken">${list.map((b) => `<div class="zeile"><span>${escapeHtml(b.label)}</span><div class="meter"><span style="width:${Math.max(0, Math.min(100, b.value))}%"></span></div><b>${fmt(b.value)} %</b></div>`).join('')}</div>`;
}

const signed = (v) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${taler(Math.abs(v))}`;

export class EconomyPanel {
  constructor({ getHistory }) {
    this.getHistory = getHistory;
    this.k = null;
    this.tab = 'leistung';
    this.tabelle = false;
    $('wirtschaftBtn').addEventListener('click', () => this.toggle());
    $('wirtschaftClose').addEventListener('click', () => this.toggle(false));
    $('wirtschaftReiter').innerHTML = REITER.map(([id, name]) => `<button type="button" role="tab" class="reiter" data-tab="${id}" aria-selected="${id === this.tab}">${name}</button>`).join('');
    $('wirtschaftReiter').addEventListener('click', (e) => {
      const b = e.target.closest('button[data-tab]');
      if (!b) return;
      this.tab = b.dataset.tab;
      this.render();
    });
    $('wirtschaftTabelleBtn').addEventListener('click', () => {
      this.tabelle = !this.tabelle;
      this.render();
    });
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') this.toggle(false);
    });
  }

  get open() {
    return !$('wirtschaftPanel').hidden;
  }

  toggle(force) {
    const open = force ?? !this.open;
    $('wirtschaftPanel').hidden = !open;
    $('wirtschaftBtn').setAttribute('aria-expanded', String(open));
    if (open) this.render();
  }

  // stats.wirtschaft: System und heutige Kennzahlen
  update(w) {
    if (!w) return;
    this.k = w;
    $('wirtschaftSystem').textContent = w.name;
    $('wirtschaftWert').textContent = `${taler(w.bip)} T`;
    const saldo = $('wirtschaftSub');
    saldo.textContent = `Kasse ${taler(w.kasse)} T`;
    saldo.classList.toggle('warn', w.kasse < 0);
    $('wirtschaftBtn').title = `Wirtschaft (${w.name})\nStadtprodukt ${taler(w.bip)} Taler am Tag · Arbeitslose ${fmt1(w.arbeitslosenquote)} %\n`
      + `Gini ${dez(w.gini)} · Staatshaushalt ${signed(w.saldo)} Taler am Tag · Kasse ${taler(w.kasse)} Taler`;
    if (this.open) this.render();
  }

  // neuer Tageswert im Verlauf
  onHistory() {
    if (this.open) this.render();
  }

  days() {
    return (this.getHistory()?.tage || []).filter((d) => d.wirtschaft);
  }

  series(key, pick = (w) => w[key]) {
    return this.days()
      .map((d) => ({ x: d.tag, y: pick(d.wirtschaft), label: `Tag ${d.tag}` }))
      .filter((p) => p.y !== null && p.y !== undefined);
  }

  render() {
    const k = this.k;
    if (!k) return;
    for (const b of $('wirtschaftReiter').querySelectorAll('button')) b.setAttribute('aria-selected', String(b.dataset.tab === this.tab));
    $('wirtschaftTitel').textContent = `Wirtschaft · ${k.name}`;
    this.renderHead(k);
    $('wirtschaftTabelleBtn').textContent = this.tabelle ? 'Diagramme zeigen' : 'Als Tabelle zeigen';
    const box = $('wirtschaftInhalt');
    if (this.tabelle) {
      box.innerHTML = this.table();
      return;
    }
    const figs = this[`tab_${this.tab}`](k);
    box.innerHTML = `<div class="multiples">${figs.map((f, i) => `<figure><figcaption>${f.title}</figcaption><div id="wf${i}"></div>${f.note ? `<p class="sub">${f.note}</p>` : ''}</figure>`).join('')}</div>`;
    figs.forEach((f, i) => f.draw($(`wf${i}`)));
  }

  renderHead(k) {
    const leit = [
      ['Stadtprodukt', `${taler(k.bip)} T`, 'am Tag'],
      ['Arbeitslose', `${fmt1(k.arbeitslosenquote)} %`, `${fmt(k.offeneStellen)} offene Stellen`],
      ['Gini', dez(k.gini), k.gini < 0.25 ? 'sehr gleich' : k.gini < 0.35 ? 'eher gleich' : k.gini < 0.45 ? 'ungleich' : 'sehr ungleich'],
      ['Staatshaushalt', `${signed(k.saldo)} T`, `Kasse ${taler(k.kasse)} T`],
    ];
    if (k.planerfuellung !== undefined && k.planerfuellung !== null) leit.push(['Planerfüllung', `${fmt(k.planerfuellung)} %`, 'Soll der Planperiode']);
    if (k.konjunktur !== undefined && k.konjunktur !== null) leit.push(['Konjunktur', k.konjunktur >= 0.3 ? 'Aufschwung' : k.konjunktur <= -0.3 ? 'Abschwung' : 'ruhig', `${k.konjunktur >= 0 ? '+' : ''}${fmt(k.konjunktur * 100)} %`]);
    if (k.grundeinkommen !== undefined && k.grundeinkommen !== null) leit.push(['Grundeinkommen', `${fmt1(k.grundeinkommen)} T`, 'je Erwachsenem am Tag']);
    if (k.system === 'kommunismus') leit.push(['Zuteilung', 'nach Bedarf', 'ohne Lohn und Miete']);
    if (k.system === 'anarchie') {
      leit.push(['Zusammenhalt', `${fmt(k.zusammenhalt ?? 0)} von 100`, k.lage || '']);
      leit.push(['Teilen', 'nach Bedarf', `${fmt1(k.freiwilligOhneArbeit ?? 0)} % arbeiten freiwillig nicht`]);
    }
    $('wirtschaftLeitwerte').innerHTML = leit.map(([l, v, s]) => `<div class="leitwert"><span class="label">${l}</span><span class="wert${l === 'Staatshaushalt' && k.saldo < 0 ? ' warn' : ''}">${v}</span><span class="sub">${s}</span></div>`).join('');
  }

  line(key, opts = {}, pick) {
    return (el) => lineChart(el, this.series(key, pick), { axisLabel: (x) => `Tag ${fmt(x)}`, ...opts });
  }

  // 1 Stadtprodukt, 2 Produktion nach Branche, 3 Versorgungsgrad
  tab_leistung(k) {
    const prod = Object.entries(k.produktion || {}).sort((a, b) => b[1] - a[1]);
    const sum = prod.reduce((s, [, v]) => s + v, 0) || 1;
    const figs = [
      { title: 'Stadtprodukt (Taler am Tag)', draw: this.line('bip', { unit: 'Taler', compactAxis: true }) },
      {
        title: 'Produktion heute nach Branche (Einheiten)',
        draw: (el) => {
          el.innerHTML = '<div class="stackbox"></div><div class="legende"></div>';
          stackedBar(el.firstChild, prod.map(([n, v], i) => ({ label: `${n} (${fmt1(v)} Einheiten)`, value: Math.round((v / sum) * 100), color: FARBEN[i % FARBEN.length] })));
          el.lastChild.innerHTML = prod.map(([n, v], i) => `<span><i style="background:${FARBEN[i % FARBEN.length]}"></i>${escapeHtml(n)} ${fmt(v)}</span>`).join('');
        },
      },
      {
        title: 'Versorgungsgrad heute (%)',
        draw: (el) => bars(el, [
          { label: 'Wohnen', value: k.versorgung.wohnen },
          { label: 'Waren', value: k.versorgung.waren },
          { label: 'Schulplätze', value: k.versorgung.schule },
          { label: 'Ärzte', value: k.versorgung.arzt },
        ]),
        note: `Gesamt ${fmt(k.versorgung.gesamt)} %`,
      },
      { title: 'Warenversorgung (%)', draw: this.line('versorgung', { unit: '%', min: 0, max: 100 }, (w) => w.versorgung?.waren) },
    ];
    if (k.planerfuellung !== undefined && k.planerfuellung !== null) figs.push({ title: 'Planerfüllung (%)', draw: this.line('planerfuellung', { unit: '%', min: 0 }) });
    if (k.grundeinkommen !== undefined && k.grundeinkommen !== null) figs.push({ title: 'Grundeinkommen je Erwachsenem (Taler am Tag)', draw: this.line('grundeinkommen', { unit: 'Taler', min: 0, decimals: 1 }), note: 'folgt dem Haushalt: Überschuss hebt es, Defizit senkt es' });
    if (k.zusammenhalt !== undefined && k.zusammenhalt !== null) figs.push({ title: 'Zusammenhalt (0–100)', draw: this.line('zusammenhalt', { min: 0, max: 100 }), note: 'ab 60 Selbstverwaltung, 40–59 Spannungen, unter 40 steht die Ordnungsfrage an' });
    if (k.konjunktur !== undefined && k.konjunktur !== null) figs.push({ title: 'Konjunktur (−100 bis +100 %)', draw: this.line('konjunktur', { unit: '%', min: -100, max: 100 }, (w) => Math.round((w.konjunktur ?? 0) * 100)) });
    return figs;
  }

  // 4 Arbeitslosenquote, 5 Offene Stellen
  tab_arbeit(k) {
    return [
      { title: 'Arbeitslosenquote (%)', draw: this.line('arbeitslosenquote', { unit: '%', min: 0, decimals: 1 }), note: k.system === 'grundeinkommen' ? 'Im Grundeinkommen arbeiten manche freiwillig nicht.' : k.system === 'anarchie' ? 'In der Anarchie zählt nur, wer arbeiten will und keine Stelle findet.' : '' },
      { title: 'Offene Stellen', draw: this.line('offeneStellen', { unit: 'Stellen' }), note: `heute ${fmt(k.stellenAusbildung)} für Ausbildung, ${fmt(k.stellenStudium)} für Studierte` },
      { title: 'Unbesetzte Stellen (% aller Stellen)', draw: this.line('leerstandStellen', { unit: '%', min: 0, decimals: 1 }) },
    ];
  }

  // 6 Einkommen, 7 Gini, 8 Inflation
  tab_einkommen(k) {
    const f = k.fuenftel || [];
    const figs = [
      { title: 'Durchschnittseinkommen (Taler am Tag)', draw: this.line('einkommen', { unit: 'Taler', decimals: 1 }) },
      { title: 'Gini-Koeffizient (0 = alle gleich)', draw: this.line('gini', { min: 0, max: 0.6, decimals: 1 }) },
      {
        title: 'Anteil am Einkommen je Fünftel der Haushalte (%)',
        draw: (el) => columns(el, f.map((v, i) => ({ label: `${i + 1}. Fünftel`, short: `${i + 1}.`, value: Math.round(v) })), { width: 300, height: 110, unit: '%' }),
        note: 'vom ärmsten zum reichsten Fünftel',
      },
    ];
    if (k.inflation !== undefined && k.inflation !== null) {
      figs.push({ title: 'Inflation (% im Jahr)', draw: this.line('inflation', { unit: '%', decimals: 1 }), note: `Preisniveau ${dez(k.preisniveau, 3)} (Gründung = 1)` });
    } else {
      figs.push({ title: 'Preise', draw: (el) => { el.innerHTML = '<p class="leer">Im Kommunismus gibt es keine Preise, nur Zuteilung nach Bedarf.</p>'; } });
    }
    return figs;
  }

  // 9 Abgabenquote, 10 Staatshaushalt
  tab_staat(k) {
    const figs = [
      { title: 'Stadtkasse (Taler)', draw: this.line('kasse', { unit: 'Taler', compactAxis: true }) },
      { title: 'Saldo des Haushalts (Taler am Tag)', draw: this.line('saldo', { unit: 'Taler', compactAxis: true }), note: `heute Einnahmen ${taler(k.einnahmen)}, Ausgaben ${taler(k.ausgaben)}` },
      { title: 'Einnahmen (Taler am Tag)', draw: this.line('einnahmen', { unit: 'Taler', compactAxis: true, color: 'var(--series-3)' }) },
      { title: 'Ausgaben (Taler am Tag)', draw: this.line('ausgaben', { unit: 'Taler', compactAxis: true, color: 'var(--series-2)' }) },
    ];
    if (k.abgabenquote !== undefined && k.abgabenquote !== null) figs.push({ title: 'Abgabenquote (% des Stadtprodukts)', draw: this.line('abgabenquote', { unit: '%', min: 0, decimals: 1 }) });
    return figs;
  }

  // 11 Bauleistung, 12 Leerstand
  tab_bauen(k) {
    return [
      { title: 'Neubauten je Tag', draw: this.line('bauNeu', { unit: 'Gebäude' }), note: `heute ${fmt(k.bauNeu)} neu, ${fmt(k.bauErsetzt)} ersetzt, ${fmt(k.bauVerbessert)} aufgestockt` },
      { title: 'Ersetzte Gebäude je Tag', draw: this.line('bauErsetzt', { unit: 'Gebäude' }) },
      { title: 'Leerstand Wohnungen (%)', draw: this.line('leerstandWohnen', { unit: '%', min: 0, decimals: 1 }) },
    ];
  }

  tab_wohl(k) {
    return [
      { title: 'Zufriedenheit mit Arbeit, Einkommen und Wohnen (%)', draw: this.line('zufriedenheit', { unit: '%', min: 0, max: 100 }) },
      { title: 'Versorgungsgrad gesamt (%)', draw: this.line('versorgung', { unit: '%', min: 0, max: 100 }, (w) => w.versorgung?.gesamt) },
      { title: 'Ärztliche Versorgung (%)', draw: this.line('arzt', { unit: '%', min: 0, max: 100 }, (w) => w.versorgung?.arzt), note: `Schulplätze ${fmt(k.versorgung.schule)} %` },
    ];
  }

  table() {
    const rows = this.days().slice(-60).reverse();
    if (!rows.length) return '<p class="leer">Noch keine Tageswerte – die Tabelle füllt sich mit jedem Tag.</p>';
    const head = '<tr><th>Tag</th><th>Stadtprodukt</th><th>Arbeitslose %</th><th>Offene Stellen</th><th>Einkommen</th><th>Gini</th><th>Inflation %</th><th>Abgaben %</th><th>Saldo</th><th>Kasse</th><th>Bau neu/ersetzt</th><th>Leerstand W %</th><th>Waren %</th><th>Zufriedenheit</th></tr>';
    const body = rows.map(({ tag, wirtschaft: w }) => `<tr><td>${tag}</td><td>${taler(w.bip)}</td><td>${fmt1(w.arbeitslosenquote)}</td><td>${fmt(w.offeneStellen)}</td><td>${fmt1(w.einkommen)}</td><td>${dez(w.gini)}</td><td>${w.inflation === null || w.inflation === undefined ? '–' : fmt1(w.inflation)}</td><td>${w.abgabenquote === null || w.abgabenquote === undefined ? '–' : fmt1(w.abgabenquote)}</td><td>${signed(w.saldo)}</td><td>${taler(w.kasse)}</td><td>${fmt(w.bauNeu)}/${fmt(w.bauErsetzt)}</td><td>${fmt1(w.leerstandWohnen)}</td><td>${fmt(w.versorgung?.waren)}</td><td>${fmt(w.zufriedenheit)} %</td></tr>`).join('');
    return `<div class="tabelle"><table>${head}${body}</table></div>`;
  }
}
