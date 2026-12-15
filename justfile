set positional-arguments

alias bfuse := build-pdfuse
alias ball := build-all
alias bhaal := build-all
alias bfind := build-pdfind
alias rfuse := run-pdfuse
alias rfind := run-pdfind
alias bfuser := build-pdfuse-release
alias bfinder := build-pdfind-release
alias balr := build-all-release
alias rfuser := run-pdfuse-release
alias rfinder := run-pdfind-release

# List all available recipes
default:
   just --list

[group('proto')]
proto1:
   cargo run --bin pdfuse -- test_items/image/large.png -o output.pdf  #&& cargo run --bin pdfind -- output.pdf 

[group('build')]
build-pdfuse:
   cargo build --bin pdfuse

[group('build')]
build-pdfind:
   cargo build --bin pdfind

[group('build')]
build-all: build-pdfind build-pdfuse

[group('build')]
build-pdfuse-release:
   cargo build --release --bin pdfuse

[group('build')]
build-pdfind-release:
   cargo build --release --bin pdfind

[group('build')]
build-all-release: build-pdfind-release build-pdfuse-release

[group('run')]
run-pdfuse:
   cargo run --bin pdfuse --

[group('run')]
run-pdfind:
   cargo run --bin pdfind --

[group('run')]
run-pdfuse-release *args:
   cargo run --release --bin pdfuse -- "$@"

[group('run')]
run-pdfind-release *args:
   cargo run --release --bin pdfind -- "$@"

# Launch all tests in the whole workspace
test:
   cargo test --no-run -p pdfuse-utils
   cargo test --no-run -p pdfuse-sizing
   cargo test --no-run -p pdfuse-parameters
   cargo test --no-run -p pdfuse-commandline
   cargo test --no-run -p pdfuse-merging
   cargo test -q --message-format short -p pdfuse-utils 2>/dev/null
   cargo test -q --message-format short -p pdfuse-sizing 2>/dev/null
   cargo test -q --message-format short -p pdfuse-parameters 2>/dev/null
   cargo test -q --message-format short -p pdfuse-commandline 2>/dev/null
   cargo test -q --message-format short -p pdfuse-merging 2>/dev/null
