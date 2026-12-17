#!/bin/sh
# Schreibt jede Minute eine Zeile über Temperatur, Drosselung und Speicher des Pi.
# So steht nach einem Hänger fest, was davor los war. Einrichten: scripts/setup-speicherschutz.sh
# Lesen:  tail -n 60 /var/log/miniply-zustand/zustand.log
# Eine einzelne Zeile zum Ausprobieren: sh pi-zustand.sh --einmal
#
# drossel= ist der Wert von vcgencmd get_throttled; 0x0 heißt: alles in Ordnung.
#   Bit 0/16: zu wenig Spannung (jetzt / seit dem Start)   Bit 2/18: gedrosselt
#   Bit 1/17: Takt begrenzt                                 Bit 3/19: Temperaturgrenze erreicht
# druck= ist der Anteil der Zeit (avg10, in %), in der alle Programme auf Speicher warten.
set -u

DATEI=${ZUSTAND_DATEI:-/var/log/miniply-zustand/zustand.log}
# Etwa 150 Bytes pro Minute: 4 MB reichen für gut zwei Wochen, dazu kommt eine ältere Datei.
GROESSE=4000000

zeile() {
    zeit=$(date '+%Y-%m-%d %H:%M:%S')
    temp=$(vcgencmd measure_temp 2>/dev/null | sed -n 's/^temp=\([0-9.]*\).*/\1/p')
    [ -n "$temp" ] || temp=$(awk '{ printf "%.1f", $1 / 1000 }' /sys/class/thermal/thermal_zone0/temp 2>/dev/null)
    drossel=$(vcgencmd get_throttled 2>/dev/null | sed -n 's/^throttled=//p')
    frei=$(awk '/^MemAvailable:/ { printf "%d", $2 / 1024 }' /proc/meminfo)
    swap=$(awk '/^SwapTotal:/ { t = $2 } /^SwapFree:/ { f = $2 } END { printf "%d", (t - f) / 1024 }' /proc/meminfo)
    druck=$(awk '/^full/ { sub("avg10=", "", $2); print $2 }' /proc/pressure/memory 2>/dev/null)
    last=$(cut -d' ' -f1 /proc/loadavg)
    gross=$(ps -eo rss=,comm= --sort=-rss | head -n 4 |
        awk '{ printf "%s%s=%dM", (NR > 1 ? "," : ""), $2, $1 / 1024 }')
    echo "$zeit temp=${temp:-?}C drossel=${drossel:-?} frei=${frei}M swap=${swap}M druck=${druck:-?} last=$last top=$gross"
}

if [ "${1:-}" = --einmal ]; then
    zeile
    exit 0
fi

echo "$(date '+%Y-%m-%d %H:%M:%S') --- Aufzeichnung gestartet (Pi läuft seit $(uptime -p | sed 's/^up //'))" >> "$DATEI"
while :; do
    if [ -f "$DATEI" ] && [ "$(stat -c %s "$DATEI")" -gt "$GROESSE" ]; then
        mv -f "$DATEI" "$DATEI.1"
    fi
    zeile >> "$DATEI"
    # Sofort auf den Stick schreiben: Friert der Pi ein, soll die letzte Zeile nicht fehlen.
    sync "$DATEI" 2>/dev/null || true
    sleep 60
done
