#!/bin/sh
# Zieht Musik, Filme und Serien vom USB-Stick auf die große Festplatte (HDD) um und legt die
# wichtigen Daten (Datenbanken und Konten von Mediaserver und Jellyfin) auf den Stick statt
# auf die empfindliche SD-Karte. Danach:
#
#   HDD   → /mnt/media          Musik, Filme, Serien (Pfad wie bisher: Apps, Jellyfin und
#                               Netzwerkfreigabe merken nichts)
#   Stick → /mnt/daten          miniply/ und jellyfin/ (eingebunden unter /var/lib/…)
#                               alte-medien-kopie/  (bisherige Medien, bis du sie löschst)
#   jede Nacht eine Kopie der Einstellungen und Datenbanken auf die HDD
#                               (/mnt/media/.einstellungen-sicherung, 30 Tage)
#
# Vom Mac aus starten (fragt nach dem Passwort des Pi):
#   sh scripts/medien-auf-hdd.sh              umziehen (fragt vor dem Löschen der HDD nach)
#   sh scripts/medien-auf-hdd.sh status       zeigt, was wo liegt
#   sh scripts/medien-auf-hdd.sh aufraeumen   alte Medien-Kopie vom Stick löschen (erst, wenn alles läuft)
# Läuft der Umzug schon und bricht die Verbindung ab: einfach noch einmal starten.
set -eu

befehl=${1:-umziehen}

if [ "$(uname -s)" = Darwin ]; then
    case "$befehl" in umziehen|status|aufraeumen) ;; *) echo "Aufruf: sh scripts/medien-auf-hdd.sh [status|aufraeumen]" >&2; exit 1 ;; esac
    scp -q "$0" pi:/tmp/medien-auf-hdd.sh
    ssh -t pi "sudo sh /tmp/medien-auf-hdd.sh $befehl; rm -f /tmp/medien-auf-hdd.sh"
    exit 0
fi

[ "$(id -u)" -eq 0 ] || { echo "Bitte mit sudo starten: sudo sh $0 $befehl" >&2; exit 1; }

medien=/mnt/media
daten=/mnt/daten
neu=/mnt/hdd-neu
hdd_name=MEDIEN-HDD
stick_name=DATEN
alt_name=SICHERUNG
programm=/usr/local/sbin/medien-umzug
zustand=/var/lib/medien-umzug
fstab=/etc/fstab
sicherung=$medien/.einstellungen-sicherung
dienste="jellyfin smbd miniply miniply-music miniply-prepare.service miniply-prepare.timer miniply-music-update.timer miniply-music-update.path"

sag() { printf '%s %s\n' "$(date +%H:%M)" "$*"; }
uuid_von() { blkid -s UUID -o value "$1" 2>/dev/null || true; }
platte_von() { lsblk -no PKNAME "$1" 2>/dev/null | head -n 1; }

# Wo stehen wir? umgezogen = in der fstab hängt schon die HDD unter /mnt/media.
hdd_teil() { blkid -L "$hdd_name" 2>/dev/null || blkid -L "$alt_name" 2>/dev/null || true; }
stick_teil() { blkid -L "$stick_name" 2>/dev/null || findmnt -no SOURCE "$medien" 2>/dev/null || true; }
umgezogen() {
    teil=$(blkid -L "$hdd_name" 2>/dev/null || true)
    [ -n "$teil" ] && grep -q "^UUID=$(uuid_von "$teil")[[:space:]]\+$medien[[:space:]]" "$fstab"
}

# ---------- Hilfen ----------
dienste_stoppen() {
    install -d -m 0755 "$zustand"
    : > "$zustand/aktive-dienste"
    for d in $dienste; do
        if systemctl is-active --quiet "$d" 2>/dev/null; then echo "$d" >> "$zustand/aktive-dienste"; fi
    done
    # Timer zuerst, damit nichts Neues startet.
    for d in miniply-prepare.timer miniply-music-update.timer miniply-music-update.path $dienste; do
        systemctl stop "$d" >/dev/null 2>&1 || true
    done
}

dienste_starten() {
    [ -f "$zustand/aktive-dienste" ] || return 0
    while read -r d; do systemctl start "$d" >/dev/null 2>&1 || sag "Achtung: $d startet nicht."; done < "$zustand/aktive-dienste"
}

zaehlen() { # ORDNER → Anzahl Dateien und Bytes
    ( cd "$1" && find Musik Filme Serien -type f 2>/dev/null | wc -l; du -sb Musik Filme Serien 2>/dev/null | awk '{s+=$1} END {print s+0}' ) | tr '\n' ' '
}

alte_medien_sichern() { # Stick unter $1 eingebunden: bisherige Medien in einen Unterordner
    install -d -m 0755 "$1/alte-medien-kopie"
    for eintrag in "$1"/* "$1"/.[!.]* "$1"/..?*; do
        [ -e "$eintrag" ] || continue
        case "$(basename "$eintrag")" in lost+found|alte-medien-kopie|miniply|jellyfin) continue ;; esac
        mv "$eintrag" "$1/alte-medien-kopie/"
    done
}

# Macht alles rückgängig, falls nach dem Umbau der fstab etwas nicht stimmt.
zurueck() {
    sag "Etwas hat nicht geklappt; stelle den alten Zustand wieder her …"
    for m in /var/lib/jellyfin /var/lib/miniply "$daten" "$medien" "$neu"; do umount "$m" >/dev/null 2>&1 || true; done
    [ ! -f "$zustand/fstab.vorher" ] || cp -p "$zustand/fstab.vorher" "$fstab"
    systemctl daemon-reload
    st=$(cat "$zustand/stick" 2>/dev/null || true)
    if [ -n "$st" ]; then
        mount "$st" "$medien" || true
        if [ -d "$medien/alte-medien-kopie" ]; then
            for eintrag in "$medien/alte-medien-kopie"/* "$medien/alte-medien-kopie"/.[!.]* "$medien/alte-medien-kopie"/..?*; do
                [ -e "$eintrag" ] || continue
                mv "$eintrag" "$medien/" || true
            done
            rmdir "$medien/alte-medien-kopie" 2>/dev/null || true
        fi
        # Die Kopien der Datenordner wieder weg; die Originale liegen noch auf der SD-Karte.
        rm -rf "$medien/miniply" "$medien/jellyfin"
    fi
    rm -f /etc/systemd/system/*.service.d/medien-umzug.conf
    systemctl daemon-reload
    dienste_starten
    printf '%s\n' "FEHLER $(date '+%d.%m.%Y %H:%M') Umzug zurückgenommen, alles wie vorher" > "$zustand/ergebnis"
    sag "Alter Zustand ist wieder aktiv. Die Medien liegen weiter auf dem Stick."
    exit 1
}

einstellungen_sichern() {
    mountpoint -q "$medien" || { echo "$medien ist nicht eingebunden." >&2; exit 1; }
    install -d -m 0700 "$sicherung"
    arbeit=$(mktemp -d)
    trap 'rm -rf "$arbeit"' EXIT
    if [ -f /var/lib/miniply/miniply.sqlite ]; then
        sqlite3 /var/lib/miniply/miniply.sqlite ".backup '$arbeit/miniply.sqlite'"
    fi
    lief=false
    if systemctl is-active --quiet jellyfin; then lief=true; systemctl stop jellyfin; fi
    tar -C / --exclude='var/lib/miniply/miniply.sqlite*' --exclude='var/lib/jellyfin/transcodes' \
        -czf "$arbeit/system.tar.gz" etc/miniply etc/jellyfin var/lib/miniply var/lib/jellyfin 2>/dev/null || true
    ! $lief || systemctl start jellyfin
    datei="$sicherung/einstellungen-$(date +%Y-%m-%d_%H%M).tar"
    tar -C "$arbeit" -cf "$datei" .
    chmod 600 "$datei"
    find "$sicherung" -name 'einstellungen-*.tar' -mtime +30 -delete
    echo "Einstellungen gesichert: $datei"
}

# ---------- Schritt 1 (im Vordergrund): prüfen, HDD vorbereiten, Umzug starten ----------
umziehen() {
    if systemctl is-active --quiet medien-umzug 2>/dev/null; then
        echo "Der Umzug läuft schon. Ich zeige den Fortschritt (Strg+C beendet nur die Anzeige):"
        mitlesen
        return
    fi
    if umgezogen && grep -q '^OK' "$zustand/ergebnis" 2>/dev/null; then
        echo "Der Umzug ist schon erledigt."
        status
        return
    fi
    command -v rsync >/dev/null && command -v sqlite3 >/dev/null || {
        apt-get update -qq; DEBIAN_FRONTEND=noninteractive apt-get install -y -qq rsync sqlite3 >/dev/null; }

    hdd=$(hdd_teil)
    [ -n "$hdd" ] || { echo "Die 1-TB-Festplatte ($alt_name bzw. $hdd_name) ist nicht angesteckt." >&2; exit 1; }
    if ! umgezogen; then
        stick=$(findmnt -no SOURCE "$medien" 2>/dev/null || true)
        [ -n "$stick" ] || { echo "$medien ist nicht eingebunden; ohne die Medien kann ich nicht umziehen." >&2; exit 1; }
        [ "$(platte_von "$stick")" != "$(platte_von "$hdd")" ] || { echo "Stick und HDD sind dieselbe Platte?" >&2; exit 1; }
        install -d -m 0755 "$zustand"
        echo "$stick" > "$zustand/stick"
        echo "$(uuid_von "$stick")" > "$zustand/stick-uuid"
    fi

    # Alte nächtliche Sicherung auf die HDD abschalten: die HDD wird jetzt der Hauptspeicher.
    systemctl disable --now medien-sicherung.timer >/dev/null 2>&1 || true
    rm -f /etc/systemd/system/medien-sicherung.service /etc/systemd/system/medien-sicherung.timer /usr/local/sbin/medien-sicherung
    rm -rf /var/lib/medien-sicherung
    systemctl daemon-reload

    if [ "$(blkid -s LABEL -o value "$hdd")" = "$alt_name" ]; then
        platte=/dev/$(platte_von "$hdd")
        echo
        echo "Die HDD wird jetzt für die Medien neu angelegt (Linux-Format ext4):"
        printf '  %s  %s  %s  (jetzt: %s, enthält nur die Sicherung von heute)\n' \
            "$(basename "$platte")" "$(lsblk -dno SIZE "$platte" | tr -d ' ')" "$(lsblk -dno MODEL "$platte")" "$alt_name"
        echo "Die Medien auf dem Stick bleiben dabei unberührt."
        printf 'Zum Bestätigen LÖSCHEN eintippen: '
        read -r ok
        [ "$ok" = "LÖSCHEN" ] || { echo "Abgebrochen, nichts verändert."; exit 1; }
        ! mountpoint -q /mnt/sicherung || umount /mnt/sicherung
        for alt in $(lsblk -lnpo NAME,TYPE "$platte" | awk '$2 == "part" {print $1}'); do wipefs -a -q "$alt" || true; done
        wipefs -a -q "$platte"
        printf 'label: gpt\n,,L\n' | sfdisk -q "$platte"
        udevadm settle
        teil=$(lsblk -lnpo NAME,TYPE "$platte" | awk '$2 == "part" {print $1; exit}')
        mkfs.ext4 -q -F -L "$hdd_name" -m 1 "$teil"
        udevadm settle
        [ -n "$(blkid -L "$hdd_name" 2>/dev/null || true)" ] || { echo "Die HDD wurde nicht richtig angelegt." >&2; exit 1; }
        echo "HDD angelegt."
    fi

    [ "$0" -ef "$programm" ] || install -m 0755 "$0" "$programm"
    rm -f "$zustand/ergebnis"
    echo
    echo "Der Umzug startet jetzt auf dem Pi und läuft dort weiter, auch wenn dieses Fenster zugeht."
    echo "Das Kopieren von etwa 70 GB dauert ungefähr 20 bis 60 Minuten."
    echo "In dieser Zeit sind Mediaserver und Jellyfin am Ende einige Minuten nicht erreichbar"
    echo "(die Ausfall-Warnung meldet das eventuell; das ist dann normal)."
    echo
    systemd-run --quiet --unit=medien-umzug --collect -p Type=exec "$programm" ausfuehren
    mitlesen
}

mitlesen() {
    journalctl -f -n 50 -o cat -u medien-umzug &
    leser=$!
    trap 'kill $leser 2>/dev/null; exit 0' INT
    sleep 2
    while systemctl is-active --quiet medien-umzug 2>/dev/null; do sleep 3; done
    sleep 2
    kill "$leser" 2>/dev/null || true
    echo
    cat "$zustand/ergebnis" 2>/dev/null || echo "Kein Ergebnis gefunden; Protokoll: sudo journalctl -u medien-umzug"
}

# ---------- Schritt 2 (im Hintergrund auf dem Pi) ----------
ausfuehren() {
    hdd=$(blkid -L "$hdd_name")
    if ! umgezogen; then
        stick=$(cat "$zustand/stick")
        install -d -m 0755 "$neu"
        mountpoint -q "$neu" || mount "$hdd" "$neu"

        sag "1/6 Kopiere die Medien auf die HDD (Dienste laufen dabei weiter) …"
        nice -n 10 rsync -aHAX --numeric-ids --exclude=/lost+found --exclude=/miniply --exclude=/jellyfin --exclude=/alte-medien-kopie --info=stats1 "$medien/" "$neu/"

        sag "2/6 Dienste kurz anhalten und letzte Änderungen kopieren …"
        dienste_stoppen
        trap zurueck EXIT
        rsync -aHAX --numeric-ids --delete --exclude=/lost+found --exclude=/miniply --exclude=/jellyfin --exclude=/alte-medien-kopie "$medien/" "$neu/"
        quelle=$(zaehlen "$medien"); ziel=$(zaehlen "$neu")
        [ "$quelle" = "$ziel" ] || { sag "Die Kopie stimmt nicht (Stick: $quelle, HDD: $ziel)."; exit 1; }
        sag "   Kopie geprüft: $(echo "$ziel" | awk '{print $1}') Dateien, identisch."

        sag "3/6 Daten von Mediaserver und Jellyfin auf den Stick …"
        alte_medien_sichern "$medien"
        for teil in miniply jellyfin; do
            install -d "$medien/$teil"
            rsync -aHAX --numeric-ids --delete "/var/lib/$teil/" "$medien/$teil/"
        done
        chmod 755 "$medien"
        chown root:root "$medien"
        setfacl -b "$medien" 2>/dev/null || true
        umount "$medien"
        umount "$neu"
        rmdir "$neu" 2>/dev/null || true

        sag "4/6 Festplatten neu zuordnen …"
        cp -p "$fstab" "$zustand/fstab.vorher"
        cp -p "$fstab" "/etc/fstab.vor-hdd-umzug"
        stick_uuid=$(cat "$zustand/stick-uuid")
        hdd_uuid=$(uuid_von "$hdd")
        awk -v s="UUID=$stick_uuid" -v m="$medien" -v d="$daten" '
            $1 == s && $2 == m { $2 = d }
            { print }' "$zustand/fstab.vorher" > "$fstab.neu"
        grep -q "^UUID=$stick_uuid[[:space:]]" "$fstab.neu" || \
            echo "UUID=$stick_uuid  $daten  ext4  defaults,noatime,nofail,x-systemd.device-timeout=30s  0  2" >> "$fstab.neu"
        {
            echo "# Medien-HDD und Daten-Stick (scripts/medien-auf-hdd.sh)"
            echo "UUID=$hdd_uuid  $medien  ext4  defaults,noatime,nofail,x-systemd.device-timeout=30s  0  2"
            echo "$daten/miniply   /var/lib/miniply   none  bind,nofail,x-systemd.requires-mounts-for=$daten  0  0"
            echo "$daten/jellyfin  /var/lib/jellyfin  none  bind,nofail,x-systemd.requires-mounts-for=$daten  0  0"
        } >> "$fstab.neu"
        # Jede Zeile braucht mindestens Quelle, Ziel, Typ und Optionen.
        if awk '!/^[[:space:]]*(#|$)/ && NF < 4 {bad = 1} END {exit bad}' "$fstab.neu"; then
            mv "$fstab.neu" "$fstab"
        else
            sag "Die neue fstab wäre fehlerhaft."; exit 1
        fi
        install -d -m 0755 "$medien" "$daten"
        systemctl daemon-reload
    else
        trap zurueck EXIT
    fi

    sag "5/6 Einbinden und Dienste starten …"
    mountpoint -q "$medien" || mount "$medien"
    mountpoint -q "$daten" || mount "$daten"
    mountpoint -q /var/lib/miniply || mount /var/lib/miniply
    mountpoint -q /var/lib/jellyfin || mount /var/lib/jellyfin
    [ -d "$medien/Musik" ] && [ -f /var/lib/miniply/miniply.sqlite ] || { sag "Nach dem Einbinden fehlen Dateien."; exit 1; }
    # Dienste starten nur, wenn ihre Daten auf dem Stick eingebunden sind.
    for unit in miniply miniply-music miniply-music-update; do
        install -d "/etc/systemd/system/$unit.service.d"
        printf '[Unit]\nRequiresMountsFor=/var/lib/miniply\n' > "/etc/systemd/system/$unit.service.d/medien-umzug.conf"
    done
    install -d /etc/systemd/system/jellyfin.service.d
    printf '[Unit]\nRequiresMountsFor=/var/lib/jellyfin\n' > /etc/systemd/system/jellyfin.service.d/medien-umzug.conf
    systemctl daemon-reload
    e2label "$(findmnt -no SOURCE "$daten")" "$stick_name" 2>/dev/null || true
    dienste_starten

    bind=$(sed -n 's/^MINIPLY_BIND=//p' /etc/miniply/server.env 2>/dev/null | tail -n 1)
    i=0
    until curl -fsS -m 5 "http://${bind:-127.0.0.1:8080}/healthz" >/dev/null 2>&1; do
        i=$((i + 5)); [ "$i" -lt 600 ] || { sag "Der Mediaserver antwortet nicht."; exit 1; }; sleep 5
    done
    i=0
    until [ "$(curl -s -m 5 http://127.0.0.1:8096/health || true)" = Healthy ]; do
        i=$((i + 5)); [ "$i" -lt 300 ] || { sag "Jellyfin antwortet nicht."; exit 1; }; sleep 5
    done
    trap - EXIT

    sag "6/6 Nächtliche Sicherung der Einstellungen auf die HDD einrichten …"
    cat > /etc/systemd/system/einstellungen-sicherung.service <<EOF
[Unit]
Description=Sicherung der Einstellungen und Datenbanken (Stick) auf die HDD
RequiresMountsFor=$medien /var/lib/miniply /var/lib/jellyfin

[Service]
Type=oneshot
ExecStart=$programm einstellungen-sichern
EOF
    cat > /etc/systemd/system/einstellungen-sicherung.timer <<'EOF'
[Unit]
Description=Nächtliche Sicherung der Einstellungen

[Timer]
OnCalendar=*-*-* 04:15
RandomizedDelaySec=15min
Persistent=true

[Install]
WantedBy=timers.target
EOF
    systemctl daemon-reload
    systemctl enable --now einstellungen-sicherung.timer >/dev/null 2>&1
    einstellungen_sichern >/dev/null || sag "Achtung: Die erste Sicherung der Einstellungen hat nicht geklappt."

    printf '%s\n' "OK $(date '+%d.%m.%Y %H:%M') Umzug fertig. Medien auf der HDD ($(df -h "$medien" | awk 'NR == 2 {print $4}') frei), Daten auf dem Stick." > "$zustand/ergebnis"
    sag "Fertig. Mediaserver und Jellyfin laufen wieder."
}

status() {
    printf 'Medien (HDD):   '; findmnt -no SOURCE,SIZE,AVAIL "$medien" 2>/dev/null | awk '{print $1", "$3" frei von "$2}' | grep . || echo "nicht eingebunden"
    printf 'Daten (Stick):  '; findmnt -no SOURCE,SIZE,AVAIL "$daten" 2>/dev/null | awk '{print $1", "$3" frei von "$2}' | grep . || echo "nicht eingebunden"
    for p in /var/lib/miniply /var/lib/jellyfin; do
        printf '  %-18s %s\n' "$p" "$(mountpoint -q "$p" && echo "liegt auf dem Stick" || echo "liegt auf der SD-Karte")"
    done
    if [ -d "$daten/alte-medien-kopie" ]; then
        echo "Alte Medien-Kopie auf dem Stick: $(du -sh "$daten/alte-medien-kopie" 2>/dev/null | cut -f1) (löschen mit: sh scripts/medien-auf-hdd.sh aufraeumen)"
    fi
    printf 'Letzte Sicherung der Einstellungen: '
    ls -1t "$sicherung"/einstellungen-*.tar 2>/dev/null | head -n 1 | sed 's|.*/einstellungen-||; s|\.tar$||' | grep . || echo "noch keine"
    [ ! -f "$zustand/ergebnis" ] || echo "Umzug: $(cat "$zustand/ergebnis")"
}

aufraeumen() {
    umgezogen && mountpoint -q "$daten" && mountpoint -q "$medien" || { echo "Der Umzug ist noch nicht fertig; nichts gelöscht." >&2; exit 1; }
    [ -d "$daten/alte-medien-kopie" ] || { echo "Es gibt keine alte Medien-Kopie mehr."; exit 0; }
    alt=$(zaehlen "$daten/alte-medien-kopie"); jetzt=$(zaehlen "$medien")
    echo "Alte Kopie auf dem Stick: $(echo "$alt" | awk '{print $1}') Dateien, $(du -sh "$daten/alte-medien-kopie" | cut -f1)."
    echo "Auf der HDD:              $(echo "$jetzt" | awk '{print $1}') Dateien."
    if [ "$(echo "$jetzt" | awk '{print $1}')" -lt "$(echo "$alt" | awk '{print $1}')" ]; then
        echo "Auf der HDD sind weniger Dateien als in der alten Kopie. Zur Sicherheit wird nichts gelöscht." >&2
        exit 1
    fi
    echo "Danach liegen Musik, Filme und Serien nur noch auf der HDD (ohne Sicherung)."
    printf 'Alte Kopie endgültig löschen? Zum Bestätigen LÖSCHEN eintippen: '
    read -r ok
    [ "$ok" = "LÖSCHEN" ] || { echo "Abgebrochen, nichts gelöscht."; exit 1; }
    rm -rf "$daten/alte-medien-kopie"
    echo "Gelöscht. Auf dem Stick sind jetzt $(df -h "$daten" | awk 'NR == 2 {print $4}') frei."
}

case "$befehl" in
    umziehen) umziehen ;;
    ausfuehren) ausfuehren ;;
    einstellungen-sichern) einstellungen_sichern ;;
    status) status ;;
    aufraeumen) aufraeumen ;;
    *) echo "Unbekannt: $befehl (umziehen, status, aufraeumen)" >&2; exit 1 ;;
esac
