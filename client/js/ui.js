// Bedienoberfläche: Kopfleiste mit Stadtinfos, Verlauf, Infofenster, Meldungen.
import { fmt, fmt1, escapeHtml } from './util.js';
import { lineChart, sparkline, columns, stackedBar } from './charts.js';

const $ = (id) => document.getElementById(id);

export const EMOTE_TEXT = {
  verliebt: 'Verliebt', liebeskummer: 'Liebeskummer', enttaeuscht: 'Enttäuscht', singen: 'Singt',
  freuen: 'Freut sich', boese: 'Böse', schlafend: 'Schläft', schwitzend: 'Schwitzt', sorglos: 'Sorglos',
  entsetzt: 'Entsetzt', fragend: 'Fragend', abweisend: 'Abweisend', benommen: 'Benommen',
};

const ORT_TEXT = { home: 'Zuhause', work: 'Bei der Arbeit', unterwegs: 'Unterwegs', freizeit: 'Zu Besuch' };

function glueckText(g) {
  if (g >= 75) return 'sehr glücklich';
  if (g >= 60) return 'zufrieden';
  if (g >= 45) return 'geht so';
  if (g >= 30) return 'unzufrieden';
  return 'unglücklich';
}

function airStatus(index) {
  if (index >= 60) return { cls: 'good', icon: '✓', text: index >= 80 ? 'sehr gut' : 'gut' };
  if (index >= 40) return { cls: 'warning', icon: '!', text: 'mäßig' };
  if (index >= 20) return { cls: 'serious', icon: '▲', text: 'schlecht' };
  return { cls: 'critical', icon: '✕', text: 'sehr schlecht' };
}

export class UI {
  constructor({ onInfoPerson, onInfoBuilding, onFollow, onOverview, onQuality }) {
    this.cb = { onInfoPerson, onInfoBuilding, onFollow, onOverview, onQuality };
    this.history = { stunden: [], tage: [] };
    this.emoteFrames = null;
    this.infoTimer = null;
    this.current = null;
    $('historieBtn').addEventListener('click', () => this.toggleHistory());
    $('historieClose').addEventListener('click', () => this.toggleHistory(false));
    $('infoClose').addEventListener('click', () => this.closeInfo());
    $('btnOverview').addEventListener('click', () => this.cb.onOverview());
    $('quality').addEventListener('change', (e) => this.cb.onQuality(e.target.value));
    $('tabelleBtn').addEventListener('click', () => {
      const t = $('historieTabelle');
      t.hidden = !t.hidden;
      $('tabelleBtn').textContent = t.hidden ? 'Als Tabelle zeigen' : 'Tabelle ausblenden';
    });
    window.addEventListener('resize', () => this.measureHud());
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        this.closeInfo();
        this.toggleHistory(false);
      }
    });
  }

  // Höhe der Kopfleiste für die Lage der Fenster darunter
  measureHud() {
    const h = $('hud').offsetHeight;
    if (h && h !== this.hudH) {
      this.hudH = h;
      document.documentElement.style.setProperty('--hud-h', `${h}px`);
    }
  }

  // Test-Tempo x1 bis x100.000 (nur zum Testen; ausgeblendet mit TEST_TEMPO=aus)
  setTempo(tempo) {
    const box = $('tempo');
    this.tempo = tempo;
    if (!tempo?.erlaubt) {
      box.hidden = true;
      return;
    }
    if (box.dataset.stufen !== tempo.stufen.join(',')) {
      for (const b of box.querySelectorAll('button')) b.remove();
      for (const f of tempo.stufen) {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'knopf';
        b.dataset.faktor = String(f);
        b.textContent = `x${fmt(f)}`;
        b.title = f === 1 ? 'Normales Tempo' : `Simulation bis zu ${fmt(f)}-mal so schnell (nur zum Testen)`;
        b.addEventListener('click', () => this.onTempo?.(f));
        box.appendChild(b);
      }
      box.dataset.stufen = tempo.stufen.join(',');
    }
    box.hidden = false;
    box.classList.toggle('schnell', tempo.faktor > 1);
    for (const b of box.querySelectorAll('button')) {
      b.setAttribute('aria-pressed', String(Number(b.dataset.faktor) === tempo.faktor));
    }
    this.setTempoIst(tempo.rate);
  }

  // Erreichtes Tempo: liegt unter der Stufe, wenn der Rechner nicht schneller kann
  setTempoIst(rate) {
    const t = this.tempo;
    if (!t?.erlaubt || !rate) return;
    const basis = t.rate / t.faktor;
    const ist = rate / basis;
    const hinten = ist < t.faktor * 0.9;
    let text = 'Test-Tempo';
    if (hinten) text += ` · erreicht x${fmt(ist)}`;
    else if (!t.figuren) text += ' · ohne Figuren';
    const label = $('tempoTitel');
    label.textContent = text;
    label.title = [
      'Nur zum Testen: beschleunigt die ganze Simulation für alle Zuschauer.',
      hinten ? `Mehr schafft der Server innerhalb seiner CPU-Grenze gerade nicht (x${fmt(ist)} statt x${fmt(t.faktor)}).` : '',
      t.figuren ? '' : 'Ab x10.000 werden keine Figuren mehr gezeigt.',
    ].filter(Boolean).join(' ');
  }

  setEmotes(assets) {
    this.emoteFrames = assets.emotes.frames;
    this.emoteSyms = null;
  }

  setInit(init) {
    $('stadtname').textContent = init.name;
    document.title = `${init.name} – Stadtsimulation`;
    this.emoteSyms = init.emotes;
    this.history = init.history || { stunden: [], tage: [] };
    this.historyDays = init.cfg.historieTage;
    $('historieTitel').textContent = `Entwicklung der letzten ${init.cfg.historieTage} Tage`;
    this.setTempo(init.cfg.tempo);
    this.updateStats(init.stats);
    this.renderHistory();
    for (const n of init.news || []) this.news(n.text, true);
  }

  // ------------------------------------------------------------------ Kopfleiste
  updateClock(z) {
    if (!z) return;
    // Schnelldurchlauf: ganze Tage ohne Uhrzeit, kein Tag-Nacht-Symbol, „Jahr x, Tag y“
    const schnell = !!z.schnelldurchlauf;
    $('zeitNormal').hidden = schnell;
    $('zeitSchnell').hidden = !schnell;
    if (schnell) {
      $('zeitSchnell').textContent = `Jahr ${fmt(z.jahr)}, Tag ${fmt(z.jahrestag)} (${z.jahreszeit})`;
      return;
    }
    $('uhr').textContent = z.uhr;
    $('tagphase').textContent = z.nacht ? '☾' : '☀';
    $('tagphase').title = z.nacht ? 'Nacht' : 'Tag';
    $('tag').textContent = fmt(z.tag);
    $('jahr').textContent = fmt(z.jahr);
    $('jahreszeit').textContent = z.jahreszeit;
  }

  updateWeather(w) {
    if (!w) return;
    const icon = { klar: '☀', heiter: '🌤', bewoelkt: '⛅', bedeckt: '☁', nebel: '🌫', niesel: '🌦', regen: '🌧', schnee: '🌨', gewitter: '⛈' }[w.typ] || '☁';
    const trocken = w.trockenzeit ? ' · Trockenzeit' : '';
    $('wetter').innerHTML = `<span aria-hidden="true">${icon}</span> ${fmt1(w.temp)} °C · ${escapeHtml(w.text)}${trocken}`;
    $('wetter').title = `Zufallswetter${w.jahreszeit ? ` im ${w.jahreszeit}` : ''}\n`
      + `Wind ${fmt(w.wind)} km/h · Bewölkung ${fmt(w.wolken)} % · Niederschlag ${fmt1(w.niederschlag)} mm`;
  }

  updateStats(s) {
    if (!s) return;
    this.stats = s;
    $('einwohner').textContent = fmt(s.einwohner);
    const l = s.leben;
    if (l) {
      // Geburten und Tode des Tages; Warnung, wenn seit 3 Tagen mehr sterben als geboren werden
      $('zuzug').textContent = l.ausgestorben ? 'ausgestorben'
        : `heute +${fmt(l.geburtenHeute)} / −${fmt(l.todeHeute)}${l.warnung ? ' ⚠' : ''}`;
      $('zuzug').classList.toggle('warn', l.warnung || l.ausgestorben);
      $('zuzug').title = `heute ${fmt(l.geburtenHeute)} geboren, ${fmt(l.todeHeute)} gestorben\n${fmt(l.paare)} Paare (${fmt(l.ehen)} verheiratet) · ${fmt(l.singles)} Singles · ${fmt(l.einsam)} einsam\n`
        + `Ø ${fmt1(l.freundeAvg)} Freunde · ${fmt(l.generationen)} Generationen · Höchststand ${fmt(l.hoechstzahl)}`
        + (l.auswandererHeute ? `\nheute ausgewandert: ${fmt(l.auswandererHeute)}` : '')
        + (l.reisende ? ` · ${fmt(l.reisende)} warten auf eine Folgestadt` : '')
        + (l.warnung ? '\nSeit 3 Tagen sterben mehr Einwohner, als geboren werden.' : '')
        + (s.zuzug.aktiv ? '' : `\nZuzug: ${s.zuzug.grund}`);
    } else {
      $('zuzug').textContent = s.zuzug.aktiv ? `+1 je Stunde · max. ${fmt(s.leistung.maxEinwohner)}` : `Zuzug pausiert: ${s.zuzug.grund}`;
      $('zuzug').classList.toggle('warn', !s.zuzug.aktiv);
    }
    $('arbeit').textContent = fmt(s.arbeit);
    $('zuhause').textContent = fmt(s.zuhause);
    $('unterwegs').textContent = fmt(s.unterwegs);
    $('arbeitSub').textContent = s.arbeitslose ? `${fmt(s.arbeitslose)} arbeitssuchend` : `${fmt(s.rentner)} in Rente`;
    const st = airStatus(s.luft.index);
    $('luft').className = `status ${st.cls}`;
    $('luft').innerHTML = `<i aria-hidden="true">${st.icon}</i><b>${st.text}</b><span>${fmt(s.luft.index)}/100</span>`;
    $('emission').textContent = `${fmt(s.emission.kgH)} kg/h`;
    $('emissionHeute').textContent = `heute ${fmt1(s.emission.heuteT)} t CO₂`;
    columns($('alter'), [
      { label: 'Kinder', short: 'K', value: s.alter[0] },
      { label: 'Schüler', short: 'S', value: s.alter[1] },
      { label: 'Ausbildung und Studium', short: 'A', value: s.alter[2] },
      { label: 'Berufstätige', short: 'B', value: s.alter[3] },
      { label: 'Rentner', short: 'R', value: s.alter[4] },
    ], { unit: 'Einwohner' });
    $('zufriedenheit').textContent = `${fmt(s.zufriedenheit)} %`;
    $('zufriedenheitMeter').style.width = `${s.zufriedenheit}%`;
    $('zufriedenheitSub').textContent = glueckText(s.zufriedenheit);
    $('dichte').textContent = `${fmt(s.bebauung.prozent)} % bebaut`;
    const [h, m, hh] = s.bebauung.wohngebaeude;
    $('gebaeude').textContent = `${fmt1(s.bebauung.dichte)} Einw. je Wohnhaus`;
    $('gebaeudeArten').textContent = `${h} Häuser · ${m} MFH · ${hh} Hochh. · ${s.bebauung.industrie} Fabr.`;
    $('gebaeudeArten').title = `${h} Einfamilienhäuser, ${m} Mehrfamilienhäuser, ${hh} Hochhäuser, ${s.bebauung.industrie} Fabriken, ${s.bebauung.versorgung ?? 0} Versorgungsgebäude, ${s.bebauung.oeffentlich ?? 0} öffentliche Gebäude`;
    this.updateSupply(s.versorgung);
    this.updateClock(s.zeit);
    this.updateWeather(s.wetter);
    // Verkehrsmittel im Verlaufsfenster
    stackedBar($('modal'), [
      { label: 'Zu Fuß', value: s.verkehr.fuss, color: 'var(--series-1)' },
      { label: 'Auto', value: s.verkehr.auto, color: 'var(--series-2)' },
      { label: 'Bahn', value: s.verkehr.bahn, color: 'var(--series-3)' },
    ]);
    $('modalLegende').innerHTML = `<span><i style="background:var(--series-1)"></i>Zu Fuß ${fmt(s.verkehr.fuss)} %</span>`
      + `<span><i style="background:var(--series-2)"></i>Auto ${fmt(s.verkehr.auto)} %</span>`
      + `<span><i style="background:var(--series-3)"></i>Bahn ${fmt(s.verkehr.bahn)} %</span>`;
    $('verkehrSub').textContent = `${s.verkehr.linien} Straßenbahnlinie${s.verkehr.linien === 1 ? '' : 'n'} · ${fmt(s.verkehr.autosAktiv)} Autos gerade unterwegs`;
    $('serverCpu').textContent = `${fmt1(s.leistung.cpu)} % (Grenze ${fmt(s.leistung.limit)} %)`;
    this.measureHud();
  }

  updateSupply(v) {
    if (!v) return;
    const n = v.nahrung;
    $('nahrung').textContent = `${fmt1(n.tage)} Tage`;
    $('nahrung').classList.toggle('warn', n.mangel > 0);
    $('stromWasser').textContent = `Strom ${fmt(v.strom.auslastung)} % · Wasser ${fmt(v.wasser.auslastung)} %`;
    $('stromWasser').classList.toggle('warn', v.strom.mangel > 0 || v.wasser.mangel > 0);
    const mangel = [
      n.mangel > 0 ? `Nahrung fehlt (${fmt(n.mangel)} %)` : '',
      v.strom.mangel > 0 ? `Strom fehlt (${fmt(v.strom.mangel)} %)` : '',
      v.wasser.mangel > 0 ? `Wasser fehlt (${fmt(v.wasser.mangel)} %)` : '',
      v.muell.ueberfaellig.length ? `Müll liegt: ${v.muell.ueberfaellig.join(', ')}` : '',
    ].filter(Boolean);
    $('versorgungSub').textContent = mangel.length ? mangel.join(' · ') : `${fmt(n.bauern)} Bauern · Ernte ×${fmt1(n.erntefaktor)}`;
    $('versorgungSub').classList.toggle('warn', mangel.length > 0);
    const g = v.gestern;
    const sign = (x) => `${x > 0 ? '+' : ''}${fmt1(x)}`;
    const bil = g
      ? `\nTagesbilanz gestern (Erzeugung − Verbrauch):\n`
        + `Nahrung ${sign(g.nahrung.erzeugt - g.nahrung.verbraucht)} (fehlend ${fmt1(g.nahrung.fehlend)}, verdorben ${fmt1(g.nahrung.verfallen)})\n`
        + `Wasser ${sign(g.wasser.erzeugt - g.wasser.verbraucht)} · Strom ${sign(g.strom.erzeugt - g.strom.verbraucht)}\n`
        + `Abwasser ${fmt1(g.abwasser.erzeugt)}, davon geklärt ${fmt1(g.abwasser.verbraucht)}\n`
        + `Müll ${fmt1(g.muell.erzeugt)} angefallen, ${fmt1(g.muell.verbraucht)} abgeholt`
      : '';
    $('versorgungKachel').title = `Nahrungsvorrat ${fmt1(n.vorrat)} von ${fmt1(n.kapazitaet)} (${fmt(n.lager)} Lager zu je 3 Tagesbedarfen)\n`
      + `${fmt(n.bauern)} Bauern (Soll ${fmt(n.bauernSoll)} = 1/5 der Einwohner), Erntefaktor ${fmt1(n.erntefaktor)}\n`
      + `${fmt(v.strom.anlagen)} Kraftwerk${v.strom.anlagen === 1 ? '' : 'e'}, Bedarf ${fmt(v.strom.auslastung)} % der Leistung\n`
      + `${fmt(v.wasser.anlagen)} Stadtwerke, Bedarf ${fmt(v.wasser.auslastung)} % der Leistung${v.wasser.klaerwerk ? ', Klärwerk vorhanden' : ''}\n`
      + `Müll liegt: ${fmt(v.muell.liegt)}${bil}`;
  }

  // ------------------------------------------------------------------ Verlauf
  addHistory(ev, render = true) {
    if (ev.stunde) {
      this.history.stunden.push(ev.stunde);
      if (this.history.stunden.length > 168) this.history.stunden.shift();
    }
    if (ev.tag) {
      this.history.tage.push(ev.tag);
      while (this.history.tage.length > this.historyDays) this.history.tage.shift();
    }
    if (render) this.renderHistory();
  }

  series() {
    const tage = this.history.tage;
    if (tage.length >= 2) {
      const lab = (d) => `Tag ${d.tag}${d.datum ? ` (${new Date(`${d.datum}T12:00:00`).toLocaleDateString('de-DE')})` : ''}`;
      return {
        mode: 'tage',
        einwohner: tage.map((d) => ({ x: d.tag, y: d.einwohner, label: lab(d) })),
        glueck: tage.map((d) => ({ x: d.tag, y: d.zufriedenheit, label: lab(d) })),
        luft: tage.map((d) => ({ x: d.tag, y: d.luft, label: lab(d) })),
        emission: tage.map((d) => ({ x: d.tag, y: d.emission_t, label: lab(d) })),
        strom: tage.map((d) => ({ x: d.tag, y: d.strom ?? 0, label: lab(d) })),
        nahrung: tage.map((d) => ({ x: d.tag, y: d.nahrung ?? 0, label: lab(d) })),
        axis: (x) => `Tag ${fmt(x)}`,
        rows: tage,
      };
    }
    const st = this.history.stunden;
    const dayMs = 86400000;
    const lab = (d) => `Tag ${Math.floor(d.t / dayMs) + 1}, ${Math.floor((d.t % dayMs) / 3600000)}:00 Uhr`;
    return {
      mode: 'stunden',
      einwohner: st.map((d) => ({ x: d.t / 3600000, y: d.einwohner, label: lab(d) })),
      glueck: st.map((d) => ({ x: d.t / 3600000, y: d.zufriedenheit, label: lab(d) })),
      luft: st.map((d) => ({ x: d.t / 3600000, y: d.luft, label: lab(d) })),
      emission: st.map((d) => ({ x: d.t / 3600000, y: d.emission, label: lab(d) })),
      strom: st.map((d) => ({ x: d.t / 3600000, y: d.strom ?? 0, label: lab(d) })),
      nahrung: st.map((d) => ({ x: d.t / 3600000, y: d.nahrung ?? 0, label: lab(d) })),
      axis: (x) => `${fmt(x)} h`,
      rows: st,
    };
  }

  renderHistory() {
    const s = this.series();
    sparkline($('spark'), s.einwohner.map((p) => p.y));
    const n = s.mode === 'tage' ? s.rows.length : 0;
    $('historieSub').textContent = s.mode === 'tage' ? `${n} Tage` : 'Stundenwerte';
    if ($('historiePanel').hidden) return;
    lineChart($('chartEinwohner'), s.einwohner, { unit: 'Einwohner', axisLabel: s.axis, compactAxis: true });
    lineChart($('chartGlueck'), s.glueck, { unit: '%', min: 0, max: 100, axisLabel: s.axis });
    lineChart($('chartLuft'), s.luft, { unit: 'von 100', min: 0, max: 100, axisLabel: s.axis });
    lineChart($('chartEmission'), s.emission, { unit: s.mode === 'tage' ? 't CO₂ pro Tag' : 'kg/h', decimals: s.mode === 'tage' ? 1 : 0, axisLabel: s.axis });
    $('emissionTitel').textContent = s.mode === 'tage' ? 'Emission (t CO₂ pro Tag)' : 'Emission (kg/h)';
    lineChart($('chartStrom'), s.strom, { unit: '%', min: 0, axisLabel: s.axis });
    lineChart($('chartNahrung'), s.nahrung, { unit: 'Tage', min: 0, decimals: 1, axisLabel: s.axis });
    // Tabellenansicht
    const rows = s.rows.slice(-60).reverse();
    const head = s.mode === 'tage'
      ? '<tr><th>Tag</th><th>Einwohner</th><th>Zufriedenheit</th><th>Luft</th><th>Emission (t)</th><th>Hochhäuser</th><th>Bahn %</th><th>Bauern</th><th>Nahrung (Tage)</th><th>Bilanz Nahrung</th><th>Strom %</th></tr>'
      : '<tr><th>Zeit</th><th>Einwohner</th><th>Zufriedenheit</th><th>Luft</th><th>Emission (kg/h)</th><th>Nahrung (Tage)</th><th>Strom %</th><th>Wasser %</th></tr>';
    const body = rows.map((d) => (s.mode === 'tage'
      ? `<tr><td>${d.tag}</td><td>${fmt(d.einwohner)}</td><td>${fmt(d.zufriedenheit)} %</td><td>${fmt(d.luft)}</td><td>${fmt1(d.emission_t)}</td><td>${fmt(d.hochhaeuser)}</td><td>${fmt(d.bahn)}</td><td>${fmt(d.bauern ?? 0)}</td><td>${fmt1(d.nahrung ?? 0)}</td><td>${fmt1(d.nahrung_bilanz ?? 0)}</td><td>${fmt(d.strom ?? 0)}</td></tr>`
      : `<tr><td>${Math.floor(d.t / 3600000)} h</td><td>${fmt(d.einwohner)}</td><td>${fmt(d.zufriedenheit)} %</td><td>${fmt(d.luft)}</td><td>${fmt(d.emission)}</td><td>${fmt1(d.nahrung ?? 0)}</td><td>${fmt(d.strom ?? 0)}</td><td>${fmt(d.wasser ?? 0)}</td></tr>`)).join('');
    $('historieTabelle').innerHTML = `<table>${head}${body}</table>`;
  }

  toggleHistory(force) {
    const p = $('historiePanel');
    const open = force ?? p.hidden;
    p.hidden = !open;
    $('historieBtn').setAttribute('aria-expanded', String(open));
    if (open) this.renderHistory();
  }

  // ------------------------------------------------------------------ Info-Fenster
  emoteIcon(key) {
    const sym = this.emoteSyms?.[key];
    const f = sym && this.emoteFrames?.[sym];
    if (!f) return '';
    return `<span class="emote" style="background-position:-${f[0]}px -${f[1]}px" role="img" aria-label="${EMOTE_TEXT[key] || ''}"></span>`;
  }

  personRow(p) {
    const thought = p.gedanke ? this.emoteIcon(p.gedanke) : '';
    return `<li><button class="person" data-id="${p.id}">
      <span class="name">${escapeHtml(p.name)}</span>
      <span class="meta">${fmt(p.alter)} Tage · ${escapeHtml(p.beruf)} · ${ORT_TEXT[p.ort] || ''}</span>
      <span class="glueck" title="Glück ${fmt(p.glueck)} %"><span style="width:${p.glueck}%"></span></span>${thought}
    </button></li>`;
  }

  showInfo(info, kind) {
    this.current = { info, kind };
    const box = $('infoInhalt');
    let html = '';
    const row = (k, v) => (v === null || v === undefined || v === '' ? '' : `<dt>${k}</dt><dd>${v}</dd>`);
    if (info.typ === 'person') {
      html += `<h2>${escapeHtml(info.titel)}</h2><p class="untertitel">${escapeHtml(info.beruf)}</p>`;
      html += `<div class="stimmung">${info.gedanke ? this.emoteIcon(info.gedanke) : ''}<div><b>${glueckText(info.glueck)}</b> (${fmt(info.glueck)} %)<div class="meter"><span style="width:${info.glueck}%"></span></div>${info.gedanke ? `<small>Gedanke: ${EMOTE_TEXT[info.gedanke]}</small>` : ''}</div></div>`;
      html += '<dl>';
      html += row('Alter', `${fmt1(info.alter)} Tage (${info.lebensphase})`);
      html += row('Tätigkeit', escapeHtml(info.taetigkeit));
      html += row('Arbeitgeber', info.arbeitgeber ? escapeHtml(info.arbeitgeber) : null);
      html += row('Schicht', info.arbeitgeber ? info.schicht : null);
      html += row('Wohnort', info.wohnort ? escapeHtml(info.wohnort) : 'ohne Wohnung');
      html += row('Einkommen', info.einkommen !== undefined ? `${fmt(info.einkommen)} Taler am Tag${info.haushaltseinkommen ? ` · Haushalt ${fmt(info.haushaltseinkommen)} je Kopf` : ''}` : null);
      html += row('Arbeitsweg', info.verkehrsmittel !== '–' ? `${info.verkehrsmittel}${info.pendelzeit ? `, ${fmt(info.pendelzeit)} s` : ''}` : null);
      html += row('Schule', info.schule ? escapeHtml(info.schule) : null);
      html += row('Partner/in', info.partner ? `${escapeHtml(info.partner)} ${this.emoteIcon('verliebt')}` : null);
      html += row('Familienstand', info.familienstand ?? null);
      html += row('Kinder', info.kinder?.length ? info.kinder.map(escapeHtml).join(', ') : null);
      html += row('Freunde', info.freunde !== undefined ? `${fmt(info.freunde)} Freunde · ${fmt(info.bekannte)} Bekannte` : null);
      html += row('Lebenserwartung', info.lebensdauer ? `${fmt(info.lebensdauer)} Tage` : null);
      const e = info.eigenschaften;
      if (e) {
        html += row('Interessen', e.interessen.map(escapeHtml).join(', '));
        html += row('Eigenschaften', `Geselligkeit ${fmt(e.geselligkeit)} · Begabung ${fmt(e.begabung)} · Fitness ${fmt(e.fitness)} · Ehrgeiz ${fmt(e.ehrgeiz)} · Familienwunsch ${fmt(e.familienwunsch)}${e.gesetzestreue !== undefined ? ` · Gesetzestreue ${fmt(e.gesetzestreue)} · Gier ${fmt(e.gier)}` : ''}`);
      }
      const a = info.akte;
      const akte = [];
      if (info.superheld) akte.push('Superheld');
      if (info.krank) akte.push('krank');
      if (a?.haftBis) akte.push(`in Haft bis Tag ${fmt(a.haftBis)}`);
      if (a?.dienstBis) akte.push(`Sozialdienst bis Tag ${fmt(a.dienstBis)}`);
      if (a?.vorstrafeBis) akte.push(`vorbestraft bis Tag ${fmt(a.vorstrafeBis)}`);
      if (a?.opfer) akte.push('Opfer einer Straftat');
      html += row('Besonderes', akte.length ? akte.join(' · ') : null);
      if (info.rat) html += row('Stadtrat', `${escapeHtml(info.rat.rolle)} · Beliebtheit ${fmt(info.rat.beliebtheit)}${info.rat.gedanke ? ` · denkt: „${escapeHtml(info.rat.gedanke)}“` : ''}`);
      const u = info.ueberzeugungen;
      if (u) html += row('Überzeugungen', `${escapeHtml(u.richtung)} · ${u.werte.map((w) => `${escapeHtml(w.name)} ${fmt(w.wert)}`).join(' · ')} · Sturheit ${fmt(u.sturheit)}`);
      html += '</dl>';
      html += '<button id="followBtn" class="knopf">Folgen</button>';
    } else if (info.typ === 'gebaeude') {
      html += `<h2>${escapeHtml(info.titel)}</h2><p class="untertitel">${escapeHtml(info.art)} · ${escapeHtml(info.adresse)} · ${escapeHtml(info.viertel)}</p><dl>`;
      if (info.art === 'Wohngebäude') {
        html += row('Einwohner', `${fmt(info.einwohner)} von ${fmt(info.kapazitaet)}`);
        html += row('Davon berufstätig', fmt(info.arbeiter));
        html += row('Gerade zuhause', fmt(info.zuhause));
      } else {
        html += row('Aufgabe', info.funktion ? escapeHtml(info.funktion) : null);
        html += row('Arbeiter', `${fmt(info.arbeiter)} von ${fmt(info.jobs)} Stellen`);
        html += row('Gerade anwesend', fmt(info.anwesend));
        html += row('Im Homeoffice', info.homeoffice ? fmt(info.homeoffice) : null);
        html += row('Emission', info.emission === null || info.emission === undefined ? null : `${fmt(info.emission)} kg/h`);
      }
      html += row('Ø Glück', info.glueck !== null ? `${fmt(info.glueck)} % (${glueckText(info.glueck)})` : null);
      html += row('Luftqualität', `${fmt(info.luft)}/100 (${airStatus(info.luft).text})`);
      html += row('Zustand', info.zustand !== undefined ? `${fmt(info.zustand)} %${info.zustand <= 30 ? ' (wird bald ersetzt)' : ''}` : null);
      html += '</dl>';
      if (info.schluessel === 'forschungszentrum') html += '<button id="forschungOeffnen" class="knopf primaer">Forschungsweg wählen</button>';
      if (info.schluessel === 'rathaus') html += '<button id="politikOeffnen" class="knopf primaer">Politik ansehen</button>';
      if (info.personen?.length) html += `<h3>${info.art === 'Wohngebäude' ? 'Bewohner' : 'Belegschaft'}</h3><ul class="personen">${info.personen.map((p) => this.personRow(p)).join('')}</ul>`;
    } else if (info.typ === 'fahrzeug') {
      html += `<h2>${escapeHtml(info.titel)}</h2><p class="untertitel">${escapeHtml(info.linie)} · Zug ${info.fahrzeug} von ${info.fahrzeuge}</p><dl>`;
      html += row('Fahrgäste', `${fmt(info.fahrgaeste)} von ${fmt(info.kapazitaet)}`);
      html += row('Halte', info.haltestellen.map(escapeHtml).join(' · '));
      html += '</dl>';
      if (info.personen?.length) html += `<h3>Fahrgäste</h3><ul class="personen">${info.personen.map((p) => this.personRow(p)).join('')}</ul>`;
    } else if (info.typ === 'station') {
      html += `<h2>${escapeHtml(info.titel)}</h2><p class="untertitel">${escapeHtml(info.art)}</p><dl>`;
      html += row('Linien', info.linien.map(escapeHtml).join('<br>'));
      html += row('Wartende', fmt(info.wartend));
      html += '</dl>';
    }
    box.innerHTML = html;
    $('info').hidden = false;
    box.querySelectorAll('button.person').forEach((b) => b.addEventListener('click', () => this.cb.onInfoPerson(Number(b.dataset.id))));
    $('followBtn')?.addEventListener('click', () => this.cb.onFollow(info.id));
    $('forschungOeffnen')?.addEventListener('click', () => this.onResearch?.());
    $('politikOeffnen')?.addEventListener('click', () => this.onPolitics?.());
  }

  closeInfo() {
    $('info').hidden = true;
    this.current = null;
    this.onClose?.();
  }

  // ------------------------------------------------------------------ Sonstiges
  news(text, quiet = false) {
    const box = $('news');
    const item = document.createElement('div');
    item.className = 'meldung';
    item.textContent = text;
    box.prepend(item);
    while (box.children.length > 3) box.lastChild.remove();
    setTimeout(() => item.classList.add('weg'), quiet ? 4000 : 10000);
    setTimeout(() => item.remove(), quiet ? 4600 : 10600);
  }

  /** Pause aller Städte nach einem Speicherfehler. */
  pause(p) {
    $('pauseBanner').hidden = !p.pausiert;
    $('pauseGrund').textContent = p.fehler || '';
  }

  /** Umschalter, wenn mehrere Städte laufen. */
  setCities(list, current) {
    const sel = $('stadtwahl');
    sel.hidden = list.length < 2;
    if (sel.hidden) return;
    sel.innerHTML = list.map((s) => `<option value="${s.id}">${s.name.replace(/[<&>"]/g, '')}</option>`).join('');
    sel.value = String(current ?? list[0].id);
    sel.onchange = () => { location.href = `/stadt/${sel.value}/`; };
  }

  connection(ok, text) {
    const c = $('verbindung');
    c.hidden = ok;
    if (text) c.textContent = text;
  }

  perf(p, settings, level) {
    $('perfFps').textContent = `${fmt(p.fps)} fps`;
    $('perfLast').textContent = `${fmt(p.load * 100)} %`;
    $('perfStufe').textContent = settings.name;
    void level;
  }

  loading(done, total, text) {
    const l = $('loading');
    if (done === null) {
      l.classList.add('fertig');
      setTimeout(() => (l.hidden = true), 600);
      return;
    }
    $('ladeText').textContent = text || `Lade Modelle … ${done}/${total}`;
    $('ladeBalken').style.width = `${(done / Math.max(1, total)) * 100}%`;
  }
}
