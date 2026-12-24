# CitySimulation

Eine dauerhaft laufende Stadtsimulation mit den Kenney-Assets. Sie läuft in einem
Docker-Container auf einem Raspberry Pi 3 (1 GB RAM, ohne Desktop) oder schneller, auch auf
einem Linux-PC mit x86-64 ([Schnellstart auf dem Linux-PC](#schnellstart-auf-dem-linux-pc-x86-64)),
und wird im Browser angezeigt. Simulation und Webserver sind ein einzelnes, sparsames
Rust-Programm; die Ansicht im Browser ist JavaScript mit three.js.

> Die erste Fassung mit Node.js-Server liegt im Branch `FirstSimulation`.
> Dieser Branch (`NextSimulation`) ist die Neuumsetzung in Rust.
Aus einem kleinen Dorf mit Einfamilienhäusern wird mit der Zeit eine Stadt mit
Mehrfamilienhäusern, Hochhäusern, Industrie, Ringbahn und Straßenbahnen.

![Übersicht aus der Vogelperspektive](docs/uebersicht.jpg)

| Nahansicht mit Gedankenblasen | Nacht | Verlauf und Infofenster |
|---|---|---|
| ![Nahansicht](docs/nahansicht.jpg) | ![Nacht](docs/nacht.jpg) | ![Verlauf](docs/verlauf.jpg) |

**Schnellstart:** [Raspberry Pi 3](#schnellstart-auf-dem-raspberry-pi-3) ·
[Linux-PC](#schnellstart-auf-dem-linux-pc-x86-64)

## Schnellstart auf dem Raspberry Pi 3

Voraussetzung: Raspberry Pi OS Lite (32 oder 64 Bit) mit Docker und dem Compose-Plugin
(`curl -fsSL https://get.docker.com | sh`).

SD-Karte: mindestens 16 GB, besser 32 GB. Eine Markenkarte der Klasse A1 oder A2 ist
deutlich schneller beim Bauen und hält das häufige Schreiben besser aus.

1. Swap vergrößern, weil das Rust-Programm beim ersten Start auf dem Pi übersetzt wird
   (1 GB RAM reichen dafür nicht). Siehe [Swap einrichten](#swap-einrichten).
2. Projekt holen:
   ```bash
   git clone https://github.com/Codexzier/CitySimulation.git
   cd CitySimulation
   git checkout NextSimulation
   ```
3. Kennwort festlegen: Beispieldatei kopieren und hinter `ADMIN_KENNWORT=` das Kennwort
   der Einrichtungsseite eintragen (siehe [Kennwort und Schlüssel](#kennwort-und-schlüssel-in-env)):
   ```bash
   cp -n .env.example .env
   nano .env
   ```
4. Starten:
   ```bash
   docker compose up -d --build
   ```
   Der erste Bau dauert auf dem Pi 3 lange. Danach startet der Container in Sekunden.
5. Im Browser öffnen: `http://<IP-des-Raspberry-Pi>:8080`. Beim ersten Start erscheint
   die [Einrichtungsseite](#einrichtungsseite); die Städte starten erst mit
   „Städte gründen“.

**Schneller: Image auf dem PC bauen und auf den Pi kopieren**

1. Auf dem PC (Docker mit Buildx) einmalig die ARM-Emulation einrichten:
   ```bash
   docker run --privileged --rm tonistiigi/binfmt --install arm64,arm
   ```
2. Image bauen. `linux/arm64` für 64-Bit-Raspberry-Pi-OS, `linux/arm/v7` für 32 Bit:
   ```bash
   docker buildx build --platform linux/arm64 -t citysimulation:latest \
     --output type=docker,dest=citysimulation.tar .
   ```
3. Auf den Pi kopieren und laden:
   ```bash
   scp citysimulation.tar pi@<IP>:~
   ssh pi@<IP> 'docker load -i citysimulation.tar'
   ```
4. Auf dem Pi im Projektordner ohne `--build` starten: `docker compose up -d`

Der Spielstand (Version 4) enthält alle Städte in einer Datei. Jeder Speichervorgang
schreibt einen neuen Stand mit Zeitstempel nach `./data/spielstaende/welt-<Zeit>.json.gz`;
die letzten 10 Stände bleiben als Sicherung. Gespeichert wird alle 60 Minuten
(`SPEICHER_MINUTEN`, 1–240) und beim Stoppen (`docker compose down`). Nach einem
Neustart laufen die Städte dort weiter, wo sie aufgehört haben.

Ein Spielstand der Version 3 (`./data/stadt.json.gz`, auch aus der Node-Fassung
`FirstSimulation`) wird beim Start übernommen und als Stadt 1 weitergeführt; nach dem
ersten Speichern heißt die alte Datei `stadt-v3.json.gz`.

Schlägt das Speichern fehl (z. B. Speicherkarte voll), pausieren alle Städte sofort und
es gibt keinen weiteren Speicherversuch. Nach der Behebung setzt „Fortsetzen“ auf der
Einrichtungsseite die Städte fort und speichert sofort.

### Swap einrichten

Aktuelles Raspberry Pi OS nutzt bereits zram (`/dev/zram0`, etwa 900 MB komprimierter
Swap im Arbeitsspeicher). Das reicht für den Bau nicht. Zusätzlich kommt eine Swap-Datei
mit 2 GB auf die SD-Karte:

1. Datei anlegen:
   ```bash
   sudo fallocate -l 2G /swapfile
   ```
   Falls `fallocate` einen Fehler meldet, stattdessen:
   ```bash
   sudo dd if=/dev/zero of=/swapfile bs=1M count=2048
   ```
2. Rechte setzen, damit nur root die Datei lesen kann:
   ```bash
   sudo chmod 600 /swapfile
   ```
3. Als Swap formatieren:
   ```bash
   sudo mkswap /swapfile
   ```
4. Einschalten:
   ```bash
   sudo swapon --priority 10 /swapfile
   ```
5. Nach einem Neustart automatisch einschalten:
   ```bash
   echo '/swapfile none swap sw,pri=10 0 0' | sudo tee -a /etc/fstab
   ```
6. Prüfen:
   ```bash
   cat /proc/swaps
   ```
   Dort stehen jetzt `/dev/zram0` und `/swapfile`. zram hat die Priorität 100 und wird
   zuerst genutzt; die Datei springt erst ein, wenn zram voll ist.

Älteres Raspberry Pi OS ohne zram (in `/proc/swaps` steht `/var/swap`): in
`/etc/dphys-swapfile` `CONF_SWAPSIZE=2048` setzen, dann
`sudo dphys-swapfile swapoff && sudo dphys-swapfile setup && sudo dphys-swapfile swapon`.

**Optional: Ein USB-Stick entlastet die SD-Karte.** Swap und Docker-Daten schreiben viel.
Wer einen USB-Stick dauerhaft einhängt (z. B. unter `/mnt/usb`, Eintrag in `/etc/fstab`),
kann beides dorthin legen:

- Swap-Datei: die Schritte oben mit `/mnt/usb/swapfile` statt `/swapfile` ausführen.
- Docker-Daten: in `/etc/docker/daemon.json` `{ "data-root": "/mnt/usb/docker" }`
  eintragen und Docker neu starten (`sudo systemctl restart docker`). Vorhandene Images
  müssen danach neu gebaut oder geladen werden.

## Schnellstart auf dem Linux-PC (x86-64)

Auf einem Linux-PC (z. B. Ubuntu oder Debian) startest und beendest du die Simulation im
Terminal, ohne oder mit Docker. Sie ist dann nur von diesem Rechner aus erreichbar
(`http://localhost:8080`), nicht im Heimnetz. Die TFT-Anzeige startet am PC nicht.

1. **Voraussetzungen** einmalig installieren, je nach Weg:
   - Ohne Docker: Git, Node.js 18 oder neuer, C-Compiler und Rust.
     ```bash
     sudo apt install git nodejs npm build-essential curl
     curl --proto '=https' -sSf https://sh.rustup.rs | sh
     ```
     Danach ein neues Terminal öffnen. `node --version` muss 18 oder höher zeigen
     (Ubuntu 22.04 bringt eine zu alte Fassung mit, dann Node.js von
     [nodejs.org](https://nodejs.org) installieren).
   - Mit Docker: Docker mit dem Compose-Plugin; danach ab- und wieder anmelden, damit der
     eigene Benutzer Docker nutzen darf.
     ```bash
     sudo apt install git curl
     curl -fsSL https://get.docker.com | sh
     sudo usermod -aG docker $USER
     ```
2. **Projekt holen:**
   ```bash
   git clone https://github.com/Codexzier/CitySimulation.git
   cd CitySimulation
   git checkout NextSimulation
   ```
3. **`.env` anlegen:** Beispieldatei kopieren, hinter `ADMIN_KENNWORT=` das Kennwort der
   [Einrichtungsseite](#einrichtungsseite) eintragen (siehe
   [Kennwort und Schlüssel](#kennwort-und-schlüssel-in-env)), in `nano` mit Strg+O und
   Enter speichern und mit Strg+X schließen. Danach die Werte für den PC anhängen:
   ```bash
   cp -n .env.example .env
   nano .env
   cat >> .env <<EOT
   ADRESSE=127.0.0.1
   DOCKER_CPUS=$(nproc)
   DOCKER_RAM=2g
   EOT
   ```
   `ADRESSE=127.0.0.1` gibt den Port nur für diesen Rechner frei, `DOCKER_CPUS` erlaubt
   Docker alle Kerne (die eigentliche Grenze stellst du auf der Einrichtungsseite ein),
   `DOCKER_RAM` ist die Obergrenze des Arbeitsspeicher-Reglers. Ohne diese Zeilen gelten
   bei Docker die Werte für den Pi (im ganzen Netz, 4 Kerne, 256 MB).
4. **Starten** im Projektordner:
   - Ohne Docker:
     ```bash
     ./scripts/start-lokal.sh
     ```
     Beim ersten Mal holt das Skript three.js, packt die Modelle aus und übersetzt das
     Programm (einige Minuten), danach startet es in Sekunden. Das Terminal bleibt offen,
     solange die Simulation läuft.
   - Mit Docker:
     ```bash
     docker compose up -d --build
     ```
     Der Container läuft im Hintergrund, auch nach dem Schließen des Terminals, und
     startet nach einem Neustart des PCs von selbst wieder, bis du ihn beendest.
     Ausgaben ansehen: `docker compose logs -f` (Strg+C schließt nur die Anzeige).
5. **Im Browser öffnen:** `http://localhost:8080`. Beim ersten Start erscheint die
   [Einrichtungsseite](#einrichtungsseite); die Städte starten mit „Städte gründen“.
6. **Beenden:**
   - Ohne Docker: Strg+C im Terminal.
   - Mit Docker: im Projektordner
     ```bash
     docker compose down
     ```

   Vorher werden alle Städte gespeichert (`./data/spielstaende/`); beim nächsten Start
   laufen sie dort weiter.

- Anderer Port: `PORT=8090` in `.env` eintragen, dann `http://localhost:8090`. Ohne
  Docker gehen alle [Einstellungen](#weitere-einstellungen) auch beim Aufruf, z. B.
  `PORT=8090 ./scripts/start-lokal.sh`.
- Neue Fassung holen: `git pull`, dann wie in Schritt 4 neu starten.
- Mit Docker gehören die Dateien in `./data` dem Benutzer im Container; zum Löschen
  `sudo rm -rf data`.

## Was die Simulation macht

**Ansicht und Steuerung**
- Startansicht: die ganze Stadt aus der Vogelperspektive. Wird das Leistungsbudget
  (Standard 30 %) im Browser überschritten, senkt die Ansicht zuerst Bildrate und
  Detailstufe und zeigt notfalls einen Ausschnitt statt der ganzen Stadt.
- Mausrad: Zoom genau zu der Stelle, auf die der Mauszeiger zeigt.
- Linke Maustaste ziehen: verschieben · rechte Maustaste (oder Shift) ziehen: drehen ·
  Tasten: Pfeile/WASD, Q/E, +/−, Esc. Touch: ziehen und mit zwei Fingern zoomen/drehen.
- Klick auf ein **Wohnhaus**: Einwohner, Berufstätige, Glück, Bewohnerliste.
  Klick auf eine **Fabrik** oder ein **Versorgungsgebäude**: Aufgabe, Arbeiter, Anwesende,
  Emission, Belegschaft.
  Klick auf eine **Person** oder ein **Auto**: Name, Alter, Lebensphase, Beruf oder Schule,
  Arbeitgeber, Wohnort, Familienstand, Partner, Kinder, Freunde, Interessen,
  Eigenschaften, Glückszustand, aktueller Gedanke, Arbeitsweg – mit „Folgen“-Knopf.
  Klick auf eine **Bahn**: Linie, Fahrgäste. Klick auf einen **Bahnsteig**: Linien, Wartende.
  Klick auf das **Forschungszentrum** oder die Kachel „Forschung“: Fenster
  „Forschungsweg wählen“.

**Infoleiste oben**
- Anzahl Einwohner mit Geburten und Toden des Tages (Tooltip: Paare, Ehen, Singles,
  Freunde, Generationen; Warnung, wenn seit 3 Tagen mehr sterben als geboren werden),
  bei der Arbeit, zuhause, unterwegs
- Luftqualität (Index 0–100 mit Ampel-Symbol) und Emission (kg CO₂/h, Tagessumme)
- Versorgung: Nahrungsvorrat in Tagen, Auslastung von Strom und Wasser, Mangel und
  liegen gebliebener Müll (Tooltip: Tagesbilanzen von gestern)
- Forschung: Fortschritt der laufenden Forschung (Klick öffnet den Technologiebaum)
- Gesellschaft: Lebensphasen (Kinder, Schüler, Ausbildung/Studium, Beruf, Rente),
  Zufriedenheit, Bebauungsdichte
- Stadtlage: Ruhig, Vorwarnung oder laufende Katastrophe, Anteil der Kranken (Klick öffnet
  Ereignislog und Katastrophen)
- Verlauf: Klick öffnet die Entwicklung der letzten 300 Tage (Einwohner, Zufriedenheit,
  Luftqualität, Emission, Strombedarf, Nahrungsvorrat, Verkehrsmittel; auch als Tabelle)

**Einwohnerleben**
- Start mit 500 Bürgern in Haushalten: Familien mit Kindern, Paare, Singles, Rentner.
  Danach wächst die Stadt nur durch Geburten (`ZUZUG_MODUS=aus`); `selten` lässt
  höchstens einen Zuzug am Tag zu (nur bei freier Wohnung und Stelle), `stuendlich`
  das frühere Verhalten.
- Jeder Einwohner hat feste Eigenschaften 0–100 (Geselligkeit, Beschäftigung, Begabung,
  Fitness, Ehrgeiz, Familienwunsch) und 1–2 Interessen (Technik, Handwerk, Musik,
  Bildung, Sport). Kinder erben das Mittel der Eltern ± 10; jede Eigenschaft ist zu
  25 % eine eigene Prägung.
- Lebensdauer 60–100 Tage, mit hoher Fitness länger; Forschung (Medizin) verlängert sie.
- Lebensphasen: Kind (6 Tage, bleibt zu Hause), Schule (10 Tage, 5 Stunden am Tag),
  Ausbildung im Betrieb (4–5 Tage) oder Studium an der Universität (6–8 Tage, mit
  Begabung ab 65 und Ehrgeiz ab 50), Beruf bis 85 % der eigenen Lebensdauer, dann Rente.
  Bei sehr kurzer Lebensdauer schrumpft die Jugend anteilig.
- Rathaus, Schulen (je 250 Schüler eine) und Universität (ab 30 geeigneten Schülern)
  baut die Stadt selbst; Lehrkräfte und Verwaltung sind normale Stellen.
- Beziehungen: Nähe 0–100 zu Kollegen, Mitschülern, Nachbarn und Leuten im Park.
  Passende Menschen (gleiche Interessen, ähnliches Alter, ähnliche Geselligkeit) kommen
  sich näher, unpassende streiten sich; ohne Treffen kühlen Beziehungen ab. Höchstens
  12 Bekannte und 8 Freunde. Weniger als 2 Freunde ohne Partner macht einsam (−10 Glück).
- Partner finden sich ab Nähe 55 und Passung 45 (Altersabstand höchstens 15 Tage),
  ziehen nach einem Tag zusammen und heiraten nach 3 Tagen bei Nähe ab 75. Unter Nähe 30
  trennen sie sich.
- Kinder: Paare im fruchtbaren Alter (Berufsstart bis 65 % der Lebensdauer) bekommen
  bis zu ihrem Kinderwunsch Kinder (25 % je Tag, mindestens 2 Tage Abstand). Glückliche
  Paare wünschen sich ein Kind mehr, unglückliche eins weniger. Gleichgeschlechtliche
  Paare stellen im Rathaus einen Adoptionsantrag (Waisen), mit künstlicher Befruchtung
  (Medizin) auch ohne Waise. Kinder machen Eltern glücklicher (+5 je Kind, höchstens +10).
- Erwachsene Kinder suchen sich eine eigene Wohnung. Ist die Stadt an ihrer Höchstzahl
  (Höchstzahl aus der Speichergrenze bzw. Leistungsgrenze), wandern sie aus und warten auf eine
  Folgestadt (siehe [Einrichtungsseite](#einrichtungsseite)). Laufen schon so viele Städte wie
  die Obergrenze erlaubt, wandert niemand mehr aus; eine volle Stadt wächst dann nicht weiter.
- Stirbt der letzte Einwohner, zeigt der Browser die **Endauswertung** (Eckdaten,
  Rekorde, Wendepunkt, Technologie; auch `GET /api/endauswertung` und
  `stadt_endauswertung.json`).

**Wachstum**
- Start als Dorf mit einfachen Häusern (City Kit Suburban).
- Ein Haus hat Platz für bis zu 4 Personen. Ab 5 Einwohnern wird es zum größeren Haus
  (City Kit Commercial), ab 11 Einwohnern zum Hochhaus (maximal 20 Einwohner).
- Die Einwohner werden möglichst gleichmäßig verteilt: zuerst freie Plätze, dann neue
  Häuser am Ortsrand, sonst wird in der Ortsmitte aufgestockt. So entsteht ein Zentrum
  mit Hochhäusern und ein Rand mit Einfamilienhäusern.
- Drei Wohnviertel (Lindenhof, Sonnenfeld, Rosengarten) und drei Industrieviertel
  (Eisenwerk, Chemiepark, Logistikpark) um einen Park in der Mitte. Fabriken entstehen,
  wenn Arbeitsplätze fehlen; jede Fabrik hat eine Branche mit passenden Berufen.
  Kraftwerke baut nur die Versorgung.

**Gebäudekatalog**
- Jeder Gebäudetyp hat einen festen Schlüssel (z. B. `wohnen_2`, `fabrik_chemie`,
  `bauernhof`) mit Größe, Farbe, Baukosten und Funktion (`src/sim/catalog.rs`).
  Der Spielstand speichert nur Schlüssel und Variante, kein Modell.
- Wohnhäuser nutzen die Kenney-Modelle, alle anderen Gebäudetypen (Fabriken, Versorgung,
  öffentliche Gebäude, Kultur, Sicherheit) haben eigene Low-Poly-Modelle
  (`Assets/modelle/<schlüssel>.glb`, mit eigener Textur). Jede Fabrikbranche und das
  Kraftwerk sehen damit verschieden aus. Krankenhaus und Klärwerk füllen 2 Grundstücke,
  das Stadion 4. Ein Gebäude ohne Modell erscheint als farbiger Quader.
  `GEBAEUDE_MODELLE=quader` oder `?quader=1` zeigt alle Gebäude als Quader.

**Versorgung**
- Nahrung: 1/5 der Einwohner sind Bauern, ein Bauer ernährt 5 Einwohner. Die Ernte
  hängt von der Jahreszeit ab (Frühling ×1,0, Sommer ×1,2, in der Trockenzeit ×0,5,
  Herbst ×1,5, Winter ×0,3). Überschuss kommt ins Lager (je Lager 3 Tagesbedarfe,
  die Lebensmittelfabrik zählt als Lager); ab Sommer baut die Stadt Lager für den Winter.
  Hofstellen werden vor Fabrikstellen besetzt.
- Wasser: die Stadtwerke liefern für bis zur Höchstzahl an Einwohnern (Speichergrenze); Luftverschmutzung
  senkt das um bis zu 50 % (ein Klärwerk hebt das später auf). Abwasser wird mitgezählt.
- Strom: ein Kraftwerk versorgt 1000 Einwohner samt Arbeitsplätzen, im Sommer und Winter
  braucht die Stadt 20 % mehr. Ab 90 % Auslastung wird ein weiteres Kraftwerk gebaut.
- Müll wird je Viertel alle 3 Tage um 8 Uhr abgeholt; fällt die Abfuhr aus, wird sie am
  nächsten Tag nachgeholt, bis dahin verschmutzt der Müll das Viertel.
- Fehlt Nahrung, Wasser oder Strom, sinkt die Zufriedenheit (bis −20, −15 bzw. −10).
- Jeden Tag entsteht eine Bilanz je Gut (Erzeugung − Verbrauch), sichtbar im Tooltip, im
  Verlauf und im Export. Fehlende Versorgungsgebäude baut die Stadt selbst (noch ohne
  Kosten, bis es eine Währung gibt).

**Forschung (Technologiebaum)**
- 8 Zweige mit 83 Stufen: Technik, Soziales, Medizin, Kunst, Versorgung (Landwirtschaft
  und Infrastruktur), Umwelt, Sicherheit, Verkehr. 48 Stufen brauchen zusätzlich Stufen
  anderer Zweige (Querverknüpfung), Technik 10 braucht 5 Medizinstufen, Kunst 11 je
  5 Stufen in jedem Zweig.
- Das Forschungszentrum (genau eines) hat Stellen für 2 % der Einwohner, mindestens 10.
  Höchstens 20 arbeiten vor Ort, der Rest im Homeoffice. Jeder Angestellte bringt 1 Punkt
  am Tag; Stufe n kostet n × 100 Punkte, mit Querverknüpfung 20 % mehr.
- Es läuft immer nur eine Forschung. Wer wählt, legt die Einrichtungsseite je Stadt beim
  Gründen fest („Forschung wählt“, Selbststeuerung B10):
  - **Bürgermeister** (Standard): wählt nach der eigenen politischen Richtung (Ordnung →
    Sicherheit, Wohlstand → Technik oder Verkehr, Umwelt → Umwelt, Gemeinschaft → Soziales
    oder Medizin); eine Not, die er kennt, geht vor. Mit Studium nimmt er die Stufe, die
    die meisten weiteren Stufen öffnet, mit Ausbildung die günstigste mit sofortiger
    Wirkung. Ohne Stadtrat (unter 20 Einwohnern) stimmen die Einwohner ab.
  - **Abstimmung der Einwohner:** Jede Person ab Ausbildung stimmt für einen Zweig aus
    Beruf (Gewicht 2), Interessen (1) und Not der Stadt (3: Hunger, Stromausfall →
    Versorgung, Pandemie → Medizin, Verschmutzung → Umwelt, viele Taten → Sicherheit,
    Stau → Verkehr). Studium zählt doppelt, Ausbildung einfach, noch ohne Abschluss halb;
    gezählt werden höchstens 600 Stimmen. Im Siegerzweig gewinnt die günstigste Stufe.
  - **Von Hand:** wie früher über das Fenster; ohne Wahl gehen die Punkte in einen Vorrat,
    nach 3 Tagen wählt die Stadt die günstigste Stufe.

  Einwohner und Bürgermeister wählen sofort, wenn eine Forschung fertig ist; die
  Begründung steht im Ereignislog und im Fenster. Beim Wechsel gehen keine Punkte verloren.
- Wirkungen addieren sich: mehr oder weniger Fabrikstellen, weniger Emission, größere
  Hochhäuser, Glück, Schichtlänge, Stau, Bahntempo, Einwohner je Bauer, Lager,
  Kraftwerksleistung, Stromverbrauch, Müll, Dürre und mehr. Was erst mit späteren
  Bausteinen wirkt (Katastrophen, Gesetze, Gewerbe), steht im Fenster als Hinweis.
- Freigeschaltete Gebäude baut die Stadt einmal: Krankenhaus, Klärwerk,
  Recyclingzentrum, Luftreinigungsturm, Gericht, Feuerwache, Reservekraftwerk, Theater,
  Museum, Stadion (große Gebäude auf 2 oder 4 Grundstücken).
- `GET /api/forschung` liefert den Baum mit Stand je Stufe, `POST /api/forschung/wahl`
  mit `{"id":"T1"}` wählt die nächste Forschung (mit `FORSCHUNG_SCHLUESSEL` zusätzlich
  `"schluessel"`).

**Wirtschaft (Taler)**
- Jede Stadt hat ein Wirtschaftssystem, fest ab der Gründung (`WIRTSCHAFT`):
  **Kapitalismus** (Standard), **Planwirtschaft**, **Kommunismus**, **Grundeinkommen
  mit Bedarfsbau** oder **Anarchie**. Die Stadtkasse beginnt mit 50.000 Taler.
- Einmal am Tag wird abgerechnet: Betriebe erzeugen Werte (150 Taler je Arbeitstag mal
  Branche und Leistung) und Waren (2,4 Einheiten je Arbeitstag, Bedarf 1 je Erwachsenem,
  0,6 je Kind). Dann fließen Löhne, Renten, Mieten (Einfamilienhaus 24, Mehrfamilienhaus 20,
  Hochhaus 16 Taler je Haushalt und Tag), Gewinne, Steuern und Abgaben. Die Stadt zahlt
  den öffentlichen Dienst, Infrastruktur (5 Taler je Einwohner), Unterhalt (0,2 % der
  Baukosten am Tag) und ihren Anteil an Neubauten. Gebäude altern um 1 % am Tag und
  werden bei 20 % am selben Ort ersetzt (60 % der Baukosten).
- **Kapitalismus:** Löhne nach Bildung, Karriere und Begabung, Gewinne an Eigentümer
  (Ehrgeiz ab 80), Gewinnsteuer (Start 15 %) und Einkommensteuer (Start 10 %, `STEUERSATZ`),
  beide setzt danach der Stadtrat. Konjunktur im 60-Tage-Takt;
  neue Fabriken nur im Aufschwung und erst ab 5 % Arbeitslosen. Etwas mehr Forschung und
  Emission.
- **Planwirtschaft:** alle 7 Tage ein Plan (Soll = geschätzter Bedarf, umso genauer, je
  besser das Rathaus besetzt ist); produziert wird höchstens das Soll. Feste Lohnstufen
  mit Norm- und Planprämie, Arbeitsplatzgarantie (Stellen für die Berufsanfänger der
  Planperiode entstehen im Voraus), feste Preise.
- **Kommunismus:** kein Lohn und keine Miete; 84 % der Wertschöpfung werden nach Bedarf
  zugeteilt (Kinder die Hälfte, Rentner 80 %). Fleißige sind etwas unzufriedener.
- **Grundeinkommen mit Bedarfsbau:** jede Person bekommt Grundeinkommen (Kinder die
  Hälfte); die Höhe (20–60 Taler, Start 40) folgt dem Haushalt. Wer kaum Lust auf Arbeit
  hat, arbeitet freiwillig nicht. Private Betriebe führen 45 % ihrer Wertschöpfung ab;
  neue Fabriken nur, wenn Waren fehlen und die vorhandenen besetzt sind. Einkommensteuer
  wie im Kapitalismus (Start 10 %, Stadtrat).
- **Anarchie** (B11): kein Stadtrat, keine Wahlen, kein Geld. Geteilt wird nach Bedarf wie
  im Kommunismus (Taler nur als Rechengröße); bei Warenmangel bekommt weniger, wer keine
  Freunde hat. Wer ein Beschäftigungsbedürfnis unter 22 hat, arbeitet freiwillig nicht
  und zählt nicht als arbeitslos. Keine Polizeiwache und kein Gefängnis: eine
  Nachbarschaftswache entdeckt halb so gut wie eine Wache, wer erwischt wird, ist 10 Tage
  aus dem Kollektiv ausgeschlossen (Glück −10, wandert eher aus). Gegenmaßnahmen nur nach
  Beschluss der Versammlung (Stichprobe 600), Freiwillige bauen sie in 2 Tagen. Häuser
  entstehen nur, wenn sich Freiwillige finden (jeder zweite Versuch). Ins
  Forschungszentrum gehen nur Begabte (ab 60) oder Leute mit Interesse Technik oder
  Bildung; Forschung ×0,9, gewählt wird immer von den Einwohnern.
  Leitwert ist der **Zusammenhalt** (0–100, täglich): 0,4 × Ø Sozialbedürfnis + 0,3 ×
  (100 − Ø Gier) + 0,3 × Versorgungsgrad, minus 5 je 100 Einwohner über 150 im Mittel der
  Viertel, minus 0,5 je bekannter Tat der letzten 5 Tage. Ab 60 Selbstverwaltung, 40–59
  Spannungen (Waren nur im eigenen Viertel, mehr Taten), unter 40 nach 10 Tagen die
  Ordnungsfrage: Ja führt zu Stadtrat und dem System der häufigsten Richtung (Wohlstand →
  Kapitalismus, Ordnung → Planwirtschaft, Gemeinschaft → Kommunismus, Umwelt →
  Grundeinkommen), Nein vertagt um 20 Tage. Unter 30 mit einer Bande (Täter mit Gier ab
  70) von 5 % der Erwachsenen: Machtergreifung, Planwirtschaft mit festem Bürgermeister.
  Zurück in die Anarchie geht es nicht.
- Die Kachel **„Wirtschaft“** öffnet die Wirtschaftsansicht mit den Leitwerten
  (Stadtprodukt, Arbeitslose, Gini, Staatshaushalt und dem Leitwert des Systems) und
  12 Kennzahlen in sechs Reitern: Leistung (Stadtprodukt, Produktion je Branche,
  Versorgungsgrad), Arbeit (Arbeitslosenquote, offene Stellen), Einkommen
  (Durchschnitt, Gini, Fünftel, Inflation), Staat (Kasse, Saldo, Abgabenquote), Bauen
  (Neubau, Ersatz, Leerstand) und Wohlbefinden. Jede Ansicht gibt es auch als Tabelle.
  Im Infofenster stehen das Einkommen einer Person und der Zustand eines Gebäudes.

**Stadtlage: Ereignislog und Katastrophen**
- Die Kachel **„Stadtlage“** zeigt „Ruhig“, eine Vorwarnung oder die laufende Katastrophe
  und öffnet ein Fenster mit zwei Reitern.
- **Ereignisse:** die letzten 1000 Ereignisse der Stadt (auch im Spielstand) mit Tag,
  Jahreszeit und Uhrzeit, filterbar nach Kategorie: Stadt, Wirtschaft, Politik,
  Kriminalität, Katastrophe, Versorgung, Leben (Hochzeit, Adoption, Auswanderung),
  Forschung. Personen und Gebäude sind anklickbar. Per API: `GET /api/ereignisse?kat=leben&n=200`.
- **Katastrophen** entstehen nur aus dem Zustand der Stadt, nie aus reinem Zufall:

  | Katastrophe | Vorwarnung ab | Folgen | Gegenmaßnahme |
  |---|---|---|---|
  | Hungersnot | Lager unter 1 Tagesbedarf (Vorratshaltung: 2) | Glück −10, Ansteckung höher, nach 3 Tagen Todesfälle bei Rentnern | Lager; dazu Notfallplan mit 25 % mehr Bauern, bis das Lager zu 80 % gefüllt ist |
  | Stromausfall | Verbrauch über 90 % der Kraftwerksleistung (Intelligentes Stromnetz: 80 %) | Fabriken liefern die Hälfte, Bahn und Müllabfuhr stehen, Wasser fällt aus | Reservekraftwerk |
  | Starke Verschmutzung | Luftqualität unter 40 | mehr Kranke, weniger Wasser, Mieten −20 %, Auswanderung | Klärwerk |
  | Pandemie | 5 % Kranke in einem Viertel | Kranke fehlen bei der Arbeit, Müllabfuhr stockt, Todesfälle bei kranken Rentnern | Krankenhaus |

  Ablauf: Vorwarnung (Ereignislog und Meldung, die Stadt baut die Gegenmaßnahme, wenn
  sie erforscht ist) → Ausbruch, wenn die Ursache 2 Tage anhält (Feuerwehr +1 Tag,
  Frühwarnsystem doppelt so lang) → Ende 12 Stunden nach behobener Ursache, die Folgen
  klingen über 3 Tage ab. Eine vorhandene Gegenmaßnahme lässt die Vorwarnzeit halb so
  schnell ablaufen und halbiert die Folgen. Ketten sind möglich (Stromausfall → kein
  Wasser → mehr Ansteckung; Pandemie → Müll bleibt liegen → Verschmutzung), dieselbe
  Katastrophe läuft nie doppelt.
- **Krankheit:** jeden Tag werden 0,2 % der Einwohner krank, dazu stecken Kranke ihr
  Viertel an (je dichter, desto mehr). Krank sind sie 3 Tage (Impfungen und Bakteriologie
  verkürzen das), bleiben zu Hause und sind danach 20 Tage immun. Ein Krankenhaus versorgt
  2.000 Einwohner und senkt Ansteckung, Dauer und Todesfälle. Mit Impfungen läuft bei
  drohender Pandemie ein Impfprogramm, mit Bakteriologie kommt das stärkste Viertel in
  Quarantäne.

**Gesetze und Kriminalität**
- Jeder Einwohner hat **Gesetzestreue** (30–100) und **Gier** (0–90), vererbt wie die
  anderen Eigenschaften, dazu laufend **Not** aus Hunger, Geldmangel, Arbeitslosigkeit
  und fehlender Wohnung. Wer mehr Not oder Gier hat als Gesetzestreue plus Angst vor
  Entdeckung (Polizei bis 20, Strafe 3–20), begeht mit einer Tageschance von 3–25 % eine
  Tat: Diebstahl, Einbruch, Steuerflucht (nur Kapitalismus und Grundeinkommen),
  Schwarzmarkt (häufiger in Plan- und Kommunismus), Schwarzarbeit, illegale
  Müllentsorgung oder Vandalismus (aus Frust, auch Schüler).
- **Entdeckung:** 10 % + Polizei bis 50 % + Zeugen bis 20 % + Forschung (Streifendienst,
  Kriminaltechnik, Vorhersagende Analyse) − Geschick von Wiederholungstätern. Offene Fälle
  klärt die Polizei noch bis zu 7 Tage auf, mit sinkender Chance. Taten mit Opfer werden
  angezeigt; alle anderen bleiben ohne Entdeckung in der **Dunkelziffer**.
- **Folgen:** Ohne Gericht nur Ermahnung. Mit Gerichtswesen Geldstrafe (an die
  Stadtkasse), Sozialdienst (1–2 Tage) oder Haft (2–5 Tage im Gefängnis, das die Stadt
  beim ersten Urteil baut). Eine Vorstrafe lässt 20 Tage lang 40 % der Bewerbungen
  scheitern. Unentdeckte Taten senken die Gesetzestreue, Strafen heben sie;
  Resozialisierung senkt den Rückfall. Opfer sind 2 Tage unglücklicher, unsichere
  Viertel haben niedrigere Mieten und verlieren Einwohner.
- Die Stadt baut je 1.500 Einwohner eine **Polizeiwache** (Pflichtaufgabe, 12 Stellen).
- **Superheld:** Wird ein Einwohner mit Gesetzestreue 100 Opfer, wird er zum Helden und
  verhindert die Hälfte der Taten in seinem Viertel; jede Tat steht im Ereignislog.
- **Protest und Streik:** bei Hungersnot, vielen Taten (über 15 je 1000 Einwohner in 5
  Tagen) oder großer Unzufriedenheit demonstrieren die Einwohner am Rathaus (höchstens
  alle 3 Tage). Nach zwei Protesten in 10 Tagen streiken unzufriedene Fabrikarbeiter
  eines Industrieviertels einen Tag.
- Der Reiter **Kriminalität** in der Stadtlage zeigt bekannte Taten je 1000 Einwohner,
  Aufklärungsquote, Urteile, Dunkelziffer, laufende Strafen, Proteste, Taten nach Art,
  Sicherheit je Viertel und den Verlauf. Im Infofenster stehen Gesetzestreue, Gier,
  Haft, Sozialdienst und Vorstrafe.

**Politik**
- Ab 20 Einwohnern regiert ein **Stadtrat** mit 3 Sitzen, ab 101 Einwohnern mit 7; einer
  ist Bürgermeister. Ratsmitglieder arbeiten im Rathaus (Beruf „Ratsmitglied“).
- **Wahlen** alle 20 Tage. Kapitalismus und Grundeinkommen wählen frei: Erwachsene stimmen
  für den Kandidaten, dessen Überzeugungen ihren eigenen am nächsten sind (Freunde und
  Nachbarn zählen mit, Not zieht zur Gemeinschaft). Kommunismus bestimmt den Rat nach
  Sozialbedürfnis, in der Planwirtschaft ernennt der Rat seine Nachfolger. Wer stirbt,
  wegzieht, in Rente geht, in Haft kommt, unter 20 Beliebtheit fällt oder bei Bestechung
  auffliegt, wird per Nachwahl ersetzt.
- Jeder Einwohner hat **Überzeugungen** 0–100 (Sparsamkeit, Sicherheit, Umwelt,
  Gemeinschaft, Wachstum) und eine Sturheit; Kinder erben sie. Daraus folgt eine von vier
  **Richtungen**: Ordnung, Wohlstand, Umwelt, Gemeinschaft.
- **Wissen mit Fehlern:** Ratsmitglieder sehen die Kennzahlen des Vortags mit ±5 % bis
  ±30 % Fehler (Qualifikation und Besetzung des Rathauses), über Statistikamt (80),
  Berater (70), Beschwerden (40, übertreiben Kriminalität), Freunde (50), ab Rundfunk
  Medien (50, Kriminalität × 1,5) und ab Social Media soziale Medien (30, Gerüchte).
- **Anträge:** höchstens einer am Tag. Pflicht nach einem Protest, sonst eine erkannte
  Vorwarnung (ein schlecht informierter Rat kann sie übersehen) oder Kennzahlen und
  Überzeugungen. Möglich sind Einkommen- und Unternehmensteuer ±5 Punkte (0–60 %), mehr
  Polizei, Strafmaß ±1, Umweltauflage (−20 % Emission, −5 % Produktion), Gegenmaßnahmen
  gegen Katastrophen und ein Stadtfest. Einfache Mehrheit, Gesetze zwei Drittel; ab
  Hybrider Demokratie entscheiden die Einwohner große Fragen per Bürgerentscheid.
- Jede Stimme hat einen **Begründungssatz** mit Quelle und Alter der Information, daneben
  der echte Wert. Nach 5 Tagen zieht der Rat Bilanz; je weniger stur, desto mehr lernt
  ein Mitglied daraus.
- **Steuererhöhung:** Glück sinkt 3 Tage je nach Gier, Steuerflucht lohnt mehr, Befürworter
  verlieren Beliebtheit. **Bestechung:** gierige Besitzer kaufen Stimmen gegen
  Steuererhöhung oder Umweltauflage; die bestochene Person lügt in der Begründung.
  Fliegt es auf, folgen Rücktritt und Strafverfahren.
- **Leere Kasse:** Kredit bis 10 Tagesausgaben, danach Kürzungen in der Reihenfolge
  Forschung (halbiert), Kultur (Glück −2), Krankenhaus (halbe Versorgung), je 5 % weniger
  Ausgaben. Eine frische Kürzung führt zum Protest.
- Reiter **Politik** in der Stadtlage (auch über „Politik ansehen“ am Rathaus): Rat mit
  Gedanken, Überzeugungen und Wissen samt echtem Wert, Anträge mit allen Stimmen,
  Richtungen der Wähler. `GET /api/politik` liefert dieselben Daten.

**Verkehr**
- Wer höchstens 4 Häuserblocks von der Arbeit entfernt wohnt, geht zu Fuß.
- Sonst Auto oder Bahn – je nachdem, was schneller ist und wie umweltbewusst die Person ist.
- Eine Ringbahn (train-electric-square) fährt in beiden Richtungen um den Ort.
- Pendeln viele Einwohner mit dem Auto zwischen einem Wohn- und einem Industrieviertel,
  wird eine **ideale Straßenbahnstrecke** (train-tram-classic) gebaut. Stehen Häuser im
  Weg, werden sie abgerissen; die Bewohner ziehen in andere Häuser und Hochhäuser um.
- Staus machen Autofahrer wütend, lange Arbeitswege unzufrieden.

**Gedanken (Emotes)**
Über Figuren und Gebäuden erscheinen Gedankenblasen: Verliebt, Enttäuscht, Singen, Freuen,
Böse, Schlafend, Schwitzend, Sorglos (Dollar), Entsetzt, Fragend, Abweisend, Benommen
(außerdem Liebeskummer). Sie hängen von Zufriedenheit, Arbeit, Partner, Wetter,
Luftqualität, Stau und Umzügen ab.

**Wetter, Tag und Jahr**
- Ein Jahr dauert 80 Tage, jede Jahreszeit 20 Tage (Frühling, Sommer, Herbst, Winter).
- Das Wetter ist ein Zufallswetter, das zur Jahreszeit passt: Frühling mild mit Regen,
  Sommer Sonne und Hitze mit gelegentlicher Trockenzeit (3–6 Tage), Herbst Wind und Regen,
  Winter Schnee und Kälte. Wind und Regen reinigen die Luft. Mit festem `SEED` ist auch
  das Wetter reproduzierbar.
- Tag und Nacht wechseln alle 3 Stunden (3 h Tag, 3 h Nacht). Nachts leuchten Fenster,
  Laternen und Scheinwerfer.

### Zeitmodell

Alle Angaben laufen in echter Zeit: „pro Stunde“, „Tage“ und „Jahr“ sind echte Stunden
und Tage. Nur der Tag-Nacht-Wechsel ist schneller (alle 3 Stunden), damit man ihn erlebt;
die Einwohner richten ihren Tagesablauf (Arbeit, Schule, Feierabend, Park, Schlafen) danach.
Mit den Standardwerten wächst eine Stadt mit 500 Startbürgern in drei Jahren (240 Tagen)
auf etwa 1.100 bis 1.700 Einwohner (je nach Wirtschaftssystem); Mangel und Unzufriedenheit senken den Kinderwunsch, die Stadt
kann auch schrumpfen und aussterben. Mit `ZEITRAFFER` läuft alles gleichmäßig schneller.

**Test-Tempo (nur zum Testen):** Unten rechts, links neben „Übersicht“, stellt der Schalter
„Test-Tempo“ die laufende Stadt auf x1, x10, x50, x100, x1.000, x10.000 oder x100.000. Das
gilt für alle Zuschauer und kommt zu `ZEITRAFFER` hinzu. Bei x100 dauert ein Tag knapp
15 Minuten, bei x1.000 etwa 86 Sekunden. Ab einer Rate von 5.000 (x10.000) zeigt die Ansicht
keine Figuren mehr, sonst würden Pi, WLAN und Browser mit Wegen überschwemmt, die nur
Millisekunden dauern. Schafft der Server das gewählte Tempo nicht innerhalb von
`CPU_LIMIT_PROZENT`, rechnet er je Takt nur so lange, wie die Grenze erlaubt (höchstens 80 %
eines Kerns); der Schalter zeigt dann „erreicht x…“. Die Stufe wird nicht gespeichert, nach
einem Neustart läuft die Stadt wieder mit x1. Per API: `GET /api/tempo`, `POST /api/tempo`
mit `{"faktor":1000}`. Mit `TEST_TEMPO=aus` verschwindet der Schalter; das wird so, sobald
mehrere Städte über die Einrichtungsseite laufen.

## Einrichtungsseite

`http://<IP-des-Raspberry-Pi>:8080/einrichtung.html` (in der Stadtansicht unten rechts
„Einrichtung“). Ohne Spielstand führt `/` dorthin; es läuft keine Stadt, bis du sie gründest.

- **Leistung:** CPU-Auslastung 10–90 % für alle Städte zusammen (jede Stadt bekommt den
  gleichen Anteil), Arbeitsspeicher vom Minimum (100 MB) bis zum freien Speicher beim Start
  abzüglich 100 MB Reserve, höchstens `mem_limit`. Daraus folgt die Höchstzahl an Einwohnern
  (etwa 5 KB je Einwohner nach 30 MB Grundbedarf, immer geteilt durch 8 Städte, bei einer
  Obergrenze von 9 durch 9; eine neue Folgestadt senkt die Grenze der anderen also nicht).
  Ist die Karte einer Stadt voll (in den Wohn- oder Industrievierteln weniger als 5 % der
  Grundstücke frei) und die Höchstzahl noch nicht erreicht, wächst sie beim Tagesabschluss
  um einen Ring von einem Block je Seite (10 → 12 → 14 … bis 50 × 50 Blöcke). Alles
  Bestehende bleibt an seinem Platz, die sechs Viertel reichen weiter nach außen, die
  Ringbahn rückt an den neuen Rand, und offene Browser laden die Stadt neu.
- **Speichern:** Intervall 1–240 Minuten, Liste der letzten 10 Stände mit Datum, Tag und
  Einwohnern; „Laden“ speichert vorher den aktuellen Stand. „Alle Städte beenden und neu
  gründen“ speichert ebenfalls vorher. Nach einem Speicherfehler steht oben „Fortsetzen“.
- **Städte gründen:** 1–3 Startstädte, jede mit Name, Wirtschaftsart, Starteinwohnern
  (50 bis Speichergrenze), Kartengröße und Startsteuer, dazu die Obergrenze aller Städte.
  Jede Stadt hat ihre eigene Karte und ist unter `/stadt/<nr>/` zu sehen; oben neben dem
  Namen schaltet eine Auswahl zwischen den Städten um.
- **Folgestadt:** Ab 50 Reisenden (Auswanderer aller Städte) zeigt die Seite einen
  Vorschlag zum Bestätigen; mit dem Schalter „Folgestädte automatisch gründen“ entsteht sie
  ohne Eingabe, sobald ein Platz frei ist (Standard: bestätigen). Vorschlag: Name „Neu-<Herkunftsstadt>“, Wirtschaftsart der meisten
  Reisenden, Startsteuer als Mittel der Herkunftsstädte (auf 5 % gerundet). Forschung, die
  alle Herkunftsstädte haben, ist sofort fertig; jede andere Stufe bringt die Hälfte ihrer
  Kosten als Vorrat mit. Die Forschungswahl folgt den meisten Herkunftsstädten. Die Reisenden behalten Alter, Lebenszeit, Eigenschaften, Partner
  und Familie und ziehen als Haushalte ein; der Stadtrat wird gleich gewählt. Ist die
  Obergrenze der Städte erreicht, nennt die Seite den Grund.
- **Kennwort:** Vor dem ersten Start ist die Seite offen, danach braucht jede Änderung
  `ADMIN_KENNWORT` (in `.env`, siehe [Kennwort und Schlüssel](#kennwort-und-schlüssel-in-env)).
  Ohne gesetztes Kennwort bleibt sie offen und zeigt einen Hinweis.
  CPU, Speicher, Intervall und die Obergrenze (nur nach oben) sind jederzeit änderbar;
  Wirtschaftsart, Starteinwohner, Kartengröße und Startsteuer gelten nur beim Gründen.
- **TFT-Anzeige am Pi:** Standby oder Bildschirmschoner ein- und ausschalten, die Art
  wählen und die Wartezeit in Minuten nach der letzten Berührung (1–1440, Standard 120)
  einstellen. Die Anzeige holt die Einstellung einmal je Minute (siehe
  [TFT-Anzeige](#tft-anzeige-am-raspberry-pi-mpi3508)).
- **Reiter „API-Beschreibung“ und „API Prompt“** für VR-Openworld (siehe
  [Lesende API](#lesende-api-apiv1)).

Die Umgebungsvariablen sind nur die Vorbelegung; die Seite speichert ihre Werte in
`data/einstellungen.json`. Das Test-Tempo gibt es nur, solange genau eine Stadt läuft.
Ab einem Tempo von x5.000 steht das Licht fest auf 9 Uhr morgens.

### Schnelldurchlauf

Reiter „Schnelldurchlauf“ auf der Einrichtungsseite: rechnet 500–10.000 Jahre mit 1–8
Startstädten ohne jede Eingabe und schreibt am Ende einen Bericht über alle Städte, auch
die ausgestorbenen und die Folgestädte. Gedacht für den PC.

1. Jahre, Startstädte, CPU-Grenze (10–90 % aller Kerne, Standard 50 %) und Seed wählen;
   je Stadt Name, Wirtschaftsart (fünf Systeme oder „zufällig“), Starteinwohner,
   Kartengröße, Startsteuer und wer die Forschung wählt (Einwohner oder Bürgermeister).
   Optional „Einwohner je Stadt höchstens“; die Seite schätzt daraus die Dauer.
2. „Schnelldurchlauf starten“. Laufende Städte werden vorher gespeichert und beendet.
3. Der Reiter zeigt Jahr, Restzeit, CPU und die Zahl der Städte; „Pause“ hält an,
   „Abbrechen“ schreibt den Bericht bis zum erreichten Jahr. Jede Stadt lässt sich wie
   gewohnt in 3D ansehen; dort steht „Jahr x, Tag y“ statt der Uhrzeit, das Licht bleibt
   auf 9 Uhr, Figuren gibt es nicht.
4. Hauptansicht während des Laufs ist die Städteübersicht `/staedte.html` (die Startseite
   leitet dorthin): oben Jahr, Restzeit, CPU und die Zahl der Städte mit Pause und
   Abbrechen, darunter die Weltkarte (Folgestädte mit dünner Linie zur Herkunft) und je
   lebende Stadt eine Kachel wie auf der TFT-Anzeige, links die Werte, rechts die Karte in
   denselben Farben. Ein Klick öffnet die Stadt groß: Mit der Zeitleiste lässt sich das
   Wachstum aus den Kartenaufnahmen (bei der Gründung, alle 10 Jahre und am Ende)
   abspielen, daneben stehen Einwohner und Zufriedenheit über alle Jahre. Die Seite holt
   alle 2 s einen einzigen Abruf für alle Städte. Im Normalbetrieb zeigt sie die laufenden
   Städte im Kreis auf der Weltkarte und lädt alle 15 s neu (Link „2D-Übersicht“ in der
   3D-Ansicht).
5. Ergebnis unter `/ergebnis.html` und in `data/ergebnisse/lauf-<Datum>/`:
   `bericht.json` (alles), `staedte.csv` (eine Zeile je Stadt), `jahre.csv` (eine Zeile je
   Stadt und Jahr), `aufnahmen/stadt-<nr>.jsonl.gz` (Kartenaufnahmen). Danach geht es mit „Alle Städte beenden und neu gründen“ oder einem
   Spielstand im Normalbetrieb weiter.

So rechnet der Lauf: Jede Stadt rechnet ganze Tage in einem Schritt (Tagesschritt, ohne
Wege und Figuren, etwa 19-mal schneller als Minute für Minute). Alle Städte rechnen einen
Tag gleichzeitig, je Stadt ein Thread mit niedrigster Priorität (bei weniger erlaubten
Kernen teilen sie sich Threads); danach kommen Folgestädte und Jahreswerte. Folgestädte
entstehen automatisch, höchstens 8 Städte leben gleichzeitig, eine ausgestorbene Stadt gibt
ihren Platz frei. Die CPU-Grenze gilt für den ganzen Prozess über ein Fenster von 1 s. Alle
100 Jahre entsteht ein Zwischenstand; nach einem Neustart des Servers läuft der Lauf von
dort weiter, mit gleichem Seed genau gleich. Handel und Krieg lassen sich schon an- und
ausschalten, wirken aber erst mit dem nächsten Ausbau.

## Leistung (Raspberry Pi 3)

- **Docker:** `cpus: "4.0"` lässt den Container alle Kerne nutzen; die eigentliche Grenze
  (10–90 %, Standard 30 %) stellst du auf der Einrichtungsseite ein. `mem_limit: 256m` ist
  die Obergrenze für den Arbeitsspeicher-Regler; der Server selbst braucht nur wenige MB.
- **Simulation:** Der Server misst seine CPU-Zeit und teilt sie auf die Städte auf. Nähert
  sich eine Stadt ihrem Anteil, drosselt sie sich und stoppt das Wachstum. Daraus ergibt sich
  die maximal mögliche Stadtgröße („max. … Einwohner“ in der Infoleiste). Zusätzlich gilt die
  Höchstzahl aus der Speichergrenze.
  Die Rust-Fassung rechnet etwa doppelt so schnell wie die frühere Node-Fassung.
- **Browser:** Läuft der Browser auf dem Pi, begrenzt der Leistungswächter die
  Darstellung auf `CLIENT_LIMIT_PROZENT` (Bildrate, Auflösung, Schatten, Details).
  Die Stufe lässt sich unten rechts auch fest einstellen.

## Einstellungen (`docker-compose.yml`)

### Kennwort und Schlüssel in `.env`

Kennwort und Schlüssel stehen nicht in `docker-compose.yml`, sondern in der Datei `.env`
im Projektordner. Sie steht in `.gitignore`; `git pull` lässt sie in Ruhe, und
`docker-compose.yml` musst du nicht mehr ändern. Ohne Docker liest
`./scripts/start-lokal.sh` dieselbe Datei.

1. Einmalig die Beispieldatei kopieren (`-n` überschreibt keine vorhandene `.env`):
   ```bash
   cp -n .env.example .env
   ```
2. `.env` öffnen (`nano .env`) und eintragen:
   ```
   ADMIN_KENNWORT='DeinKennwort'
   ```
   Einfache Anführungszeichen schützen Sonderzeichen wie `$`, `#` und Leerzeichen.
   Hatte die `.env` schon Zeilen (z. B. `COMPOSE_PROFILES=tft` oder die PC-Werte), die
   Zeile einfach dazuschreiben.
3. Übernehmen: `docker compose up -d`, ohne Docker `./scripts/start-lokal.sh` neu starten.

| Variable in `.env` | Standard | Bedeutung |
|---|---|---|
| `ADMIN_KENNWORT` | leer | Kennwort der Einrichtungsseite nach dem ersten Start |
| `API_SCHLUESSEL` | leer | gesetzt: `/api/v1` nur mit diesem Schlüssel; gilt auch für die TFT-Anzeige |
| `FORSCHUNG_SCHLUESSEL` | leer | gesetzt: Forschung lässt sich nur mit diesem Schlüssel wählen |

### Weitere Einstellungen

| Variable | Standard | Bedeutung |
|---|---|---|
| `TZ` | `Europe/Berlin` | Zeitzone (für die Exportzeit) |
| `ADMIN_KENNWORT` | leer | Kennwort der Einrichtungsseite nach dem ersten Start (in `.env`) |
| `START_STAEDTE` / `MAX_STAEDTE` | `1` / `3` | Vorbelegung Startstädte (1–3) und Obergrenze aller Städte |
| `SPEICHER_MINUTEN` | `60` | Speicherintervall (1–240; 0 wird 1, 241 wird 240) |
| `ARBEITSSPEICHER_MB` | Mitte des Bereichs | Vorbelegung der Speichergrenze |
| `STADT_NAME` | `Neustadt` | Vorbelegung für den Namen der ersten Stadt |
| `STADT_BLOECKE` | `10` | Vorbelegung Kartengröße in Blöcken je Seite (6–16); eine volle Stadt wächst darüber hinaus |
| `START_EINWOHNER` | `500` | Vorbelegung Startbürger in Haushalten (50–2000) |
| `CPU_LIMIT_PROZENT` | `30` | Vorbelegung CPU-Grenze aller Städte (Einrichtungsseite 10–90 %) |
| `CLIENT_LIMIT_PROZENT` | `30` | Leistungsbudget der Darstellung im Browser |
| `CLIENT_MAX_FPS` | `30` | höchste Bildrate im Browser |
| `API_SCHLUESSEL` | leer | gesetzt: `/api/v1` nur mit diesem Schlüssel |
| `API_ENGINE` | leer | Vorbelegung der Engine im API-Prompt |
| `TAG_NACHT_WECHSEL_STUNDEN` | `3` | Dauer von Tag bzw. Nacht |
| `ZUZUG_MODUS` | `aus` | `aus` (nur Geburten), `selten` (höchstens 1 je Tag), `stuendlich` |
| `EINWOHNER_PRO_STUNDE` | `1` | Zuzug bei `ZUZUG_MODUS=stuendlich` |
| `LEBENSDAUER_MIN_TAGE` / `_MAX_TAGE` | `60` / `100` | Lebensdauer der Einwohner (Forschung verlängert) |
| `JAHR_TAGE` | `80` | Länge eines Jahres (4 Jahreszeiten zu je 20 Tagen) |
| `HISTORIE_TAGE` | `300` | Länge des gespeicherten Verlaufs |
| `ZEITRAFFER` | `1` | beschleunigt die gesamte Simulation (z. B. `60` zum Ausprobieren) |
| `WIRTSCHAFT` | `kapitalismus` | Vorbelegung Wirtschaftssystem: `kapitalismus`, `planwirtschaft`, `kommunismus`, `grundeinkommen`, `anarchie` (ein Spielstand behält sein System) |
| `STEUERSATZ` | `10` | Vorbelegung Einkommensteuer zum Start in % (0–60, Schritte von 5); danach entscheidet der Stadtrat |
| `TEST_TEMPO` | `an` | Schalter x1 bis x100.000 in der Ansicht (nur zum Testen und nur mit einer Stadt, `aus` blendet ihn aus) |
| `ZU_FUSS_BLOECKE` | `4` | bis zu dieser Entfernung wird zu Fuß gegangen |
| `TRAM_SCHWELLE` | `30` | Autopendler je Tag zwischen zwei Vierteln, ab denen eine Straßenbahn gebaut wird |
| `MAX_TRAM_LINIEN` | `6` | höchstens so viele Straßenbahnlinien |
| `EXPORT_ZEIT` | `00:05` | Uhrzeit für den täglichen Export |
| `GEBAEUDE_MODELLE` | `kenney` | `quader` zeigt alle Gebäude als Quader aus dem Gebäudekatalog (Übergang ohne Kenney-Modelle) |
| `FORSCHUNG_PUNKTE_PRO_ANGESTELLTEM` | `1` | Forschungspunkte je Angestelltem und Tag (0,1–10) |
| `FORSCHUNG_GRUNDKOSTEN` | `100` | Stufe n kostet n × Grundkosten (10–10000) |
| `FORSCHUNG_QUER_AUFSCHLAG_PROZENT` | `20` | Aufschlag für Stufen mit Querverknüpfung |
| `FORSCHUNG_AUTO_WAHL_TAGE` | `3` | nur bei Wahl von Hand: ohne Wahl nimmt die Stadt nach so vielen Tagen die günstigste Stufe (0 = nie) |
| `FORSCHUNGSWAHL` | `buergermeister` | Vorbelegung „Forschung wählt“ auf der Einrichtungsseite: `einwohner`, `buergermeister` oder `hand` |
| `FORSCHUNG_SCHLUESSEL` | leer | gesetzt: Forschung lässt sich nur mit diesem Schlüssel wählen (mit Docker in `.env`) |
| `SEED` | zufällig | feste Zufallszahl für eine reproduzierbare Karte und reproduzierbares Wetter |
| `PORT` | `8080` | Port des Webservers (mit Docker: in `.env` der Port am Rechner) |
| `ADRESSE` | `127.0.0.1` | Adresse, an der der Server lauscht: `127.0.0.1` = nur dieser Rechner, `0.0.0.0` = auch im Netz. Das Docker-Image lauscht immer auf `0.0.0.0`; dort steuert `ADRESSE` in `.env` die Port-Freigabe (ohne Angabe `0.0.0.0`) |
| `DOCKER_CPUS` | `4.0` | nur in `.env`: Kerne für den Container (höchstens so viele, wie der Rechner hat) |
| `DOCKER_RAM` | `256m` | nur in `.env`: Speichergrenze des Containers, Obergrenze des Arbeitsspeicher-Reglers |
| `DATEN_VERZEICHNIS` | `./data` | Spielstand und Export |
| `WEB_VERZEICHNIS` | `.` | Ordner mit `client/` und `build/` |

Für Bildschirmfotos kann die Beleuchtung im Browser fest eingestellt werden:
`http://<pi>:8080/?tageszeit=12` (und `&wetter=regen|schnee|nebel|klar` für das Wetterbild).
Mit `?quader=1` zeigt nur dieser Browser alle Gebäude als Quader.

## Lesende API (`/api/v1`)

Für VR-Openworld und andere Anwendungen, die die Stadt mit eigenen Modellen nachbauen.
Die API liefert nur Daten (Katalogschlüssel, Stufe, Position, Drehung, Wege), keine Modelle,
und bleibt stabil, wenn sich die Browser-Ansicht ändert.

| Aufruf | Inhalt |
|---|---|
| `GET /api/v1` | Version, Endpunkte, Serverzeit |
| `GET /api/v1/katalog` | Gebäude-, Gelände-, Fahrzeug-, Figuren- und Emote-Typen mit Grundfläche |
| `GET /api/v1/staedte` | alle Städte mit Status, Einwohnern, Wirtschaftsart |
| `GET /api/v1/staedte/{id}/karte` | Raster Kachel für Kachel, Viertel, Park, Gleise |
| `GET /api/v1/staedte/{id}/gebaeude` | Gebäude mit Typ, Stufe, x, z, Drehung, Bewohnern, Arbeitern |
| `GET /api/v1/staedte/{id}/verkehr` | Linien mit Gleisverlauf, Haltestellen und Fahrplan |
| `GET /api/v1/staedte/{id}/zustand` | Uhr, Tag, Jahreszeit, Nacht, Wetter, Luft, Kennzahlen |
| `GET /api/v1/staedte/{id}/anzeige` | Kurzfassung für kleine Anzeigen (TFT): Kennzahlen, Stadtlage und Raster mit Gebäudearten |
| `GET /api/v1/anzeige` | Einstellung der TFT-Anzeige aus der Einrichtungsseite: Standby oder Bildschirmschoner, an/aus, Wartezeit in Minuten |
| `GET /api/v1/staedte/{id}/personen/{pid}` | Lebenslauf einer Person |
| `GET /api/v1/welt/anzeige` | alle Städte in einem Abruf: Kopf (Modus, Jahr, Restzeit, CPU), Kacheln wie `/anzeige`, Orte auf der Weltkarte, beendete Städte |
| `GET /api/v1/welt/staedte/{nr}/verlauf` | Schnelldurchlauf: Einwohner und Zufriedenheit je Jahr, Jahre der Kartenaufnahmen |
| `GET /api/v1/welt/staedte/{nr}/aufnahmen?ab=&anzahl=` | Schnelldurchlauf: Kartenaufnahmen (alle 10 Jahre), höchstens 100 je Abruf |
| `GET /api/v1/staedte/{id}/strom` | Live-Datenstrom: gebaeude, abriss, figur, figur_weg, emote, wetter, uhr, meldung, strassen, verkehr |
| `GET /api/v1/beschreibung` | Beschreibung im OpenAPI-Format |

- Nur lesend: andere Methoden als `GET` ergeben 405. CORS ist offen.
- Mit `API_SCHLUESSEL` braucht jeder Aufruf die Kopfzeile `X-Api-Schluessel` (oder
  `?schluessel=` für den Datenstrom im Browser).
- Koordinaten in Kacheln, Mitte der Karte = (0, 0); Drehung in Grad. Alle Zeiten sind
  Serverzeit in Millisekunden; Bewegungen kommen als Wegstrecke mit Startzeit und Dauer.
- Die Reiter „API-Beschreibung“ und „API Prompt“ der Einrichtungsseite zeigen die
  Beschreibung lesbar und einen Prompt zum Kopieren für den KI-Assistenten in VR-Openworld.

## TFT-Anzeige am Raspberry Pi (MPI3508)

Eine zweite, eigenständige Anwendung (`tft/`, Rust) zeigt die Städte auf dem 3,5-Zoll-TFT
am HDMI-Ausgang des Pi (MPI3508, 480 × 320 Punkte, Touch). Links stehen Stadtname, Tag und
Uhrzeit, Wetter, Einwohner, bei der Arbeit und unterwegs, Luftqualität, Forschung,
Stadtlage, Stadtkasse und Zufriedenheit, rechts eine 2D-Karte der Stadt von oben.

![TFT-Anzeige mit Werten links und Karte rechts](docs/tft.png)
![Bildschirmschoner: Karte vergrößert über den ganzen Bildschirm](docs/tft-schoner.png)

- Alle 60 Sekunden kommt die nächste Stadt (läuft nur eine, bleibt sie stehen). Die Werte
  werden alle 15 Sekunden aufgefrischt.
- **Standby oder Bildschirmschoner:** Nach der Wartezeit ohne Berührung (Standard 2 Stunden,
  ab dem Start bzw. dem letzten Tipp) kommt eines von beiden. Ein- und ausschalten, Art und
  Wartezeit stellst du auf der [Einrichtungsseite](#einrichtungsseite) im Tab
  „Einstellungen“ unter „TFT-Anzeige am Pi“ ein; die Anzeige übernimmt Änderungen innerhalb
  einer Minute. Ein Tipp auf den Bildschirm beendet Standby und Bildschirmschoner.
  - *Standby:* schwarzes Bild, es werden keine Städte abgefragt. Die Beleuchtung des
    MPI3508 bleibt an, sie hängt nicht am Pi.
  - *Bildschirmschoner:* die Karte einer Stadt vergrößert über den ganzen Bildschirm
    (16 Punkte je Kachel), die Kamera fährt langsam (höchstens 10 Punkte je Sekunde) auf
    einer Schleifenbahn darüber; unten links stehen Name und Einwohner. Alle 60 Sekunden
    kommt die nächste Stadt.
- Ohne Desktop und ohne 3D: Das Programm schreibt direkt in den Framebuffer (`/dev/fb0`)
  und schläft zwischen seinen Aufgaben. Ein Bild kostet auf dem Pi 3 wenige
  Millisekunden, das Programm ist etwa 0,6 MB groß und braucht wenige MB Arbeitsspeicher.
  Der Bildschirmschoner zeichnet 10 Bilder je Sekunde und zeichnet dabei nur die
  sichtbaren Kacheln; das ist ein kleiner Teil eines Kerns.
- Die Daten kommen aus `GET /api/v1/staedte/{id}/anzeige` (etwa 4 KB je Abfrage), die
  Einstellung aus `GET /api/v1/anzeige`.
- Für den Touch zählt nur, dass getippt wurde, nicht wo. Eine Kalibrierung ist dafür
  nicht nötig.

### Einrichten Schritt für Schritt

**Schritt 1: Prüfen, was der Pi gerade ausgibt.** Auf dem Pi (per SSH):

```bash
cat /etc/debian_version                       # 12.x = Bookworm, 13.x = Trixie
cat /sys/class/graphics/fb0/virtual_size      # Auflösung, z. B. 480,320 oder 640,480
grep -i -A5 -E "ads7846|touch" /proc/bus/input/devices   # ist der Touch schon da?
```

Zeigt der TFT schon das Terminal, passt die Bildausgabe und an den Bild-Einstellungen
muss nichts geändert werden. Die Anzeige streckt ihr Bild auf jede Auflösung; der
MPI3508 rechnet sie wieder auf seine 480 × 320 Punkte um. 480 × 320 ist am schärfsten.

**Schritt 2: Touch einschalten** (nur wenn Schritt 1 keinen Touch gefunden hat).

```bash
sudo nano /boot/firmware/config.txt          # ältere Systeme: /boot/config.txt
```

Am Ende eintragen (Werte aus dem Einrichtungsskript des Herstellers):

```ini
# MPI3508: Touch (XPT2046 über SPI an der Steckleiste)
dtparam=spi=on
dtoverlay=ads7846,cs=1,penirq=25,penirq_pull=2,speed=50000,keep_vref_on=0,swapxy=0,pmax=255,xohms=150,xmin=200,xmax=3900,ymin=200,ymax=3900
```

Speichern (Strg+O, Enter, Strg+X) und neu starten: `sudo reboot`.

**Schritt 3 (optional): Bild auf 480 × 320.** Nur nötig, wenn das Bild unscharf ist oder
der TFT gar nichts zeigt. Es kommt darauf an, ob in `config.txt` die Zeile
`dtoverlay=vc4-kms-v3d` aktiv ist (Standard bei Bookworm und Trixie):

- *Mit* `vc4-kms-v3d` werden die `hdmi_…`-Zeilen nicht beachtet. Dann in
  `/boot/firmware/cmdline.txt` ans Ende der einen Zeile (mit Leerzeichen davor)
  `video=HDMI-A-1:640x480M@60` anhängen. So macht es auch das Herstellerskript für neue
  Systeme; der TFT verkleinert 640 × 480 auf seine Größe.
- *Ohne* KMS (Zeile auskommentiert: `#dtoverlay=vc4-kms-v3d`, geht mit Bookworm Lite)
  gibt die Firmware 480 × 320 direkt aus. Dafür in `config.txt` eintragen:

  ```ini
  hdmi_force_hotplug=1
  config_hdmi_boost=7
  hdmi_group=2
  hdmi_mode=87
  hdmi_drive=2
  hdmi_cvt 480 320 60 6 0 0 0
  ```

Danach `sudo reboot` und Schritt 1 wiederholen.

**Schritt 4: Touch prüfen.**

```bash
grep -i -A5 ads7846 /proc/bus/input/devices   # Zeile "H: Handlers=… eventN" merken
sudo apt install -y evtest
sudo evtest /dev/input/eventN                 # N aus der Zeile oben; tippen zeigt BTN_TOUCH
```

Strg+C beendet evtest. *Kalibrieren* (nur falls der Touch später für etwas anderes
gebraucht wird): In evtest an den vier Ecken die kleinsten und größten Werte von
`ABS_X` und `ABS_Y` ablesen und als `xmin`, `xmax`, `ymin`, `ymax` in die
`dtoverlay=ads7846`-Zeile eintragen. Sind die Achsen vertauscht, `swapxy=1` setzen.

**Schritt 5: Anzeige starten.** Im Projektordner:

```bash
cd ~/CitySimulation
git pull
echo "COMPOSE_PROFILES=tft" >> .env           # einmalig: der TFT-Dienst gehört ab jetzt dazu
docker compose up -d --build
docker compose logs -f tft                    # Strg+C beendet nur die Ausgabe
```

Der erste Bau dauert auf dem Pi 3 einige Minuten. Im Log stehen danach die Größe des
Framebuffers und das Touch-Gerät, z. B. `Touch /dev/input/event0`.

**Schritt 6: Standby und Bildschirmschoner testen.**

1. Im Browser `http://<IP-des-Pi>:8080/einrichtung.html` öffnen, Tab „Einstellungen“.
2. Im Bereich „TFT-Anzeige am Pi“ (direkt unter „Leistung und Speichern“) das Kennwort
   oben eintragen (falls gesetzt), „Standby oder
   Bildschirmschoner nach einer Wartezeit“ anhaken, „Bildschirmschoner“ wählen, Wartezeit
   `1` eintragen und „TFT-Einstellungen übernehmen“ drücken.
3. Bis zu 2 Minuten warten, ohne den TFT zu berühren: Die Karte füllt den Bildschirm und
   bewegt sich langsam. Im Log (`docker compose logs -f tft`) steht
   „Einstellung: Bildschirmschoner nach 1 Minuten ohne Berührung“.
4. Auf den TFT tippen: Die Stadtanzeige ist sofort wieder da.
5. Dasselbe mit „Standby“: Der Bildschirm wird schwarz, ein Tipp holt die Anzeige zurück.
6. Zum Schluss die gewünschte Art und Wartezeit (z. B. `120`) eintragen und übernehmen.

### Wenn etwas nicht passt

| Beobachtung | Abhilfe |
|---|---|
| Terminal-Text oder Cursor über dem Bild | Im Log steht „Konsole bleibt im Textmodus“: `cap_add: SYS_TTY_CONFIG` und `/dev/tty0` bei `devices` prüfen |
| Im Standby bleibt der TFT beleuchtet | So gebaut: Die Beleuchtung des MPI3508 hängt nicht am Pi, Standby zeigt ein schwarzes Bild. Die Taste am TFT schaltet die Beleuchtung bei 3 Sekunden Drücken ab. Alternativ den Bildschirmschoner wählen. |
| Im Standby steht „No Signal“ | `TFT_AUS` steht auf `blank` (HDMI-Signal aus). `TFT_AUS: "schwarz"` eintragen und `docker compose up -d` ausführen. |
| Standby oder Bildschirmschoner kommen nicht | Haken auf der Einrichtungsseite prüfen; im Log muss ein Touch-Gerät stehen. Ohne Touch ruht die Anzeige nie, weil sie sich sonst nicht wecken ließe. Ältere Simulation ohne `/api/v1/anzeige`: Standby nach 2 Stunden. |
| Log: „kein Touch gefunden“ | Schritte 2 und 4; das Gerät mit `TFT_TOUCH: "/dev/input/eventN"` fest eintragen. Ohne Touch bleibt die Stadtanzeige immer an. |
| TFT zeigt „Keine Verbindung“ | Läuft die Simulation? `docker compose ps` |
| TFT zeigt „API-Schlüssel fehlt“ | `API_SCHLUESSEL` in `.env` prüfen; der TFT-Dienst übernimmt ihn, danach `docker compose up -d` |
| TFT zeigt „Noch keine Stadt gegründet“ | Auf der Einrichtungsseite eine Stadt gründen |

### Einstellungen (Dienst `tft` in `docker-compose.yml`)

Standby, Bildschirmschoner und Wartezeit stehen auf der Einrichtungsseite, nicht hier.

| Variable | Standard | Bedeutung |
|---|---|---|
| `TFT_SERVER` | `http://stadt:8080` | Adresse der Simulation (ohne Docker `http://127.0.0.1:8080`) |
| `TFT_API_SCHLUESSEL` | `API_SCHLUESSEL` aus `.env` | Schlüssel für `/api/v1`, mit Docker automatisch derselbe wie bei der Simulation |
| `TFT_WECHSEL_SEKUNDEN` | `60` | nächste Stadt nach so vielen Sekunden (10–3600) |
| `TFT_AKTUALISIEREN_SEKUNDEN` | `15` | Werte der angezeigten Stadt neu holen (2–600) |
| `TFT_AUS` | `schwarz` | Standby: `schwarz` = schwarzes Bild, `blank` = zusätzlich HDMI-Signal aus (der MPI3508 zeigt dann „No Signal“) |
| `TFT_AUS_BEFEHL`, `TFT_AN_BEFEHL` | leer | Standby: eigene Befehle zum Ab- und Einschalten, z. B. für einen Bildschirm mit schaltbarer Beleuchtung |
| `TFT_SCHONER_ZOOM` | `16` | Bildschirmschoner: Bildpunkte je Kachel (4–48), größer = näher |
| `TFT_SCHONER_BILDER` | `10` | Bildschirmschoner: Bilder je Sekunde (1–30), weniger = weniger Last |
| `TFT_TOUCH` | automatisch | Touch-Gerät, z. B. `/dev/input/event0` |
| `TFT_KONSOLE` | `/dev/tty0` | Konsole, die während der Anzeige keinen Text zeigt; `aus` = nicht umschalten |
| `TFT_FRAMEBUFFER` | `/dev/fb0` | Framebuffer des HDMI-Ausgangs |

### Ohne Docker (systemd)

```bash
curl --proto '=https' -sSf https://sh.rustup.rs | sh     # einmalig Rust installieren
cd ~/CitySimulation/tft && cargo build --release
sudo cp target/release/tft-anzeige /usr/local/bin/
sudo cp tft-anzeige.service /etc/systemd/system/
sudo systemctl enable --now tft-anzeige
journalctl -u tft-anzeige -f                  # Ausgaben ansehen
```

Den TFT-Dienst in Docker dann nicht zusätzlich starten (Zeile `COMPOSE_PROFILES=tft`
aus `.env` entfernen).

**Vorschau ohne Pi:** `cd tft && cargo run --example vorschau -- http://<IP-des-Pi>:8080`
schreibt für jede Stadt das Bild des TFT als `tft-stadt-<nr>.ppm` und ein Bild des
Bildschirmschoners als `tft-schoner-<nr>.ppm`.

## Täglicher Upload auf GitHub

Die Simulation schreibt jeden Tag um `EXPORT_ZEIT` die Ergebnisse nach `./data/export/`
und liefert sie auch über HTTP aus (`/api/export` erzeugt einen frischen Stand,
`/export/<datei>` lädt ihn). Das Skript `scripts/upload-ergebnisse.sh` holt die Dateien
ab und pusht sie in ein Ergebnis-Repository – die Webseite dafür entsteht separat.

1. Auf GitHub ein Repository anlegen, z. B. `CitySimulationResults`.
2. Auf dem Pi klonen (der Pi braucht Schreibrechte, z. B. per SSH-Schlüssel):
   ```bash
   git clone git@github.com:Codexzier/CitySimulationResults.git ~/CitySimulationResults
   ```
3. Cron-Job eintragen (`crontab -e`), täglich um 00:10 Uhr:
   ```
   10 0 * * * /home/pi/CitySimulation/scripts/upload-ergebnisse.sh >> /home/pi/stadt-upload.log 2>&1
   ```
   Pfade, Branch und Zielordner lassen sich mit Umgebungsvariablen anpassen
   (`SIM_URL`, `REPO_DIR`, `ZIEL_ORDNER` – Standard `data`, `BRANCH`, `GIT_NAME`, `GIT_MAIL`).
   Die Commits heißen z. B. `Stadt 2026-10-10 00:10 (Tag 37, 843 Einwohner)`.

### Exportierte Dateien

| Datei | Inhalt |
|---|---|
| `stadt_aktuell.json` | aktueller Stand: Einwohner, bei der Arbeit/zuhause/unterwegs, Arbeitslose, Rentner, Zufriedenheit, Luftqualität, Emission, Lebensphasen, Einwohnerleben (Geburten, Paare, Freunde), Gebäude nach Art, Bebauung, Verkehrsmittel in %, Straßenbahnlinien, Wetter, Leistung, Wirtschaft (System und Kennzahlen des letzten Tages), Katastrophen (Stufe und Messwert je Art, Kranke), Kriminalität (bekannte Taten, Aufklärung, Sicherheit je Viertel), Politik (Rat, Bürgermeister, Steuern, Gesetze, Kürzung) |
| `stadt_historie.json` | ein Eintrag je Tag (bis zu 300): `tag`, `datum`, `jahr`, `einwohner`, `zufriedenheit`, `luft`, `emission_t`, `arbeitslose`, `zuzuege`, `tode`, `geburten`, `auswanderer`, `paare`, `ehen`, `phasen`, `freunde`, `haeuser`, `mehrfamilienhaeuser`, `hochhaeuser`, `fabriken`, `bebauung`, `tramlinien`, `fuss`, `auto`, `bahn`, `wirtschaft` (Kennzahlen des Tages), `kranke`, `katastrophen` (laufende), `taten` (bekannt), `aufgeklaert`, `verurteilt`, `proteste`, `streiks` |
| `stadt_ereignisse.json` | die letzten 50 Ereignisse mit Kategorie (`kat`) und anklickbarer Person oder Gebäude |
| `stadt_karte.svg` | Grundriss der Stadt von oben (Straßen, Gebäude nach Art, Gleise, Haltestellen) |
| `stadt_endauswertung.json` | Endauswertung (vor dem Aussterben Zwischenstand): Eckdaten, Rekorde, Wendepunkt, Technologie, Verlauf |

## Entwicklung ohne Docker

Benötigt Rust (über [rustup](https://rustup.rs)) und einmalig Node.js 18 oder neuer, um
three.js und die Modelle vorzubereiten. `./scripts/start-lokal.sh` erledigt alle Schritte;
einzeln:

```bash
npm install                     # three.js
npm run prepare-assets          # Modelle aus Assets/*.zip nach build/ entpacken
cargo run --release             # http://localhost:8080 (nur dieser Rechner)
ZEITRAFFER=120 cargo run --release   # schneller Durchlauf (1 Tag ≈ 12 Minuten)
ADRESSE=0.0.0.0 cargo run --release  # auch im Heimnetz erreichbar
```

Fehlen `client/` oder `build/` im Startordner, nennt der Server das beim Start.

### Tests

```bash
cargo test                      # alle Tests
cargo test --lib sim::weather   # nur ein Bereich
cargo clippy --all-targets      # Hinweise zum Code
```

- Unit-Tests stehen in jedem Modul unter `#[cfg(test)] mod tests`, je Methode ein
  Untermodul mit mindestens einem Erfolgs- und einem Rand-/Fehlerfall.
- `tests/characterization.rs` prüft das Gesamtverhalten: gleicher Seed ergibt dieselbe
  Stadt, Spielstände der Node-Fassung (`tests/fixtures/`) laden ohne Verlust.
- `tests/http_*.rs` prüfen Webseite, Abfragen und Live-Datenstrom.
- `tests/tagesschritt.rs` vergleicht den Tagesschritt mit der Minutenrechnung (nach zwei
  Jahren innerhalb von 15 %) und misst das Tempo; nur im Release-Bau:
  `cargo test --release --test tagesschritt -- --ignored`.
- Die TFT-Anzeige hat eigene Tests: `cd tft && cargo test` (Stadtwechsel, Standby und
  Bildschirmschoner, Kamerafahrt, Aufteilung, Zeichnen, HTTP gegen einen Testserver).
- Uhr, Zufall und Ausgaben sind austauschbar (`WallClock`, Seed, `LogFn`), damit Tests
  ohne echte Zeit laufen.

## Aufbau

```
Assets/                      Kenney-Pakete (ZIP), werden beim Bauen entpackt
Assets/modelle/              eigene Gebäudemodelle (GLB, Dateiname = Katalogschlüssel)
scripts/prepare-assets.mjs   wählt die benötigten Modelle aus und komprimiert sie
scripts/upload-ergebnisse.sh täglicher Upload ins Ergebnis-Repository (Cron)
scripts/start-lokal.sh       Start ohne Docker (z. B. PC): three.js, Modelle, cargo run
src/main.rs                  Start, Takt-Thread, Speichern, Export-Zeitplan, Beenden
src/server/welt.rs           alle Städte, gemeinsamer Takt, Speichern mit Pause bei Fehlern
src/server/storage.rs        Spielstand v4 mit 10 Sicherungen, Migration aus v3
src/server/settings.rs       Einstellungen der Einrichtungsseite (einstellungen.json)
src/server/setup.rs          Abfragen der Einrichtungsseite (/api/einrichtung/…)
src/server/api_v1.rs         lesende API /api/v1 mit OpenAPI-Beschreibung und Datenstrom
src/server/schnell.rs        Schnelldurchlauf: Gleichschritt, CPU-Regler, Zwischenstand, Endbericht
client/ergebnis.html         Ergebnis des Schnelldurchlaufs (js/ergebnis.js)
src/server/uebersicht.rs     Städteübersicht: ein Abruf für alle Städte, Verlauf, Kartenaufnahmen
client/staedte.html          Städteübersicht als 2D-Seite (js/staedte.js, css/staedte.css)
client/einrichtung.html      Einrichtungsseite (js/setup.js, css/einrichtung.css)
src/config.rs                Einstellungen aus Umgebungsvariablen
src/server/http.rs           Abfragen (/api/…), Live-Datenstrom (/events), /stadt/<nr>/
src/server/hub.rs            Verteilung der Server-Sent Events an alle Browser
src/server/ticker.rs         Takt und Leistungswächter
src/server/export.rs         täglicher JSON-/SVG-Export
src/server/web.rs            Ausliefern von client/ und build/
src/sim/world.rs             Karte: Blöcke, Grundstücke, Viertel, Straßenbau
src/sim/expansion.rs         Stadterweiterung: volle Karte wächst um einen Ring von Blöcken
src/sim/population.rs        Zuzug, Wohnungssuche für Haushalte, Häuser, Umzüge, Tod
src/sim/routine.rs           Tagesablauf und Wege
src/sim/daystep.rs           Tagesschritt: ganzer Tag in einem Schritt für den Schnelldurchlauf
src/sim/transit.rs, tram.rs  Ringbahn, Straßenbahnplanung (A* mit Abrisskosten), Fahrpläne
src/sim/paths.rs             Wegsuche für Fußgänger und Autos
src/sim/calendar.rs          Tag, Jahr (80 Tage), Jahreszeit
src/sim/catalog.rs           Gebäudekatalog: Schlüssel, Quader, Baukosten, Funktion
src/sim/supply.rs            Versorgung: Nahrung, Lager, Wasser, Abwasser, Strom, Müll
src/sim/tech.rs              Technologiebaum: 83 Stufen, Querverknüpfungen, Kosten, Wirkungen
src/sim/research.rs          Forschungszentrum, Forschungspunkte, Auswahl, freigeschaltete Gebäude
src/sim/steering.rs          Selbststeuerung: Forschungswahl durch Einwohner oder Bürgermeister
src/sim/migration.rs         Folgestadt: Reisende übernehmen, Forschung zusammenführen
src/sim/life.rs              Einwohnerleben: Eigenschaften, Lebensphasen, Haushalte, Schule, Ehe, Geburt, Adoption, Auswanderung, Endauswertung
src/sim/social.rs            Beziehungen: Nähe, Treffen, Freundschaften, Partnerwahl
src/sim/economy.rs           Wirtschaft: Taler, fünf Systeme, Löhne, Mieten, Steuern, Plan, 12 Kennzahlen
src/sim/anarchy.rs           Anarchie: Zusammenhalt, Versammlung, Ordnungsfrage, Machtergreifung
src/sim/disaster.rs          Katastrophen (Vorwarnung, Ausbruch, Abklingen), Krankheit, Gegenmaßnahmen
src/sim/crime.rs             Gesetze und Kriminalität: Not, Gier, Taten, Entdeckung, Urteile, Superheld, Protest, Streik
src/sim/politics.rs          Politik: Stadtrat, Wahlen, Überzeugungen, Wissen mit Fehlern, Anträge, Steuern, Kürzungen
src/sim/weather.rs           Zufallswetter je Jahreszeit mit Trockenzeit
src/sim/tempo.rs             Test-Tempo x1 bis x100.000 (nur zum Testen)
src/sim/…                    Arbeit, Emotionen, Umwelt, Statistik, Ansicht für den Browser
client/                      Browser-Ansicht (three.js): Stadt, Figuren, Bahnen, Licht, Wetter, Oberfläche
tft/                         TFT-Anzeige für den 3,5-Zoll-TFT am Pi (eigenes Rust-Programm)
tft/src/app.rs               Ablauf: Abfragen, Stadtwechsel, Standby, Bildschirmschoner, Tipp
tft/src/render.rs, layout.rs Werte links, Karte rechts, Legende
tft/src/schoner.rs           Bildschirmschoner: Karte vergrößert, Kamerafahrt
tft/src/fb.rs, touch.rs      Framebuffer (/dev/fb0, FBIOBLANK) und Touch (evdev)
```

Bewegungen werden nicht Bild für Bild übertragen: Der Server schickt nur Wegstrecken mit
Startzeit, Fahrpläne der Bahnen sind rein zeitbasiert. Der Browser berechnet daraus die
Positionen selbst – das hält die Last auf dem Pi und im Netzwerk sehr klein.

## Lizenzen

- Grafiken: [Kenney](https://kenney.nl) (CC0) – City Kit Suburban/Commercial/Industrial/Roads,
  Car Kit, Train Kit, Mini Characters, Emotes Pack
- Eigene Gebäudemodelle in `Assets/modelle/`: mit dem AiModellCreator erzeugt
- [three.js](https://threejs.org) (MIT)
- Rust-Bibliotheken (MIT bzw. Apache-2.0): axum, tokio, serde, serde_json, flate2,
  chrono, libc, futures-util
