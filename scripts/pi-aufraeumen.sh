#!/bin/sh
# Räumt Ubuntu auf dem Pi auf: schaltet Dienste ab, die ein Heimserver nicht braucht, und
# sorgt dafür, dass sie auch nach Updates nicht zurückkommen („maskieren“, snapd gesperrt).
# Dazu werden die alten Dienste „planer“ und „notizen“ entfernt; ihre Dateien bleiben als
# Archiv in /var/backups/alte-dienste, falls doch einmal etwas gebraucht wird.
#
# Vom Mac aus starten (fragt einmal nach dem Passwort des Pi):
#   sh scripts/pi-aufraeumen.sh
# Gefahrlos mehrfach ausführbar. Nicht angefasst werden Mediaserver, Samba, SSH, WireGuard,
# Ausfall- und WLAN-Wächter und die automatischen Sicherheitsupdates.
set -eu

if [ "$(uname -s)" = Darwin ]; then
    scp -q "$0" pi:/tmp/pi-aufraeumen.sh
    ssh -t pi 'sudo sh /tmp/pi-aufraeumen.sh; rm -f /tmp/pi-aufraeumen.sh'
    exit 0
fi

[ "$(id -u)" -eq 0 ] || { echo "Bitte mit sudo starten: sudo sh $0" >&2; exit 1; }
vorher=$(free -m | awk '/^Mem:/ {print $7}')

# ---------- 1. Planer und Notizen entfernen ----------
alte=""
for dienst in planer notizen; do
    if [ -f "/etc/systemd/system/$dienst.service" ] || [ -d "/opt/$dienst" ] || [ -d "/var/lib/$dienst" ]; then
        alte="$alte $dienst"
    fi
done
if [ -n "$alte" ]; then
    echo "Entferne:$alte"
    install -d -m 0700 /var/backups/alte-dienste
    archiv=/var/backups/alte-dienste/$(echo "$alte" | sed 's/^ //; s/ /-/g')-$(date +%Y-%m-%d).tar.gz
    teile=""
    for dienst in $alte; do
        systemctl disable --now "$dienst.service" >/dev/null 2>&1 || true
        for pfad in "/etc/systemd/system/$dienst.service" "/opt/$dienst" "/var/lib/$dienst"; do
            [ ! -e "$pfad" ] || teile="$teile ${pfad#/}"
        done
    done
    # shellcheck disable=SC2086
    (umask 077; tar -C / -czf "$archiv" $teile)
    for dienst in $alte; do
        rm -rf "/etc/systemd/system/$dienst.service" "/opt/$dienst" "/var/lib/$dienst"
        if id "$dienst" >/dev/null 2>&1; then userdel "$dienst" 2>/dev/null || true; fi
        if getent group "$dienst" >/dev/null; then groupdel "$dienst" 2>/dev/null || true; fi
    done
    systemctl daemon-reload
    echo "  Archiv (zur Sicherheit): $archiv"
fi

# ---------- 2. Unnötige Dienste abschalten und sperren ----------
# maskieren = abschalten und verhindern, dass ein Update oder ein anderes Programm sie startet.
for einheit in fwupd.service fwupd-refresh.service fwupd-refresh.timer \
               ModemManager.service udisks2.service motd-news.service motd-news.timer; do
    if systemctl list-unit-files "$einheit" --no-legend 2>/dev/null | grep -q .; then
        systemctl stop "$einheit" >/dev/null 2>&1 || true
        systemctl mask "$einheit" >/dev/null 2>&1 || true
    fi
done
echo "Abgeschaltet: Firmware-Updater (fwupd), Modem-Dienst, USB-Automatik (udisks2), Werbe-Meldungen beim Anmelden"

# ---------- 3. snapd entfernen und sperren ----------
if dpkg -s snapd >/dev/null 2>&1; then
    eigene_snaps=$(snap list 2>/dev/null | awk 'NR > 1 && $1 != "snapd" && $1 !~ /^core/ {print $1}')
    if [ -n "$eigene_snaps" ]; then
        echo "snapd bleibt, weil Snap-Programme installiert sind:" $eigene_snaps
    else
        # Nur entfernen, wenn dabei nichts anderes mit verschwinden würde.
        weg=$(apt-get -s purge snapd 2>/dev/null | awk '/^Purg |^Remv / {print $2}' | grep -vx snapd || true)
        if [ -z "$weg" ]; then
            systemctl stop snapd.service snapd.socket snapd.seeded.service >/dev/null 2>&1 || true
            DEBIAN_FRONTEND=noninteractive apt-get purge -y -qq snapd >/dev/null
            rm -rf /var/cache/snapd /var/lib/snapd /snap
            echo "Entfernt: snapd (Ubuntus App-Store-System, hier ungenutzt)"
        else
            for einheit in snapd.service snapd.socket snapd.seeded.service; do
                systemctl stop "$einheit" >/dev/null 2>&1 || true
                systemctl mask "$einheit" >/dev/null 2>&1 || true
            done
            echo "Abgeschaltet: snapd (Entfernen würde auch$(printf ' %s' $weg) mitnehmen)"
        fi
    fi
fi
if [ ! -f /etc/apt/preferences.d/kein-snapd ] && ! snap list 2>/dev/null | awk 'NR > 1 && $1 != "snapd" && $1 !~ /^core/' | grep -q .; then
    cat > /etc/apt/preferences.d/kein-snapd <<'EOF'
# Eingerichtet von pi-aufraeumen.sh: snapd nicht wieder installieren.
Package: snapd
Pin: release a=*
Pin-Priority: -10
EOF
fi

# ---------- 4. Keine Suche nach neuen Ubuntu-Versionen ----------
# (Das Programm check-new-release blieb nach jeder SSH-Anmeldung mit 25 MB im Speicher.)
# Sicherheitsupdates laufen weiter automatisch.
if [ -f /etc/update-manager/release-upgrades ]; then
    sed -i 's/^Prompt=.*/Prompt=never/' /etc/update-manager/release-upgrades
fi
[ ! -f /etc/update-motd.d/91-release-upgrade ] || chmod -x /etc/update-motd.d/91-release-upgrade
pkill -f ubuntu-release-upgrader/check-new-release 2>/dev/null || true
echo "Abgeschaltet: Suche nach neuen Ubuntu-Versionen (Sicherheitsupdates laufen weiter)"

# ---------- 5. Systemprotokoll begrenzen ----------
install -d -m 0755 /etc/systemd/journald.conf.d
cat > /etc/systemd/journald.conf.d/heimserver.conf <<'EOF'
# Eingerichtet von pi-aufraeumen.sh: Protokoll klein halten (schont Speicher und SD-Karte).
[Journal]
SystemMaxUse=50M
RuntimeMaxUse=16M
MaxRetentionSec=1month
EOF
journalctl --vacuum-size=50M >/dev/null 2>&1 || true
systemctl restart systemd-journald
echo "Begrenzt: Systemprotokoll auf 50 MB / einen Monat"

# ---------- Ergebnis ----------
sleep 2
nachher=$(free -m | awk '/^Mem:/ {print $7}')
echo
echo "Fertig. Freier Arbeitsspeicher: vorher $vorher MB, jetzt $nachher MB."
for dienst in miniply smbd ssh; do
    printf '  %-8s %s\n' "$dienst" "$(systemctl is-active "$dienst" 2>/dev/null || true)"
done
