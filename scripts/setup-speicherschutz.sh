#!/bin/sh
# Schützt den Pi davor, wegen vollem Arbeitsspeicher einzufrieren (so am 15. und 17.12.2026),
# und zeichnet auf, was vor einem Hänger los war. Vom Mac aus starten (fragt nach dem Passwort des Pi):
#   sh scripts/setup-speicherschutz.sh
# Gefahrlos mehrfach ausführbar. Richtet ein:
#   1. miniply-zustand: schreibt jede Minute Temperatur, Drosselung und Speicher nach
#      /var/log/miniply-zustand/zustand.log (deploy/pi-zustand.sh).
#   2. earlyoom: beendet den größten Speicherfresser (bevorzugt ffmpeg, yt-dlp, Deno, Jellyfin),
#      bevor der Pi einfriert. Miniply, SSH, Samba und NFS verschont er.
#      Protokoll: journalctl -u earlyoom
#   3. Speichergrenzen (MemoryHigh bremst, MemoryMax beendet) für Jellyfin, den Musikladen,
#      OpenCloud, die Medienvorbereitung, HLS und die automatischen Updates. Sie stehen in
#      /etc/systemd/system/<dienst>.service.d/speicherschutz.conf und gehen den Werten
#      in deploy/*.service und setup-jellyfin.sh vor.
set -eu
cd "$(dirname "$0")/.."

if [ "$(uname -s)" = Darwin ]; then
    scp -q deploy/pi-zustand.sh deploy/miniply-zustand.service "$0" pi:/tmp/
    ssh -t pi 'sudo sh /tmp/setup-speicherschutz.sh; rm -f /tmp/setup-speicherschutz.sh /tmp/pi-zustand.sh /tmp/miniply-zustand.service'
    exit 0
fi
[ "$(id -u)" -eq 0 ] || { echo "Bitte mit sudo starten: sudo sh $0" >&2; exit 1; }

echo "1/3 Minuten-Aufzeichnung einrichten …"
install -d -m 0755 /usr/local/lib/miniply
install -m 0755 /tmp/pi-zustand.sh /usr/local/lib/miniply/
install -m 0644 /tmp/miniply-zustand.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable miniply-zustand.service >/dev/null 2>&1
systemctl restart miniply-zustand.service

echo "2/3 earlyoom installieren …"
command -v earlyoom >/dev/null || DEBIAN_FRONTEND=noninteractive apt-get install -y -qq earlyoom >/dev/null
# -m 8,4: ab 8 % freiem RAM (~70 MB) wird ein Programm beendet, ab 4 % hart.
# -s 100,100: den Swap nicht abwarten. Er liegt als zram selbst im RAM; ist er voll, ist es zu spät.
# Keine Anführungszeichen: systemd reicht $EARLYOOM_ARGS nur an den Leerzeichen getrennt weiter.
cat > /etc/default/earlyoom <<'EOF'
# Eingerichtet von scripts/setup-speicherschutz.sh
EARLYOOM_ARGS="-m 8,4 -s 100,100 -r 0 --prefer ^(ffmpeg|ffprobe|yt-dlp|deno|jellyfin)$ --avoid ^(miniply-server|sshd|smbd|nfsd|systemd|systemd-.*|earlyoom|sh)$"
EOF
systemctl enable earlyoom >/dev/null 2>&1
systemctl restart earlyoom

echo "3/3 Speichergrenzen setzen …"
# dienst  MemoryHigh  MemoryMax  Restart (leer = unverändert)
# Jellyfin und OpenCloud starten bisher nur nach Fehlern neu; ein Beenden durch earlyoom
# (SIGTERM) gilt für systemd aber als normal. Darum dort Restart=always.
while read -r dienst hoch max neustart; do
    if ! systemctl list-unit-files "$dienst.service" --no-legend 2>/dev/null | grep -q .; then
        echo "  $dienst: nicht installiert, übersprungen"
        continue
    fi
    install -d -m 0755 "/etc/systemd/system/$dienst.service.d"
    {
        echo "# Eingerichtet von scripts/setup-speicherschutz.sh"
        echo "[Service]"
        echo "MemoryHigh=$hoch"
        [ "$max" = - ] || echo "MemoryMax=$max"
        [ "$neustart" = - ] || { echo "Restart=$neustart"; echo "RestartSec=30"; }
    } > "/etc/systemd/system/$dienst.service.d/speicherschutz.conf"
    if [ "$max" = - ]; then echo "  $dienst: bremst ab $hoch"; else echo "  $dienst: bremst ab $hoch, höchstens $max"; fi
done <<'EOF'
jellyfin 400M 550M always
miniply-music 300M 450M -
opencloud 350M 450M always
miniply-prepare 250M - -
miniply-hls 400M - -
apt-daily-upgrade 250M - -
EOF
systemctl daemon-reload
# Laufende Dienste übernehmen MemoryHigh/MemoryMax sofort, ohne Neustart.
for dienst in jellyfin miniply-music opencloud; do
    if systemctl is-active -q "$dienst"; then
        systemctl set-property --runtime "$dienst.service" \
            "MemoryHigh=$(systemctl show "$dienst" -p MemoryHigh --value)" \
            "MemoryMax=$(systemctl show "$dienst" -p MemoryMax --value)" 2>/dev/null || true
    fi
done

echo
systemctl is-active miniply-zustand earlyoom
tail -n 2 /var/log/miniply-zustand/zustand.log 2>/dev/null || true
echo "Fertig. Aufzeichnung: tail -n 60 /var/log/miniply-zustand/zustand.log"
