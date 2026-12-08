# homelab-domain

Interactive CLI that sets up nginx vhosts, locally-trusted HTTPS and database
scaffolding for a domain on a homelab server.

## What it does

Prompts for server username (default `docker`), domain, subdomain, web root
(default `~/personal`), server (nginx / nginx docker proxy) and options (public
docroot, HTTPS, PHP-FPM, MySQL/PostgreSQL), then:

- Creates `<web-root>/<domain.tld>[/public]` with a placeholder `index.html`, or
  `<web-root>/<sub.domain.tld>[/public]` when a subdomain is given
- Writes and enables the nginx vhost config (`sites-available` + symlink)
- Creates a long-lived local root CA once, then signs a per-site certificate
  with it when HTTPS is enabled (SANs for the FQN and, for bare domains,
  `www.<domain>`)
- Installs the CA into the system trust store (Debian/Ubuntu and RHEL
  families) and, when `certutil` is available, into the user NSS DB used by
  Chrome/Chromium/Brave
- Copies the CA cert to `<web-root>/homelab-root-ca.crt` for trusting on other
  devices
- Saves database SQL to `<web-root>/mysql-<fqn>.sql` or
  `<web-root>/pgsql-<fqn>.sql` for manual import
- Saves a ready-to-use `.env` to `<web-root>/env-<fqn>`
- Writes access/error logs to `/var/log/nginx/<fqn>.{access,error}.log` when
  logging is enabled
- Finishes with `nginx -t` and a service restart
- Failures don't abort the run — all steps execute and a summary of failed
  commands is shown at the end

In docker-proxy mode, nginx reverse-proxies to a container published on
`127.0.0.1:<port>` instead of serving files.

No Cloudflare/DNS integration — point DNS at the server yourself. `.test` is a
good TLD for local vhosts (e.g. `127.0.0.1 ztest.test` in `/etc/hosts`).

## Usage

```bash
homelab-domain                            # interactive prompts, dry run
homelab-domain -y                         # interactive prompts, execute
homelab-domain sub.domain.tld             # non-interactive defaults, dry run
homelab-domain sub.domain.tld user        # non-interactive, dry run
homelab-domain sub.domain.tld user -y     # non-interactive, execute
homelab-domain --root /srv/www -y         # override web root for this run
```

Defaults for the argument mode: web root `~/personal`, nginx, public docroot,
HTTPS (local CA), PHP-FPM, access/error logs, deny dotfiles, MySQL, server user
`docker` (no PostgreSQL).

Options:

| Flag          | Effect                                      |
| ------------- | ------------------------------------------- |
| `-y`, `--yes` | Execute instead of printing a dry run       |
| `--root PATH` | Override the web root for this run          |
| `--no-public` | Skip the `public/` docroot suffix           |
| `--no-https`  | HTTP only, no certificate                   |
| `--no-php`    | Do not configure PHP-FPM                    |
| `--no-logs`   | Do not configure per-site access/error logs |
| `--no-deny`   | Do not deny `.ht*` files                    |
| `--no-mysql`  | Do not scaffold a MySQL database            |
| `--pgsql`     | Scaffold a PostgreSQL database              |

With `-y` each step prints as it runs, command output is hidden unless a step
fails, and at the end you get:

- `✔ Setup complete` with the site root, or a red summary of failed steps with
  their output
- Manual follow-up commands, e.g.:
  - `sudo mysql -u root -p < ~/personal/mysql-<fqn>.sql`
  - `sudo psql -U postgres -f ~/personal/pgsql-<fqn>.sql`

## HTTPS / local CA

The first HTTPS run creates a local root CA that is reused on every later run,
so trusting it once survives certificate renewals and new sites:

| File                                   | Purpose                          |
| -------------------------------------- | -------------------------------- |
| `/etc/ssl/certs/homelab-root-ca.crt`   | Root CA certificate (public)     |
| `/etc/ssl/private/homelab-root-ca.key` | Root CA key (root-only, `600`)   |
| `/etc/ssl/certs/<fqn>.crt`             | Site certificate, CA-signed      |
| `/etc/ssl/private/<fqn>.key`           | Site private key (root-only)     |
| `<web-root>/homelab-root-ca.crt`       | Copy of the CA for other devices |

Trust the CA once per device that runs a browser. On macOS:

```bash
scp user@server:~/personal/homelab-root-ca.crt .
sudo security add-trusted-cert -d -r trustRoot \
  -k /Library/Keychains/System.keychain homelab-root-ca.crt
```

On Linux the CA is installed into the system store automatically. Chrome,
Chromium and Brave also need it in their NSS DB: install `libnss3-tools` before
running the tool to have this done automatically, then restart the browser.
Firefox has its own store — Settings → Privacy & Security → Certificates →
Authorities → Import.

## Build

```bash
cargo build --release
```

Binary: `target/release/homelab-domain`

## Manual copy to a homelab server

Build the Linux binary (from macOS, cross-compile via Docker):

```bash
docker run --rm -v "$PWD:/app" -w /app rust:1 \
  cargo build --release --target x86_64-unknown-linux-gnu
```

Copy to the server and install:

```bash
# via docker
docker cp target/x86_64-unknown-linux-gnu/release/homelab-domain <container>:/usr/local/bin/homelab-domain

# via scp to the server
scp target/x86_64-unknown-linux-gnu/release/homelab-domain user@<server-ip>:/tmp/
ssh user@<server-ip>
sudo mv /tmp/homelab-domain /usr/local/bin/
sudo chmod +x /usr/local/bin/homelab-domain
```

Then run on the server itself (the setup steps use `sudo`, so run as a user with
sudo rights):

```bash
homelab-domain sub.domain.tld docker -y
```

## Development

```bash
cargo build
cargo test
```
