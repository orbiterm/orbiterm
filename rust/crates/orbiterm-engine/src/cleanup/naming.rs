//! What a group of processes is called.
use super::*;

#[derive(Clone, Default)]
pub(super) struct Described {
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) watching: bool,
    pub(super) compose: bool,
}

pub(super) static JEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[/ ])jest([ .]|$)").unwrap());

// node running a package manager is only a wrapper: the program is what it runs.
pub(super) static NODE_WRAPPERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(npm-cli|npx-cli|pnpm|pnpx|yarn|yarnpkg|corepack|bun)(\.c?js|\.mjs)?$").unwrap());

pub(super) const WRAPPERS: [&str; 14] = ["zsh", "bash", "fish", "sh", "env", "npm", "npx", "pnpm", "yarn", "bun", "login", "caffeinate", "cmd", "conhost"];

pub(super) const NODE_VALUED: [&str; 10] = ["--eval", "--print", "--require", "--import", "--loader", "--experimental-loader", "--env-file", "--conditions", "-C", "--title"];

/// One process of a tree as describe reads it.
pub(super) struct ProcText {
    pub(super) args: Vec<String>,
    pub(super) name: String,
    pub(super) path: String,
}

pub(super) fn describe_procs(procs: &[ProcText]) -> Described {
    let lines: Vec<String> = procs.iter().map(|p| format!("{} {}", p.args.join(" "), p.path).replace('\\', "/").to_lowercase()).collect();
    let tokens: Vec<Vec<String>> = procs.iter().map(|p| p.args.iter().map(|a| a.replace('\\', "/").to_lowercase()).collect()).collect();
    let titles: Vec<String> = procs.iter().map(|p| p.name.to_lowercase()).collect();
    let any = |f: &dyn Fn(&str) -> bool| lines.iter().any(|l| f(l));
    let count = |s: &str| lines.iter().filter(|l| l.contains(s)).count();
    let has_token = |i: usize, set: &[&str]| tokens[i].iter().any(|t| set.contains(&t.as_str()));
    let mut d = Described { kind: "gear".into(), ..Default::default() };

    let server = |name: &str, d: &mut Described| {
        d.name = name.to_owned();
        d.kind = "server".into();
    };
    if titles.iter().any(|n| n.starts_with("next-server"))
        || any(&|l| l.contains("next-server (v"))
        || lines.iter().enumerate().any(|(i, l)| l.contains("next/dist/bin/next") && has_token(i, &["dev"]))
        || any(&|l| l.contains("next-render-worker"))
    {
        server(&tp("cleanupNative.name.devServer", &[("name", "Next.js")]), &mut d);
        return d;
    }
    if any(&|l| l.contains("vitest")) {
        let workers = count("vitest/dist/workers/forks.js");
        d.name = "Vitest".into();
        if workers > 1 {
            d.name = tp("cleanupNative.name.workers", &[("name", &d.name), ("count", &workers.to_string())]);
        }
        let running = lines.iter().enumerate().any(|(i, l)| l.contains("vitest") && has_token(i, &["run", "--run"]));
        if !running {
            d.name = tp("cleanupNative.name.watching", &[("name", &d.name)]);
            d.watching = true;
        }
        d.kind = "test".into();
        return d;
    }
    if any(&|l| l.contains("jest-worker/build/workers/processchild.js") || JEST.is_match(l)) {
        let workers = count("jest-worker/build/workers/processchild.js");
        d.name = "Jest".into();
        if workers > 1 {
            d.name = tp("cleanupNative.name.workers", &[("name", &d.name), ("count", &workers.to_string())]);
        }
        if (0..lines.len()).any(|i| has_token(i, &["--watch", "--watchall"])) {
            d.name = tp("cleanupNative.name.watching", &[("name", &d.name)]);
            d.watching = true;
        }
        d.kind = "test".into();
        return d;
    }
    let token_base = |t: &str| {
        let b = base_of(t);
        ["exe", "cmd", "bat", "ps1"].iter().find_map(|e| b.strip_suffix(&format!(".{e}")).map(str::to_owned)).unwrap_or(b)
    };
    if (0..procs.len()).any(|i| tokens[i].iter().any(|t| token_base(t) == "vite") || lines[i].contains("/vite/bin/vite.js")) {
        server(&tp("cleanupNative.name.devServer", &[("name", "Vite")]), &mut d);
        return d;
    }
    if any(&|l| l.contains("webpack serve") || l.contains("webpack-dev-server")) || lines.iter().enumerate().any(|(i, l)| l.contains("webpack") && has_token(i, &["serve"])) {
        server(&tp("cleanupNative.name.devServer", &[("name", "webpack")]), &mut d);
        return d;
    }
    if any(&|l| l.contains("storybook")) {
        server("Storybook", &mut d);
        return d;
    }
    if any(&|l| l.contains("chrome-headless-shell") || l.contains("google chrome for testing") || l.contains("ms-playwright/")) {
        d.name = "Headless Chrome (Playwright)".into();
        d.kind = "browser".into();
        return d;
    }
    if any(&|l| l.contains(".cache/puppeteer/")) {
        d.name = "Headless Chrome (Puppeteer)".into();
        d.kind = "browser".into();
        return d;
    }
    if lines.iter().enumerate().any(|(i, l)| l.contains("tsc") && has_token(i, &["--watch", "-w"]) && tokens[i].iter().any(|t| token_base(t) == "tsc")) {
        d.name = "tsc --watch".into();
        return d;
    }
    if lines.iter().any(|l| l.contains("docker") && (l.contains("compose up") || l.contains("docker-compose up"))) {
        d.name = "docker compose".into();
        d.compose = true;
        return d;
    }
    const SERVERS: [(&str, &str); 5] = [("uvicorn", "Uvicorn"), ("flask run", "Flask"), ("manage.py runserver", "Django"), ("rails s", "Rails"), ("php artisan serve", "Laravel")];
    for (needle, label) in SERVERS {
        if any(&|l| l.contains(needle)) {
            server(&tp("cleanupNative.name.server", &[("name", label)]), &mut d);
            return d;
        }
    }
    // Otherwise the first process that isn't only a wrapper: a node script by its file name, else the program.
    for p in procs {
        let name = p.name.strip_suffix(".exe").unwrap_or(&p.name);
        if name.is_empty() || WRAPPERS.contains(&name.to_lowercase().as_str()) || ["pwsh", "powershell"].contains(&name.to_lowercase().as_str()) {
            continue;
        }
        if name == "node" {
            // The script's file name: never inline code (-e, -p) or a preloaded module's name, which can hold a token.
            let mut skip = false;
            let mut script: Option<&String> = None;
            for a in p.args.iter().skip(1) {
                if skip {
                    skip = false;
                    continue;
                }
                // -e, -p, -pe, -r (a cluster ending in one of them) and the long flags that take a value.
                if NODE_VALUED.contains(&a.as_str()) || (a.starts_with('-') && !a.starts_with("--") && a.chars().count() > 1 && a.ends_with(['e', 'p', 'r'])) {
                    skip = true;
                    continue;
                }
                if a.starts_with('-') {
                    continue;
                }
                script = Some(a);
                break;
            }
            if script.is_some_and(|s| NODE_WRAPPERS.is_match(&base_of(s))) {
                continue;
            }
            d.name = script.map_or_else(|| "node".into(), |s| base_of(s));
        } else {
            d.name = p.name.clone();
        }
        return d;
    }
    d.name = match procs.first() {
        Some(p) if !p.name.is_empty() => p.name.clone(),
        _ => t("cleanupNative.name.aProgram"),
    };
    d
}
