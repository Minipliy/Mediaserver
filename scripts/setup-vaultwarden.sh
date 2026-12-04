#!/bin/sh
# Vaultwarden: ein eigener Passwort-Tresor, mit dem die Bitwarden-Apps (Browser, PC, Handy)
# arbeiten. Läuft auf dem VPS in Docker, nur intern auf 127.0.0.1:8222; Caddy stellt ihn
# mit HTTPS unter https://vault.minipliy.net bereit (anderer Name: VAULT_DOMAIN=… davor).
#
# Vom Mac aus starten; das Skript kopiert sich auf den VPS und läuft dort mit sudo weiter:
#   sh scripts/setup-vaultwarden.sh               einrichten oder aktualisieren
#   sh scripts/setup-vaultwarden.sh zu            Registrierung schließen (nach dem eigenen Konto)
#   sh scripts/setup-vaultwarden.sh auf           Registrierung für eine Stunde öffnen
#   sh scripts/setup-vaultwarden.sh admin         Admin-Seite mit eigenem Passwort einschalten
#   sh scripts/setup-vaultwarden.sh admin-aus     Admin-Seite wieder ausschalten
#   sh scripts/setup-vaultwarden.sh sicherung     jetzt eine Sicherung anlegen
#   sh scripts/setup-vaultwarden.sh holen         neueste Sicherung auf den Mac kopieren
#   sh scripts/setup-vaultwarden.sh status        zeigt, was läuft
#   sh scripts/setup-vaultwarden.sh wiederherstellen DATEI.tar.gz
# Auf dem VPS selbst geht dasselbe mit: sudo vaultwarden-einrichten zu   (usw.)
set -eu

befehl=${1:-einrichten}

# ---------- Teil 1: auf dem Mac ----------
if [ "$(uname -s)" = Darwin ]; then
    vps=${MINIPLY_VPS:-$(cat "$HOME/.config/miniply/vps" 2>/dev/null || true)}
    [ -n "$vps" ] || { echo "Kein VPS angegeben: MINIPLY_VPS=benutzer@adresse setzen oder die Zeile in ~/.config/miniply/vps eintragen." >&2; exit 1; }
    if [ "$befehl" = holen ]; then
        ordner="$HOME/Documents/Vaultwarden-Sicherungen"
        neueste=$(ssh "$vps" 'ls -1t /var/backups/vaultwarden/vaultwarden-*.tar.gz 2>/dev/null | head -n 1' || true)
        [ -n "$neueste" ] || { echo "Auf dem VPS gibt es noch keine Sicherung." >&2; exit 1; }
        mkdir -p "$ordner"
        ziel="$ordner/$(basename "$neueste")"
        ssh "$vps" "sudo cat '$neueste'" > "$ziel"
        echo "Gespeichert: $ziel"
        echo "Am besten zusätzlich auf einen USB-Stick oder in die iCloud kopieren."
        exit 0
    fi
    weiter="$befehl"
    if [ "$befehl" = wiederherstellen ]; then
        datei=${2:-}
        [ -f "$datei" ] || { echo "Aufruf: sh scripts/setup-vaultwarden.sh wiederherstellen /Pfad/zu/vaultwarden-….tar.gz" >&2; exit 1; }
        scp -q "$datei" "$vps:/tmp/vaultwarden-wiederherstellen.tar.gz"
        weiter="wiederherstellen /tmp/vaultwarden-wiederherstellen.tar.gz"
    fi
    scp -q "$0" "$vps:/tmp/setup-vaultwarden.sh"
    ssh -t "$vps" "sudo VAULT_DOMAIN='${VAULT_DOMAIN:-}' sh /tmp/setup-vaultwarden.sh $weiter; rm -f /tmp/setup-vaultwarden.sh"
    exit 0
fi

# ---------- Teil 2: auf dem VPS (Ubuntu) ----------
[ "$(id -u)" -eq 0 ] || { echo "Bitte mit sudo starten: sudo sh $0 $*" >&2; exit 1; }

daten=/var/lib/vaultwarden
konfig=/etc/vaultwarden
umgebung=$konfig/vaultwarden.env
sicherungen=/var/backups/vaultwarden
programm=/usr/local/sbin/vaultwarden-einrichten
seite=/etc/caddy/sites/vaultwarden.caddy
caddyfile=/etc/caddy/Caddyfile
port=8222
abbild=vaultwarden/server:latest

wert() { # SCHLÜSSEL → Wert aus der Umgebungsdatei
    sed -n "s/^$1=//p" "$umgebung" 2>/dev/null | tail -n 1
}

setzen() { # SCHLÜSSEL WERT (Wert wird wörtlich übernommen, auch mit $)
    rest=$(grep -v "^$1=" "$umgebung" || true)
    { [ -z "$rest" ] || printf '%s\n' "$rest"; printf '%s=%s\n' "$1" "$2"; } > "$umgebung.neu"
    chmod 600 "$umgebung.neu"
    mv "$umgebung.neu" "$umgebung"
}

loeschen() { # SCHLÜSSEL
    grep -v "^$1=" "$umgebung" > "$umgebung.neu" || true
    chmod 600 "$umgebung.neu"
    mv "$umgebung.neu" "$umgebung"
}

domain=${VAULT_DOMAIN:-}
[ -n "$domain" ] || domain=$(wert DOMAIN | sed 's|^https://||')
[ -n "$domain" ] || domain=vault.minipliy.net

starten() { # Container mit der aktuellen Umgebungsdatei neu anlegen (Daten bleiben)
    docker rm -f vaultwarden >/dev/null 2>&1 || true
    docker run -d --name vaultwarden --restart unless-stopped \
        --env-file "$umgebung" \
        -v "$daten:/data" \
        -p "127.0.0.1:$port:80" \
        "$abbild" >/dev/null
    i=0
    until curl -fsS "http://127.0.0.1:$port/alive" >/dev/null 2>&1; do
        i=$((i + 1))
        [ "$i" -lt 30 ] || { echo "Vaultwarden antwortet nicht. Protokoll: docker logs vaultwarden" >&2; exit 1; }
        sleep 1
    done
}

konten() { # Zahl der angelegten Konten (0, solange noch keines existiert)
    [ -s "$daten/db.sqlite3" ] || { echo 0; return; }
    sqlite3 "$daten/db.sqlite3" 'SELECT COUNT(*) FROM users;' 2>/dev/null || echo 0
}

zeitschalter_weg() {
    systemctl stop vaultwarden-registrierung-zu.timer >/dev/null 2>&1 || true
    systemctl reset-failed vaultwarden-registrierung-zu.timer vaultwarden-registrierung-zu.service >/dev/null 2>&1 || true
}

registrierung_auf() {
    setzen SIGNUPS_ALLOWED true
    starten
    zeitschalter_weg
    systemd-run --quiet --unit=vaultwarden-registrierung-zu --on-active=1h "$programm" zu
    echo "Registrierung ist offen: https://$domain → „Konto erstellen\"."
    echo "Sie schließt sich in einer Stunde von selbst; früher mit: sh scripts/setup-vaultwarden.sh zu"
}

registrierung_zu() {
    setzen SIGNUPS_ALLOWED false
    starten
    zeitschalter_weg
    if grep -q '"signups_allowed": *true' "$daten/config.json" 2>/dev/null; then
        echo "Achtung: Auf der Admin-Seite ist „Allow new signups\" eingeschaltet; das hat Vorrang. Dort ausschalten." >&2
    fi
    echo "Registrierung geschlossen. Neue Konten kann niemand mehr anlegen."
}

sicherung() {
    if [ "$(konten)" = 0 ]; then
        echo "Noch nichts zu sichern (es gibt noch kein Konto)."
        return 0
    fi
    install -d -m 0700 "$sicherungen"
    arbeit=$(mktemp -d)
    sqlite3 "$daten/db.sqlite3" ".backup '$arbeit/db.sqlite3'"
    for teil in attachments sends config.json rsa_key.pem rsa_key.der rsa_key.pub.der; do
        [ ! -e "$daten/$teil" ] || cp -a "$daten/$teil" "$arbeit/"
    done
    datei="$sicherungen/vaultwarden-$(date +%Y-%m-%d_%H%M%S).tar.gz"
    (umask 077; tar -C "$arbeit" -czf "$datei" .)
    rm -rf "$arbeit"
    find "$sicherungen" -name 'vaultwarden-*.tar.gz' -mtime +30 -delete
    echo "Sicherung: $datei"
}

caddy_eintragen() {
    install -d -m 0755 /etc/caddy/sites
    alt=$(mktemp -d)
    cp -p "$caddyfile" "$alt/Caddyfile"
    [ ! -f "$seite" ] || cp -p "$seite" "$alt/seite"
    cat > "$seite" <<EOF
# Vaultwarden (Passwort-Tresor), eingerichtet von setup-vaultwarden.sh
$domain {
    encode zstd gzip
    header {
        Strict-Transport-Security "max-age=31536000"
        X-Robots-Tag "noindex, nofollow"
        -Server
    }
    reverse_proxy 127.0.0.1:$port {
        header_up X-Real-IP {remote_host}
    }
}
EOF
    chmod 644 "$seite"
    if ! grep -Eq "^[[:space:]]*import[[:space:]]+(/etc/caddy/)?sites/\*|^[[:space:]]*import[[:space:]]+$seite" "$caddyfile"; then
        printf '\nimport %s\n' "$seite" >> "$caddyfile"
    fi
    if pruefung=$(caddy validate --config "$caddyfile" --adapter caddyfile 2>&1); then
        install -d -m 0700 /root/miniply-backups
        cp -p "$alt/Caddyfile" "/root/miniply-backups/Caddyfile.vor-vaultwarden-$(date +%Y%m%d%H%M%S)"
        rm -rf "$alt"
        systemctl reload caddy
    else
        cp -p "$alt/Caddyfile" "$caddyfile"
        if [ -f "$alt/seite" ]; then cp -p "$alt/seite" "$seite"; else rm -f "$seite"; fi
        rm -rf "$alt"
        echo "Die Caddy-Konfiguration war fehlerhaft; die alte ist wieder aktiv. Vaultwarden läuft, ist aber von außen noch nicht erreichbar." >&2
        printf '%s\n' "$pruefung" | grep -i error | tail -n 3 >&2 || true
        exit 1
    fi
}

einrichten() {
    command -v caddy >/dev/null || { echo "Caddy fehlt auf diesem Server." >&2; exit 1; }
    pakete=""
    command -v docker >/dev/null || pakete="$pakete docker.io"
    command -v sqlite3 >/dev/null || pakete="$pakete sqlite3"
    command -v curl >/dev/null || pakete="$pakete curl"
    if [ -n "$pakete" ]; then
        echo "Installiere:$pakete"
        apt-get update -qq
        # shellcheck disable=SC2086
        DEBIAN_FRONTEND=noninteractive apt-get install -y -qq $pakete >/dev/null
    fi
    systemctl enable --now docker >/dev/null 2>&1 || true
    if ! docker ps --format '{{.Names}}' | grep -qx vaultwarden && ss -ltn | grep -q "127.0.0.1:$port "; then
        echo "Port $port ist schon belegt. In diesem Skript oben einen anderen Port eintragen." >&2
        exit 1
    fi

    [ "$0" -ef "$programm" ] || install -m 0755 "$0" "$programm"
    install -d -m 0700 "$daten" "$konfig"
    if [ ! -f "$umgebung" ]; then
        (umask 077; cat > "$umgebung" <<EOF
DOMAIN=https://$domain
SIGNUPS_ALLOWED=false
SIGNUPS_VERIFY=false
INVITATIONS_ALLOWED=false
SHOW_PASSWORD_HINT=false
PASSWORD_HINTS_ALLOWED=false
IP_HEADER=X-Real-IP
LOG_LEVEL=warn
EOF
)
    fi
    setzen DOMAIN "https://$domain"

    echo "Lade Vaultwarden …"
    docker pull -q "$abbild" >/dev/null
    starten

    cat > /etc/systemd/system/vaultwarden-sicherung.service <<EOF
[Unit]
Description=Sicherung des Vaultwarden-Tresors

[Service]
Type=oneshot
ExecStart=$programm sicherung
EOF
    cat > /etc/systemd/system/vaultwarden-sicherung.timer <<'EOF'
[Unit]
Description=Tägliche Sicherung des Vaultwarden-Tresors

[Timer]
OnCalendar=*-*-* 03:30
RandomizedDelaySec=20min
Persistent=true

[Install]
WantedBy=timers.target
EOF
    systemctl daemon-reload
    systemctl enable --now vaultwarden-sicherung.timer >/dev/null 2>&1

    caddy_eintragen

    if [ -z "$(getent ahosts "$domain" 2>/dev/null)" ]; then
        echo
        echo "Hinweis: $domain hat noch keinen DNS-Eintrag. Beim Domain-Anbieter einen A-Eintrag"
        echo "„${domain%%.*}\" auf die IP dieses Servers anlegen. Caddy holt das Zertifikat danach von selbst."
    fi

    echo
    if [ "$(konten)" = 0 ]; then
        registrierung_auf
        echo "Jetzt im Browser das eigene Konto anlegen, danach: sh scripts/setup-vaultwarden.sh zu"
    else
        docker image prune -f >/dev/null 2>&1 || true
        echo "Vaultwarden ist eingerichtet bzw. aktualisiert: https://$domain"
    fi
}

admin_an() {
    command -v argon2 >/dev/null || { apt-get install -y -qq argon2 >/dev/null || { apt-get update -qq && apt-get install -y -qq argon2 >/dev/null; }; }
    echo "Neues Passwort für die Admin-Seite (nicht das Master-Passwort, mindestens 12 Zeichen)."
    stty -echo 2>/dev/null || true
    printf 'Passwort: '; read -r eins; echo
    printf 'Noch einmal: '; read -r zwei; echo
    stty echo 2>/dev/null || true
    [ "$eins" = "$zwei" ] || { echo "Die beiden Eingaben sind verschieden." >&2; exit 1; }
    [ "${#eins}" -ge 12 ] || { echo "Zu kurz: mindestens 12 Zeichen." >&2; exit 1; }
    salz=$(openssl rand -base64 32)
    token=$(printf '%s' "$eins" | argon2 "$salz" -e -id -k 65540 -t 3 -p 4)
    eins=""; zwei=""
    case "$token" in '$argon2id$'*) ;; *) echo "Konnte das Passwort nicht verschlüsseln." >&2; exit 1 ;; esac
    setzen ADMIN_TOKEN "$token"
    starten
    echo "Admin-Seite: https://$domain/admin (mit diesem Passwort anmelden)."
    echo "Dort keine Einstellungen speichern, sonst gelten die von hier aus nicht mehr. Danach: sh scripts/setup-vaultwarden.sh admin-aus"
}

admin_aus() {
    loeschen ADMIN_TOKEN
    starten
    echo "Admin-Seite ist ausgeschaltet."
}

wiederherstellen() { # DATEI
    datei=${1:-}
    [ -f "$datei" ] || { echo "Aufruf: wiederherstellen /Pfad/zu/vaultwarden-….tar.gz" >&2; exit 1; }
    tar -tzf "$datei" | grep -q 'db.sqlite3$' || { echo "$datei ist keine Vaultwarden-Sicherung." >&2; exit 1; }
    [ -f "$umgebung" ] || { echo "Vaultwarden ist hier noch nicht eingerichtet: zuerst ohne Zusatz starten." >&2; exit 1; }
    sicherung || true
    docker stop vaultwarden >/dev/null 2>&1 || true
    rm -f "$daten/db.sqlite3" "$daten/db.sqlite3-wal" "$daten/db.sqlite3-shm"
    tar -C "$daten" -xzf "$datei"
    rm -f "$datei"
    setzen SIGNUPS_ALLOWED false
    starten
    zeitschalter_weg
    echo "Wiederhergestellt. Mit dem bisherigen Konto und Master-Passwort anmelden."
}

status() {
    echo "Adresse:       https://$domain"
    printf 'Container:     '; docker ps --filter name=^vaultwarden$ --format '{{.Status}}' | grep . || echo "läuft nicht"
    echo "Registrierung: $( [ "$(wert SIGNUPS_ALLOWED)" = true ] && echo offen || echo geschlossen)"
    echo "Konten:        $(konten)"
    echo "Admin-Seite:   $( [ -n "$(wert ADMIN_TOKEN)" ] && echo an || echo aus)"
    printf 'Sicherungen:   '; ls -1t "$sicherungen"/vaultwarden-*.tar.gz 2>/dev/null | head -n 1 | grep . || echo "noch keine"
    printf 'Von außen:     '; curl -s -o /dev/null -w '%{http_code}\n' "https://$domain/alive" || echo "nicht erreichbar"
}

case "$befehl" in
    einrichten) einrichten ;;
    zu) registrierung_zu ;;
    auf) registrierung_auf ;;
    admin) admin_an ;;
    admin-aus) admin_aus ;;
    sicherung) sicherung ;;
    status) status ;;
    wiederherstellen) wiederherstellen "${2:-}" ;;
    *) echo "Unbekannt: $befehl (einrichten, zu, auf, admin, admin-aus, sicherung, status, wiederherstellen)" >&2; exit 1 ;;
esac
