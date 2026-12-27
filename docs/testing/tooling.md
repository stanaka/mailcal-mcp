# Optional checkout-local tools

Follow the [build prerequisites](../../README.md) first. The default
`make check` uses your existing Cargo settings. To isolate Cargo downloads
and installed tools, run this from the checkout root in a POSIX shell.

```sh
(
    if [ -z "${CARGO_HOME:-}" ]; then
        if git check-ignore -q .cargo-home/; then
            export CARGO_HOME="$PWD/.cargo-home"
        else
            export CARGO_HOME="$PWD/target/.cargo-home"
        fi
    fi
    make check
)
```

The subshell preserves an existing nonempty `CARGO_HOME` and leaves your
shell unchanged. To opt into `.cargo-home/` on a fresh clone, add
`/.cargo-home/` to the local exclude file shown by
`git rev-parse --git-path info/exclude` before running the snippet.
The fallback lives under the repository's ignored `target/` directory
and can be removed by `cargo clean`.

No extra Cargo tools are required. For an optional trusted tool, run
`cargo install --locked --root "$CARGO_HOME" PACKAGE` inside the subshell
before `make check`, substituting the package name. Invoke its executable
directly as `"$CARGO_HOME/bin/TOOL"` (for example, under `.cargo-home/bin/`)
to avoid changing PATH. Use only trusted checkouts for local tools and
keep credentials out of the checkout.

Keep disposable test outputs under `target/`. If you configure other
in-tree cache or build paths, verify each with `git check-ignore -v`
before use and exclude any uncovered paths locally.
