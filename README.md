# homelab-domain

Interactive CLI that sets up nginx vhosts, SSL and database scaffolding for a domain on a homelab server.

## What it does

Prompts for email, server username (default `docker`), domain, subdomain, web root (default `~/personal`), server (nginx / nginx docker proxy) and options (public docroot, Let's Encrypt, HTTPS, PHP-FPM, logs, deny dotfiles, MySQL/PostgreSQL), then:

- Creates `<web-root>/<domain.tld>/<subdomain>[/public]` with a placeholder `index.html` (web root defaults to `~/personal`, override per run with `--root <path>`)
- Writes and enables the nginx vhost config (`sites-available` + symlink)
- Generates a self-signed certificate when HTTPS is enabled without Let's Encrypt
- Saves database SQL to `<web-root>/<domain.tld>/mysql-<fqn>.sql` or `pgsql-<fqn>.sql` for manual import
- Saves a ready-to-use `.env` to `<web-root>/<domain.tld>/env-<fqn>`
- Writes the nginx vhost with JSON-formatted access logs when logging is enabled
- Finishes with `nginx -t` and a service restart
- Failures don't abort the run — all steps execute and a summary of failed commands is shown at the end

In docker-proxy mode, nginx reverse-proxies to a container published on `127.0.0.1:<port>` instead of serving files.

No Cloudflare/DNS integration — point DNS at the server yourself.

## Usage

```bash
homelab-domain                            # interactive prompts, dry run
homelab-domain -y                         # interactive prompts, execute
homelab-domain sub.domain.tld             # non-interactive defaults, dry run
homelab-domain sub.domain.tld user        # non-interactive, dry run
homelab-domain sub.domain.tld user -y     # non-interactive, execute
homelab-domain --root /srv/www -y        # override web root for this run
```
Defaults for the argument mode: web root `~/personal`, nginx, public docroot, HTTPS (self-signed), PHP-FPM, logs, deny dotfiles, MySQL, server user `docker` (no Let's Encrypt, no PostgreSQL).

With `-y` each step prints as it runs, command output is hidden unless a step fails, and at the end you get:

- `✔ Setup complete` with the site root, or a red summary of failed steps with their output
- Manual follow-up commands, e.g.:
  - `sudo mysql -u root -p < ~/personal/mango.com/pear10.mango.com-mysql.sql`
  - `sudo psql -U postgres -f ~/personal/mango.com/pear10.mango.com-pgsql.sql`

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

Then run on the server itself (the setup steps use `sudo`, so run as a user with sudo rights):

```bash
homelab-domain sub.domain.tld docker -y
```

## Development

```bash
cargo build
cargo test
```
