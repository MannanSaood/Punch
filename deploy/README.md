# Deploy Punch server on Oracle VM (with WSS)

Clients use the signalling URL **without** a path: `wss://your-domain.example` (the CLI appends `/v2/ws`).

## 1. Domain and DNS

1. Register or use a hostname, e.g. `punch.example.com`.
2. Create an **A record** pointing to your Oracle VM **public IP**.
3. Wait until DNS resolves: `dig +short punch.example.com` shows the VM IP.

Let's Encrypt needs a real domain; IP-only HTTPS is not supported by this setup.

## 2. Oracle Cloud networking

In the VCN **security list** (or NSG on the instance):

| Direction | Port | Purpose |
|-----------|------|---------|
| Ingress | 22 | SSH |
| Ingress | 80 | HTTP (ACME + redirect to HTTPS) |
| Ingress | 443 | HTTPS / WSS |

You do **not** need to expose **8080** publicly; Caddy talks to the container on the Docker network.

On the VM (if `ufw` is enabled):

```bash
sudo ufw allow 22/tcp
sudo ufw allow 80/tcp
sudo ufw allow 443/tcp
sudo ufw enable
```

## 3. VM one-time setup

```bash
sudo apt update && sudo apt install -y docker.io docker-compose-v2 curl
sudo usermod -aG docker $USER
# log out and back in

sudo mkdir -p /opt/punch
sudo chown "$USER:$USER" /opt/punch
```

Add your SSH **public** key to `~/.ssh/authorized_keys` (GitHub Actions uses the matching **private** key in `ORACLE_SSH_KEY`).

## 4. GitHub Actions secrets

| Secret | Example |
|--------|---------|
| `ORACLE_HOST` | VM public IP (for SSH) |
| `ORACLE_USER` | `ubuntu` |
| `ORACLE_SSH_KEY` | Private key PEM |
| `ORACLE_HOST_KEY` | `ssh-ed25519 AAAA...` (see below) |
| `PUNCH_DOMAIN` | `punch.example.com` (no `https://`, no trailing slash) |

`ORACLE_HOST_KEY` lets the workflow recognise your VM, so that it never hands the
deployment to another machine. Log in to the VM the way you normally do and copy the
first two words this prints:

```bash
cat /etc/ssh/ssh_host_ed25519_key.pub
```

Every deployment runs the full test suite first and stops if anything fails.

Push to `main` (with `server/` or `deploy/` changes) or run **Build and Deploy Punch Server** manually.

## 5. Verify WSS

```bash
curl -fsS "https://punch.example.com/health"
# {"status":"ok","service":"punch-signalling"}

# Optional: websocket check (needs websocat or similar)
# websocat -v "wss://punch.example.com/v2/ws"
```

CLI:

```bash
punch generate --server wss://punch.example.com
punch connect <code> --server wss://punch.example.com
```

## 6. Manual deploy on the VM (without Actions)

```bash
cd /opt/punch
# copy deploy/Caddyfile and deploy/docker-compose.yml here
cat > .env <<EOF
PUNCH_IMAGE=ghcr.io/YOUR_USER/punch:latest
PUNCH_DOMAIN=punch.example.com
EOF
docker login ghcr.io
docker compose pull
docker compose up -d
```

## 7. Optional: your own address discovery

Hole punching needs a server that tells each device its public address. By default Iroh's public relays do that. This one does only that and relays nothing. **It is off until you start it yourself**, and the deploy workflow never touches it.

1. Open **UDP 7842** in the Oracle security list, and in `ufw` if it is on.
2. Copy `deploy/discovery/` to `/opt/punch/discovery/` on the VM. In `iroh-relay.toml`, replace `punch.example.com` with your domain everywhere.
3. Check the names, then start it:

```bash
docker volume ls | grep caddy_data     # must be the name in docker-compose.yml
cd /opt/punch/discovery && docker compose up -d
docker logs punch-discovery
```

4. On both devices, set `PUNCH_RELAY=https://punch.example.com`. Then there is no relay to fall back to: sessions without a direct path fail. Two such servers with different addresses also let Punch recognise a hard router, which one alone cannot. Without that it does not guess ports.

It costs almost no traffic, because each device only asks for its address. Everyone who knows the domain can ask.

## Troubleshooting

- **Certificate errors:** DNS must point at this VM before the first deploy; retry `docker compose up -d` after DNS propagates.
- **502 on /v2/ws:** `docker logs punch-server` and `docker logs punch-caddy`.
- **Firewall:** confirm 443 is open in Oracle console, not only on the VM.
