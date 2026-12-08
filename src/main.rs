use anyhow::{Result, bail};
use homelab_domain::config::{self, Answers, Server};
use homelab_domain::ui;
use homelab_domain::{execute, generate, password};
use inquire::{Confirm, Select, Text};
use owo_colors::OwoColorize;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let execute_now = args.iter().any(|a| a == "-y" || a == "--yes");
    let positional: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with('-'))
        .cloned()
        .collect();
    let opts: Vec<String> = args
        .iter()
        .filter(|a| a.starts_with("--") && !["--yes", "--root"].contains(&a.as_str()))
        .cloned()
        .collect();
    let root_opt = flag_value(&args, "--root").map(|v| expand_tilde(&v));

    println!("{}", ui::banner());
    println!(
        "  {} web server domain setup\n",
        "domain provisioning, interactive".dimmed()
    );

    let answers = match positional.as_slice() {
        [] => prompt(root_opt)?,
        [domain] => from_args(domain, None, root_opt, &opts)?,
        [domain, user, ..] => from_args(domain, Some(user), root_opt, &opts)?,
    };

    let db_password = if answers.db_mysql || answers.db_pgsql {
        password::random_password()
    } else {
        String::new()
    };
    let steps = generate::build_steps(&answers, &db_password);

    print_summary(&answers);
    if !execute_now {
        println!("{}", ui::section("The following will be executed"));
        for (i, step) in steps.iter().enumerate() {
            println!(
                "\n{}",
                ui::step(i + 1, steps.len(), step.icon, &step.description)
            );
            println!("  {}", ui::command(&execute::describe_step(step)));
        }
        if let Some(env) = generate::env_snippet(&answers, &db_password) {
            println!("\n{} {}", ui::ICON_DB, ".env (copy into your app)".bold());
            println!("{}", env.dimmed());
        }
        print_followups(&answers);
        // Rebuild the non-interactive equivalent of this run so the user can apply it with one command.
        let mut rerun = if answers.subdomain.is_empty() {
            format!("homelab-domain {}", answers.domain)
        } else {
            format!("homelab-domain {}.{}", answers.subdomain, answers.domain)
        };
        rerun.push_str(&format!(" {}", answers.server_user));
        rerun.push_str(&format!(" --root {}", answers.web_root));
        if !answers.public {
            rerun.push_str(" --no-public");
        }
        if !answers.nginx_https {
            rerun.push_str(" --no-https");
        }
        if !answers.nginx_php {
            rerun.push_str(" --no-php");
        }
        if !answers.nginx_logs {
            rerun.push_str(" --no-logs");
        }
        if !answers.nginx_deny {
            rerun.push_str(" --no-deny");
        }
        if !answers.db_mysql {
            rerun.push_str(" --no-mysql");
        }
        if answers.db_pgsql {
            rerun.push_str(" --pgsql");
        }
        rerun.push_str(" -y");
        println!(
            "\n{} {}",
            ui::info("Dry run — nothing executed. Apply it with:"),
            rerun.bright_blue().bold()
        );
        return Ok(());
    }

    let failures = execute::run_steps(&steps, true);

    if failures.is_empty() {
        println!(
            "\n{} Setup complete. Site root: {}",
            ui::ICON_CHECK,
            answers.root().yellow().bold()
        );
    } else {
        println!(
            "\n{} {} step(s) failed:",
            ui::ICON_CROSS,
            failures.len().to_string().red().bold()
        );
        for f in &failures {
            println!("\n  {} {}", ui::ICON_CROSS, f.description.red());
            println!("  {} {}", ui::ICON_WRENCH, f.command);
            if !f.output.is_empty() {
                println!("{}", f.output.dimmed());
            }
        }
        println!(
            "\n{} {}",
            ui::ICON_CHECK,
            "Remaining steps completed. Site root:".green(),
        );
        println!("  {}", answers.root().yellow().bold());
    }
    print_followups(&answers);
    Ok(())
}

/// Value after `--root <path>` or `--root=<path>`.
fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
        .or_else(|| {
            args.iter()
                .find_map(|a| a.strip_prefix(&format!("{flag}=")))
                .map(str::to_string)
        })
}

/// Expand a leading `~` to the home dir (default root lives there).
fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path
        .strip_prefix("~/")
        .filter(|_| std::env::var_os("HOME").is_some())
    {
        return format!("{}/{rest}", std::env::var("HOME").unwrap());
    }
    path.to_string()
}

/// Default web root: `~/personal`.
fn web_root_default() -> String {
    expand_tilde("~/personal")
}

/// Commands the user must run manually, e.g. importing the generated SQL.
fn print_followups(a: &Answers) {
    let fqn = a.fqn();
    let domain_folder = a.web_root.trim_end_matches('/').to_string();
    let mut cmds: Vec<(&str, String)> = Vec::new();
    if a.db_mysql {
        cmds.push((
            "Import MySQL SQL",
            format!("sudo mysql -u root -p < {domain_folder}/mysql-{fqn}.sql"),
        ));
    }
    if a.db_pgsql {
        cmds.push((
            "Import PostgreSQL SQL",
            format!("sudo psql -U postgres -f {domain_folder}/pgsql-{fqn}.sql"),
        ));
    }
    if !cmds.is_empty() {
        println!("\n{}", ui::section("Run these manually"));
        for (label, cmd) in cmds {
            println!("  {} {}", label, cmd.bright_blue());
        }
    }

    if a.nginx_https {
        let ca_file = format!("{}/homelab-root-ca.crt", a.web_root.trim_end_matches('/'));
        println!(
            "\n{}",
            ui::section("Trust the local CA (one-time per device)")
        );
        println!("  {} {}", "CA cert:".dimmed(), ca_file.bright_blue());
        println!(
            "  {} {}",
            "macOS:".dimmed(),
            "sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain homelab-root-ca.crt"
                .bright_blue()
        );
        println!(
            "  {} {}",
            "Firefox:".dimmed(),
            "Settings > Privacy & Security > Certificates > Manage Certificates > Authorities > Import"
                .bright_blue()
        );
        println!(
            "  {} {}",
            "Chrome/Brave:".dimmed(),
            "uses the system store; restart it after trusting. Install libnss3-tools before the run to auto-trust the NSS DB."
                .dimmed()
        );
    }
}

/// Non-interactive mode: `homelab-domain sub.domain.tld [username]`.
/// A 2+ label argument is `sub.domain.tld`; a single-label TLD-only value is
/// invalid. Everything else falls back to defaults (matching prompt defaults).
fn from_args(
    domain: &str,
    user: Option<&str>,
    web_root: Option<String>,
    opts: &[String],
) -> Result<Answers> {
    let domain = domain.trim().to_lowercase();
    if !matches!(
        config::validate_domain(&domain),
        inquire::validator::Validation::Valid
    ) {
        bail!("invalid domain: {domain} (expected sub.domain.tld or domain.tld)");
    }

    // `a.b.c` -> subdomain `a`, domain `b.c`; `a.b` -> bare domain (implicit www).
    let (subdomain, domain) = match domain.split_once('.') {
        Some((first, rest)) if rest.contains('.') => (first.to_string(), rest.to_string()),
        Some((_, _)) => (String::new(), domain),
        None => unreachable!("validated domain always has a dot"),
    };

    Ok(Answers {
        server_user: user.map(str::to_string).unwrap_or_else(whoami_default),
        domain,
        subdomain,
        web_root: web_root.unwrap_or_else(web_root_default),
        server: Server::Nginx,
        public: !opts.contains(&"--no-public".to_string()),
        nginx_https: !opts.contains(&"--no-https".to_string()),
        nginx_php: !opts.contains(&"--no-php".to_string()),
        nginx_logs: !opts.contains(&"--no-logs".to_string()),
        nginx_deny: !opts.contains(&"--no-deny".to_string()),
        docker: false,
        docker_host_port: 0,
        db_mysql: !opts.contains(&"--no-mysql".to_string()),
        db_pgsql: opts.contains(&"--pgsql".to_string()),
    })
}

fn print_summary(a: &Answers) {
    println!("{}", ui::section("Plan"));
    println!("{}", ui::label_value("Domain", &a.fqn()));
    println!(
        "{}",
        ui::label_value("Server", if a.docker { "nginx (docker)" } else { "nginx" })
    );
    let docroot = if a.docker {
        "— (docker proxy)".to_string()
    } else {
        a.root()
    };
    println!("{}", ui::label_value("Docroot", &docroot));
    println!(
        "{}",
        ui::label_value("SSL", if a.nginx_https { "local CA" } else { "none" })
    );
    let mut dbs: Vec<&str> = Vec::new();
    if a.db_mysql {
        dbs.push("MySQL");
    }
    if a.db_pgsql {
        dbs.push("PostgreSQL");
    }
    let dbs_joined = dbs.join(", ");
    println!(
        "{}",
        ui::label_value(
            "Databases",
            if dbs.is_empty() { "none" } else { &dbs_joined }
        )
    );
    if a.docker {
        println!(
            "{}",
            ui::label_value(
                "Backend",
                &format!("http://127.0.0.1:{}", a.docker_host_port)
            )
        );
    }
}

fn whoami_default() -> String {
    // Homelab default: containers run as the `docker` user on the server.
    "docker".into()
}

fn prompt(web_root: Option<String>) -> Result<Answers> {
    let server_user = Text::new("Server username (for file ownership)")
        .with_default(whoami_default().as_str())
        .prompt()?;

    let domain = Text::new("Domain")
        .with_placeholder("example.com")
        .with_validator(|v: &str| Ok(config::validate_domain(v.trim())))
        .prompt()?;
    let domain = domain.trim().to_lowercase();

    let subdomain = Text::new("Subdomain")
        .with_placeholder("www (optional)")
        .prompt()?;
    let subdomain = subdomain.trim().to_string();

    // Asked after the domain; the CLI `--root` flag skips the question.
    let web_root = match web_root {
        Some(root) => root,
        None => expand_tilde(
            Text::new("Web root (parent folder of site dirs)")
                .with_default("~/personal")
                .prompt()?
                .trim(),
        ),
    };

    let server = Select::new("Server", vec!["nginx", "nginx docker"])
        .with_starting_cursor(0)
        .prompt()?;
    let (server, docker) = match server {
        "nginx docker" => (Server::Nginx, true),
        _ => (Server::Nginx, false),
    };

    let mut public = false;
    if !docker {
        public = Confirm::new("Use public directory?")
            .with_default(true)
            .prompt()?;
    }

    let (mut nginx_https, mut nginx_php, nginx_logs, nginx_deny) = (false, false, true, true);
    let mut docker_host_port = 0;
    if docker {
        nginx_https = true;
        let port = Text::new("Host port (container published on 127.0.0.1)")
            .with_placeholder("8091")
            .with_validator(|v: &str| Ok(config::validate_port(v.trim())))
            .prompt()?;
        docker_host_port = port.trim().parse().unwrap_or(0);
    } else if server == Server::Nginx {
        nginx_https = Confirm::new("HTTPS (SSL + redirect)?")
            .with_default(true)
            .prompt()?;
        nginx_php = Confirm::new("PHP (PHP-FPM)?").with_default(true).prompt()?;
    }

    let (mut db_mysql, mut db_pgsql) = (false, false);
    if !docker {
        db_mysql = Confirm::new("MySQL database?")
            .with_default(true)
            .prompt()?;
        db_pgsql = Confirm::new("PostgreSQL database?")
            .with_default(false)
            .prompt()?;
    }

    Ok(Answers {
        server_user,
        domain,
        subdomain,
        web_root,
        server,
        public,
        nginx_https,
        nginx_php,
        nginx_logs,
        nginx_deny,
        docker,
        docker_host_port,
        db_mysql,
        db_pgsql,
    })
}
