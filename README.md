# bvm-lspconfig

Language server setups for [BVM](https://github.com/Alexander-Brandon/bvm). It knows how to start the usual server for each language, so an installed server works without configuring it.

## Install

You need BVM and the Rust toolchain it was built with.

1. Put the plugin in BVM’s config folder.

   ```sh
   git clone https://github.com/Alexander-Brandon/bvm-lspconfig ~/.config/bvm/plugins/bvm-lspconfig
   ```

2. Add it to `plugins` near the top of `~/.config/bvm/config.toml`.

   ```toml
   plugins = ["bvm-lspconfig"]
   ```

3. Build it into BVM, then restart BVM.

   ```sh
   bvm plugin sync
   ```

To update, run `git pull` in that folder and `bvm plugin sync` again.

## Install language servers

In BVM:

| Command | What it does |
| --- | --- |
| `:LspInstall` | Installs the usual server for the current file |
| `:LspInstall basedpyright` | Installs one by its name in `SERVERS` |
| `:lsp` | Says which servers are running |

The install runs in the terminal pane, with the tool the server is published for:

| Tool | Servers for |
| --- | --- |
| npm | Python, JavaScript, TypeScript, JSON, HTML, CSS, YAML, Bash, PHP, Svelte, Prisma, Dockerfile, Elm, fish |
| rustup | Rust |
| Go | Go |
| Python’s pip | Python, with `:LspInstall ty` |
| Homebrew | Lua |

You need that tool, and npm’s servers need a recent Node.js (22.22.2 or later covers them). What npm, Go and pip install goes in `~/.local/share/bvm/lsp`, apart from your own packages. Run `:LspInstall` again to update those. Bash also needs [ShellCheck](https://www.shellcheck.net) to show errors.

Without the tool, BVM says where to get it. Node.js, Go and Rust are needed to use their servers, not only to install them. For Python without Node.js, use `:LspInstall ty`. Some Linux systems have pip in a package of its own, such as `python3-pip`. For Lua without Homebrew, download [lua-language-server](https://github.com/LuaLS/lua-language-server/releases) and put it on your `PATH`.

For other languages, install a server yourself. BVM starts any server listed here that is on your `PATH`. For C and C++ on a Mac, `clangd` comes with Xcode’s command line tools.

## Settings

It is optional, in `config.toml`.

```toml
[plugin.bvm-lspconfig]
skip = ["markdown"]  # languages to start no server for
```

A key can be bound to `bvm-lspconfig.install`. A server set in BVM’s `languages.toml` always comes before the ones here.

## Add or change a server

Each server is one row of `SERVERS` in [src/lib.rs](src/lib.rs).

```rust
known(&["python"], "pyright", Npm(&["pyright"]), "pyright-langserver", STDIO, PYTHON_ROOTS),
```

In order, a row has the languages, its name for `:LspInstall`, how it is installed (`ByHand` if BVM can’t), the command, its arguments and the files that mark a project. `.config(...)` adds settings as JSON. When a language has several rows, BVM uses the first that is installed, and recommends the first when none is.

A language BVM has no grammar for also needs its file names in `FILES`. [nvim-lspconfig](https://github.com/neovim/nvim-lspconfig/tree/master/lsp) is a good place to look up a server’s command. Servers that need more from the editor than a command and settings, such as Vue’s, don’t fit here yet.

To test with a BVM checkout beside this one, run

```sh
cargo test --config 'patch."https://github.com/Alexander-Brandon/bvm".bvm-api.path="../bvm/crates/bvm-api"'
```

## License

[Apache-2.0](LICENSE)
