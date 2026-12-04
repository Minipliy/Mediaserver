# Jellyfin statt Mediaserver-App

Jellyfin ist ein kostenloser Medienserver mit fertigen Apps für iPhone, iPad, Mac und Apple TV. Er läuft auf dem Pi **neben** dem Mediaserver und liest dieselben Ordner (Musik, Filme, Serien), ändert daran aber nichts. So kannst du in Ruhe ausprobieren; ein Apple-Developer-Abo ist dafür nicht nötig.

## 1. DNS-Eintrag (einmalig, für unterwegs)

Im STRATO-Kundenbereich bei `minipliy.net`: Subdomain **`jellyfin`** anlegen, **A-Eintrag** auf die IP des VPS (dieselbe wie bei `media.minipliy.net`). Ohne diesen Eintrag funktioniert Jellyfin nur zu Hause.

## 2. Einrichten

Am Mac im Terminal:

```sh
cd ~/Desktop/Mediaserver
sh scripts/setup-jellyfin.sh
```

Das Skript fragt nach dem Passwort des Pi (beim Tippen erscheinen keine Zeichen) und erledigt:

- Jellyfin aus der offiziellen Paketquelle installieren,
- etwas zusätzlichen Arbeitsspeicher einrichten (komprimierter Swap; wichtig bei 1 GB RAM),
- Jellyfin sparsam einstellen und erst starten lassen, wenn die Medien-Festplatte da ist,
- die Firewall des Pi für das Heimnetz und den VPS öffnen (Port 8096),
- auf dem VPS `https://jellyfin.minipliy.net` einrichten (mit automatischer Rücknahme, falls etwas nicht stimmt).

Nur zu Hause, ohne VPS: `sh scripts/setup-jellyfin.sh nur-pi`.

Am Ende zeigt es die Adresse für zu Hause an (`http://PI-LAN-IP:8096`).

## 3. Ersteinrichtung im Browser (etwa 5 Minuten)

Die Adresse aus dem Skript öffnen (oder `https://jellyfin.minipliy.net`):

1. **Sprache:** Deutsch → Weiter.
2. **Benutzer:** Name und ein **starkes Passwort** (Jellyfin ist aus dem Internet erreichbar). Am besten im Passwortmanager speichern.
3. **Medienbibliotheken** – dreimal „Medienbibliothek hinzufügen“:

   | Inhaltstyp | Anzeigename | Ordner |
   |---|---|---|
   | Musik | Musik | `/mnt/media/Musik` |
   | Serien | Serien | `/mnt/media/Serien` |
   | Filme | Filme | `/mnt/media/Filme` |

   Jeweils: Sprache **Deutsch**, Land **Deutschland**. Weiter unten **„Trickplay-Bilder extrahieren“** und **„Kapitelbilder extrahieren“** ausschalten – das würde den Pi stundenlang beschäftigen.
4. **Metadatensprache:** Deutsch / Deutschland.
5. **Fernzugriff:** „Fernverbindungen zu diesem Server erlauben“ **an**, „Automatische Portzuordnung“ **aus**.
6. Fertig → anmelden.

Danach liest Jellyfin die Bibliothek ein und holt Cover und Beschreibungen. Beim ersten Mal kann das auf dem Pi eine halbe Stunde dauern; währenddessen ist er etwas langsamer.

## 4. Apps verbinden

Bei jeder App als **Server** `https://jellyfin.minipliy.net` eintragen und mit deinem Jellyfin-Benutzer anmelden. Zu Hause geht auch `http://PI-LAN-IP:8096` (schneller, weil nicht über den VPS).

| Gerät | Musik | Filme und Serien |
|---|---|---|
| iPhone / iPad | **Finamp** oder **Amperfy** (beide kostenlos, mit Downloads für offline) | **Swiftfin** (kostenlos) oder Infuse |
| Mac | **Amperfy** (kostenlos) oder im Browser | im Browser oder **Jellyfin Media Player** |
| Apple TV | – | **Swiftfin** oder Infuse |

Tipps:

- **Offline hören:** In Finamp oder Amperfy Alben/Playlists herunterladen, bevor du unterwegs bist.
- **Mehrere Personen:** Im Browser unter **Dashboard → Benutzer** eigene Konten anlegen; jeder hat dann eigene Playlists und „Weiterschauen“.
- Deine Dateien sind schon iPhone-tauglich (MP4 mit H.264, M4A, MP3). Darum spielt alles direkt ab, ohne dass der Pi umwandeln muss. Neue Videos am besten auch in diesem Format hinzufügen.

## 5. Und der Mediaserver?

Er läuft vorerst weiter. Dinge wie Hochladen aus der App, die Musiksuche und die Ausfall-Warnung gehören zum Mediaserver. Was er neu in die Ordner legt, erscheint automatisch auch in Jellyfin. Wenn du nach einer Testphase nur noch Jellyfin benutzt, kann der Mediaserver ausgeschaltet werden (das spart etwa 50 MB Arbeitsspeicher).

## Aktualisieren und Hilfe

- **Neue Jellyfin-Version:** dasselbe Skript noch einmal starten. Einstellungen und Bibliothek bleiben.
- **Läuft Jellyfin?** `ssh pi systemctl status jellyfin`
- **Seite lädt unterwegs nicht:** DNS-Eintrag prüfen (`host jellyfin.minipliy.net`), ein paar Minuten warten, dann das Skript noch einmal laufen lassen.
- **Pi wird sehr langsam:** Meist läuft gerade der erste Bibliotheks-Scan. Abwarten; unter **Dashboard → Geplante Aufgaben** sieht man, was er tut.
