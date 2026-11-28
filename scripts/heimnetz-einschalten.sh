#!/bin/sh
# Schaltet auf dem Raspberry Pi die Abkürzung im Heimnetz ein: Im selben WLAN
# sprechen die Apps den Pi direkt an (verschlüsselt, Port 8443) statt über die
# normale Adresse. Unterwegs ändert sich nichts.
# Vom Mac aus starten, nach scripts/update-pi.sh.
#
# Die Adresse im Heimnetz findet der Server selbst. Stimmt sie nicht, mit
# Adresse aufrufen: sh scripts/heimnetz-einschalten.sh 192.168.178.42
set -eu
address=${1:-}
case "$address" in
    "") ;;
    *[!0-9.]*) echo "Bitte die Adresse als Zahlen angeben, z. B. 192.168.178.42" >&2; exit 1 ;;
esac
ssh -t pi "sudo sh -eu -c '
    sed -i -e /^MINIPLY_HOME_BIND=/d -e /^MINIPLY_HOME_ADDRESS=/d /etc/miniply/server.env
    echo MINIPLY_HOME_BIND=0.0.0.0:8443 >> /etc/miniply/server.env
    if [ -n \"$address\" ]; then echo MINIPLY_HOME_ADDRESS=$address:8443 >> /etc/miniply/server.env; fi
    systemctl restart miniply
    sleep 3
    if journalctl -u miniply --since \"-1min\" | grep -q \"home network shortcut ready\"; then
        journalctl -u miniply --since \"-1min\" | grep \"home network shortcut ready\" | tail -1
        echo Die Abkürzung im Heimnetz ist eingeschaltet. Die Apps merken sie sich beim nächsten Öffnen.
    else
        echo Die Abkürzung startet nicht. Letzte Meldungen: >&2
        journalctl -u miniply -n 15 --no-pager >&2
        exit 1
    fi
'"
