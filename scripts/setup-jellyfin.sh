#!/bin/sh
# Jellyfin auf dem Pi: liest dieselben Ordner wie der Mediaserver (nur lesend) und ist danach
#   zu Hause unter  http://PI-LAN-IP:8096
#   unterwegs unter https://jellyfin.minipliy.net  (über den VPS; anderer Name: JELLYFIN_DOMAIN=…)
# erreichbar. Der Mediaserver läuft unverändert weiter, bis du ihn nicht mehr brauchst.
#
# Vom Mac aus starten (fragt nach dem Passwort des Pi):
#   sh scripts/setup-jellyfin.sh            einrichten bzw. auf neue Version aktualisieren
#   sh scripts/setup-jellyfin.sh nur-pi     nur zu Hause, ohne Eintrag auf dem VPS
# Danach im Browser die Ersteinrichtung machen, siehe docs/JELLYFIN.md.
set -eu

teil=${1:-einrichten}
domain=${JELLYFIN_DOMAIN:-jellyfin.minipliy.net}
pi_tunnel=10.77.0.2
vps_tunnel=10.77.0.1
port=8096

# ---------- Teil 1: auf dem Mac ----------
if [ "$(uname -s)" = Darwin ]; then
    case "$teil" in einrichten|nur-pi) ;; *) echo "Aufruf: sh scripts/setup-jellyfin.sh [nur-pi]" >&2; exit 1 ;; esac
    vps=""
    if [ "$teil" = einrichten ]; then
        vps=${MINIPLY_VPS:-$(cat "$HOME/.config/miniply/vps" 2>/dev/null || true)}
        [ -n "$vps" ] || { echo "Kein VPS angegeben: MINIPLY_VPS=benutzer@adresse setzen, ~/.config/miniply/vps anlegen oder „nur-pi\" anhängen." >&2; exit 1; }
    fi
    echo "== Pi =="
    scp -q "$0" pi:/tmp/setup-jellyfin.sh
    ssh -t pi "sudo sh /tmp/setup-jellyfin.sh pi; rm -f /tmp/setup-jellyfin.sh"
    if [ -n "$vps" ]; then
        echo
        echo "== VPS =="
        scp -q "$0" "$vps:/tmp/setup-jellyfin.sh"
        ssh -t "$vps" "sudo JELLYFIN_DOMAIN='$domain' sh /tmp/setup-jellyfin.sh vps; rm -f /tmp/setup-jellyfin.sh"
        sleep 3
        antwort=$(curl -s -m 15 "https://$domain/health" || true)
        echo
        if [ "$antwort" = Healthy ]; then
            echo "Von unterwegs erreichbar: https://$domain"
        else
            echo "https://$domain antwortet noch nicht. Fehlt der DNS-Eintrag „${domain%%.*}\" (A-Eintrag auf die VPS-IP)?"
            echo "Ist er angelegt, holt Caddy das Zertifikat von selbst; einfach in ein paar Minuten noch einmal probieren."
        fi
    fi
    echo
    echo "Weiter mit der Ersteinrichtung im Browser: docs/JELLYFIN.md, Schritt 3."
    exit 0
fi

[ "$(id -u)" -eq 0 ] || { echo "Bitte mit sudo starten: sudo sh $0 $*" >&2; exit 1; }

# ---------- Teil 2: auf dem Pi ----------
auf_dem_pi() {
    medien=${MINIPLY_MEDIA:-/mnt/media}
    [ -d "$medien" ] || medien=/srv/media
    [ -d "$medien" ] || { echo "Kein Medienordner gefunden (/mnt/media oder /srv/media)." >&2; exit 1; }
    . /etc/os-release
    case "$(dpkg --print-architecture)" in arm64|amd64|armhf) ;; *) echo "Nicht unterstützte Architektur." >&2; exit 1 ;; esac

    echo "1/5 Zusätzlichen Arbeitsspeicher einrichten (komprimierter Swap im RAM) …"
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq curl gnupg ca-certificates acl systemd-zram-generator >/dev/null
    if [ ! -f /etc/systemd/zram-generator.conf ]; then
        cat > /etc/systemd/zram-generator.conf <<'EOF'
# Eingerichtet von setup-jellyfin.sh: komprimierter Swap im Arbeitsspeicher,
# damit Jellyfin beim Einlesen großer Bibliotheken nicht abstürzt.
[zram0]
zram-size = ram / 2
compression-algorithm = zstd
EOF
        echo 'vm.swappiness = 100' > /etc/sysctl.d/90-zram.conf
        sysctl -q -p /etc/sysctl.d/90-zram.conf
        systemctl daemon-reload
        systemctl restart systemd-zram-setup@zram0.service
    fi

    echo "2/5 Jellyfin installieren bzw. aktualisieren (offizielle Paketquelle) …"
    install -d -m 0755 /etc/apt/keyrings
    curl -fsSL https://repo.jellyfin.org/jellyfin_team.gpg.key | gpg --dearmor --yes -o /etc/apt/keyrings/jellyfin.gpg
    cat > /etc/apt/sources.list.d/jellyfin.sources <<EOF
Types: deb
URIs: https://repo.jellyfin.org/$ID
Suites: $VERSION_CODENAME
Components: main
Architectures: $(dpkg --print-architecture)
Signed-By: /etc/apt/keyrings/jellyfin.gpg
EOF
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq jellyfin >/dev/null

    echo "3/5 An den Pi anpassen …"
    install -d -m 0755 /etc/systemd/system/jellyfin.service.d
    cat > /etc/systemd/system/jellyfin.service.d/heimserver.conf <<EOF
# Eingerichtet von setup-jellyfin.sh
[Unit]
# Erst starten, wenn die Medien-Festplatte da ist.
RequiresMountsFor=$medien

[Service]
# Sparsam mit dem Speicher; der Mediaserver und SSH bleiben flüssig.
Environment=DOTNET_GCConserveMemory=7
MemoryHigh=520M
Nice=5
EOF
    systemctl daemon-reload
    # Jellyfin liest nur. Falls ein Ordner nicht lesbar ist: Leserecht nur für Jellyfin ergänzen.
    for ordner in Musik Filme Serien; do
        [ -d "$medien/$ordner" ] || continue
        if ! runuser -u jellyfin -- test -r "$medien/$ordner" -a -x "$medien/$ordner"; then
            setfacl -R -m u:jellyfin:rX "$medien/$ordner"
            setfacl -R -d -m u:jellyfin:rX "$medien/$ordner"
        fi
    done

    echo "4/5 Firewall für das Heimnetz und den VPS-Tunnel öffnen (Port $port) …"
    if command -v ufw >/dev/null && ufw status | grep -q "Status: active"; then
        for netz in $(ip -4 route | awk '/proto kernel/ && $3 != "wg0" && $1 ~ /^(10|172|192\.168)\./ {print $1}' | sort -u); do
            ufw allow from "$netz" to any port "$port" proto tcp comment Jellyfin >/dev/null
        done
        if ip link show wg0 >/dev/null 2>&1; then
            ufw allow in on wg0 from "$vps_tunnel" to any port "$port" proto tcp comment Jellyfin >/dev/null
        fi
    fi

    echo "5/5 Starten …"
    systemctl enable jellyfin >/dev/null 2>&1
    systemctl restart jellyfin
    i=0
    until [ "$(curl -s -m 5 "http://127.0.0.1:$port/health" || true)" = Healthy ]; do
        i=$((i + 5))
        [ "$i" -lt 300 ] || { echo "Jellyfin antwortet nicht. Protokoll: sudo journalctl -u jellyfin -n 50" >&2; exit 1; }
        sleep 5
    done
    # Anfragen über den VPS sollen mit der echten Adresse ankommen (für Anmeldesperren und Protokoll).
    netz=/etc/jellyfin/network.xml
    if [ -f "$netz" ] && grep -q '<KnownProxies */>' "$netz"; then
        sed -i "s|<KnownProxies */>|<KnownProxies><string>$vps_tunnel</string></KnownProxies>|" "$netz"
        systemctl restart jellyfin
    fi

    lan=$(ip -4 -o addr show scope global | awk '$2 != "wg0" {sub("/.*", "", $4); print $4; exit}')
    echo
    echo "Jellyfin läuft. Zu Hause: http://$lan:$port"
    echo "Medienordner für die Ersteinrichtung: $medien/Musik, $medien/Filme, $medien/Serien"
    echo "Freier Arbeitsspeicher: $(free -m | awk '/^Mem:/ {print $7}') MB (dazu $(free -m | awk '/^Swap:/ {print $2}') MB Swap)"
}

# ---------- Teil 3: auf dem VPS ----------
auf_dem_vps() {
    command -v caddy >/dev/null || { echo "Caddy fehlt auf diesem Server." >&2; exit 1; }
    seite=/etc/caddy/sites/jellyfin.caddy
    caddyfile=/etc/caddy/Caddyfile
    install -d -m 0755 /etc/caddy/sites
    alt=$(mktemp -d)
    cp -p "$caddyfile" "$alt/Caddyfile"
    [ ! -f "$seite" ] || cp -p "$seite" "$alt/seite"
    cat > "$seite" <<EOF
# Jellyfin auf dem Pi (durch den WireGuard-Tunnel), eingerichtet von setup-jellyfin.sh
$domain {
    # Stream-Adressen enthalten Zugangsschlüssel: nicht protokollieren.
    log_skip
    header {
        X-Content-Type-Options nosniff
        Referrer-Policy no-referrer
        X-Robots-Tag "noindex, nofollow"
        -Server
    }
    reverse_proxy $pi_tunnel:$port
}
EOF
    chmod 644 "$seite"
    if ! grep -Eq "^[[:space:]]*import[[:space:]]+(/etc/caddy/)?sites/\*|^[[:space:]]*import[[:space:]]+$seite" "$caddyfile"; then
        printf '\nimport %s\n' "$seite" >> "$caddyfile"
    fi
    if pruefung=$(caddy validate --config "$caddyfile" --adapter caddyfile 2>&1); then
        install -d -m 0700 /root/miniply-backups
        cp -p "$alt/Caddyfile" "/root/miniply-backups/Caddyfile.vor-jellyfin-$(date +%Y%m%d%H%M%S)"
        rm -rf "$alt"
        systemctl reload caddy
        echo "Caddy leitet https://$domain an Jellyfin auf dem Pi weiter."
    else
        cp -p "$alt/Caddyfile" "$caddyfile"
        if [ -f "$alt/seite" ]; then cp -p "$alt/seite" "$seite"; else rm -f "$seite"; fi
        rm -rf "$alt"
        echo "Die Caddy-Konfiguration war fehlerhaft; die alte ist wieder aktiv." >&2
        printf '%s\n' "$pruefung" | grep -i error | tail -n 3 >&2 || true
        exit 1
    fi
    if ! curl -s -m 5 -o /dev/null "http://$pi_tunnel:$port/health"; then
        echo "Achtung: Der VPS erreicht Jellyfin auf dem Pi nicht ($pi_tunnel:$port). Läuft der WireGuard-Tunnel?" >&2
    fi
    if [ -z "$(getent ahosts "$domain" 2>/dev/null)" ]; then
        echo "Hinweis: $domain hat noch keinen DNS-Eintrag (A-Eintrag „${domain%%.*}\" auf die IP dieses Servers)."
    fi
}

case "$teil" in
    pi) auf_dem_pi ;;
    vps) auf_dem_vps ;;
    *) echo "Unbekannt: $teil" >&2; exit 1 ;;
esac
