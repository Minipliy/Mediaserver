# Eigener Passwort-Tresor mit Vaultwarden

Diese Anleitung richtet einen eigenen Passwortmanager ein. Danach liegen deine Passwörter auf **deinem** Server statt bei einer fremden Firma, und du benutzt trotzdem die bekannten, kostenlosen **Bitwarden-Apps** auf PC, Browser und Handy.

## Wie das Ganze funktioniert

- **Vaultwarden** ist das Programm auf dem Server. Es spricht dieselbe „Sprache“ wie der offizielle Bitwarden-Server, deshalb funktionieren alle Bitwarden-Apps damit.
- Es läuft auf dem **VPS** (dem gemieteten Server bei STRATO), nicht auf dem Raspberry Pi. Der VPS ist immer online und hat schon Caddy mit HTTPS. Fällt zu Hause das Internet aus, kommst du trotzdem an deine Passwörter.
- Vaultwarden läuft in einem **Docker-Container**, also in einer abgeschlossenen Box. Die Box ist nur von innen erreichbar; nach außen spricht nur **Caddy**, unter `https://vault.minipliy.net`, und Caddy kümmert sich selbst um das HTTPS-Zertifikat.
- **Wichtig:** Deine Passwörter werden **auf deinem Gerät** mit deinem **Master-Passwort** verschlüsselt, bevor sie den Server erreichen. Auf dem Server liegt nur unlesbarer Datensalat. Selbst wer den Server knackt, sieht deine Passwörter nicht.
- Die Kehrseite: **Das Master-Passwort kann niemand zurücksetzen**, auch du nicht über den Server. Vergessen = alles weg.
- Jede Nacht um etwa 3:30 Uhr legt der Server eine **Sicherung** an (die letzten 30 Tage bleiben).

## 1. DNS-Eintrag anlegen (einmalig)

Im STRATO-Kundenbereich bei der Domain `minipliy.net`:

1. Subdomain **`vault`** anlegen.
2. Bei dieser Subdomain unter DNS einen **A-Eintrag** auf die IP-Adresse des VPS setzen (dieselbe wie bei `media.minipliy.net`).
3. Etwas warten (meist Minuten, selten bis zu einigen Stunden).

Prüfen am Mac im Terminal (es muss die IP des VPS erscheinen):

```sh
host vault.minipliy.net
```

## 2. Vaultwarden einrichten

Am Mac im Ordner `Mediaserver`:

```sh
sh scripts/setup-vaultwarden.sh
```

Das Skript kopiert sich auf den VPS und erledigt dort alles: Docker installieren (falls nötig), Vaultwarden starten, Caddy-Eintrag hinzufügen und prüfen, nächtliche Sicherung einrichten. Ist die neue Caddy-Konfiguration fehlerhaft, stellt es automatisch die alte wieder her; die anderen Seiten (Mediaserver, Website, Hyse) bleiben also unberührt.

Am Ende steht: **„Registrierung ist offen“**. Ab jetzt hast du **eine Stunde**, um dein Konto anzulegen; danach schließt sich die Registrierung von selbst.

## 3. Konto anlegen und die Tür schließen

1. Im Browser **https://vault.minipliy.net** öffnen → **„Konto erstellen“**.
2. E-Mail-Adresse und Name eintragen (es werden keine Mails verschickt; die Adresse ist nur dein Benutzername).
3. **Master-Passwort** wählen: lang, aber merkbar, z. B. vier bis fünf zufällige Wörter: `Kaktus-Regen-Laterne-Fahrrad-7`. **Aufschreiben** und zu Hause sicher aufbewahren (nicht im Handy, nicht in einer Datei).
4. Anmelden und einmal umsehen.
5. Registrierung sofort schließen:

   ```sh
   sh scripts/setup-vaultwarden.sh zu
   ```

Jetzt kann niemand sonst mehr ein Konto anlegen. Soll später z. B. ein Familienmitglied ein Konto bekommen: `sh scripts/setup-vaultwarden.sh auf` (wieder eine Stunde offen), danach `zu`.

**Sehr empfohlen – Zwei-Faktor-Anmeldung:** Im Web-Tresor oben rechts → **Kontoeinstellungen → Sicherheit → Zweistufige Anmeldung → Authentifizierungs-App** (z. B. mit der App „Google Authenticator“ oder der iPhone-Passwörter-App). Den **Wiederherstellungscode** ausdrucken bzw. zu dem Master-Passwort legen.

## 4. Handy verbinden

### iPhone

1. Im App Store **„Bitwarden Password Manager“** installieren (vom Hersteller Bitwarden Inc.).
2. Beim Anmelden steht oben **„Anmelden bei: bitwarden.com“** → antippen → **„Selbst gehostet“**.
3. Bei **Server-URL** eintragen: `https://vault.minipliy.net` → Speichern.
4. Mit E-Mail und Master-Passwort anmelden. Tipp: in der App unter Einstellungen → Kontosicherheit **Mit Face ID entsperren** einschalten.
5. **Automatisch ausfüllen einschalten:** iPhone-**Einstellungen → Allgemein → Automatisch ausfüllen & Passwörter** → **Bitwarden** einschalten. „Passwörter“ (iCloud-Schlüsselbund) kannst du dort ausschalten, damit nicht zwei Programme gleichzeitig fragen.
6. Ab jetzt erscheint beim Antippen eines Anmeldefelds über der Tastatur ein Vorschlag bzw. „Passwörter“ → Bitwarden.

### Android

1. Im Play Store **„Bitwarden Password Manager“** installieren.
2. Beim Anmelden **„Anmelden bei: bitwarden.com“** → **„Selbst gehostet“** → Server-URL `https://vault.minipliy.net` → Speichern → anmelden.
3. In der App: **Einstellungen → Automatisch ausfüllen → Autofill-Dienst** einschalten. Android fragt nach dem bevorzugten Dienst → **Bitwarden** wählen (alternativ: Android-Einstellungen → **Passwörter & Konten** → Bevorzugter Dienst → Bitwarden).
4. Den Passwortspeicher von Google kannst du dort ausschalten, damit nur noch Bitwarden fragt.
5. Entsperren mit Fingerabdruck: in der App unter Einstellungen → Kontosicherheit.

## 5. PC verbinden

### Browser-Erweiterung (das Wichtigste)

1. Erweiterung installieren:
   - **Chrome / Edge / Brave:** im Chrome Web Store „Bitwarden Password Manager“
   - **Firefox:** bei addons.mozilla.org „Bitwarden Password Manager“
   - **Safari (Mac):** die App „Bitwarden“ aus dem Mac App Store installieren, öffnen, dann Safari → Einstellungen → Erweiterungen → Bitwarden einschalten
2. Auf das Bitwarden-Symbol in der Symbolleiste klicken (ggf. über das Puzzle-Symbol anheften).
3. **„Anmelden bei: bitwarden.com“** → **„Selbst gehostet“** → `https://vault.minipliy.net` → Speichern → anmelden.
4. Den **eingebauten Passwortspeicher des Browsers ausschalten**, sonst fragen zwei Programme:
   - Chrome: Einstellungen → Autofill und Passwörter → Google Passwortmanager → Einstellungen → „Speichern von Passwörtern anbieten“ aus
   - Firefox: Einstellungen → Datenschutz & Sicherheit → „Fragen, ob Zugangsdaten gespeichert werden sollen“ aus
   - Safari: Einstellungen → Automatisch ausfüllen → „Benutzernamen und Passwörter“ aus
5. Benutzen: Auf einer Anmeldeseite erscheint ein kleines Bitwarden-Feld im Eingabefeld, oder du klickst auf das Symbol und wählst den Eintrag. Neue Passwörter bietet Bitwarden nach dem Anmelden zum Speichern an. Der **Generator** (im Symbol → „Generator“) erzeugt sichere neue Passwörter.

### Desktop-App (optional)

Unter **bitwarden.com/download** (Windows, Linux) bzw. im **Mac App Store** „Bitwarden“. Beim Anmelden wieder **„Selbst gehostet“** und dieselbe Server-URL. Die Desktop-App ist praktisch zum Aufräumen und Suchen; zum Ausfüllen reicht die Browser-Erweiterung.

## 6. Passwörter aus dem alten Passwortmanager übernehmen

Das geht am bequemsten im **Web-Tresor** (https://vault.minipliy.net) am PC.

1. **Aus dem alten Programm exportieren** (als CSV-Datei):
   - **Chrome:** `chrome://password-manager/settings` → „Passwörter exportieren“
   - **Apple Passwörter (Mac):** App „Passwörter“ → Menü **Ablage → Alle Passwörter in Datei exportieren**
   - **Firefox:** `about:logins` → ⋯ → „Zugangsdaten exportieren“
   - **1Password, LastPass, KeePass & Co.:** im Programm „Exportieren“ wählen
2. Im Web-Tresor: **Werkzeuge → Daten importieren** → beim Format das alte Programm auswählen (z. B. „Chrome (csv)“) → Datei wählen → **Daten importieren**.
3. Kurz prüfen, ob alles da ist.
4. **Die Exportdatei danach sofort löschen und den Papierkorb leeren** – sie enthält alle Passwörter unverschlüsselt.
5. Erst wenn du dich ein paar Tage sicher fühlst: die Passwörter im alten Programm löschen.

## 7. Sicherungen

Auf dem VPS entsteht jede Nacht automatisch eine Sicherung (letzte 30 Tage, unter `/var/backups/vaultwarden`). Weil sie **auf demselben Server** liegt, hilft sie nicht, wenn der ganze Server weg ist. Darum ab und zu (z. B. einmal im Monat) eine Kopie auf den Mac holen:

```sh
sh scripts/setup-vaultwarden.sh holen
```

Die Datei landet in `Dokumente/Vaultwarden-Sicherungen`. Die Passwörter darin sind weiterhin mit deinem Master-Passwort verschlüsselt. Trotzdem gut aufbewahren (z. B. zusätzlich USB-Stick).

**Zweite, unabhängige Sicherung:** Im Web-Tresor **Werkzeuge → Tresor exportieren** → Format **„.json (Verschlüsselt)“** → Art **„Passwortgeschützt“** wählen und ein eigenes Export-Passwort vergeben (aufschreiben!). Diese Datei kann man in jeden Bitwarden-kompatiblen Tresor wieder importieren, auch in ein ganz neues Konto. (Die andere Art, an das Konto gebunden, geht nur ins selbe Konto zurück – das hilft nicht, wenn der Server samt Konto weg ist.) Den Export ab und zu wiederholen.

Weitere Befehle:

| Befehl | Was er tut |
|---|---|
| `sh scripts/setup-vaultwarden.sh status` | zeigt, ob alles läuft, wie viele Konten es gibt und die neueste Sicherung |
| `sh scripts/setup-vaultwarden.sh sicherung` | legt sofort eine Sicherung an |
| `sh scripts/setup-vaultwarden.sh` | **Aktualisieren**: holt die neueste Vaultwarden-Version (etwa einmal im Monat sinnvoll; Daten bleiben) |

## 8. Was passiert, wenn der Server weg ist?

- **Kurz nicht erreichbar** (Wartung, Störung): Die Apps auf Handy und PC haben eine **verschlüsselte Kopie** deines Tresors. Du kannst weiter Passwörter **ansehen und ausfüllen**. Neue Einträge speichern und Änderungen gehen erst wieder, wenn der Server zurück ist.
- **Server ganz weg** (gekündigt, kaputt): Neuen Server einrichten, `sh scripts/setup-vaultwarden.sh` laufen lassen (aber **kein** neues Konto anlegen), dann die Sicherung vom Mac einspielen:

  ```sh
  sh scripts/setup-vaultwarden.sh wiederherstellen ~/Documents/Vaultwarden-Sicherungen/vaultwarden-….tar.gz
  ```

  Danach wie gewohnt mit E-Mail und Master-Passwort anmelden.
- **Keine Sicherung mehr da:** Den verschlüsselten JSON-Export aus Schritt 7 in einen neuen Tresor importieren (eigener Server oder bitwarden.com). Ohne jede Sicherung hilft nur noch die Kopie in einer App, die noch angemeldet ist: dort nichts abmelden, sondern im Web-Tresor oder in der Desktop-App sofort einen Export machen.

## 9. Admin-Seite (nur bei Bedarf)

Vaultwarden hat eine Verwaltungsseite unter `/admin`. Sie ist **aus**, solange du sie nicht brauchst – das ist sicherer. Einschalten:

```sh
sh scripts/setup-vaultwarden.sh admin
```

Das Skript fragt nach einem **eigenen** Admin-Passwort (nicht das Master-Passwort) und speichert es nur verschlüsselt (Argon2). Auf der Admin-Seite nur nachsehen, **keine Einstellungen speichern** – sonst gelten die Einstellungen aus dem Skript (z. B. „Registrierung zu“) nicht mehr. Danach wieder ausschalten:

```sh
sh scripts/setup-vaultwarden.sh admin-aus
```

## Häufige Fragen

- **Kostet das etwas?** Nein. Vaultwarden und die Bitwarden-Apps sind kostenlos; sogar Extras wie der Code-Generator für Zwei-Faktor-Codes sind mit Vaultwarden freigeschaltet.
- **„Zertifikatsfehler“ oder Seite lädt nicht:** Meist ist der DNS-Eintrag noch nicht angekommen. `host vault.minipliy.net` prüfen, ein paar Minuten warten, dann `sh scripts/setup-vaultwarden.sh status`.
- **Master-Passwort vergessen?** Leider nicht rettbar. Darum aufschreiben.
- **Kann ich das Konto auf mehreren Geräten gleichzeitig nutzen?** Ja, beliebig viele; Änderungen erscheinen nach wenigen Sekunden überall.
