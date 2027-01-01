# mmte-lsp-config

Language server setups for [MMTE](https://github.com/Alexander-Brandon/mmte). It knows how to start the usual server for each language, so an installed server works without configuring it.

## Install

You need MMTE 0.1.2 or later (with the managed-server and program-completion API), and the Rust toolchain it was built with.

1. Put the plugin in MMTE’s config folder.

   ```sh
   git clone https://github.com/Alexander-Brandon/mmte-lsp-config ~/.config/mmte/plugins/mmte-lsp-config
   ```

2. Add it to `plugins` near the top of `~/.config/mmte/config.toml`.

   ```toml
   plugins = ["mmte-lsp-config"]
   ```

3. Build it into MMTE, then restart MMTE.

   ```sh
   mmte plugin sync
   ```

To update, run `git pull` in that folder and `mmte plugin sync` again.

## Install language servers

In MMTE:

| Command | What it does |
| --- | --- |
| `:LspInstall` | Installs the server for the current file: the one `languages.toml` names, else the one you prefer, else the usual one |
| `:LspInstall basedpyright` | Installs one by name. A wrong name lists the right ones for the current file |
| `:lsp` | Says which servers are running |

The install runs in the terminal pane, with the tool the server is published for. You need that tool; without it, MMTE says where to get it.

| Tool | Servers for |
| --- | --- |
| npm | Python, JavaScript, TypeScript, JSON, HTML, CSS, YAML, Bash, PHP, Perl, Svelte, Prisma, Dockerfile, Elm, fish |
| rustup | Rust |
| Go | Go |
| Python’s pip | Python, with `:LspInstall ty` |
| Homebrew | Lua, TOML, Markdown, Java, Clojure, Terraform, CMake, LaTeX, Typst, Protobuf, just, Odin, WGSL, and Elixir with `:LspInstall expert` |

For other languages, `:LspInstall` says how to get the server. Some, such as those for Zig, Ruby and Haskell, have to match your version of the language, so they are left to its own tools. MMTE starts any server listed here that is on your `PATH`. For C and C++ on a Mac, `clangd` comes with Xcode’s command line tools.

After an install, MMTE starts the server without a restart. If another one still comes first for the file, it says which and how to change that. `:lsp` shows whether the server runs; `mmte health` checks all of them.

### What servers need

- npm’s servers need Node.js to run, and a recent one: 22.22.2 or later covers them. For Python without Node.js, use `:LspInstall ty`.
- gopls needs Go, and rust-analyzer needs Rust. rustup uses the toolchain of the current file’s project. A `rust-analyzer` that fails with “Unknown binary” is rustup’s stand-in: `:LspInstall` gets the real one.
- Bash needs [ShellCheck](https://www.shellcheck.net) to show errors. The server for fish needs [fish](https://fishshell.com/), and Elm’s needs the [Elm compiler](https://guide.elm-lang.org/install/elm.html). MMTE tells you when one is missing.
- Some Linux systems have pip in a package of its own, such as `python3-pip`.

### Where they go

What npm, Go and pip install goes in `~/.local/share/mmte/lsp`, apart from your own packages. Run `:LspInstall` again to update a server. Those installed when MMTE was called BVM, in `~/.local/share/bvm/lsp`, still work and are updated there.

## Settings

They are optional, in `config.toml`.

```toml
[plugin.mmte-lsp-config]
skip = ["markdown"]  # languages to start no server for
prefer = { python = "basedpyright", javascript = "vtsls", typescript = "vtsls", tsx = "vtsls" }
```

`prefer` puts a server first for a language. If it isn’t installed or fails to start, MMTE tries the next one. A change applies to the open files when MMTE reloads the config.

A server in MMTE’s `languages.toml` comes before the ones here. It can name any server installed here, for any language, even a skipped one. `:LspInstall` then installs that server, or says so when it isn’t one this plugin knows.

To install with a key, bind it to `mmte-lsp-config.install`.

## Add or change a server

Each server is one row of `SERVERS` in [src/lib.rs](src/lib.rs).

```rust
known(&["python"], "pyright", Npm(&["pyright"]), "pyright-langserver", STDIO, PYTHON_ROOTS),
```

In order, a row has the languages, its name for `:LspInstall`, how it is installed (`ByHand` or `Comes`, with where to get it, if MMTE can’t), the command, its arguments and the files that mark a project. `.config(...)` adds settings as JSON. When a language has several rows, MMTE uses the first that is installed, and recommends the first when none is.

A language MMTE has no grammar for also needs its file names in `FILES`. [nvim-lspconfig](https://github.com/neovim/nvim-lspconfig/tree/master/lsp) is a good place to look up a server’s command. Servers that need more from the editor than a command and settings, such as Vue’s, don’t fit here yet.

To test with a MMTE checkout beside this one, run

```sh
cargo test --config 'patch.crates-io.mmte.path="../mmte"'
```

Add `-- --ignored --nocapture` to also download the npm and pip servers into a temporary folder and check that each one works with a real file. Servers on your `PATH` are checked too. It takes about a minute. Set `MMTE_LSP_LIVE` to a folder to keep the downloads for the next run.

## License

[Apache-2.0](LICENSE)
