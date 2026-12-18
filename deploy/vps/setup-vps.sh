#!/usr/bin/env bash
# Turn an Ubuntu/Debian VPS into the public face of the QTST devnet:
#   rpc.finux.tech  -> read-only JSON gateway (qoin-gateway.py) over HTTPS
#   see.finux.tech  -> IceLynx web viewer
#   port 18731      -> qoin-node for remote QoinWeavers (only with WEAVERS=1)
#
# Run as root on the VPS from a checkout of this repository:
#   sudo bash deploy/vps/setup-vps.sh            # read-only RPC + IceLynx
#   sudo WEAVERS=1 bash deploy/vps/setup-vps.sh  # also accept remote weavers
#
# Point the DNS records at this server first (see deploy/vps/README.md).
# QTST v3 is a zero-value development network.
set -euo pipefail
[[ $EUID -eq 0 ]] || { echo "Run with sudo"; exit 1; }
src=$(cd "$(dirname "$0")/../.." && pwd)
NODE_PORT=${NODE_PORT:-18731}
GATEWAY_PORT=${GATEWAY_PORT:-8787}
RPC_HOST=${RPC_HOST:-rpc.finux.tech}
SEE_HOST=${SEE_HOST:-}   # see.finux.tech is served by the Cloudflare Worker in deploy/cloudflare
WEAVERS=${WEAVERS:-0}

for p in 80 443 "$NODE_PORT" "$GATEWAY_PORT"; do
  if ss -ltnH "sport = :$p" | grep -q . && ! ss -ltnpH "sport = :$p" | grep -Eq 'caddy|qoin-node|python3'; then
    echo "Port $p is already used by another program:"; ss -ltnpH "sport = :$p"
    echo "Stop it or pick another port, then rerun."; exit 1
  fi
done

echo "== packages"
apt-get update
apt-get install -y build-essential cmake pkg-config ca-certificates curl git python3 debian-keyring debian-archive-keyring apt-transport-https gnupg
if ! apt-cache policy caddy | grep -q 'Candidate: [0-9]'; then
  curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' | gpg --dearmor -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
  curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' > /etc/apt/sources.list.d/caddy-stable.list
  apt-get update
fi
apt-get install -y caddy

echo "== qoin user and source"
id qoin >/dev/null 2>&1 || useradd --system --create-home --home-dir /var/lib/qoin --shell /usr/sbin/nologin qoin
install -d -o qoin -g qoin -m 700 /var/lib/qoin/data
install -d -o qoin -g qoin -m 755 /var/lib/qoin/albums
rm -rf /opt/frostnote.new
cp -a "$src" /opt/frostnote.new
chown -R qoin:qoin /opt/frostnote.new

ram=$(awk '/^MemTotal:/{print int($2/1024)}' /proc/meminfo)
if (( ram < 3600 )) && ! swapon --noheadings | grep -q .; then
  echo "== only ${ram} MiB RAM: adding a 4 GiB swap file so the build fits"
  fallocate -l 4G /swapfile && chmod 600 /swapfile && mkswap /swapfile && swapon /swapfile
  grep -q '^/swapfile ' /etc/fstab || echo '/swapfile none swap sw 0 0' >> /etc/fstab
fi

echo "== build (this takes a while on a small VPS)"
sudo -u qoin -H bash -c '
  set -euo pipefail
  export PATH="$HOME/.cargo/bin:$PATH"
  command -v rustup >/dev/null || curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.88.0
  cd /opt/frostnote.new
  CARGO_BUILD_JOBS=1 cargo build --locked --release -p qoin-node -p icelynx -p frostweaver
  CARGO_BUILD_JOBS=1 cargo test --locked -p qoin-node
'
systemctl stop qoin-node qoin-gateway 2>/dev/null || true
rm -rf /opt/frostnote.old
[[ -d /opt/frostnote ]] && mv /opt/frostnote /opt/frostnote.old
mv /opt/frostnote.new /opt/frostnote

echo "== services"
bind=127.0.0.1
[[ $WEAVERS == 1 ]] && bind=0.0.0.0
cat > /etc/systemd/system/qoin-node.service <<EOF
[Unit]
Description=Finux QOIN QTST v3 node
After=network-online.target
[Service]
User=qoin
Environment=QOIN_BIND=$bind
ExecStart=/opt/frostnote/target/release/qoin-node /var/lib/qoin/data $NODE_PORT QTST
Restart=on-failure
RestartSec=5
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
ReadWritePaths=/var/lib/qoin/data
PrivateTmp=yes
[Install]
WantedBy=multi-user.target
EOF
cat > /etc/systemd/system/qoin-gateway.service <<EOF
[Unit]
Description=rpc.finux.tech read-only gateway
After=qoin-node.service
[Service]
User=qoin
ExecStart=/usr/bin/python3 -I /opt/frostnote/deploy/vps/qoin-gateway.py --node-port $NODE_PORT --listen 127.0.0.1:$GATEWAY_PORT --albums /var/lib/qoin/albums
Restart=on-failure
RestartSec=3
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
[Install]
WantedBy=multi-user.target
EOF

# Daily album: at 03:14 Eastern, freeze each finished day's blocks.
cat > /etc/systemd/system/qoin-album.service <<EOF
[Unit]
Description=Publish finished QTST daily albums (Quantum Time Attack)
After=qoin-node.service
[Service]
Type=oneshot
User=qoin
ExecStart=/usr/bin/python3 -I /opt/frostnote/deploy/vps/qoin-album.py --node-port $NODE_PORT --data /var/lib/qoin/data --out /var/lib/qoin/albums
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
ReadWritePaths=/var/lib/qoin/albums
PrivateTmp=yes
EOF
cat > /etc/systemd/system/qoin-album.timer <<EOF
[Unit]
Description=QTST daily album at 03:14 Eastern
[Timer]
OnCalendar=*-*-* 03:14:00 America/New_York
Persistent=true
[Install]
WantedBy=timers.target
EOF

install -d -m 755 /var/www/icelynx
install -m 644 /opt/frostnote/deploy/vps/icelynx-web/index.html /var/www/icelynx/index.html
cat > /etc/caddy/Caddyfile <<EOF
$RPC_HOST {
    encode gzip
    reverse_proxy 127.0.0.1:$GATEWAY_PORT
}
EOF
if [[ -n $SEE_HOST ]]; then cat >> /etc/caddy/Caddyfile <<EOF
$SEE_HOST {
    encode gzip
    root * /var/www/icelynx
    file_server
    header Content-Security-Policy "default-src 'self'; connect-src https://$RPC_HOST; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:"
}
EOF
fi

systemctl daemon-reload
systemctl enable --now qoin-node qoin-gateway qoin-album.timer
systemctl reload caddy || systemctl restart caddy

if ufw status 2>/dev/null | grep -q 'Status: active'; then
  ufw allow 80/tcp; ufw allow 443/tcp
  if [[ $WEAVERS == 1 ]]; then ufw allow "$NODE_PORT/tcp"; else ufw deny "$NODE_PORT/tcp"; fi
fi

sleep 3
echo "== check"
curl -s "http://127.0.0.1:$GATEWAY_PORT/status" && echo
echo "RPC:      https://$RPC_HOST/status"
echo "Albums:   https://$RPC_HOST/albums (first one at the next 03:14 Eastern)"
[[ -n $SEE_HOST ]] && echo "IceLynx:  https://$SEE_HOST"
if [[ $WEAVERS == 1 ]]; then
  echo "Weavers:  QOIN_NODE_HOST=<this server's IP> QOIN_WALLET=<wallet file> frostweaver $NODE_PORT <your lock> 1"
else
  echo "Remote weavers are off. Rerun with WEAVERS=1 to open port $NODE_PORT."
fi
