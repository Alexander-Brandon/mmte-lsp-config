//! The usual setup of language servers, as nvim-lspconfig has it for Neovim: for each
//! language, how its servers are started and which files mark a project ([`SERVERS`]).
//! mmte uses the first of a language's servers that is installed, unless languages.toml
//! names one.
//!
//! `:LspInstall` runs the tool each server is published for, such as npm ([`Install`]).
//! What npm, Go and pip install goes in a folder of mmte's own, found without being on PATH.

use std::path::{Path, PathBuf};

use mmte::api::{Command, Host, LanguageServer, Plugin, PluginSpec, Program, Servers, toml};

pub static PLUGIN: PluginSpec = PluginSpec {
    name: "mmte-lsp-config",
    about: "Sets up the usual language server for each language",
    actions: &["mmte-lsp-config.install"],
    commands: &["LspInstall"],
    new,
    servers: Some(servers),
    ..PluginSpec::NONE
};

/// How a server is installed.
#[derive(Debug, Clone, Copy)]
enum Install {
    /// npm packages, into a folder of their own in ours, named after the first.
    Npm(Names),
    /// A Go package, into our folder.
    Go(&'static str),
    /// A component of the Rust toolchain in use.
    Rustup(&'static str),
    /// A Python package that is a program, into a folder of its own in ours.
    Pip(&'static str),
    /// A Homebrew formula, and where to download the server without Homebrew.
    Brew(&'static str, &'static str),
    /// Not by us: where it comes from, to follow its command.
    Comes(&'static str),
    /// Not by us, yet.
    ByHand,
}
use Install::*;

/// A server and the languages it is for, by mmte's names.
struct Known {
    languages: &'static [&'static str],
    /// What `:LspInstall` calls it.
    name: &'static str,
    install: Install,
    command: &'static str,
    args: &'static [&'static str],
    roots: &'static [&'static str],
    /// Settings it needs to be useful, as JSON.
    config: Option<&'static str>,
}

type Names = &'static [&'static str];

const fn known(
    languages: Names,
    name: &'static str,
    install: Install,
    command: &'static str,
    args: Names,
    roots: Names,
) -> Known {
    Known {
        languages,
        name,
        install,
        command,
        args,
        roots,
        config: None,
    }
}

impl Known {
    const fn config(self, json: &'static str) -> Known {
        Known {
            config: Some(json),
            ..self
        }
    }

    /// How to get it.
    fn hint(&self) -> String {
        match self.install {
            Comes(from) => format!("{} {from}", self.command),
            ByHand => format!("install {} yourself, and have it on PATH", self.command),
            _ => format!(":LspInstall installs {}", self.name),
        }
    }

    /// What to do when its installer isn't there.
    fn without_installer(&self) -> String {
        let name = self.name;
        let get = |tool: &str, url: &str| format!("{name} needs {tool}: get it from {url}, then try again");
        match self.install {
            Npm(_) => get("Node.js", "https://nodejs.org/en/download"),
            Go(_) => get("Go", "https://go.dev/dl/"),
            Pip(_) => get("Python 3", "https://www.python.org/downloads/"),
            Rustup(_) => {
                format!("without rustup, get {name} as in https://rust-analyzer.github.io/book/installation.html")
            }
            Brew(_, url) => format!("without Homebrew, get {name} from {url} and have it on PATH"),
            Comes(_) | ByHand => self.hint(),
        }
    }

    /// Where its program is put, with `folder` as ours, if that isn't up to its tool.
    fn bin(&self, folder: &Path) -> Option<PathBuf> {
        match self.install {
            // Apart, as npm won't have pyright and basedpyright in one: both have a `pyright`.
            Npm(packages) => Some(folder.join("npm").join(packages[0]).join("bin")),
            Pip(package) => Some(folder.join("pip").join(package).join("bin")),
            Go(_) => Some(folder.join("bin")),
            _ => None,
        }
    }

    /// What installs it, with `folder` as ours. `None` when we don't.
    fn installer(&self, folder: &Path) -> Option<Program> {
        // Not the project's folder: its settings have no say in what is installed.
        let mut dir = folder.to_path_buf();
        let mut env = Vec::new();
        let bin = self.bin(folder).unwrap_or_default();
        // npm and pip add the `bin`.
        let prefix = bin.parent().unwrap_or(folder).display().to_string();
        let args: Vec<&str> = match self.install {
            // None of these packages needs its scripts, so they don't get to run.
            Npm(packages) => [
                "npm",
                "install",
                "--global",
                "--ignore-scripts",
                "--no-fund",
                "--no-audit",
            ]
            .into_iter()
            .chain(["--prefix", prefix.as_str()])
            .chain(packages.iter().copied())
            .collect(),
            Go(package) => {
                env.push(("GOBIN".into(), Some(bin.display().to_string())));
                vec!["go", "install", package]
            }
            Rustup(component) => {
                // But a project may choose its toolchain, and each has its own components.
                dir = std::env::current_dir().unwrap_or(dir);
                vec!["rustup", "component", "add", component]
            }
            // Into a folder, pip leaves Python's own packages alone, so systems that guard
            // those allow it. Only what is built already, as building runs the package's code.
            Pip(package) => ["python3", "-m", "pip", "install", "--upgrade", "--only-binary", ":all:"]
                .into_iter()
                .chain(["--target", prefix.as_str(), package])
                .collect(),
            Brew(formula, _) => vec!["brew", "install", formula],
            Comes(_) | ByHand => return None,
        };
        Some(Program {
            name: format!("install {}", self.name),
            args: args.into_iter().map(String::from).collect(),
            dir,
            env,
        })
    }
}

const LANGUAGE: Install = Comes("comes with the language's own tools");
const CLANGD: Install = Comes("comes with Xcode's command line tools, or from your package manager");
const LUALS: Install = Brew(
    "lua-language-server",
    "https://github.com/LuaLS/lua-language-server/releases",
);
const EMMYLUA: Install = Brew(
    "emmylua_ls",
    "https://github.com/EmmyLuaLs/emmylua-analyzer-rust/releases",
);
/// For css, html and json. Zed's newer copy of it fails to start for css and json.
const VSCODE: Install = Npm(&["vscode-langservers-extracted"]);
/// The server runs TypeScript's tsserver, which TypeScript 7 no longer has. The one in 7
/// (`tsc --lsp`) only gives errors when asked for them, and mmte doesn't ask.
const TYPESCRIPT: Install = Npm(&["typescript-language-server", "typescript@6"]);

const STDIO: Names = &["--stdio"];
const SCRIPT: Names = &["javascript", "typescript", "tsx"];
const SCRIPT_ROOTS: Names = &["tsconfig.json", "jsconfig.json", "package.json"];
const LUA_ROOTS: Names = &[".luarc.json", ".luarc.jsonc", ".emmyrc.json"];
const PYTHON_ROOTS: Names = &[
    "pyrightconfig.json",
    "ty.toml",
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "requirements.txt",
    "Pipfile",
];
const JVM_ROOTS: Names = &[
    "settings.gradle",
    "settings.gradle.kts",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
];
/// These three ask for the settings of each language, and check nothing without them.
const JSON: &str = r#"{"provideFormatter":true,"json":{"validate":{"enable":true}}}"#;
const CSS: &str =
    r#"{"provideFormatter":true,"css":{"validate":true},"scss":{"validate":true},"less":{"validate":true}}"#;
const HTML: &str = r#"{"provideFormatter":true,"embeddedLanguages":{"css":true,"javascript":true},"html":{},"css":{"validate":true},"javascript":{}}"#;

/// For a language with several, the first is the one to recommend. Servers that need
/// more of an editor than a command and settings are left out.
#[rustfmt::skip]
static SERVERS: &[Known] = &[
    known(&["rust"], "rust-analyzer", Rustup("rust-analyzer"), "rust-analyzer", &[], &["Cargo.toml"]),
    known(&["lua"], "lua-language-server", LUALS, "lua-language-server", &[], LUA_ROOTS),
    known(&["lua"], "emmylua_ls", EMMYLUA, "emmylua_ls", &[], LUA_ROOTS),
    known(&["zig"], "zls", ByHand, "zls", &[], &["zls.json", "build.zig"]),
    known(&["toml"], "taplo", ByHand, "taplo", &["lsp", "stdio"], &[".taplo.toml", "taplo.toml"]),
    known(&["c", "cpp"], "clangd", CLANGD, "clangd", &[], &[".clangd", "compile_commands.json", "compile_flags.txt"]),
    known(&["python"], "pyright", Npm(&["pyright"]), "pyright-langserver", STDIO, PYTHON_ROOTS),
    known(&["python"], "basedpyright", Npm(&["basedpyright"]), "basedpyright-langserver", STDIO, PYTHON_ROOTS),
    known(&["python"], "ty", Pip("ty"), "ty", &["server"], PYTHON_ROOTS),
    known(SCRIPT, "typescript-language-server", TYPESCRIPT, "typescript-language-server", STDIO, SCRIPT_ROOTS),
    known(SCRIPT, "vtsls", Npm(&["@vtsls/language-server"]), "vtsls", STDIO, SCRIPT_ROOTS),
    known(&["json"], "json-lsp", VSCODE, "vscode-json-language-server", STDIO, &[]).config(JSON),
    known(&["css", "scss", "less"], "css-lsp", VSCODE, "vscode-css-language-server", STDIO, &["package.json"]).config(CSS),
    known(&["html"], "html-lsp", VSCODE, "vscode-html-language-server", STDIO, &["package.json"]).config(HTML),
    // This one reports on its use unless told not to, and so does intelephense.
    known(&["yaml"], "yaml-language-server", Npm(&["yaml-language-server"]), "yaml-language-server", STDIO, &[])
        .config(r#"{"redhat":{"telemetry":{"enabled":false}},"yaml":{"format":{"enable":true}}}"#),
    known(&["bash"], "bash-language-server", Npm(&["bash-language-server"]), "bash-language-server", &["start"], &[]),
    known(&["markdown"], "marksman", ByHand, "marksman", &["server"], &[".marksman.toml"]),
    known(&["go"], "gopls", Go("golang.org/x/tools/gopls@latest"), "gopls", &[], &["go.work", "go.mod"]),
    known(&["ruby"], "ruby-lsp", ByHand, "ruby-lsp", &[], &["Gemfile"]),
    known(&["ruby"], "solargraph", ByHand, "solargraph", &["stdio"], &["Gemfile"]),
    known(&["php"], "intelephense", Npm(&["intelephense"]), "intelephense", STDIO, &["composer.json"])
        .config(r#"{"intelephense":{"telemetry":{"enabled":false}}}"#),
    known(&["php"], "phpactor", ByHand, "phpactor", &["language-server"], &["composer.json", ".phpactor.json", ".phpactor.yml"]),
    known(&["java"], "jdtls", ByHand, "jdtls", &[], JVM_ROOTS),
    known(&["kotlin"], "kotlin-language-server", ByHand, "kotlin-language-server", &[], JVM_ROOTS),
    known(&["csharp"], "csharp-language-server", ByHand, "csharp-ls", &[], &[]),
    known(&["fsharp"], "fsautocomplete", ByHand, "fsautocomplete", &["--adaptive-lsp-server-enabled"], &[])
        .config(r#"{"AutomaticWorkspaceInit":true}"#),
    known(&["swift"], "sourcekit-lsp", LANGUAGE, "sourcekit-lsp", &[], &["Package.swift"]),
    known(&["dart"], "dart", LANGUAGE, "dart", &["language-server", "--protocol=lsp"], &["pubspec.yaml"]),
    known(&["gleam"], "gleam", LANGUAGE, "gleam", &["lsp"], &["gleam.toml"]),
    known(&["elixir"], "elixir-ls", ByHand, "elixir-ls", &[], &["mix.exs"]),
    known(&["elixir"], "expert", ByHand, "expert", STDIO, &["mix.exs"]),
    known(&["haskell"], "haskell-language-server", ByHand, "haskell-language-server-wrapper", &["--lsp"],
        &["hie.yaml", "stack.yaml", "cabal.project", "package.yaml"]),
    known(&["ocaml"], "ocaml-lsp", ByHand, "ocamllsp", &[], &["dune-project", "dune-workspace"]),
    known(&["elm"], "elm-language-server", Npm(&["@elm-tooling/elm-language-server"]), "elm-language-server", &[], &["elm.json"]),
    known(&["clojure"], "clojure-lsp", ByHand, "clojure-lsp", &[], &["project.clj", "deps.edn", "shadow-cljs.edn", "bb.edn"]),
    known(&["perl"], "perlnavigator", ByHand, "perlnavigator", &[], &[]),
    known(&["nim"], "nimlangserver", ByHand, "nimlangserver", &[], &[]),
    known(&["odin"], "ols", ByHand, "ols", &[], &["ols.json"]),
    known(&["svelte"], "svelte-language-server", Npm(&["svelte-language-server"]), "svelteserver", STDIO, &["package.json"]),
    known(&["prisma"], "prisma-language-server", Npm(&["@prisma/language-server"]), "prisma-language-server", STDIO, &["package.json"])
        // It crashes when told it has no settings.
        .config(r#"{"prisma":{}}"#),
    known(&["dockerfile"], "dockerfile-language-server", Npm(&["dockerfile-language-server-nodejs"]), "docker-langserver", STDIO, &[]),
    known(&["terraform"], "terraform-ls", ByHand, "terraform-ls", &["serve"], &[".terraform"]),
    known(&["nix"], "nil", ByHand, "nil", &[], &["flake.nix"]),
    known(&["cmake"], "neocmakelsp", ByHand, "neocmakelsp", &["stdio"], &["CMakePresets.json"]),
    known(&["cmake"], "cmake-language-server", ByHand, "cmake-language-server", &[], &["CMakePresets.json"]),
    known(&["just"], "just-lsp", ByHand, "just-lsp", &[], &[]),
    known(&["fish"], "fish-lsp", Npm(&["fish-lsp"]), "fish-lsp", &["start"], &["config.fish"]),
    known(&["proto"], "buf", ByHand, "buf", &["lsp", "serve", "--log-format=text"], &["buf.yaml"]),
    known(&["proto"], "protols", ByHand, "protols", &[], &[]),
    known(&["latex", "bibtex"], "texlab", ByHand, "texlab", &[], &[".latexmkrc", "latexmkrc", ".texlabroot", "Tectonic.toml"]),
    known(&["typst"], "tinymist", ByHand, "tinymist", &[], &[]),
    known(&["glsl"], "glsl_analyzer", ByHand, "glsl_analyzer", &[], &[]),
    known(&["wgsl"], "wgsl-analyzer", ByHand, "wgsl-analyzer", &[], &[]),
];

/// The files of languages mmte has no grammar for. Their names are the ones servers use.
#[rustfmt::skip]
static FILES: &[(&str, Names)] = &[
    ("bibtex", &["*.bib"]),
    ("clojure", &["*.clj", "*.cljs", "*.cljc", "*.edn"]),
    ("cmake", &["*.cmake", "CMakeLists.txt"]),
    ("csharp", &["*.cs"]),
    ("dart", &["*.dart"]),
    ("dockerfile", &["*.dockerfile", "Dockerfile", "Containerfile"]),
    ("elixir", &["*.ex", "*.exs"]),
    ("elm", &["*.elm"]),
    ("fish", &["*.fish"]),
    ("fsharp", &["*.fs", "*.fsi", "*.fsx"]),
    ("gleam", &["*.gleam"]),
    ("glsl", &["*.glsl", "*.vert", "*.frag", "*.geom", "*.comp", "*.tesc", "*.tese"]),
    ("haskell", &["*.hs"]),
    ("java", &["*.java"]),
    ("just", &["*.just", "justfile", "Justfile", ".justfile"]),
    ("kotlin", &["*.kt", "*.kts"]),
    ("latex", &["*.tex"]),
    ("less", &["*.less"]),
    ("nim", &["*.nim", "*.nims"]),
    ("nix", &["*.nix"]),
    ("ocaml", &["*.ml"]),
    ("odin", &["*.odin"]),
    ("perl", &["*.pl", "*.pm"]),
    ("php", &["*.php"]),
    ("prisma", &["*.prisma"]),
    ("proto", &["*.proto"]),
    ("ruby", &["*.rb", "*.rake", "*.gemspec", "Gemfile", "Rakefile"]),
    ("scss", &["*.scss"]),
    ("svelte", &["*.svelte"]),
    ("swift", &["*.swift"]),
    ("terraform", &["*.tf"]),
    ("typst", &["*.typ"]),
    ("wgsl", &["*.wgsl"]),
];

struct Settings {
    /// Languages to leave alone.
    skip: Vec<String>,
}

fn settings(cfg: &toml::Table) -> Result<Settings, String> {
    let mut s = Settings { skip: Vec::new() };
    for (key, v) in cfg {
        match key.as_str() {
            "skip" => {
                s.skip = v
                    .as_array()
                    .and_then(|a| a.iter().map(|x| x.as_str().map(str::to_string)).collect())
                    .ok_or("skip must be a list of languages")?;
                if let Some(l) = s.skip.iter().find(|l| recommended(l).is_none()) {
                    return Err(format!("skip: no server is known for {l:?}"));
                }
            }
            _ => return Err(format!("unknown key {key:?}")),
        }
    }
    Ok(s)
}

/// Where npm, Go and pip put servers: `mmte/lsp` in the user's data folder.
/// Those from when mmte was called bvm stay in use where they are.
fn our_folder() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let data = var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?;
    let (new, old) = (data.join("mmte/lsp"), data.join("bvm/lsp"));
    Some(if !new.exists() && old.is_dir() { old } else { new })
}

/// Where to look in our folder.
fn folders(ours: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for bin in SERVERS.iter().filter_map(|s| s.bin(ours)) {
        if !all.contains(&bin) {
            all.push(bin);
        }
    }
    all
}

fn recommended(language: &str) -> Option<&'static Known> {
    SERVERS.iter().find(|s| s.languages.contains(&language))
}

fn servers(cfg: &toml::Table) -> Result<Servers, String> {
    let s = settings(cfg)?;
    let mut list = Vec::new();
    for k in SERVERS {
        for language in k.languages.iter().filter(|l| !s.skip.iter().any(|skip| skip == *l)) {
            list.push(LanguageServer {
                language,
                command: k.command,
                args: k.args,
                roots: k.roots,
                config: k.config,
                files: FILES.iter().find(|(l, _)| l == language).map_or(&[], |(_, f)| f),
                hint: k.hint(),
            });
        }
    }
    Ok(Servers {
        folders: our_folder().map_or(Vec::new(), |f| folders(&f)),
        list,
    })
}

fn new(cfg: &toml::Table) -> Result<Box<dyn Plugin>, String> {
    settings(cfg)?;
    Ok(Box::new(Lspconfig { folder: our_folder() }))
}

struct Lspconfig {
    folder: Option<PathBuf>,
}

impl Lspconfig {
    /// Installs the server of that name, or without one the usual server for the file.
    fn install(&self, name: &str, h: &mut dyn Host) -> Result<(), String> {
        let server = if name.is_empty() {
            let language = h
                .language()
                .ok_or("no language is known for this file: name a server")?;
            recommended(language).ok_or(format!("no server is known for {language}"))?
        } else {
            SERVERS
                .iter()
                .find(|s| s.name == name)
                .ok_or(format!("no server is named {name:?}"))?
        };
        let folder = self
            .folder
            .as_deref()
            .ok_or("HOME isn't set, so there is nowhere to install to")?;
        let program = server.installer(folder).ok_or_else(|| server.hint())?;
        std::fs::create_dir_all(folder).map_err(|e| format!("can't make {}: {e}", folder.display()))?;
        h.terminal(program).map_err(|e| match e.contains("can't start") {
            true => format!("{e}. {}", server.without_installer()),
            false => e,
        })?;
        // Into the pane, for the tool's questions.
        h.ex("terminal");
        Ok(())
    }
}

impl Plugin for Lspconfig {
    fn action(&mut self, _: &str, h: &mut dyn Host) {
        if let Err(e) = self.install("", h) {
            h.error(&e);
        }
    }

    fn command(&mut self, cmd: &Command, h: &mut dyn Host) {
        if let Err(e) = self.install(cmd.args.trim(), h) {
            h.error(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmte::api::testing::FakeHost;

    /// Languages mmte knows itself, with their files (its runtime/grammars.toml).
    const GRAMMARS: Names = &[
        "rust",
        "lua",
        "zig",
        "toml",
        "c",
        "cpp",
        "python",
        "javascript",
        "typescript",
        "tsx",
        "json",
        "bash",
        "markdown",
        "html",
        "css",
        "go",
        "yaml",
    ];

    fn folder() -> PathBuf {
        std::env::temp_dir().join(format!("mmte-lsp-config-test-{}", std::process::id()))
    }

    fn run(line: &str, h: &mut FakeHost) {
        let (name, args) = line.split_once(' ').unwrap_or((line, ""));
        let cmd = Command {
            name,
            args,
            bang: false,
            lines: (0, 0),
        };
        Lspconfig { folder: Some(folder()) }.command(&cmd, h);
    }

    #[test]
    fn settings_are_checked() {
        let with = |t: &str| servers(&t.parse().unwrap());
        let s = with("skip = [\"python\"]").unwrap();
        assert!(s.folders.iter().all(|f| f.ends_with("bin")));
        assert!(s.list.iter().all(|s| s.language != "python"));
        assert!(s.list.iter().any(|s| s.language == "tsx"));
        for bad in ["mason = \"/m\"", "skip = \"rust\"", "skip = [\"cobol\"]", "other = 1"] {
            assert!(with(bad).is_err(), "{bad}");
            assert!(new(&bad.parse().unwrap()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_tables_agree() {
        let s = servers(&toml::Table::new()).unwrap().list;
        for (language, _) in FILES {
            assert!(recommended(language).is_some(), "no server for {language}");
        }
        for s in &s {
            let known = GRAMMARS.contains(&s.language);
            assert_eq!(s.files.is_empty(), known, "files of {}", s.language);
            // mmte passes it on as it is.
            assert!(
                s.config.is_none_or(|c| c.starts_with('{') && c.ends_with('}')),
                "{c:?}",
                c = s.config
            );
        }
    }

    #[test]
    fn names_are_for_one_server() {
        for (i, s) in SERVERS.iter().enumerate() {
            assert!(SERVERS[..i].iter().all(|o| o.name != s.name), "{} twice", s.name);
        }
    }

    #[test]
    fn installs_what_the_file_needs() {
        let mut h = FakeHost::new("");
        h.language = Some("typescript".into());
        run("LspInstall", &mut h);
        let p = &h.programs[0];
        assert_eq!(p.args[..3], ["npm", "install", "--global"]);
        assert!(
            p.args
                .ends_with(&["typescript-language-server".into(), "typescript@6".into()])
        );
        let prefix = p.args.iter().position(|a| a == "--prefix").unwrap();
        let prefix = Path::new(&p.args[prefix + 1]);
        assert_eq!(prefix, folder().join("npm/typescript-language-server"));
        assert!(folders(&folder()).contains(&prefix.join("bin")), "mmte looks there");
        assert_eq!(p.dir, folder(), "not the project");
        assert_eq!(h.ex, ["terminal"], "the pane has the keys");
        std::fs::remove_dir(folder()).ok();
    }

    #[test]
    fn each_tool_has_its_command() {
        let installer = |name: &str| {
            let s = SERVERS.iter().find(|s| s.name == name).unwrap();
            s.installer(Path::new("/ours")).unwrap()
        };
        let go = installer("gopls");
        assert_eq!(go.args, ["go", "install", "golang.org/x/tools/gopls@latest"]);
        assert_eq!(go.env, [("GOBIN".to_string(), Some("/ours/bin".to_string()))]);
        assert!(
            folders(Path::new("/ours")).contains(&"/ours/bin".into()),
            "mmte looks there"
        );
        let rust = installer("rust-analyzer");
        assert_eq!(rust.args, ["rustup", "component", "add", "rust-analyzer"]);
        assert_eq!(rust.dir, std::env::current_dir().unwrap(), "the project's toolchain");
        assert_eq!(
            installer("lua-language-server").args,
            ["brew", "install", "lua-language-server"]
        );
        let ty = installer("ty");
        assert_eq!(ty.args[..4], ["python3", "-m", "pip", "install"]);
        assert!(
            ty.args
                .ends_with(&["--target".into(), "/ours/pip/ty".into(), "ty".into()])
        );
        assert!(
            folders(Path::new("/ours")).contains(&"/ours/pip/ty/bin".into()),
            "mmte looks there"
        );
    }

    #[test]
    fn says_what_to_do_without_the_installer() {
        for s in SERVERS.iter().filter(|s| s.installer(Path::new("/ours")).is_some()) {
            let text = s.without_installer();
            assert!(text.contains(s.name) && text.contains("https://"), "{text}");
        }
    }

    #[test]
    fn says_why_it_installs_nothing() {
        let mut h = FakeHost::new("");
        for line in [
            "LspInstall",
            "LspInstall left-pad",
            "LspInstall --force",
            "LspInstall zls",
        ] {
            run(line, &mut h);
        }
        h.language = Some("swift".into());
        run("LspInstall", &mut h);
        assert!(h.programs.is_empty());
        assert_eq!(h.errors.len(), 5);
        assert_eq!(h.errors[3], "install zls yourself, and have it on PATH");
        assert_eq!(h.errors[4], "sourcekit-lsp comes with the language's own tools");
    }
}
