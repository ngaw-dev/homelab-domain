use rand::RngCore;
use rand::rng;

use crate::config::Answers;

/// Long-lived local root CA. Created once and reused so browsers only have to
/// trust it a single time; site certs are signed by it instead of self-signed.
const CA_CERT: &str = "/etc/ssl/certs/homelab-root-ca.crt";
const CA_KEY: &str = "/etc/ssl/private/homelab-root-ca.key";
const CA_SUBJECT: &str =
    "/C=NZ/ST=Wellington/L=NGAW/O=NGAW/OU=Homelab/CN=homelab-root-ca/emailAddress=hello@ngaw.xyz";

/// One shell command to run, with an optional stdin payload (heredoc body).
#[derive(Debug)]
pub struct Step {
    pub description: String,
    pub icon: &'static str,
    pub program: String,
    pub args: Vec<String>,
    pub stdin: Option<String>,
}

pub fn build_steps(a: &Answers, db_password: &str) -> Vec<Step> {
    let fqn = a.fqn();
    let root = a.root();

    let mut steps = Vec::new();

    // Create document root and placeholder index.html (not for docker proxies).
    if !a.docker {
        let index_body = format!("<h1>{fqn}</h1>\n");
        steps.push(Step {
            description: format!("Create document root {root}"),
            icon: "📁",
            program: "mkdir".into(),
            args: vec!["-p".into(), root.clone()],
            stdin: None,
        });
        steps.push(Step {
            description: "Write placeholder index.html".into(),
            icon: "📄",
            program: "tee".into(),
            args: vec![format!("{}/index.html", root.trim_end_matches('/'))],
            stdin: Some(index_body),
        });
    }

    // Vhost config + enable site.
    steps.extend(nginx_steps(a, &fqn));

    // Drop the CA cert next to the other generated files so it can be copied
    // to phones/laptops that need to trust it.
    if a.nginx_https {
        let ca_copy = format!("{}/homelab-root-ca.crt", a.web_root.trim_end_matches('/'));
        steps.push(Step {
            description: format!("Save local CA cert to {ca_copy}"),
            icon: "📜",
            program: "install".into(),
            args: vec![
                "-D".into(),
                "-m".into(),
                "644".into(),
                CA_CERT.into(),
                ca_copy,
            ],
            stdin: None,
        });
    }

    // Permissions (docker proxies serve no local files).
    // shortcut: group fixed to amolw, no www-data needed for a homelab
    if !a.docker {
        steps.push(Step {
            description: format!("Grant ownership to {}:{}", a.server_user, a.server_user),
            icon: "👤",
            program: "chown".into(),
            args: vec![
                "-R".into(),
                format!("{}:{}", a.server_user, a.server_user),
                format!("{}/{}", a.web_root.trim_end_matches('/'), a.dir()),
            ],
            stdin: None,
        });
    }

    // Databases: save SQL directly in the web root for the user to import.
    let password = db_password;
    let dbname = a.dbname();
    let username = a.username();
    let domain_folder = a.web_root.trim_end_matches('/').to_string();
    let has_files = a.db_mysql || a.db_pgsql || env_snippet(a, db_password).is_some();
    if has_files {
        steps.push(Step {
            description: format!("Create folder {domain_folder}"),
            icon: "📁",
            program: "mkdir".into(),
            args: vec!["-p".into(), domain_folder.clone()],
            stdin: None,
        });
    }
    if a.db_mysql {
        let sql = format!(
            "CREATE DATABASE {dbname};\n\
             CREATE USER '{username}'@'localhost' IDENTIFIED BY '{password}';\n\
             GRANT ALL PRIVILEGES ON {dbname}.* TO '{username}'@'localhost';\n\
             FLUSH PRIVILEGES;\n"
        );
        steps.push(Step {
            description: format!("Save MySQL SQL to {domain_folder}/mysql-{fqn}.sql"),
            icon: "🗃️",
            program: "tee".into(),
            args: vec![format!("{domain_folder}/mysql-{fqn}.sql")],
            stdin: Some(sql),
        });
    }
    if a.db_pgsql {
        let sql = format!(
            "CREATE DATABASE {dbname};\n\
             CREATE USER {username} WITH PASSWORD '{password}';\n\
             GRANT ALL PRIVILEGES ON DATABASE {dbname} TO {username};\n\
             GRANT ALL ON SCHEMA public TO {username};\n"
        );
        steps.push(Step {
            description: format!("Save PostgreSQL SQL to {domain_folder}/pgsql-{fqn}.sql"),
            icon: "🗃️",
            program: "tee".into(),
            args: vec![format!("{domain_folder}/pgsql-{fqn}.sql")],
            stdin: Some(sql),
        });
    }

    // Save .env as env-<fqn> in the web root.
    if let Some(env) = env_snippet(a, db_password) {
        let env_path = format!("{domain_folder}/env-{fqn}");
        steps.push(Step {
            description: format!("Save .env to {env_path}"),
            icon: "📝",
            program: "tee".into(),
            args: vec![env_path],
            stdin: Some(env),
        });
    }

    // Finish: validate and restart the web server so everything is live.
    steps.push(Step {
        description: "Test nginx configuration".into(),
        icon: "🧪",
        program: "nginx".into(),
        args: vec!["-t".into()],
        stdin: None,
    });
    steps.push(Step {
        description: "Restart nginx".into(),
        icon: "🔄",
        program: "service".into(),
        args: vec!["nginx".into(), "restart".into()],
        stdin: None,
    });

    // Wrap every step in sudo (we run as a normal user); runuser steps are
    // root-only and take explicit credentials.
    for step in &mut steps {
        if !["runuser", "sh", "sudo"].contains(&step.program.as_str()) {
            let mut args = std::mem::take(&mut step.args);
            args.insert(0, step.program.clone());
            step.program = "sudo".into();
            step.args = args;
        }
    }

    steps
}

fn nginx_steps(a: &Answers, fqn: &str) -> Vec<Step> {
    let server_names = if a.is_implicit_www() {
        format!("{fqn} www.{fqn}")
    } else {
        fqn.to_string()
    };

    let mut conf = String::new();
    if a.nginx_https {
        conf.push_str("server {\n");
        conf.push_str("    listen 80;\n");
        conf.push_str("    listen [::]:80;\n");
        conf.push_str(&format!("    server_name {server_names};\n"));
        conf.push_str("    return 301 https://$host$request_uri;\n");
        conf.push_str("}\n\n");
    }
    conf.push_str("server {\n");
    if a.nginx_https {
        conf.push_str("    listen 443 ssl;\n    listen [::]:443 ssl;\n\n");
    } else {
        conf.push_str("    listen 80;\n    listen [::]:80;\n\n");
    }
    conf.push_str(&format!("    server_name {server_names};\n\n"));
    if a.nginx_https {
        conf.push_str(&format!("    ssl_certificate /etc/ssl/certs/{fqn}.crt;\n"));
        conf.push_str(&format!(
            "    ssl_certificate_key /etc/ssl/private/{fqn}.key;\n\n"
        ));
    }
    if a.docker {
        conf.push_str("    location / {\n");
        conf.push_str(&format!(
            "        proxy_pass http://127.0.0.1:{};\n",
            a.docker_host_port
        ));
        conf.push_str("        proxy_set_header Host $host;\n");
        conf.push_str("        proxy_set_header X-Real-IP $remote_addr;\n");
        conf.push_str("        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;\n");
        conf.push_str("        # Important: Tell your app that it's behind HTTPS\n");
        conf.push_str("        proxy_set_header X-Forwarded-Proto $scheme;\n");
        conf.push_str("    }\n");
    } else {
        conf.push_str(&format!("    root {};\n", a.root()));
        conf.push_str(&format!(
            "    index {}index.html index.htm;\n\n",
            if a.nginx_php { "index.php " } else { "" }
        ));
        conf.push_str("    location / {\n");
        conf.push_str(if a.nginx_php {
            "        try_files $uri $uri/ /index.php?$query_string;\n"
        } else {
            "        try_files $uri $uri/ =404;\n"
        });
        conf.push_str("    }\n");
        if a.nginx_php {
            conf.push_str("\n    location ~ \\.php$ {\n");
            conf.push_str("        include snippets/fastcgi-php.conf;\n");
            conf.push_str("        fastcgi_pass unix:/run/php/php8.3-fpm.sock;\n");
            conf.push_str(
                "        fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;\n",
            );
            conf.push_str("        include fastcgi_params;\n");
            conf.push_str("    }\n");
        }
        if a.nginx_deny {
            conf.push_str("\n    location ~ /\\.ht {\n");
            conf.push_str("        deny all;\n");
            conf.push_str("    }\n");
        }
    }
    if a.nginx_logs {
        conf.push_str(&format!(
            "\n    access_log /var/log/nginx/{fqn}.access.log;\n"
        ));
        conf.push_str(&format!("    error_log /var/log/nginx/{fqn}.error.log;\n"));
    }
    conf.push_str("}\n");

    let mut steps = vec![
        Step {
            description: "Write nginx vhost config".into(),
            icon: "⚙️",
            program: "tee".into(),
            args: vec![format!("/etc/nginx/sites-available/{fqn}.conf")],
            stdin: Some(conf),
        },
        Step {
            description: "Enable site".into(),
            icon: "🔗",
            program: "ln".into(),
            args: vec![
                "-sfn".into(),
                format!("/etc/nginx/sites-available/{fqn}.conf"),
                "/etc/nginx/sites-enabled/".into(),
            ],
            stdin: None,
        },
    ];

    if a.nginx_https {
        // Browsers ignore CN and require a subjectAltName (Chrome since 58),
        // so a CN-only cert fails with a name-mismatch error even when trusted.
        let san = if a.is_implicit_www() {
            format!("DNS:{fqn},DNS:www.{fqn}")
        } else {
            format!("DNS:{fqn}")
        };

        // Reuse the CA forever so a browser trust decision survives re-runs.
        steps.push(Step {
            description: "Ensure local root CA".into(),
            icon: "🏛️",
            program: "sudo".into(),
            args: vec![
                "sh".into(),
                "-c".into(),
                format!(
                    "set -e\n\
                     if [ ! -s {CA_KEY} ] || [ ! -s {CA_CERT} ]; then\n\
                       umask 077\n\
                       openssl req -x509 -nodes -newkey rsa:2048 -days 3650 \\\n\
                         -keyout {CA_KEY} -out {CA_CERT} \\\n\
                         -subj '{CA_SUBJECT}' \\\n\
                         -addext 'basicConstraints=critical,CA:TRUE' \\\n\
                         -addext 'keyUsage=critical,keyCertSign,cRLSign' \\\n\
                         -addext 'subjectKeyIdentifier=hash'\n\
                     fi\n\
                     chmod 600 {CA_KEY}\n\
                     chmod 644 {CA_CERT}"
                ),
            ],
            stdin: None,
        });

        // Random positive serial: `openssl req -x509` has no -CAcreateserial,
        // and reusing a serial across sites breaks verification.
        let serial = format!("0x{:016x}", rng().next_u64() | 1);
        steps.push(Step {
            description: format!("Generate certificate for {fqn} signed by local CA"),
            icon: "🔑",
            program: "openssl".into(),
            args: vec![
                "req".into(),
                "-x509".into(),
                "-nodes".into(),
                "-days".into(),
                "825".into(),
                "-newkey".into(),
                "rsa:2048".into(),
                "-keyout".into(),
                format!("/etc/ssl/private/{fqn}.key"),
                "-out".into(),
                format!("/etc/ssl/certs/{fqn}.crt"),
                "-CA".into(),
                CA_CERT.into(),
                "-CAkey".into(),
                CA_KEY.into(),
                "-set_serial".into(),
                serial,
                "-subj".into(),
                format!(
                    "/C=NZ/ST=Wellington/L=NGAW/O=NGAW/OU=Unit/CN={fqn}/emailAddress=hello@ngaw.xyz"
                ),
                "-addext".into(),
                format!("subjectAltName={san}"),
                "-addext".into(),
                "basicConstraints=critical,CA:FALSE".into(),
                "-addext".into(),
                "keyUsage=critical,digitalSignature,keyEncipherment".into(),
                "-addext".into(),
                "extendedKeyUsage=serverAuth".into(),
            ],
            stdin: None,
        });

        // Make the CA trusted by the OS (curl, and browsers that follow the
        // system store). Debian/Ubuntu and RHEL families covered.
        steps.push(Step {
            description: "Install local CA into system trust store".into(),
            icon: "🛡️",
            program: "sudo".into(),
            args: vec![
                "sh".into(),
                "-c".into(),
                format!(
                    "set -e\n\
                     if [ -d /usr/local/share/ca-certificates ]; then\n\
                       install -m 644 {CA_CERT} /usr/local/share/ca-certificates/homelab-root-ca.crt\n\
                       if command -v update-ca-certificates >/dev/null; then update-ca-certificates; fi\n\
                     elif [ -d /etc/pki/ca-trust/source/anchors ]; then\n\
                       install -m 644 {CA_CERT} /etc/pki/ca-trust/source/anchors/homelab-root-ca.crt\n\
                       if command -v update-ca-trust >/dev/null; then update-ca-trust; fi\n\
                     fi"
                ),
            ],
            stdin: None,
        });

        // Best-effort: Chrome/Chromium/Brave on Linux use a per-user NSS DB.
        // Runs as the invoking user (no sudo); no-op when certutil is absent.
        steps.push(Step {
            description: "Trust local CA in Chrome/Brave (if certutil is installed)".into(),
            icon: "🌐",
            program: "sh".into(),
            args: vec![
                "-c".into(),
                format!(
                    "if ! command -v certutil >/dev/null 2>&1; then exit 0; fi\n\
                     db=\"$HOME/.pki/nssdb\"\n\
                     mkdir -p \"$db\"\n\
                     [ -f \"$db/cert9.db\" ] || certutil -d \"sql:$db\" -N --empty-password\n\
                     certutil -d \"sql:$db\" -A -t 'C,,' -n 'homelab local CA' -i {CA_CERT}"
                ),
            ],
            stdin: None,
        });
    }

    steps
}

pub fn env_snippet(a: &Answers, password: &str) -> Option<String> {
    if !a.db_mysql && !a.db_pgsql {
        return None;
    }
    let pg_only = a.db_pgsql && !a.db_mysql;
    let (connection, host, port) = if pg_only {
        ("pgsql", "localhost", "5432")
    } else {
        ("mysql", "127.0.0.1", "3306")
    };
    Some(format!(
        "DB_CONNECTION=\"{connection}\"\n\
         DB_HOST=\"{host}\"\n\
         DB_PORT=\"{port}\"\n\
         DB_DATABASE=\"{}\"\n\
         DB_USERNAME=\"{}\"\n\
         DB_PASSWORD=\"{password}\"\n",
        a.dbname(),
        a.username()
    ))
}
