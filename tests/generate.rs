use homelab_domain::config::{Answers, Server};

fn answers() -> Answers {
    Answers {
        server_user: "deploy".into(),
        domain: "example.com".into(),
        subdomain: String::new(),
        web_root: "/var/www".into(),
        server: Server::Nginx,
        public: true,
        nginx_https: true,
        nginx_php: true,
        nginx_logs: true,
        nginx_deny: true,
        docker: false,
        docker_host_port: 0,
        db_mysql: true,
        db_pgsql: false,
    }
}

fn docker_answers() -> Answers {
    Answers {
        subdomain: "glitchtip".into(),
        nginx_php: false,
        nginx_deny: false,
        docker: true,
        docker_host_port: 8091,
        db_mysql: false,
        db_pgsql: false,
        ..answers()
    }
}

#[test]
fn fqn_bare_domain_when_no_subdomain() {
    assert_eq!(answers().fqn(), "example.com");
}

#[test]
fn fqn_includes_subdomain_when_given() {
    let mut a = answers();
    a.subdomain = "app".into();
    assert_eq!(a.fqn(), "app.example.com");
}

#[test]
fn dir_uses_public_suffix_and_bare_domain() {
    assert_eq!(answers().dir(), "example.com/public");
}

#[test]
fn dir_without_public_uses_bare_root() {
    let mut a = answers();
    a.public = false;
    assert_eq!(a.dir(), "example.com");
}

#[test]
fn dir_with_explicit_subdomain() {
    let mut a = answers();
    a.subdomain = "app".into();
    a.public = false;
    assert_eq!(a.dir(), "app.example.com");
}

#[test]
fn root_defaults_under_web_root() {
    let a = answers();
    assert_eq!(a.root(), "/var/www/example.com/public");
    let mut b = a;
    b.web_root = "/home/docker/personal".into();
    b.public = false;
    assert_eq!(b.root(), "/home/docker/personal/example.com");
}

#[test]
fn db_identifiers_replace_dots_and_dashes() {
    let mut a = answers();
    a.subdomain = "my-app".into();
    assert_eq!(a.dbname(), "my_app_example_com");
    assert_eq!(a.username(), "my_app_example_com_user");
}

#[test]
fn validate_domain_accepts_valid() {
    assert!(
        homelab_domain::config::validate_domain("example.com")
            == inquire::validator::Validation::Valid
    );
    assert!(
        homelab_domain::config::validate_domain("sub.example.co.nz")
            == inquire::validator::Validation::Valid
    );
}

#[test]
fn validate_domain_rejects_invalid() {
    assert_ne!(
        homelab_domain::config::validate_domain("example"),
        inquire::validator::Validation::Valid
    );
    assert_ne!(
        homelab_domain::config::validate_domain("exa mple.com"),
        inquire::validator::Validation::Valid
    );
    assert_ne!(
        homelab_domain::config::validate_domain("-bad.com"),
        inquire::validator::Validation::Valid
    );
    assert_ne!(
        homelab_domain::config::validate_domain(""),
        inquire::validator::Validation::Valid
    );
}

#[test]
fn nginx_conf_contains_expected_blocks() {
    let steps = homelab_domain::generate::build_steps(&answers(), "pw");
    let conf_step = steps
        .iter()
        .find(|s| {
            s.args.first().map(String::as_str) == Some("tee")
                && s.args
                    .iter()
                    .any(|a| a.contains("/etc/nginx/sites-available/"))
        })
        .expect("vhost step");
    let conf = conf_step.stdin.as_deref().unwrap();
    assert!(conf.contains("listen 443 ssl;"));
    assert!(conf.contains("server_name example.com www.example.com;"));
    assert!(conf.contains("return 301 https://$host$request_uri;"));
    assert!(conf.contains("fastcgi_pass unix:/run/php/php8.3-fpm.sock;"));
    assert!(conf.contains("deny all;"));
    assert!(conf.contains("access_log /var/log/nginx/example.com.access.log;"));
    assert!(conf.contains("ssl_certificate /etc/ssl/certs/example.com.crt;"));
    assert!(conf.contains("ssl_certificate_key /etc/ssl/private/example.com.key;"));
}

#[test]
fn no_https_skips_ca_and_trust_steps() {
    let mut a = answers();
    a.nginx_https = false;
    let steps = homelab_domain::generate::build_steps(&a, "pw");
    assert!(
        !steps
            .iter()
            .any(|s| s.description.contains("local root CA") || s.description.contains("local CA"))
    );
    assert!(!steps.iter().any(|s| s.args.iter().any(|arg| arg == "-CA")));
}

#[test]
fn site_cert_is_signed_by_reusable_local_ca() {
    let steps = homelab_domain::generate::build_steps(&answers(), "pw");
    let cert = steps
        .iter()
        .find(|s| s.args.iter().any(|a| a == "-CA"))
        .expect("site cert step");
    let value_after = |flag: &str| {
        cert.args
            .iter()
            .position(|a| a == flag)
            .and_then(|i| cert.args.get(i + 1))
            .map(String::as_str)
    };
    assert_eq!(
        value_after("-CA"),
        Some("/etc/ssl/certs/homelab-root-ca.crt")
    );
    assert_eq!(
        value_after("-CAkey"),
        Some("/etc/ssl/private/homelab-root-ca.key")
    );
    assert_eq!(value_after("-out"), Some("/etc/ssl/certs/example.com.crt"));
    assert_eq!(
        value_after("-keyout"),
        Some("/etc/ssl/private/example.com.key")
    );
    assert!(value_after("-set_serial").is_some());
}

#[test]
fn local_ca_is_created_once_and_trusted() {
    let steps = homelab_domain::generate::build_steps(&answers(), "pw");
    let ensure = steps
        .iter()
        .find(|s| s.description.contains("Ensure local root CA"))
        .expect("CA ensure step");
    let script = ensure.args.last().unwrap();
    // Skips regeneration when both files already exist.
    assert!(script.contains("if [ ! -s /etc/ssl/private/homelab-root-ca.key ]"));
    assert!(script.contains("[ ! -s /etc/ssl/certs/homelab-root-ca.crt ]"));
    assert!(script.contains("chmod 644 /etc/ssl/certs/homelab-root-ca.crt"));

    let trust = steps
        .iter()
        .find(|s| s.description.contains("system trust store"))
        .expect("trust step");
    let script = trust.args.last().unwrap();
    assert!(script.contains("update-ca-certificates"));
    assert!(script.contains("/usr/local/share/ca-certificates"));

    let ca_copy = steps
        .iter()
        .find(|s| s.description.contains("Save local CA cert"))
        .expect("CA copy step");
    assert_eq!(ca_copy.args.last().unwrap(), "/var/www/homelab-root-ca.crt");
}

#[test]
fn cert_san_covers_fqn_and_implicit_www() {
    let steps = homelab_domain::generate::build_steps(&answers(), "pw");
    let cert = steps
        .iter()
        .find(|s| s.args.iter().any(|a| a == "-addext"))
        .expect("cert step with SAN");
    let san = cert
        .args
        .iter()
        .find(|a| a.starts_with("subjectAltName="))
        .expect("subjectAltName");
    assert_eq!(san, "subjectAltName=DNS:example.com,DNS:www.example.com");
}

#[test]
fn cert_san_is_fqn_only_for_explicit_subdomain() {
    let a = docker_answers();
    let steps = homelab_domain::generate::build_steps(&a, "pw");
    let san = steps
        .iter()
        .flat_map(|s| s.args.iter())
        .find(|a| a.starts_with("subjectAltName="))
        .expect("subjectAltName");
    assert_eq!(san, "subjectAltName=DNS:glitchtip.example.com");
}

#[test]
fn nginx_docker_conf_proxies_to_host_port() {
    let a = docker_answers();
    let steps = homelab_domain::generate::build_steps(&a, "pw");
    let conf = steps
        .iter()
        .find(|s| {
            s.args
                .iter()
                .any(|a| a.contains("/etc/nginx/sites-available/"))
        })
        .expect("vhost step")
        .stdin
        .as_deref()
        .unwrap();
    assert!(conf.contains("server_name glitchtip.example.com;"));
    assert!(conf.contains("return 301 https://$host$request_uri;"));
    assert!(conf.contains("listen 443 ssl;"));
    assert!(conf.contains("proxy_pass http://127.0.0.1:8091;"));
    assert!(conf.contains("proxy_set_header Host $host;"));
    assert!(conf.contains("proxy_set_header X-Real-IP $remote_addr;"));
    assert!(conf.contains("proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;"));
    assert!(conf.contains("proxy_set_header X-Forwarded-Proto $scheme;"));
    assert!(conf.contains("access_log /var/log/nginx/glitchtip.example.com.access.log;"));
    assert!(!conf.contains("root /var/www"));
    assert!(!conf.contains("try_files"));
    assert!(!conf.contains("fastcgi"));
    assert!(!conf.contains("deny all;"));
}

#[test]
fn docker_mode_skips_docroot_and_db_steps() {
    let steps = homelab_domain::generate::build_steps(&docker_answers(), "pw");
    assert!(!steps.iter().any(|s| s.program == "mkdir"));
    assert!(!steps.iter().any(|s| s.program == "chown"));
    assert!(
        !steps
            .iter()
            .any(|s| s.stdin.is_some() && s.description.contains("index.html"))
    );
    assert!(!steps.iter().any(|s| s.description.contains("SQL")));
    assert!(!steps.iter().any(|s| s.description.contains(".env")));
}

#[test]
fn mysql_step_uses_shared_password() {
    let steps = homelab_domain::generate::build_steps(&answers(), "S3cret!pw");
    let sql = steps
        .iter()
        .find(|s| s.args.iter().any(|a| a.ends_with("mysql-example.com.sql")))
        .expect("mysql step")
        .stdin
        .as_deref()
        .unwrap();
    assert!(sql.contains("CREATE DATABASE example_com;"));
    assert!(sql.contains("IDENTIFIED BY 'S3cret!pw'"));
}

#[test]
fn env_snippet_matches_db_choice() {
    let a = answers();
    let env = homelab_domain::generate::env_snippet(&a, "pw").unwrap();
    assert!(env.contains("DB_CONNECTION=\"mysql\""));
    assert!(env.contains("DB_PORT=\"3306\""));

    let mut pg = a;
    pg.db_mysql = false;
    pg.db_pgsql = true;
    let env = homelab_domain::generate::env_snippet(&pg, "pw").unwrap();
    assert!(env.contains("DB_CONNECTION=\"pgsql\""));
    assert!(env.contains("DB_PORT=\"5432\""));
}

#[test]
fn env_snippet_none_without_db() {
    let mut a = answers();
    a.db_mysql = false;
    assert!(homelab_domain::generate::env_snippet(&a, "pw").is_none());
}

#[test]
fn password_shape_matches_php_generator() {
    for _ in 0..100 {
        let pw = homelab_domain::password::random_password();
        assert_eq!(pw.len(), 16);
        assert!(pw.chars().next().unwrap().is_ascii_alphabetic());
        assert!(pw.chars().filter(|c| c.is_ascii_digit()).count() >= 2);
        assert!(pw.chars().filter(|c| !c.is_ascii_alphanumeric()).count() >= 2);
    }
}

#[test]
fn no_fluentbit_steps_are_generated() {
    let steps = homelab_domain::generate::build_steps(&answers(), "pw");
    assert!(!steps.iter().any(|s| {
        s.args
            .iter()
            .any(|arg| arg == "/etc/fluent-bit/fluent-bit.conf")
    }));
    assert!(
        !steps
            .iter()
            .any(|s| s.description.contains("Restart Fluent Bit"))
    );
}
