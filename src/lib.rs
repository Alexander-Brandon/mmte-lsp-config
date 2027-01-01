//! The usual setup of language servers, as nvim-lspconfig has it for Neovim: for each
//! language, how its servers are started and which files mark a project ([`SERVERS`]).
//! mmte uses the first of a language's servers that is installed, unless languages.toml
//! names one.
//!
//! `:LspInstall` runs the tool each server is published for, such as npm ([`Install`]).
//! What npm, Go and pip install goes in a folder of mmte's own, found without being on PATH.

use std::path::{Path, PathBuf};

use mmte::api::{Command, Host, LanguageServer, ManagedServer, Plugin, PluginSpec, Program, toml};

pub static PLUGIN: PluginSpec = PluginSpec {
    name: "mmte-lsp-config",
    about: "Sets up the usual language server for each language",
    actions: &["mmte-lsp-config.install"],
    commands: &["LspInstall"],
    new,
    managed_servers: Some(servers),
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
    /// Not by us: where it comes from, to follow its command. For those that have to match
    /// the language's own version, too.
    Comes(&'static str),
    /// Not by us: where to download it.
    ByHand(&'static str),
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
            ByHand(url) => format!("get {} from {url} and have it on PATH", self.command),
            _ => match self.prerequisite() {
                Some((tool, _)) => format!(":LspInstall installs {} (it also needs {tool})", self.name),
                None => format!(":LspInstall installs {}", self.name),
            },
        }
    }

    /// Prerequisites that the installer does not provide.
    fn prerequisite(&self) -> Option<(&'static str, &'static str)> {
        match self.name {
            "fish-lsp" => Some(("fish", "https://fishshell.com/")),
            "elm-language-server" => Some(("elm", "https://guide.elm-lang.org/install/elm.html")),
            "bash-language-server" => Some(("shellcheck", "https://www.shellcheck.net/")),
            _ => None,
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
            Comes(_) | ByHand(_) => self.hint(),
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
    fn installer(&self, folder: &Path, active: Option<&Path>) -> Option<Program> {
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
                dir = active
                    .and_then(Path::parent)
                    .filter(|p| !p.as_os_str().is_empty())
                    .and_then(|p| p.ancestors().find(|a| a.is_dir()).map(Path::to_path_buf))
                    .or_else(|| std::env::current_dir().ok())
                    .unwrap_or(dir);
                vec!["rustup", "component", "add", component]
            }
            // Into a folder, pip leaves Python's own packages alone, so systems that guard
            // those allow it. Only what is built already, as building runs the package's code.
            Pip(package) => ["python3", "-m", "pip", "install", "--upgrade", "--only-binary", ":all:"]
                .into_iter()
                .chain(["--target", prefix.as_str(), package])
                .collect(),
            Brew(formula, _) => vec!["brew", "install", formula],
            Comes(_) | ByHand(_) => return None,
        };
        Some(Program {
            name: format!("install {}", self.name),
            args: args.into_iter().map(String::from).collect(),
            dir,
            env,
        })
    }
}

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn program_on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| executable(&dir.join(name))))
}

const LANGUAGE: Install = Comes("comes with the language's own tools");
const CLANGD: Install = Comes("comes with Xcode's command line tools, or from your package manager");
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
    known(&["lua"], "lua-language-server", Brew("lua-language-server", "https://github.com/LuaLS/lua-language-server/releases"), "lua-language-server", &[], LUA_ROOTS),
    known(&["lua"], "emmylua_ls", Brew("emmylua_ls", "https://github.com/EmmyLuaLs/emmylua-analyzer-rust/releases"), "emmylua_ls", &[], LUA_ROOTS),
    known(&["zig"], "zls", Comes("has to match your Zig: see https://zigtools.org/zls/install/"), "zls", &[], &["zls.json", "build.zig"]),
    known(&["toml"], "taplo", Brew("taplo", "https://taplo.tamasfe.dev"), "taplo", &["lsp", "stdio"], &[".taplo.toml", "taplo.toml"]),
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
    known(&["markdown"], "marksman", Brew("marksman", "https://github.com/artempyanykh/marksman/releases"), "marksman", &["server"], &[".marksman.toml"]),
    known(&["go"], "gopls", Go("golang.org/x/tools/gopls@latest"), "gopls", &[], &["go.work", "go.mod"]),
    known(&["ruby"], "ruby-lsp", Comes("comes from `gem install ruby-lsp`, with your project's Ruby"), "ruby-lsp", &[], &["Gemfile"]),
    known(&["ruby"], "solargraph", Comes("comes from `gem install solargraph`, with your project's Ruby"), "solargraph", &["stdio"], &["Gemfile"]),
    known(&["php"], "intelephense", Npm(&["intelephense"]), "intelephense", STDIO, &["composer.json"])
        .config(r#"{"intelephense":{"telemetry":{"enabled":false}}}"#),
    known(&["php"], "phpactor", ByHand("https://github.com/phpactor/phpactor"), "phpactor", &["language-server"], &["composer.json", ".phpactor.json", ".phpactor.yml"]),
    known(&["java"], "jdtls", Brew("jdtls", "https://github.com/eclipse-jdtls/eclipse.jdt.ls"), "jdtls", &[], JVM_ROOTS),
    // JetBrains' own, which the older one's authors point to.
    known(&["kotlin"], "kotlin-lsp", ByHand("https://github.com/Kotlin/kotlin-lsp"), "kotlin-lsp", STDIO, JVM_ROOTS),
    known(&["kotlin"], "kotlin-language-server", Brew("kotlin-language-server", "https://github.com/fwcd/kotlin-language-server/releases"), "kotlin-language-server", &[], JVM_ROOTS),
    known(&["csharp"], "csharp-language-server", Comes("comes from `dotnet tool install --global csharp-ls`"), "csharp-ls", &[], &[]),
    known(&["fsharp"], "fsautocomplete", Comes("comes from `dotnet tool install --global fsautocomplete`"), "fsautocomplete", &["--adaptive-lsp-server-enabled"], &[])
        .config(r#"{"AutomaticWorkspaceInit":true}"#),
    known(&["swift"], "sourcekit-lsp", LANGUAGE, "sourcekit-lsp", &[], &["Package.swift"]),
    known(&["dart"], "dart", LANGUAGE, "dart", &["language-server", "--protocol=lsp"], &["pubspec.yaml"]),
    known(&["gleam"], "gleam", LANGUAGE, "gleam", &["lsp"], &["gleam.toml"]),
    known(&["elixir"], "elixir-ls", ByHand("https://github.com/elixir-lsp/elixir-ls"), "elixir-ls", &[], &["mix.exs"]),
    known(&["elixir"], "expert", Brew("expert", "https://expert-lsp.org"), "expert", STDIO, &["mix.exs"]),
    known(&["haskell"], "haskell-language-server", Comes("has to match your GHC: `ghcup install hls`"), "haskell-language-server-wrapper", &["--lsp"],
        &["hie.yaml", "stack.yaml", "cabal.project", "package.yaml"]),
    known(&["ocaml"], "ocaml-lsp", Comes("comes from `opam install ocaml-lsp-server`"), "ocamllsp", &[], &["dune-project", "dune-workspace"]),
    known(&["elm"], "elm-language-server", Npm(&["@elm-tooling/elm-language-server"]), "elm-language-server", &[], &["elm.json"]),
    known(&["clojure"], "clojure-lsp", Brew("clojure-lsp", "https://clojure-lsp.io/installation/"), "clojure-lsp", &[], &["project.clj", "deps.edn", "shadow-cljs.edn", "bb.edn"]),
    known(&["perl"], "perlnavigator", Npm(&["perlnavigator-server"]), "perlnavigator", &[], &[]),
    known(&["nim"], "nimlangserver", Comes("comes from `nimble install nimlangserver`"), "nimlangserver", &[], &[]),
    known(&["odin"], "ols", Brew("ols", "https://github.com/DanielGavin/ols"), "ols", &[], &["ols.json"]),
    known(&["svelte"], "svelte-language-server", Npm(&["svelte-language-server"]), "svelteserver", STDIO, &["package.json"]),
    known(&["prisma"], "prisma-language-server", Npm(&["@prisma/language-server"]), "prisma-language-server", STDIO, &["package.json"])
        // It crashes when told it has no settings.
        .config(r#"{"prisma":{}}"#),
    known(&["dockerfile"], "dockerfile-language-server", Npm(&["dockerfile-language-server-nodejs"]), "docker-langserver", STDIO, &[]),
    known(&["terraform", "terraform-vars"], "terraform-ls", Brew("terraform-ls", "https://github.com/hashicorp/terraform-ls/releases"), "terraform-ls", &["serve"], &[".terraform"]),
    known(&["nix"], "nil", ByHand("https://github.com/oxalica/nil"), "nil", &[], &["flake.nix"]),
    known(&["cmake"], "neocmakelsp", Brew("neocmakelsp", "https://github.com/neocmakelsp/neocmakelsp/releases"), "neocmakelsp", &["stdio"], &["CMakePresets.json"]),
    known(&["cmake"], "cmake-language-server", Brew("cmake-language-server", "https://github.com/regen100/cmake-language-server"), "cmake-language-server", &[], &["CMakePresets.json"]),
    known(&["just"], "just-lsp", Brew("just-lsp", "https://github.com/terror/just-lsp/releases"), "just-lsp", &[], &[]),
    known(&["fish"], "fish-lsp", Npm(&["fish-lsp"]), "fish-lsp", &["start"], &["config.fish"]),
    known(&["proto"], "buf", Brew("buf", "https://buf.build/docs/cli/installation/"), "buf", &["lsp", "serve", "--log-format=text"], &["buf.yaml"]),
    known(&["proto"], "protols", Comes("comes from `cargo install protols`"), "protols", &[], &[]),
    known(&["latex", "bibtex"], "texlab", Brew("texlab", "https://github.com/latex-lsp/texlab/releases"), "texlab", &[], &[".latexmkrc", "latexmkrc", ".texlabroot", "Tectonic.toml"]),
    known(&["typst"], "tinymist", Brew("tinymist", "https://github.com/Myriad-Dreamin/tinymist/releases"), "tinymist", &[], &[]),
    known(&["glsl"], "glsl_analyzer", ByHand("https://github.com/nolanderc/glsl_analyzer"), "glsl_analyzer", &[], &[]),
    known(&["wgsl"], "wgsl-analyzer", Brew("wgsl-analyzer", "https://github.com/wgsl-analyzer/wgsl-analyzer/releases"), "wgsl-analyzer", &[], &[]),
];

/// The files of languages mmte has no grammar for. Their names are the ones servers use.
#[rustfmt::skip]
static FILES: &[(&str, Names)] = &[
    ("bibtex", &["*.bib"]),
    ("clojure", &["*.clj", "*.cljs", "*.cljc", "*.edn"]),
    ("cmake", &["*.cmake", "CMakeLists.txt"]),
    ("csharp", &["*.cs", "*.csx"]),
    ("dart", &["*.dart"]),
    ("dockerfile", &["*.dockerfile", "Dockerfile", "Containerfile", "Dockerfile.*", "Containerfile.*"]),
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
    ("latex", &["*.tex", "*.sty", "*.cls"]),
    ("less", &["*.less"]),
    ("nim", &["*.nim", "*.nims", "*.nimble"]),
    ("nix", &["*.nix"]),
    ("ocaml", &["*.ml", "*.mli"]),
    ("odin", &["*.odin"]),
    ("perl", &["*.pl", "*.pm"]),
    ("php", &["*.php", "*.phtml"]),
    ("prisma", &["*.prisma"]),
    ("proto", &["*.proto"]),
    ("ruby", &["*.rb", "*.rake", "*.gemspec", "*.ru", "Gemfile", "Rakefile", "Brewfile", "Podfile", "Vagrantfile"]),
    ("scss", &["*.scss"]),
    ("svelte", &["*.svelte"]),
    ("swift", &["*.swift"]),
    ("terraform", &["*.tf"]),
    ("terraform-vars", &["*.tfvars"]),
    ("typst", &["*.typ"]),
    ("wgsl", &["*.wgsl"]),
];

struct Settings {
    /// Languages to leave alone.
    skip: Vec<String>,
    prefer: std::collections::BTreeMap<String, String>,
}

fn settings(cfg: &toml::Table) -> Result<Settings, String> {
    let mut s = Settings {
        skip: Vec::new(),
        prefer: Default::default(),
    };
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
            "prefer" => {
                let table = v.as_table().ok_or("prefer must be a table of language = server")?;
                for (language, name) in table {
                    let name = name.as_str().ok_or("prefer values must be server names")?;
                    if !SERVERS
                        .iter()
                        .any(|k| k.name == name && k.languages.contains(&language.as_str()))
                    {
                        return Err(format!("prefer: {name:?} is not a server for {language:?}"));
                    }
                    s.prefer.insert(language.clone(), name.into());
                }
            }
            _ => return Err(format!("unknown key {key:?}")),
        }
    }
    Ok(s)
}

/// New packages are installed under mmte/lsp; existing BVM packages remain usable
/// and can be updated in place. Decide per executable, never from the existence
/// of either top-level directory.
#[derive(Clone)]
struct Folders {
    new: PathBuf,
    old: PathBuf,
}

impl Folders {
    fn at(data: &Path) -> Self {
        Self {
            new: data.join("mmte/lsp"),
            old: data.join("bvm/lsp"),
        }
    }

    fn for_server(&self, server: &Known) -> &Path {
        let installed = |folder: &Path| {
            server
                .bin(folder)
                .is_some_and(|bin| executable(&bin.join(server.command)))
        };
        if !installed(&self.new) && installed(&self.old) {
            &self.old
        } else {
            &self.new
        }
    }

    fn bin(&self, server: &Known) -> Option<PathBuf> {
        server.bin(self.for_server(server))
    }
}

fn our_folders() -> Option<Folders> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let data = var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?;
    Some(Folders::at(&data))
}

/// Match a literal catalog command, or a path to the selected managed executable.
/// An arbitrary custom path remains unmanaged: installing a same-named package
/// into our own folder cannot fix the user's explicit path.
fn configured_server(command: &str, folders: Option<&Folders>) -> Option<&'static Known> {
    SERVERS.iter().find(|s| {
        s.command == command
            || folders
                .and_then(|f| f.bin(s))
                .is_some_and(|bin| bin.join(s.command) == Path::new(command))
    })
}

impl Settings {
    fn skips(&self, language: &str) -> bool {
        // Its variables are a language of their own only for the server.
        let whole = if language == "terraform-vars" {
            "terraform"
        } else {
            language
        };
        self.skip.iter().any(|l| l == language || l == whole)
    }
}

/// The servers for `language`, the one to use first.
fn ranked(language: &str, settings: &Settings) -> Vec<&'static Known> {
    let mut all: Vec<_> = SERVERS.iter().filter(|s| s.languages.contains(&language)).collect();
    let preferred = settings.prefer.get(language);
    // Stable, so the others stay in the catalog's order.
    all.sort_by_key(|s| preferred.is_none_or(|name| name != s.name));
    all
}

fn recommended(language: &str) -> Option<&'static Known> {
    SERVERS.iter().find(|s| s.languages.contains(&language))
}

fn servers(cfg: &toml::Table) -> Result<Vec<ManagedServer>, String> {
    offers(cfg, our_folders().as_ref())
}

fn offers(cfg: &toml::Table, folders: Option<&Folders>) -> Result<Vec<ManagedServer>, String> {
    let s = settings(cfg)?;
    let mut list = Vec::new();
    for k in SERVERS {
        for language in k.languages {
            let server = LanguageServer {
                language,
                command: k.command,
                args: k.args,
                roots: k.roots,
                config: k.config,
                files: FILES.iter().find(|(l, _)| l == language).map_or(&[], |(_, f)| f),
                hint: k.hint(),
            };
            list.push((
                k.name,
                ManagedServer {
                    server,
                    bin: folders.and_then(|f| f.bin(k)),
                    health_args: match k.name {
                        "rust-analyzer" => Some(&["--version"]),
                        _ => None,
                    },
                    // languages.toml may still name one we installed.
                    named_only: s.skips(language),
                },
            ));
        }
    }
    // Stable sort: explicit preferences first; otherwise retain catalog order.
    list.sort_by_key(|(name, o)| {
        let preferred = s.prefer.get(o.server.language);
        preferred.is_none_or(|preferred| preferred != name)
    });
    Ok(list.into_iter().map(|(_, offer)| offer).collect())
}

fn new(cfg: &toml::Table) -> Result<Box<dyn Plugin>, String> {
    Ok(Box::new(Lspconfig {
        folders: our_folders(),
        settings: settings(cfg)?,
        pending: None,
    }))
}

struct Lspconfig {
    folders: Option<Folders>,
    settings: Settings,
    pending: Option<(u32, &'static Known)>,
}

impl Lspconfig {
    /// Installs the server of that name, or without one the usual server for the file.
    fn install(&mut self, name: &str, h: &mut dyn Host) -> Result<(), String> {
        let server = if name.is_empty() {
            if let Some(command) = h.configured_language_server() {
                configured_server(command, self.folders.as_ref())
                    .ok_or_else(|| format!("configured server {command:?} is not managed by this plugin; install it yourself or name a server explicitly"))?
            } else {
                let language = h
                    .language()
                    .ok_or("no language is known for this file: name a server")?;
                if self.settings.skips(language) {
                    return Err(format!(
                        "{language} is in this plugin's skip setting: name a server to install it anyway"
                    ));
                }
                *ranked(language, &self.settings)
                    .first()
                    .ok_or(format!("no server is known for {language}"))?
            }
        } else {
            SERVERS.iter().find(|s| s.name == name).ok_or_else(|| {
                let known = h.language().map(|l| (l, ranked(l, &self.settings)));
                match known.filter(|(_, servers)| !servers.is_empty()) {
                    Some((language, servers)) => {
                        let names: Vec<_> = servers.iter().map(|s| s.name).collect();
                        format!("no server is named {name:?}; for {language}: {}", names.join(", "))
                    }
                    None => format!("no server is named {name:?}"),
                }
            })?
        };
        let folder = self
            .folders
            .as_ref()
            .ok_or("HOME isn't set, so there is nowhere to install to")?
            .for_server(server);
        let program = server.installer(folder, h.path()).ok_or_else(|| server.hint())?;
        if let Some((_, other)) = self.pending {
            return Err(format!("{} is still being installed", other.name));
        }
        std::fs::create_dir_all(folder).map_err(|e| format!("can't make {}: {e}", folder.display()))?;
        let pid = h.terminal(program).map_err(|e| match e.contains("can't start") {
            true => format!("{e}. {}", server.without_installer()),
            false => e,
        })?;
        self.pending = Some((pid, server));
        // Into the pane, for the tool's questions.
        h.ex("terminal");
        Ok(())
    }

    /// Why `server`, just installed, isn't the one the current file gets.
    fn passed_over(&self, server: &Known, h: &dyn Host) -> Option<String> {
        let language = h.language().filter(|l| server.languages.contains(l))?;
        let folders = self.folders.as_ref();
        if let Some(command) = h.configured_language_server() {
            let same = configured_server(command, folders).is_some_and(|s| s.name == server.name);
            return (!same).then(|| format!("languages.toml has {command} for {language}"));
        }
        if self.settings.skips(language) {
            return Some(format!("{language} is in this plugin's skip setting"));
        }
        let installed = |s: &Known| {
            let ours = folders.and_then(|f| f.bin(s));
            ours.is_some_and(|bin| executable(&bin.join(s.command))) || program_on_path(s.command)
        };
        let first = ranked(language, &self.settings)
            .into_iter()
            .take_while(|s| s.name != server.name)
            .find(|s| installed(s))?;
        Some(format!(
            "{} still comes first for {language}: prefer.{language} = \"{}\" changes that",
            first.name, server.name
        ))
    }
}

impl Plugin for Lspconfig {
    fn program_finished(&mut self, pid: u32, status: i32, h: &mut dyn Host) {
        let server = match self.pending {
            Some((id, server)) if id == pid => server,
            Some(_) => return,
            // Our settings changed since it was started, and only installers are.
            None => {
                match status {
                    0 => h.refresh_lsp(),
                    _ => h.error(&format!("installation failed (status {status}); see terminal output")),
                }
                return;
            }
        };
        self.pending = None;
        if status == 0 {
            let next = self
                .passed_over(server, h)
                .unwrap_or_else(|| ":lsp shows server status".into());
            h.message(&format!("{} installer finished; {next}", server.name));
            h.refresh_lsp();
            if let Some((tool, url)) = server.prerequisite().filter(|(tool, _)| !program_on_path(tool)) {
                h.error(&format!(
                    "{} installed, but {tool} is missing on PATH; see {url}",
                    server.name
                ));
            }
        } else {
            h.error(&format!(
                "{} installation failed (status {status}); see terminal output",
                server.name
            ));
        }
    }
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
        Lspconfig {
            folders: Some(Folders {
                new: folder(),
                old: folder().join("legacy"),
            }),
            settings: settings(&toml::Table::new()).unwrap(),
            pending: None,
        }
        .command(&cmd, h);
    }

    #[test]
    fn settings_are_checked() {
        let with = |t: &str| servers(&t.parse().unwrap());
        let s = with("skip = [\"python\"]").unwrap();
        assert!(s.iter().filter_map(|s| s.bin.as_ref()).all(|f| f.ends_with("bin")));
        // Not offered, but languages.toml may name one.
        assert!(s.iter().all(|s| s.named_only == (s.server.language == "python")));
        assert!(s.iter().any(|s| s.server.language == "tsx"));
        for bad in ["mason = \"/m\"", "skip = \"rust\"", "skip = [\"cobol\"]", "other = 1"] {
            assert!(with(bad).is_err(), "{bad}");
            assert!(new(&bad.parse().unwrap()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_tables_agree() {
        let s = servers(&toml::Table::new())
            .unwrap()
            .into_iter()
            .map(|o| o.server)
            .collect::<Vec<_>>();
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
        assert_eq!(
            SERVERS
                .iter()
                .find(|k| k.name == "typescript-language-server")
                .unwrap()
                .bin(&folder()),
            Some(prefix.join("bin"))
        );
        assert_eq!(p.dir, folder(), "not the project");
        assert_eq!(h.ex, ["terminal"], "the pane has the keys");
        std::fs::remove_dir(folder()).ok();
    }

    #[test]
    fn each_tool_has_its_command() {
        let installer = |name: &str| {
            let s = SERVERS.iter().find(|s| s.name == name).unwrap();
            s.installer(Path::new("/ours"), None).unwrap()
        };
        let go = installer("gopls");
        assert_eq!(go.args, ["go", "install", "golang.org/x/tools/gopls@latest"]);
        assert_eq!(go.env, [("GOBIN".to_string(), Some("/ours/bin".to_string()))]);
        assert!(
            SERVERS
                .iter()
                .find(|k| k.name == "gopls")
                .unwrap()
                .bin(Path::new("/ours"))
                == Some("/ours/bin".into()),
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
            SERVERS.iter().find(|k| k.name == "ty").unwrap().bin(Path::new("/ours")) == Some("/ours/pip/ty/bin".into()),
            "mmte looks there"
        );
    }

    #[test]
    fn says_what_to_do_without_the_installer() {
        for s in SERVERS
            .iter()
            .filter(|s| s.installer(Path::new("/ours"), None).is_some())
        {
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
        assert!(h.errors[3].starts_with("zls has to match your Zig: see https://"));
        assert_eq!(h.errors[4], "sourcekit-lsp comes with the language's own tools");
    }

    #[test]
    fn a_wrong_name_lists_the_right_ones() {
        let mut h = FakeHost::new("");
        h.language = Some("python".into());
        run("LspInstall pyrihgt", &mut h);
        assert_eq!(
            h.errors,
            ["no server is named \"pyrihgt\"; for python: pyright, basedpyright, ty"]
        );
    }

    /// Nobody is left with only a name to search for.
    #[test]
    fn every_hint_says_what_to_do() {
        for s in SERVERS {
            let hint = s.hint();
            let way = [":LspInstall", "https://", "`", "comes with"];
            assert!(way.iter().any(|w| hint.contains(w)), "{hint}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn says_when_what_it_installed_is_not_used() {
        use std::os::unix::fs::PermissionsExt;
        let data = folder().join("passed-over");
        std::fs::remove_dir_all(&data).ok();
        let folders = Folders::at(&data);
        let pyright = SERVERS.iter().find(|s| s.name == "pyright").unwrap();
        let bin = pyright.bin(&folders.new).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(pyright.command), "").unwrap();
        std::fs::set_permissions(bin.join(pyright.command), std::fs::Permissions::from_mode(0o755)).unwrap();
        let said = |cfg: &str, configured: Option<&str>, name: &str| {
            let mut p = Lspconfig {
                folders: Some(folders.clone()),
                settings: settings(&cfg.parse().unwrap()).unwrap(),
                pending: None,
            };
            let mut h = FakeHost::new("");
            h.language = Some("python".into());
            h.configured_language_server = configured.map(String::from);
            p.install(name, &mut h).unwrap();
            p.program_finished(1, 0, &mut h);
            h.messages.pop().unwrap()
        };
        let text = said("", None, "ty");
        assert!(text.contains("pyright still comes first for python"), "{text}");
        assert!(text.contains("prefer.python = \"ty\""), "{text}");
        for (cfg, configured, name) in [
            ("", None, "pyright"),
            ("prefer.python = \"ty\"", None, "ty"),
            ("", Some("ty"), "ty"),
            ("", None, "gopls"),
        ] {
            let text = said(cfg, configured, name);
            assert!(text.contains(":lsp shows"), "{text}");
        }
        assert!(said("", Some("pylsp"), "ty").contains("languages.toml has pylsp"));
        assert!(said("skip = [\"python\"]", None, "ty").contains("skip"));
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_skipped_language_installs_only_by_name() {
        let mut p = new(&"skip = [\"python\"]".parse().unwrap()).unwrap();
        let mut h = FakeHost::new("");
        h.language = Some("python".into());
        p.action("mmte-lsp-config.install", &mut h);
        assert!(h.programs.is_empty() && h.errors[0].contains("skip"), "{:?}", h.errors);
    }

    /// A file of each language with a mistake in it, where its servers report one.
    #[rustfmt::skip]
    const SAMPLES: &[(&str, &str, &str, bool)] = &[
        ("python", "a.py", "x: int = \"s\"\n", true),
        ("typescript", "a.ts", "const x: number = \"s\";\n", true),
        ("json", "a.json", "{\"a\": }\n", true),
        ("css", "a.css", "a { colr: red; }\n", true),
        ("scss", "a.scss", "a { colr: red; }\n", true),
        ("html", "a.html", "<style>a { colr: red; }</style>\n", false),
        ("yaml", "a.yaml", "a: [1\nb: 2\n", true),
        ("bash", "a.sh", "#!/bin/bash\necho $1\n", false),
        ("php", "a.php", "<?php\nfoo(;\n", true),
        ("svelte", "a.svelte", "{#if x}\n", true),
        ("prisma", "schema.prisma", "model A {\n", true),
        ("dockerfile", "Dockerfile", "FRM x\n", true),
        ("perl", "a.pl", "my $x = ;\n", false),
        ("elm", "A.elm", "module A exposing (..)\n", false),
        ("fish", "a.fish", "if true\n", false),
        ("toml", "a.toml", "a = \n", true),
        ("lua", "a.lua", "local = 1\n", true),
        ("markdown", "a.md", "# A\n", false),
        ("rust", "a.rs", "fn main() {\n", false),
    ];

    /// Installs every server that goes into our folder, and has mmte run each of those and
    /// any on PATH with a file. It needs the network, npm and Python, so only when asked:
    /// `cargo test -- --ignored --nocapture`. `MMTE_LSP_LIVE` names a folder to keep them in.
    #[test]
    #[ignore = "downloads servers"]
    fn real_servers_answer() {
        let keep = std::env::var_os("MMTE_LSP_LIVE").map(PathBuf::from);
        let data = keep.clone().unwrap_or_else(|| folder().join("live"));
        // Those of one package together, so that it is installed once.
        let mut groups: Vec<Vec<&Known>> = Vec::new();
        for s in SERVERS {
            let bin = s.bin(&data);
            match groups.iter_mut().find(|g| bin.is_some() && g[0].bin(&data) == bin) {
                Some(group) => group.push(s),
                None => groups.push(vec![s]),
            }
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let (next, groups) = (&next, &groups);
        let results: Vec<(String, Result<(), String>)> = std::thread::scope(|scope| {
            let data = &data;
            // A few at a time.
            let workers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(move || {
                        let mut done = Vec::new();
                        while let Some(group) = groups.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                            for s in group {
                                for sample in SAMPLES.iter().filter(|(l, ..)| s.languages.contains(l)) {
                                    if let Some(r) = live(s, sample, data) {
                                        done.push((format!("{} ({})", s.name, sample.0), r));
                                    }
                                }
                            }
                        }
                        done
                    })
                })
                .collect();
            workers.into_iter().flat_map(|w| w.join().unwrap()).collect()
        });
        for (name, r) in &results {
            eprintln!("{name}: {r:?}");
        }
        if keep.is_none() {
            std::fs::remove_dir_all(&data).ok();
        }
        assert!(!results.is_empty() && results.iter().all(|(_, r)| r.is_ok()));
    }

    /// `None` when it is neither ours to install nor on PATH.
    fn live(s: &Known, sample: &(&str, &str, &str, bool), data: &Path) -> Option<Result<(), String>> {
        use mmte::{config::Config, document::Document, editor::Editor};
        use std::sync::{Arc, mpsc};
        use std::time::{Duration, Instant};
        let (language, file, text, reports) = sample;
        let folders = Folders::at(data);
        let bin = s.bin(&folders.new).filter(|_| !matches!(s.install, Go(_)));
        if let Some(bin) = bin.filter(|b| !executable(&b.join(s.command))) {
            std::fs::create_dir_all(&folders.new).unwrap();
            let p = s.installer(&folders.new, None)?;
            let out = std::process::Command::new(&p.args[0])
                .args(&p.args[1..])
                .current_dir(&p.dir)
                .output();
            match out {
                Ok(o) if o.status.success() && executable(&bin.join(s.command)) => {}
                Ok(o) => return Some(Err(format!("install: {}", String::from_utf8_lossy(&o.stderr)))),
                Err(e) => return Some(Err(format!("{}: {e}", p.args[0]))),
            }
        } else if s.bin(&folders.new).is_none() && !program_on_path(s.command) {
            return None;
        }
        // rustup puts a stand-in on PATH for a component that isn't there, and the server
        // for fish doesn't start without it.
        let stand_in = matches!(s.install, Rustup(_))
            && !std::process::Command::new(s.command)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success());
        if stand_in || *language == "fish" && !program_on_path("fish") {
            eprintln!("{} skipped: what it needs isn't installed", s.name);
            return None;
        }
        let project = data.join("projects").join(format!("{}-{language}", s.name));
        std::fs::create_dir_all(project.join(".git")).unwrap();
        let project = project.canonicalize().unwrap();
        std::fs::write(project.join(file), text).unwrap();
        let mut cfg = Config::load(&project);
        let prefer = format!("prefer.{language} = {:?}", s.name).parse().unwrap();
        cfg.languages.offer_managed(offers(&prefer, Some(&folders)).unwrap());
        let mut ed = Editor::new(Document::open(&project.join(file), None).unwrap());
        let (tx, rx) = mpsc::channel();
        ed.lsp.set_notify(Arc::new(move |m| drop(tx.send(m))));
        ed.lsp.log_dir = Some(project.join("logs"));
        ed.lsp.trust.grant(&project).unwrap();
        ed.apply_config(&cfg);
        let until = Instant::now() + Duration::from_secs(45);
        let ok = loop {
            ed.lsp_sync();
            let name = ed.lsp.running().next().map(|r| r.name.clone());
            if name.is_some_and(|n| n != s.command) {
                break false;
            }
            if ed.doc.lsp_encoding.is_some() && (!reports || !ed.doc.diagnostics.is_empty()) {
                break true;
            }
            if Instant::now() > until {
                break false;
            }
            if let Ok(m) = rx.recv_timeout(Duration::from_millis(50)) {
                ed.handle_lsp(m);
            }
        };
        let open = ed.doc.lsp_encoding.is_some();
        let said = ed.message.as_ref().map(|m| m.text.clone());
        ed.lsp.shutdown_all();
        Some(if ok {
            Ok(())
        } else {
            Err(format!("opened: {open}, no diagnostics or another server; {said:?}"))
        })
    }

    #[test]
    fn active_rust_project_sets_installer_cwd() {
        let project = folder().join("nested-project");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("rust-toolchain.toml"), "[toolchain]\nchannel = \"stable\"").unwrap();
        let mut h = FakeHost::new("");
        h.path = Some(project.join("src/lib.rs"));
        h.language = Some("rust".into());
        run("LspInstall", &mut h);
        assert_eq!(h.programs[0].dir, project.join("src"));
    }

    #[test]
    fn preferred_server_is_first_and_used_for_unnamed_install() {
        let cfg: toml::Table = "prefer.python = \"basedpyright\"".parse().unwrap();
        let offers = servers(&cfg).unwrap();
        let python: Vec<_> = offers.iter().filter(|o| o.server.language == "python").collect();
        assert_eq!(python[0].server.command, "basedpyright-langserver");
        assert_eq!(python[1].server.command, "pyright-langserver");
        if let Some(bin) = &python[0].bin {
            assert!(bin.ends_with("npm/basedpyright/bin"));
            assert!(python[1].bin.as_ref().unwrap().ends_with("npm/pyright/bin"));
        }
        assert!(servers(&"prefer.python = \"gopls\"".parse().unwrap()).is_err());
        let mut p = Lspconfig {
            folders: Some(Folders {
                new: folder(),
                old: folder().join("legacy"),
            }),
            settings: settings(&cfg).unwrap(),
            pending: None,
        };
        let mut h = FakeHost::new("");
        h.language = Some("python".into());
        p.install("", &mut h).unwrap();
        assert_eq!(h.programs[0].args.last().unwrap(), "basedpyright");
    }

    #[test]
    fn explicit_server_wins_over_preference_even_for_cross_language_override() {
        let mut p = Lspconfig {
            folders: Some(Folders::at(&folder().join("explicit"))),
            settings: settings(&"prefer.python = \"basedpyright\"".parse().unwrap()).unwrap(),
            pending: None,
        };
        let mut h = FakeHost::new("");
        h.language = Some("python".into());
        h.configured_language_server = Some("ty".into());
        p.install("", &mut h).unwrap();
        assert_eq!(h.programs[0].args[0], "python3");
        assert_eq!(h.programs[0].args.last().unwrap(), "ty");
        p.program_finished(1, 0, &mut h);

        h.language = Some("vue".into());
        p.install("", &mut h).unwrap();
        assert_eq!(h.programs[1].args.last().unwrap(), "ty");
        p.program_finished(2, 0, &mut h);

        h.configured_language_server = Some("/custom/bin/ty".into());
        assert!(p.install("", &mut h).unwrap_err().contains("not managed"));
        h.configured_language_server = Some("custom-ls".into());
        assert!(p.install("", &mut h).unwrap_err().contains("not managed"));
        assert_eq!(h.programs.len(), 2);

        // An expressly named installation retains precedence over the file's override.
        p.install("basedpyright", &mut h).unwrap();
        assert_eq!(h.programs[2].args.last().unwrap(), "basedpyright");
    }

    #[cfg(unix)]
    #[test]
    fn mixed_data_folders_find_and_update_each_server_independently() {
        use std::os::unix::fs::PermissionsExt;
        let data = folder().join("mixed");
        std::fs::remove_dir_all(&data).ok();
        let folders = Folders::at(&data);
        let pyright = SERVERS.iter().find(|s| s.name == "pyright").unwrap();
        let based = SERVERS.iter().find(|s| s.name == "basedpyright").unwrap();
        let ty = SERVERS.iter().find(|s| s.name == "ty").unwrap();
        let put = |server: &Known, root: &Path, mode: u32| {
            let bin = server.bin(root).unwrap();
            std::fs::create_dir_all(&bin).unwrap();
            let file = bin.join(server.command);
            std::fs::write(&file, "#!/bin/sh\nexit 0\n").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        put(based, &folders.old, 0o755);
        let before = folders.bin(based).unwrap();
        assert!(before.starts_with(&folders.old));
        put(pyright, &folders.new, 0o755);
        put(based, &folders.new, 0o644);
        assert_eq!(folders.bin(based).unwrap(), before);
        assert!(folders.bin(pyright).unwrap().starts_with(&folders.new));
        assert!(
            folders.bin(ty).unwrap().starts_with(&folders.new),
            "fresh packages go to MMTE"
        );

        let cfg = "prefer.python = \"basedpyright\"".parse().unwrap();
        let mut langs = mmte::languages::Languages::load(None).unwrap();
        langs.offer_managed(offers(&cfg, Some(&folders)).unwrap());
        let chosen = langs.get("python").unwrap().server_in(&[]).unwrap().0;
        assert_eq!(Path::new(&chosen.command), before.join(based.command));

        let mut p = Lspconfig {
            folders: Some(folders.clone()),
            settings: settings(&cfg).unwrap(),
            pending: None,
        };
        let mut h = FakeHost::new("");
        h.language = Some("python".into());
        p.install("", &mut h).unwrap();
        assert_eq!(h.programs[0].dir, folders.old, "updates the selected legacy package");
        assert!(
            h.programs[0]
                .args
                .iter()
                .any(|a| Path::new(a) == before.parent().unwrap())
        );
        p.program_finished(1, 0, &mut h);
        p.install("ty", &mut h).unwrap();
        assert_eq!(h.programs[1].dir, folders.new, "uninstalled server goes to MMTE");
        p.program_finished(2, 0, &mut h);

        put(based, &folders.new, 0o755);
        let selected = folders.bin(based).unwrap();
        assert!(
            selected.starts_with(&folders.new),
            "new executable wins when both are usable"
        );
        h.configured_language_server = Some(selected.join(based.command).display().to_string());
        p.install("", &mut h).unwrap();
        assert_eq!(h.programs[2].dir, folders.new);
        assert_eq!(h.programs[2].args.last().unwrap(), "basedpyright");
        std::fs::remove_dir_all(data).unwrap();
    }

    /// The package with the JSON server has one for ESLint, which the catalog doesn't list.
    #[cfg(unix)]
    #[test]
    fn languages_toml_finds_what_comes_with_a_package() {
        use std::os::unix::fs::PermissionsExt;
        let data = std::env::temp_dir().join(format!("mmte-lsp-extra-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let folders = Folders::at(&data);
        let json = SERVERS.iter().find(|s| s.name == "json-lsp").unwrap();
        let bin = folders.bin(json).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let program = bin.join("vscode-eslint-language-server");
        std::fs::write(&program, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let own = "[[language]]\nname = \"javascript\"\nserver = \"vscode-eslint-language-server\"\n";
        let mut langs = mmte::languages::Languages::load(Some(own)).unwrap();
        langs.offer_managed(offers(&toml::Table::new(), Some(&folders)).unwrap());
        // One installed on this machine may come first.
        let found = langs.get("javascript").unwrap().server_in(&[]).unwrap().0;
        assert!(Path::new(&found.command).is_absolute(), "{}", found.command);
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn terraform_variables_and_ocaml_interfaces_have_server_ids() {
        let mut langs = mmte::languages::Languages::load(None).unwrap();
        langs.offer_managed(servers(&toml::Table::new()).unwrap());
        for (file, id, command) in [
            ("main.tf", "terraform", "terraform-ls"),
            ("terraform.tfvars", "terraform-vars", "terraform-ls"),
            ("prod.auto.tfvars", "terraform-vars", "terraform-ls"),
            ("lib.ml", "ocaml", "ocamllsp"),
            ("lib.mli", "ocaml", "ocamllsp"),
        ] {
            let lang = langs.detect(Some(Path::new(file)), "").unwrap();
            assert_eq!(lang.name, id);
            assert_eq!(lang.offered[0].command.command, command);
        }
        let skipped = servers(&"skip = [\"terraform\"]".parse().unwrap()).unwrap();
        let terraform = skipped.iter().filter(|s| s.server.command == "terraform-ls");
        assert!(terraform.clone().count() == 2 && terraform.into_iter().all(|s| s.named_only));
        for file in ["main.tf.json", "terraform.tfvars.json"] {
            let lang = langs.detect(Some(Path::new(file)), "").unwrap();
            assert_eq!(lang.name, "json");
            assert_ne!(lang.offered[0].command.command, "terraform-ls");
        }
    }

    #[test]
    fn completion_is_matched_by_pid_and_only_success_reprobes() {
        let mut p = Lspconfig {
            folders: Some(Folders {
                new: folder(),
                old: folder().join("legacy"),
            }),
            settings: settings(&toml::Table::new()).unwrap(),
            pending: None,
        };
        let mut h = FakeHost::new("");
        p.install("ty", &mut h).unwrap();
        p.program_finished(99, 0, &mut h);
        assert_eq!(h.lsp_refreshes, 0);
        p.program_finished(1, 17, &mut h);
        assert_eq!(h.lsp_refreshes, 0);
        assert!(h.errors.last().unwrap().contains("status 17"));
        p.install("ty", &mut h).unwrap();
        p.program_finished(2, 0, &mut h);
        assert_eq!(h.lsp_refreshes, 1);
    }

    #[test]
    fn an_install_outlives_a_change_of_settings() {
        let mut h = FakeHost::new("");
        let mut p = new(&"prefer.python = \"ty\"".parse().unwrap()).unwrap();
        p.program_finished(1, 0, &mut h);
        assert_eq!((h.lsp_refreshes, h.errors.len()), (1, 0));
        p.program_finished(2, 17, &mut h);
        assert_eq!(h.lsp_refreshes, 1);
        assert!(h.errors[0].contains("status 17"));
    }

    #[test]
    fn a_skipped_language_can_name_what_is_installed() {
        let own = "[[language]]\nname = \"python\"\nserver = \"basedpyright-langserver\"\n\
                   [[language]]\nname = \"vue\"\nserver = \"typescript-language-server\"\n";
        let mut langs = mmte::languages::Languages::load(Some(own)).unwrap();
        langs.offer_managed(servers(&"skip = [\"python\", \"svelte\"]".parse().unwrap()).unwrap());
        let bin = |l: &str| langs.get(l).unwrap().server_bin.clone().unwrap();
        assert!(bin("python").ends_with("npm/basedpyright/bin"));
        assert!(bin("vue").ends_with("npm/typescript-language-server/bin"));
        assert!(langs.get("python").unwrap().offered.is_empty());
        assert!(langs.get("svelte").is_none(), "skipped, so still unknown");
    }

    #[test]
    fn docker_file_variants_are_detected() {
        let mut langs = mmte::languages::Languages::load(None).unwrap();
        langs.offer_managed(servers(&toml::Table::new()).unwrap());
        for f in [
            "Dockerfile",
            "Containerfile",
            "Dockerfile.dev",
            "Containerfile.prod",
            "web.dockerfile",
        ] {
            assert_eq!(langs.detect(Some(Path::new(f)), "").unwrap().name, "dockerfile");
        }
        assert_eq!(
            langs.detect(Some(Path::new("Dockerfile.md")), "").unwrap().name,
            "markdown"
        );
    }
}
